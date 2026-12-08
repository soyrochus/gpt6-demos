//! TCC-I2 invitation encoding, Noise channel binding and device proofs.
use super::*;
use anyhow::{Context, bail};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use hkdf::Hkdf;
use sha2::{Digest as _, Sha256};

pub const LIFETIME: u64 = 86400;
pub const TOKEN_MAX: usize = 4096;
const TAG: &[u8] = b"TCC/invite2";
#[derive(Clone, Serialize, Deserialize)]
pub struct Invite {
    pub id: Id,
    pub author: Key,
    pub secret: Key,
    pub expires: u64,
    pub origins: Vec<String>,
}

impl Invite {
    pub fn create(key: &SigningKey, origins: Vec<String>, at: u64) -> Result<Self> {
        ensure!(
            !origins.is_empty(),
            "Configure a rendezvous service before creating an invitation."
        );
        let invite = Self {
            id: Id::random(),
            author: pairing::public(key),
            secret: Key::random(),
            expires: at + LIFETIME,
            origins,
        };
        invite.validate_origins()?;
        Ok(invite)
    }
    fn validate_origins(&self) -> Result<()> {
        ensure!(
            (1..=8).contains(&self.origins.len())
                && self.origins.is_sorted()
                && self.origins.windows(2).all(|w| w[0] != w[1]),
            "Invalid invitation origins."
        );
        for o in &self.origins {
            ensure!(
                o.len() <= 255 && signal::origin(o, true)? == *o,
                "Invalid invitation origin."
            );
        }
        Ok(())
    }
    fn body(&self) -> Vec<u8> {
        let mut b = TAG.to_vec();
        b.extend(self.id.0);
        b.extend(self.author.0);
        b.extend(self.secret.0);
        b.extend(self.expires.to_be_bytes());
        b.push(self.origins.len() as u8);
        for o in &self.origins {
            field(&mut b, o.as_bytes());
        }
        b
    }
    pub fn token(&self, key: &SigningKey) -> String {
        let mut b = self.body();
        b.extend(key.sign(&b).to_bytes());
        format!("tcc2.{}", B64.encode(b))
    }
    pub fn parse(token: &str, mine: Key, at: u64) -> Result<Self> {
        ensure!(token.len() <= TOKEN_MAX, "Invitation is too long.");
        let Some(payload) = token.trim().strip_prefix("tcc2.") else {
            bail!("Unsupported invitation. Update both clients and request a fresh invitation.")
        };
        let parse = || -> Result<Self> {
            let bytes = B64.decode(payload)?;
            let mut r = Reader(&bytes);
            ensure!(r.take(TAG.len())? == TAG, "tag");
            let id = r.fixed()?;
            let author: Key = r.fixed()?;
            let secret = r.fixed()?;
            let expires = u64::from_be_bytes(r.take(8)?.try_into()?);
            let count = r.take(1)?[0];
            ensure!((1..=8).contains(&count), "count");
            let mut origins = vec![];
            for _ in 0..count {
                origins.push(std::str::from_utf8(r.field()?)?.to_owned());
            }
            let signature = Signature::from_slice(r.0)?;
            VerifyingKey::from_bytes(&author.0)?
                .verify_strict(&bytes[..bytes.len() - 64], &signature)?;
            let invite = Self {
                id,
                author,
                secret,
                expires,
                origins,
            };
            invite.validate_origins()?;
            Ok(invite)
        };
        let invite = parse().map_err(|_| {
            anyhow::anyhow!("Invalid invitation. Copy the complete invitation again.")
        })?;
        ensure!(
            invite.expires > at,
            "Invitation expired. Ask for a fresh invitation."
        );
        ensure!(
            invite.expires <= at.saturating_add(LIFETIME + 300),
            "Invalid invitation expiry."
        );
        ensure!(
            invite.author != mine,
            "This device created the invitation. Open it on the other device."
        );
        Ok(invite)
    }
    fn prologue(&self, origin: &str) -> Vec<u8> {
        let mut b = b"TCC/enroll2".to_vec();
        b.extend(Sha256::digest(self.body()));
        field(&mut b, origin.as_bytes());
        b
    }
    pub fn room(&self, origin: &str) -> Key {
        let mut key = [0; 32];
        Hkdf::<Sha256>::new(Some(b"TCC/room2"), &self.secret.0)
            .expand(&self.prologue(origin), &mut key)
            .expect("fixed key size");
        Fixed(key)
    }
    pub fn handshake(&self, origin: &str, joiner: bool) -> Result<snow::HandshakeState> {
        let prologue = self.prologue(origin);
        let b = snow::Builder::new("Noise_NNpsk0_25519_ChaChaPoly_SHA256".parse()?)
            .psk(0, &self.secret.0)?
            .prologue(&prologue)?;
        Ok(if joiner {
            b.build_initiator()?
        } else {
            b.build_responder()?
        })
    }
}
pub struct Transcript {
    pub hash: Key,
    pub author: Key,
    pub joiner: Key,
    pub transaction: Id,
}
impl Transcript {
    fn message(&self, joiner: bool, label: &str) -> Vec<u8> {
        let mut b = b"TCC/proof2".to_vec();
        b.extend(self.hash.0);
        b.extend(self.author.0);
        b.extend(self.joiner.0);
        b.extend(self.transaction.0);
        b.push(u8::from(joiner));
        field(&mut b, label.as_bytes());
        b
    }
    pub fn proof(&self, key: &SigningKey, joiner: bool, label: &str) -> Vec<u8> {
        let mut bytes = key.sign(&self.message(joiner, label)).to_bytes().to_vec();
        bytes.extend(label.as_bytes());
        bytes
    }
    pub fn verify(&self, joiner: bool, bytes: &[u8]) -> Result<String> {
        let (sig, label) = bytes.split_at_checked(64).context("short proof")?;
        let label = std::str::from_utf8(label)?;
        ensure!(
            !label.trim().is_empty() && label.len() <= 80 && !label.chars().any(char::is_control),
            "invalid label"
        );
        let key = if joiner { self.joiner } else { self.author };
        VerifyingKey::from_bytes(&key.0)?
            .verify_strict(&self.message(joiner, label), &Signature::from_slice(sig)?)?;
        Ok(label.into())
    }
}
pub fn safety_code(a: Key, b: Key) -> String {
    let mut keys = [a, b];
    keys.sort();
    let mut hash = Sha256::new();
    hash.update(b"TCC/contact2");
    for key in keys {
        hash.update(key.0);
    }
    hash.finalize()
        .chunks(2)
        .map(hex::encode_upper)
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn signal(bytes: &[u8]) -> Wire {
    Wire::Signal {
        nonce: Fixed::random(),
        ciphertext: B64.encode(bytes),
    }
}
pub fn payload(wire: Wire) -> Result<Vec<u8>> {
    let Wire::Signal { ciphertext, .. } = wire else {
        bail!("enrollment connection closed")
    };
    ensure!(ciphertext.len() <= 1024, "oversized enrollment frame");
    Ok(B64.decode(ciphertext)?)
}
