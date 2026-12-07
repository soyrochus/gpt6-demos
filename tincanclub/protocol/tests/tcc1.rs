use anyhow::Result;
use ed25519_dalek::SigningKey;
use serde_json::Value;
use tincanclub_protocol::{pairing::*, signal::*, *};

#[test]
fn transcript_vectors_and_signal_binding() -> Result<()> {
    let v: Value = serde_json::from_str(include_str!("../fixtures/tcc1.json"))?;
    let bytes = |s: &Value| hex::decode(s.as_str().unwrap()).unwrap();
    let keys: Vec<_> = v["seeds"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| SigningKey::from_bytes(&bytes(s).try_into().unwrap()))
        .collect();
    let secret = Fixed(bytes(&v["pair_secret"]).try_into().unwrap());
    let sid = Fixed(bytes(&v["session"]).try_into().unwrap());
    let at = v["unix_seconds"].as_u64().unwrap();
    let bind = |i: usize, o: &str, secret| {
        Binding::new(o.into(), secret, public(&keys[i]), public(&keys[1 - i]))
    };
    let origin = v["origin"].as_str().unwrap();
    let a = bind(0, origin, secret)?;
    let b = bind(1, origin, secret)?;
    assert_eq!(a.room.encode(), v["room"]);
    assert!(a.room == b.room && a.room != bind(0, "https://backup.example", secret)?.room);
    let offer = a.sign(&keys[0], sid, at, v["offer"]["sdp"].as_str().unwrap(), None)?;
    assert_eq!(offer, bytes(&v["offer"]["signed_hex"]));
    let hash = hash(&offer);
    let answer = b.sign(
        &keys[1],
        sid,
        at,
        v["answer"]["sdp"].as_str().unwrap(),
        Some(hash),
    )?;
    assert_eq!(answer, bytes(&v["answer"]["signed_hex"]));
    let frame = a.seal(&offer)?;
    assert!(b.open(frame.clone(), None, at)?.hash == hash);
    assert!(a.open(b.seal(&answer)?, Some((sid, hash)), at)?.session == sid);
    assert!(
        a.open(b.seal(&answer)?, Some((Id::random(), hash)), at)
            .is_err()
    );
    assert!(
        a.open(b.seal(&answer)?, Some((sid, Key::random())), at)
            .is_err()
    );
    assert!(b.open(frame.clone(), None, at + 121).is_err());
    assert!(
        bind(1, "https://other.example", secret)?
            .open(frame.clone(), None, at)
            .is_err()
    );
    assert!(
        bind(1, origin, Key::random())?
            .open(frame.clone(), None, at)
            .is_err()
    );
    let stranger = SigningKey::from_bytes(&Key::random().0);
    let wrong = Binding::new(origin.into(), secret, public(&keys[1]), public(&stranger))?;
    assert!(wrong.open(frame.clone(), None, at).is_err());
    let mut tampered = offer.clone();
    tampered[10] ^= 1;
    assert!(b.open(a.seal(&tampered)?, None, at).is_err());
    let wire = String::from_utf8(frame.encode()?)?;
    for text in [
        v["offer"]["sdp"].as_str().unwrap(),
        &public(&keys[0]).encode(),
        &public(&keys[1]).encode(),
    ] {
        assert!(!wire.contains(text));
    }
    let mut replay = ReplayCache::default();
    replay.accept(sid)?;
    assert!(replay.accept(sid).is_err());
    Ok(())
}
#[test]
fn framing_origin_and_limits() -> Result<()> {
    assert_eq!(
        origin("HTTPS://EXAMPLE.COM:443/", false)?,
        "https://example.com"
    );
    assert_eq!(
        origin("https://example.com:9443", false)?,
        "https://example.com:9443"
    );
    for invalid in [
        "http://localhost",
        "https://u@host",
        "https://host/path",
        "https://host/?q",
        "https://host/#x",
        "https://host/a/..",
    ] {
        assert!(origin(invalid, false).is_err());
    }
    assert!(origin("http://127.0.0.1:1234", true).is_ok());
    let id = Id::random();
    let good = Control::Chat {
        id,
        text: "ok".into(),
    }
    .encode()?;
    let text = String::from_utf8(good)?;
    for bad in [
        text.replace("\"version\":1", "\"version\":2"),
        text.replace("\"text\":\"ok\"", "\"text\":\"a\",\"text\":\"ok\""),
        text.replace(&id.encode(), "invalid"),
    ] {
        assert!(Control::decode(bad.as_bytes()).is_err());
    }
    assert!(
        Control::Chat {
            id,
            text: "é".repeat(4097)
        }
        .encode()
        .is_err()
    );
    assert!(Wire::decode(&vec![0; WS_MAX + 1]).is_err());
    for name in ["", ".", "..", "a/b", "a\\b", "a\nb"] {
        assert!(!valid_name(name));
    }
    for n in [0, 24, 25 + CHUNK] {
        assert!(file_frame(&vec![0; n]).is_err());
    }
    Ok(())
}
