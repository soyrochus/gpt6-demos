use super::*;
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};

#[derive(Clone, Serialize, Deserialize)]
pub struct Invitation {
    pub id: Id,
    pub author: Key,
    pub secret: Key,
    pub expires: u64,
}
#[derive(Clone)]
pub struct Reply {
    pub id: Id,
    pub author: Key,
    pub peer: Key,
    pub expires: u64,
}

pub fn public(key: &SigningKey) -> Key {
    Fixed(key.verifying_key().to_bytes())
}

fn token(domain: &[u8], id: Id, first: Key, second: Key, expires: u64, key: &SigningKey) -> String {
    let mut bytes = domain.to_vec();
    bytes.push(VERSION);
    bytes.extend(id.0);
    bytes.extend(first.0);
    bytes.extend(second.0);
    bytes.extend(expires.to_be_bytes());
    bytes.extend(key.sign(&bytes).to_bytes());
    B64.encode(bytes)
}
fn read(value: &str, tag: &[u8], reply: bool, at: u64) -> Result<(Id, Key, Key, u64)> {
    ensure!(value.len() < 512, "invalid pairing token");
    let bytes = B64.decode(value.trim())?;
    let mut r = Reader(&bytes);
    ensure!(
        r.take(tag.len())? == tag && r.take(1)? == [VERSION],
        "invalid pairing token"
    );
    let id = r.fixed()?;
    let first: Key = r.fixed()?;
    let second: Key = r.fixed()?;
    let expires = u64::from_be_bytes(r.take(8)?.try_into()?);
    ensure!(
        at < expires && r.0.len() == 64,
        "expired or invalid pairing token"
    );
    let signer = if reply { second } else { first };
    VerifyingKey::from_bytes(&signer.0)?
        .verify_strict(&bytes[..bytes.len() - 64], &Signature::from_slice(r.0)?)?;
    Ok((id, first, second, expires))
}
impl Invitation {
    pub fn create(key: &SigningKey, at: u64) -> (Self, String) {
        let invite = Self {
            id: Id::random(),
            author: public(key),
            secret: Key::random(),
            expires: at + 86400,
        };
        let text = token(
            b"TCC/invite",
            invite.id,
            invite.author,
            invite.secret,
            invite.expires,
            key,
        );
        (invite, text)
    }
    pub fn parse(value: &str, mine: Key, at: u64) -> Result<Self> {
        let (id, author, secret, expires) = read(value, b"TCC/invite", false, at)?;
        ensure!(author != mine, "self invitation");
        Ok(Self {
            id,
            author,
            secret,
            expires,
        })
    }
    pub fn reply(&self, key: &SigningKey) -> String {
        token(
            b"TCC/reply",
            self.id,
            self.author,
            public(key),
            self.expires,
            key,
        )
    }
}
impl Reply {
    pub fn parse(value: &str, mine: Key, at: u64) -> Result<Self> {
        let (id, author, peer, expires) = read(value, b"TCC/reply", true, at)?;
        ensure!(author == mine && peer != mine, "incorrect reply recipient");
        Ok(Self {
            id,
            author,
            peer,
            expires,
        })
    }
}
