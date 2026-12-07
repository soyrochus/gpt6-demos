use super::*;
use crate::pairing::public;
use anyhow::{Context, bail};
use chacha20poly1305::{
    KeyInit, XChaCha20Poly1305,
    aead::{Aead, Payload},
};
use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use hkdf::Hkdf;
use sha2::{Digest as _, Sha256};
use std::{
    collections::VecDeque,
    time::{Duration, Instant},
};
use url::Url;

pub fn origin(input: &str, local_test: bool) -> Result<String> {
    let u = Url::parse(input)?;
    let authority = input
        .split_once("://")
        .context("expected origin")?
        .1
        .trim_end_matches('/');
    ensure!(
        !authority.is_empty()
            && !authority.contains(['/', '@', '\\', '?', '#'])
            && !input.chars().any(char::is_whitespace)
            && !input.ends_with("//")
            && u.path() == "/"
            && u.query().is_none()
            && u.fragment().is_none(),
        "expected bare origin"
    );
    let localhost = matches!(u.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    ensure!(
        u.scheme() == "https" || (u.scheme() == "http" && local_test && localhost),
        "HTTPS required"
    );
    Ok(u.origin().ascii_serialization())
}

#[derive(Clone)]
pub struct Binding {
    pub origin: String,
    pub room: Key,
    pub role: u8,
    keys: [Key; 2],
    peers: [Key; 2],
}
impl Binding {
    pub fn new(origin: String, secret: Key, mine: Key, peer: Key) -> Result<Self> {
        ensure!(mine != peer, "self pair");
        let role = u8::from(mine > peer);
        let kdf = Hkdf::<Sha256>::new(Some(b"TCC/1"), &secret.0);
        let derive = |purpose: &[u8], role: Option<u8>| {
            let mut info = Vec::new();
            field(&mut info, purpose);
            field(&mut info, origin.as_bytes());
            info.extend(role);
            let mut out = [0; 32];
            kdf.expand(&info, &mut out).expect("fixed HKDF length");
            Fixed(out)
        };
        let room = derive(b"room", None);
        let keys = [derive(b"signal", Some(0)), derive(b"signal", Some(1))];
        let mut peers = [mine, peer];
        peers.sort();
        Ok(Self {
            origin,
            room,
            role,
            keys,
            peers,
        })
    }
    fn aad(&self, role: u8) -> Vec<u8> {
        let mut b = b"TCC/signal".to_vec();
        b.push(VERSION);
        field(&mut b, self.origin.as_bytes());
        b.extend(self.room.0);
        b.push(role);
        b
    }
    fn prefix(&self, role: u8) -> Vec<u8> {
        let mut b = b"TCC/sdp".to_vec();
        b.extend([VERSION, role]);
        field(&mut b, self.origin.as_bytes());
        b.extend(self.room.0);
        b
    }
    pub fn sign(
        &self,
        key: &SigningKey,
        session: Id,
        at: u64,
        sdp: &str,
        offer: Option<Digest>,
    ) -> Result<Vec<u8>> {
        ensure!(
            public(key) == self.peers[self.role as usize] && offer.is_some() == (self.role == 1),
            "incorrect sender"
        );
        let mut b = self.prefix(self.role);
        b.extend(session.0);
        for peer in self.peers {
            b.extend(peer.0);
        }
        b.extend(at.to_be_bytes());
        field(&mut b, sdp.as_bytes());
        if let Some(hash) = offer {
            b.extend(hash.0);
        }
        b.extend(key.sign(&b).to_bytes());
        Ok(b)
    }
    pub fn seal(&self, signed: &[u8]) -> Result<Wire> {
        let nonce = Fixed::<24>::random();
        let cipher = XChaCha20Poly1305::new((&self.keys[self.role as usize].0).into());
        let ciphertext = cipher
            .encrypt(
                (&nonce.0).into(),
                Payload {
                    msg: signed,
                    aad: &self.aad(self.role),
                },
            )
            .map_err(|_| anyhow::anyhow!("invalid signal"))?;
        Ok(Wire::Signal {
            nonce,
            ciphertext: B64.encode(ciphertext),
        })
    }
    pub fn open(
        &self,
        frame: Wire,
        expected: Option<(Id, Digest)>,
        at: u64,
    ) -> Result<OfferOrAnswer> {
        let Wire::Signal { nonce, ciphertext } = frame else {
            bail!("expected signal")
        };
        let role = 1 - self.role;
        ensure!(
            expected.is_some() == (role == 1) && ciphertext.len() <= WS_MAX,
            "unexpected signal"
        );
        let cipher = XChaCha20Poly1305::new((&self.keys[role as usize].0).into());
        let signed = cipher
            .decrypt(
                (&nonce.0).into(),
                Payload {
                    msg: &B64.decode(ciphertext)?,
                    aad: &self.aad(role),
                },
            )
            .map_err(|_| anyhow::anyhow!("unauthenticated signal"))?;
        let sig_at = signed.len().checked_sub(64).context("short signature")?;
        let (body, sig) = signed.split_at(sig_at);
        VerifyingKey::from_bytes(&self.peers[role as usize].0)?
            .verify_strict(body, &Signature::from_slice(sig)?)?;
        let mut r = Reader(body);
        let prefix = self.prefix(role);
        ensure!(r.take(prefix.len())? == prefix, "incorrect binding");
        let session = r.fixed()?;
        for peer in self.peers {
            ensure!(r.fixed()? == peer, "incorrect peers");
        }
        ensure!(
            at.abs_diff(u64::from_be_bytes(r.take(8)?.try_into()?)) <= 120,
            "stale signal"
        );
        let sdp = std::str::from_utf8(r.field()?)?.to_owned();
        if let Some((id, hash)) = expected {
            ensure!(
                id == session && r.fixed()? == hash,
                "incorrect offer binding"
            );
        }
        ensure!(r.0.is_empty(), "trailing bytes");
        Ok(OfferOrAnswer {
            session,
            sdp,
            hash: hash(&signed),
        })
    }
}
pub struct OfferOrAnswer {
    pub session: Id,
    pub sdp: String,
    pub hash: Digest,
}
pub fn hash(bytes: &[u8]) -> Digest {
    Fixed(Sha256::digest(bytes).into())
}

#[derive(Default)]
pub struct ReplayCache(VecDeque<(Instant, Id)>);
impl ReplayCache {
    pub fn accept(&mut self, id: Id) -> Result<()> {
        let now = Instant::now();
        while self
            .0
            .front()
            .is_some_and(|(seen, _)| now.duration_since(*seen) >= Duration::from_secs(300))
        {
            self.0.pop_front();
        }
        ensure!(
            self.0.len() < 1024 && !self.0.iter().any(|(_, seen)| *seen == id),
            "replayed offer or full cache"
        );
        self.0.push_back((now, id));
        Ok(())
    }
}
