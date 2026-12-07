use crate::connection::Endpoints;
use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::SigningKey;
use fs2::FileExt;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use tincanclub_protocol::{
    Id, Key, fingerprint, now,
    pairing::{Invitation, Reply, public},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Pair {
    pub peer: Key,
    pub secret: Key,
    pub label: String,
    pub awaiting: bool,
    #[serde(default)]
    pub reply: Option<String>,
}
#[derive(Clone, Serialize, Deserialize)]
struct Vault {
    seed: Key,
    pairs: Vec<Pair>,
    invitations: Vec<Invitation>,
    label: String,
    endpoints: Endpoints,
}
#[derive(Serialize, Deserialize)]
struct Marker {
    public: Key,
    keyring: Option<Id>,
}

pub struct Profile {
    pub dir: PathBuf,
    _lock: File,
    marker: Marker,
    vault: Vault,
    pub history: crate::history::History,
}
fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("invalid profile path")?;
    let mut temp = NamedTempFile::new_in(dir)?;
    temp.write_all(bytes)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    File::open(dir)?.sync_all()?;
    Ok(())
}
fn entry(id: Id) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new("TinCanClub", &id.encode())?)
}
fn label_ok(label: &str) -> Result<()> {
    ensure!(
        !label.trim().is_empty() && label.len() <= 80 && !label.chars().any(char::is_control),
        "invalid location label"
    );
    Ok(())
}
impl Profile {
    /// local_files is an explicit isolated development profile (also usable without D-Bus).
    pub fn open(dir: &Path, local_files: bool) -> Result<Self> {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        let meta = fs::symlink_metadata(dir)?;
        ensure!(
            meta.is_dir() && meta.permissions().mode() & 0o077 == 0,
            "profile needs a private 0700 directory"
        );
        let dir = dir.canonicalize()?;
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dir.join(".lock"))?;
        lock.try_lock_exclusive()
            .context("profile is already in use")?;
        let marker_path = dir.join("location.json");
        let vault_path = dir.join("private.json");
        let (marker, vault) = if marker_path.try_exists()? {
            let marker: Marker = serde_json::from_slice(&fs::read(&marker_path)?)
                .context("identity needs recovery")?;
            let raw = if let Some(id) = marker.keyring {
                entry(id)?
                    .get_secret()
                    .context("unlock or restore location credential")?
            } else {
                let meta = fs::symlink_metadata(&vault_path)
                    .context("restore missing private location file")?;
                ensure!(
                    meta.is_file() && meta.permissions().mode() & 0o077 == 0,
                    "unsafe private file"
                );
                fs::read(vault_path)?
            };
            (
                marker,
                serde_json::from_slice(&raw).context("restore damaged location credential")?,
            )
        } else {
            ensure!(
                !vault_path.try_exists()? && !dir.join("history.sqlite").try_exists()?,
                "missing identity marker; restore profile"
            );
            let vault = Vault {
                seed: Key::random(),
                pairs: vec![],
                invitations: vec![],
                label: "My location".into(),
                endpoints: Endpoints::default(),
            };
            let raw = serde_json::to_vec(&vault)?;
            let id = Id::random();
            let secure = !local_files && entry(id).and_then(|e| Ok(e.set_secret(&raw)?)).is_ok();
            if !secure {
                atomic(&vault_path, &raw)?;
            }
            let marker = Marker {
                public: public(&SigningKey::from_bytes(&vault.seed.0)),
                keyring: secure.then_some(id),
            };
            atomic(&marker_path, &serde_json::to_vec(&marker)?)?;
            (marker, vault)
        };
        ensure!(
            public(&SigningKey::from_bytes(&vault.seed.0)) == marker.public,
            "identity mismatch; restore profile"
        );
        let history = crate::history::History::open(&dir)?;
        Ok(Self {
            dir,
            _lock: lock,
            marker,
            vault,
            history,
        })
    }
    fn commit(&mut self, vault: Vault) -> Result<()> {
        let raw = serde_json::to_vec(&vault)?;
        if let Some(id) = self.marker.keyring {
            entry(id)?.set_secret(&raw)?;
        } else {
            atomic(&self.dir.join("private.json"), &raw)?;
        }
        self.vault = vault;
        Ok(())
    }
    pub fn key(&self) -> SigningKey {
        SigningKey::from_bytes(&self.vault.seed.0)
    }
    pub fn public(&self) -> Key {
        self.marker.public
    }
    pub fn pairs(&self) -> &[Pair] {
        &self.vault.pairs
    }
    pub fn label(&self) -> &str {
        &self.vault.label
    }
    pub fn endpoints(&self) -> Endpoints {
        self.vault.endpoints.clone()
    }
    pub fn configure(&mut self, label: String, mut endpoints: Endpoints) -> Result<()> {
        label_ok(&label)?;
        endpoints.validate()?;
        let mut v = self.vault.clone();
        v.label = label;
        v.endpoints = endpoints;
        self.commit(v)
    }
    pub fn invite(&mut self) -> Result<String> {
        let (invite, token) = Invitation::create(&self.key(), now());
        let mut v = self.vault.clone();
        v.invitations.retain(|i| i.expires > now());
        ensure!(v.invitations.len() < 16, "too many pending invitations");
        v.invitations.push(invite);
        self.commit(v)?;
        Ok(token)
    }
    pub fn revoke(&mut self) -> Result<()> {
        let mut v = self.vault.clone();
        v.invitations.clear();
        self.commit(v)
    }
    pub fn inspect(&self, token: &str) -> Result<Key> {
        if let Ok(invite) = Invitation::parse(token, self.public(), now()) {
            Ok(invite.author)
        } else {
            Ok(self.reply(token)?.peer)
        }
    }
    fn reply(&self, token: &str) -> Result<Reply> {
        let r = Reply::parse(token, self.public(), now())?;
        ensure!(
            self.vault
                .invitations
                .iter()
                .any(|i| i.id == r.id && i.expires == r.expires),
            "invitation consumed or revoked"
        );
        Ok(r)
    }
    pub fn confirm(
        &mut self,
        token: &str,
        expected: &str,
        label: String,
    ) -> Result<(Key, Option<String>)> {
        label_ok(&label)?;
        let peer = self.inspect(token)?;
        ensure!(
            fingerprint(peer) == expected,
            "fingerprint confirmation mismatch"
        );
        ensure!(
            !self.vault.pairs.iter().any(|p| p.peer == peer),
            "location already paired"
        );
        let mut v = self.vault.clone();
        let (secret, reply) = if let Ok(i) = Invitation::parse(token, self.public(), now()) {
            (i.secret, Some(i.reply(&self.key())))
        } else {
            let r = self.reply(token)?;
            let index = v
                .invitations
                .iter()
                .position(|i| i.id == r.id)
                .context("invitation consumed")?;
            (v.invitations.remove(index).secret, None)
        };
        v.pairs.push(Pair {
            peer,
            secret,
            label,
            awaiting: reply.is_some(),
            reply: reply.clone(),
        });
        self.commit(v)?;
        Ok((peer, reply))
    }
    pub fn established(&mut self, peer: Key) -> Result<()> {
        let mut v = self.vault.clone();
        if let Some(p) = v.pairs.iter_mut().find(|p| p.peer == peer && p.awaiting) {
            p.awaiting = false;
            p.reply = None;
            self.commit(v)?;
        }
        Ok(())
    }
    pub fn rename_peer(&mut self, peer: Key, label: String) -> Result<()> {
        label_ok(&label)?;
        let mut v = self.vault.clone();
        v.pairs
            .iter_mut()
            .find(|p| p.peer == peer)
            .context("unknown peer")?
            .label = label;
        self.commit(v)
    }
    pub fn forget(&mut self, peer: Key, delete_history: bool) -> Result<()> {
        let mut v = self.vault.clone();
        v.pairs.retain(|p| p.peer != peer);
        if v.pairs.len() == self.vault.pairs.len() {
            bail!("unknown location");
        }
        self.commit(v)?;
        if delete_history {
            self.history.delete(peer)?;
        }
        Ok(())
    }
}
