pub mod enrollment;
pub mod pairing;
pub mod signal;

use anyhow::{Result, ensure};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD as B64};
use rand::{RngCore, rngs::OsRng};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::time::{SystemTime, UNIX_EPOCH};

pub const VERSION: u8 = 1;
pub const WS_MAX: usize = 64 * 1024;
pub const CONTROL_MAX: usize = 16 * 1024;
pub const CHUNK: usize = 16 * 1024;
pub const FILE_MAX: u64 = 100 * 1024 * 1024;
pub type Id = Fixed<16>;
pub type Key = Fixed<32>;
pub type Digest = Fixed<32>;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Fixed<const N: usize>(pub [u8; N]);

impl<const N: usize> Fixed<N> {
    pub fn random() -> Self {
        let mut bytes = [0; N];
        OsRng.fill_bytes(&mut bytes);
        Self(bytes)
    }
    pub fn encode(&self) -> String {
        B64.encode(self.0)
    }
    pub fn parse(text: &str) -> Result<Self> {
        let bytes = B64.decode(text)?;
        Ok(Self(
            bytes
                .try_into()
                .map_err(|_| anyhow::anyhow!("invalid field length"))?,
        ))
    }
}

impl<const N: usize> Serialize for Fixed<N> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.encode())
    }
}
impl<'de, const N: usize> Deserialize<'de> for Fixed<N> {
    fn deserialize<D: serde::Deserializer<'de>>(de: D) -> Result<Self, D::Error> {
        Self::parse(&String::deserialize(de)?).map_err(serde::de::Error::custom)
    }
}
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
pub fn fingerprint(key: Key) -> String {
    use sha2::{Digest, Sha256};
    let bytes = Sha256::digest(key.0);
    bytes
        .chunks(2)
        .map(hex::encode_upper)
        .collect::<Vec<_>>()
        .join(" ")
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Envelope<T> {
    version: u8,
    body: T,
}

fn encode<T: Serialize>(body: &T, max: usize) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(&Envelope {
        version: VERSION,
        body,
    })?;
    ensure!(bytes.len() <= max, "frame too large");
    Ok(bytes)
}
fn decode<T: DeserializeOwned>(bytes: &[u8], max: usize) -> Result<T> {
    ensure!(bytes.len() <= max, "frame too large");
    let frame: Envelope<T> = serde_json::from_slice(bytes)?;
    ensure!(frame.version == VERSION, "unsupported version");
    Ok(frame.body)
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Wire {
    Join {
        room: Key,
        role: u8,
    },
    Signal {
        nonce: Fixed<24>,
        ciphertext: String,
    },
    JoinEnrollment {
        room: Key,
        role: u8,
    },
    Registered,
    PeerPresent,
    PeerLeft,
    RoomUnavailable,
    PeerAbsent,
}
impl Wire {
    pub fn encode(&self) -> Result<Vec<u8>> {
        encode(self, WS_MAX)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let frame = decode(bytes, WS_MAX)?;
        match &frame {
            Self::Join { role, .. } | Self::JoinEnrollment { role, .. } => {
                ensure!(*role < 2, "invalid role")
            }
            Self::Signal { ciphertext, .. } => {
                ensure!(B64.decode(ciphertext)?.len() >= 16, "invalid signal")
            }
            _ => {}
        }
        Ok(frame)
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub enum Reason {
    Cancelled,
    Timeout,
    Storage,
    Integrity,
    Busy,
    Invalid,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
pub enum Control {
    Hello {
        session: Id,
    },
    Chat {
        id: Id,
        text: String,
    },
    ChatAck {
        id: Id,
    },
    FileOffer {
        id: Id,
        name: String,
        length: u64,
        sha256: Digest,
    },
    FileAccept {
        id: Id,
    },
    FileReject {
        id: Id,
    },
    FileFinish {
        id: Id,
    },
    FileReceipt {
        id: Id,
        length: u64,
        sha256: Digest,
    },
    FileCancel {
        id: Id,
        reason: Reason,
    },
    FileError {
        id: Id,
        reason: Reason,
    },
}
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !matches!(name, "." | "..")
        && !name
            .chars()
            .any(|c| c.is_control() || matches!(c, '/' | '\\'))
}
impl Control {
    fn validate(&self) -> Result<()> {
        match self {
            Self::Chat { text, .. } => ensure!(
                !text.is_empty() && text.len() <= 8192,
                "invalid chat length"
            ),
            Self::FileOffer { name, length, .. } => {
                ensure!(valid_name(name) && *length <= FILE_MAX, "invalid offer")
            }
            Self::FileReceipt { length, .. } => ensure!(*length <= FILE_MAX, "invalid receipt"),
            _ => {}
        }
        Ok(())
    }
    pub fn encode(&self) -> Result<Vec<u8>> {
        self.validate()?;
        encode(self, CONTROL_MAX)
    }
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let frame: Self = decode(bytes, CONTROL_MAX)?;
        frame.validate()?;
        Ok(frame)
    }
}

pub fn file_frame(bytes: &[u8]) -> Result<(Id, u64, &[u8])> {
    ensure!(
        (25..=24 + CHUNK).contains(&bytes.len()),
        "invalid chunk size"
    );
    Ok((
        Fixed(bytes[..16].try_into()?),
        u64::from_be_bytes(bytes[16..24].try_into()?),
        &bytes[24..],
    ))
}

pub(crate) fn field(out: &mut Vec<u8>, bytes: &[u8]) {
    out.extend((bytes.len() as u32).to_be_bytes());
    out.extend(bytes);
}
pub(crate) struct Reader<'a>(pub &'a [u8]);
impl<'a> Reader<'a> {
    pub fn take(&mut self, n: usize) -> Result<&'a [u8]> {
        let (head, tail) = self
            .0
            .split_at_checked(n)
            .ok_or_else(|| anyhow::anyhow!("short frame"))?;
        self.0 = tail;
        Ok(head)
    }
    pub fn fixed<const N: usize>(&mut self) -> Result<Fixed<N>> {
        Ok(Fixed(self.take(N)?.try_into()?))
    }
    pub fn field(&mut self) -> Result<&'a [u8]> {
        let len = u32::from_be_bytes(self.take(4)?.try_into()?);
        self.take(len as usize)
    }
}
