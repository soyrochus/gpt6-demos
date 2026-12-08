use anyhow::Result;
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use ed25519_dalek::SigningKey;
use tincanclub_protocol::{enrollment::*, pairing::public, *};
#[test]
fn independent_enrollment_fixture() -> Result<()> {
    let f: serde_json::Value = serde_json::from_str(include_str!("../fixtures/enrollment2.json"))?;
    let a = SigningKey::from_bytes(&[1; 32]);
    let b = SigningKey::from_bytes(&[2; 32]);
    let origin = "https://meet.example.org";
    let i = Invite {
        id: Fixed([4; 16]),
        author: public(&a),
        secret: Fixed([3; 32]),
        expires: 2000000000,
        origins: vec![origin.into()],
    };
    assert_eq!(i.token(&a), f["token"]);
    assert_eq!(i.room(origin).encode(), f["room"]);
    assert!(Invite::parse(&i.token(&a), public(&b), i.expires - 10)?.id == i.id);
    let first = B64.decode(f["messages"][0].as_str().unwrap())?;
    let mut buffer = [0; 512];
    let mut responder = i.handshake(origin, false)?;
    assert_eq!(responder.read_message(&first, &mut buffer)?, 48);
    assert_eq!(&buffer[..32], public(&b).0);
    assert!(
        i.handshake("https://other.example.org", false)?
            .read_message(&first, &mut buffer)
            .is_err()
    );
    let mut wrong = i.clone();
    wrong.secret = i.room(origin);
    assert!(
        wrong
            .handshake(origin, false)?
            .read_message(&first, &mut buffer)
            .is_err()
    );

    // Feed the independent responder message into Snow with the fixture's fixed initiator ephemeral.
    use sha2::{Digest, Sha256};
    let encoded = B64.decode(i.token(&a).strip_prefix("tcc2.").unwrap())?;
    let mut prologue = b"TCC/enroll2".to_vec();
    prologue.extend(Sha256::digest(&encoded[..encoded.len() - 64]));
    prologue.extend((origin.len() as u32).to_be_bytes());
    prologue.extend(origin.as_bytes());
    let mut initiator = snow::Builder::new("Noise_NNpsk0_25519_ChaChaPoly_SHA256".parse()?)
        .psk(0, &i.secret.0)?
        .prologue(&prologue)?
        .fixed_ephemeral_key_for_testing_only(&[7; 32])
        .build_initiator()?;
    let n = initiator.write_message(&[public(&b).0.as_slice(), &[6; 16]].concat(), &mut buffer)?;
    assert_eq!(first, &buffer[..n]);
    assert_eq!(
        initiator.read_message(
            &B64.decode(f["messages"][1].as_str().unwrap())?,
            &mut buffer
        )?,
        0
    );
    assert_eq!(
        B64.encode(initiator.get_handshake_hash()),
        f["handshake_hash"]
    );
    let mut t = Transcript {
        hash: Fixed(initiator.get_handshake_hash().try_into()?),
        author: public(&a),
        joiner: public(&b),
        transaction: Fixed([6; 16]),
    };
    let proof = t.proof(&b, true, "Home");
    assert_eq!(B64.encode(&proof), f["joiner_proof"]);
    assert_eq!(t.verify(true, &proof)?, "Home");
    assert!(t.verify(false, &proof).is_err());
    t.transaction = Id::random();
    assert!(t.verify(true, &proof).is_err());
    assert_eq!(
        safety_code(public(&a), public(&b)).replace(' ', ""),
        f["code"]
    );
    Ok(())
}

#[test]
fn reject_invalid_expired_self_and_legacy_before_registration() -> Result<()> {
    let author = SigningKey::from_bytes(&[1; 32]);
    let peer = public(&SigningKey::from_bytes(&[2; 32]));
    let i = Invite::create(&author, vec!["https://one.example.org".into()], 100)?;
    let token = i.token(&author);
    for invalid in ["short", "tcc3.bad", "tcc2.bad", &"a".repeat(TOKEN_MAX + 1)] {
        assert!(Invite::parse(invalid, peer, 100).is_err());
    }
    assert!(Invite::parse(&token, public(&author), 100).is_err());
    assert!(Invite::parse(&token, peer, i.expires).is_err());
    let mut modified = B64.decode(&token[5..])?;
    modified[40] ^= 1;
    assert!(Invite::parse(&format!("tcc2.{}", B64.encode(modified)), peer, 100).is_err());
    Ok(())
}
