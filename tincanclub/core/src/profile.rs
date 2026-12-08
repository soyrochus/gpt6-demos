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
    Id, Key,
    enrollment::{Invite, LIFETIME},
    now,
    pairing::{Invitation, public},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Pair {
    pub peer: Key,
    pub secret: Key,
    pub label: String,
    #[serde(default, rename = "awaiting", skip_serializing)]
    legacy_awaiting: bool,
    #[serde(default)]
    enrollment_id: Option<Id>,
    #[serde(default)]
    pub verified: bool,
    #[serde(default)]
    pub retired: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "stage")]
pub enum Stage {
    Issued,
    Review {
        old: Key,
    },
    Joining {
        transaction: Id,
        submitted: bool,
        old: Option<Key>,
    },
    Won {
        transaction: Id,
        peer: Key,
        material: Key,
    },
}
impl Stage {
    fn replaces(&self) -> Option<Key> {
        match *self {
            Self::Review { old } => Some(old),
            Self::Joining { old, .. } => old,
            _ => None,
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Enrollment {
    pub invite: Invite,
    pub state: Stage,
}
impl Enrollment {
    pub fn deadline(&self) -> u64 {
        let grace = matches!(
            self.state,
            Stage::Won { .. }
                | Stage::Joining {
                    submitted: true,
                    ..
                }
        );
        self.invite
            .expires
            .saturating_add(if grace { LIFETIME } else { 0 })
    }
}
#[derive(Clone, Serialize, Deserialize)]
struct Vault {
    seed: Key,
    pairs: Vec<Pair>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    invitations: Vec<Invitation>,
    #[serde(default, rename = "enrollment_v2")]
    enrollments: Vec<Enrollment>,
    #[serde(default)]
    pub migration_notice: bool,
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
    pub(crate) write_failed: bool,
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
                enrollments: vec![],
                migration_notice: false,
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
        let mut profile = Self {
            dir,
            _lock: lock,
            marker,
            vault,
            write_failed: false,
            history,
        };
        if !profile.vault.invitations.is_empty()
            || profile.vault.pairs.iter().any(|p| p.legacy_awaiting)
        {
            let mut v = profile.vault.clone();
            v.invitations.clear();
            v.pairs.retain(|p| !p.legacy_awaiting);
            v.migration_notice = true;
            profile.commit(v)?;
        }
        profile.prune()?;
        Ok(profile)
    }
    fn commit(&mut self, vault: Vault) -> Result<()> {
        ensure!(
            !self.write_failed,
            "Reopen the profile before trying again."
        );
        let raw = serde_json::to_vec(&vault)?;
        let saved = if let Some(id) = self.marker.keyring {
            entry(id).and_then(|e| Ok(e.set_secret(&raw)?))
        } else {
            atomic(&self.dir.join("private.json"), &raw)
        };
        // A directory sync or keyring call can fail after publishing. Reopen to establish
        // which vault won before attempting another admission or revocation.
        if saved.is_err() {
            self.write_failed = true;
        }
        saved.context("Could not save the local pairing credential. Reopen the profile.")?;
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
    pub fn enrollments(&self) -> &[Enrollment] {
        &self.vault.enrollments
    }
    pub fn migration_notice(&self) -> bool {
        self.vault.migration_notice
    }
    pub fn prune(&mut self) -> Result<bool> {
        let at = now();
        if self.enrollments().iter().all(|e| e.deadline() > at) {
            return Ok(false);
        }
        let mut v = self.vault.clone();
        v.enrollments.retain(|e| e.deadline() > at);
        self.commit(v)?;
        Ok(true)
    }
    pub fn issue(&mut self) -> Result<Id> {
        self.prune()?;
        ensure!(
            self.enrollments()
                .iter()
                .filter(|e| matches!(e.state, Stage::Issued))
                .count()
                < 16,
            "Revoke a pending invitation before creating another."
        );
        ensure!(
            self.enrollments().len() < 64,
            "Too many pending pairings. Try again later."
        );
        let invite = Invite::create(&self.key(), self.endpoints().origins, now())?;
        let id = invite.id;
        let mut v = self.vault.clone();
        v.migration_notice = false;
        v.enrollments.push(Enrollment {
            invite,
            state: Stage::Issued,
        });
        self.commit(v)?;
        Ok(id)
    }
    pub fn join(&mut self, token: &str, replace: Option<Key>) -> Result<Option<Key>> {
        self.prune()?;
        let invite = Invite::parse(token, self.public(), now())?;
        ensure!(
            invite
                .origins
                .iter()
                .any(|o| self.vault.endpoints.origins.contains(o)),
            "No common rendezvous service. Check the configured origins."
        );
        if let Some(old) = replace {
            ensure!(
                self.pairs().iter().any(|p| p.peer == old && !p.retired),
                "Unknown or replaced location."
            );
            ensure!(
                old != invite.author,
                "This location still has its saved key."
            );
            ensure!(
                !self.pairs().iter().any(|p| p.peer == invite.author),
                "This key already belongs to a saved location."
            );
            ensure!(
                !self.blocked(old),
                "A replacement is already pending for this location."
            );
        } else if let Some(p) = self.pairs().iter().find(|p| p.peer == invite.author) {
            ensure!(
                !self.blocked(p.peer),
                "This location key is retired or under review."
            );
            if p.enrollment_id == Some(invite.id) {
                return Ok(Some(p.peer));
            }
        }
        if let Some(e) = self.enrollments().iter().find(|e| e.invite.id == invite.id) {
            ensure!(
                e.invite.author == invite.author
                    && matches!(e.state,Stage::Joining{old,..} if old==replace),
                "Invitation is already in use."
            );
            return Ok(None);
        }
        ensure!(
            !self
                .enrollments()
                .iter()
                .any(|e| e.invite.author == invite.author
                    && matches!(e.state, Stage::Review { .. } | Stage::Joining { .. })),
            "A pairing for this device is already pending."
        );
        ensure!(
            self.enrollments().len() < 64
                && self
                    .enrollments()
                    .iter()
                    .filter(|e| matches!(e.state, Stage::Review { .. } | Stage::Joining { .. }))
                    .count()
                    < 16,
            "Too many pending invitations."
        );
        let state = if let Some(old) = replace {
            Stage::Review { old }
        } else {
            Stage::Joining {
                transaction: Id::random(),
                submitted: false,
                old: None,
            }
        };
        let mut v = self.vault.clone();
        v.migration_notice = false;
        v.enrollments.push(Enrollment { invite, state });
        self.commit(v)?;
        Ok(None)
    }
    pub fn confirm_replacement(&mut self, id: Id) -> Result<()> {
        let mut v = self.vault.clone();
        let e = v
            .enrollments
            .iter_mut()
            .find(|e| e.invite.id == id && e.invite.expires > now())
            .context("Invitation expired.")?;
        let Stage::Review { old } = e.state else {
            bail!("No replacement to confirm.")
        };
        e.state = Stage::Joining {
            transaction: Id::random(),
            submitted: false,
            old: Some(old),
        };
        self.commit(v)
    }
    pub fn blocked(&self, key: Key) -> bool {
        let retired = self.pairs().iter().any(|p| p.peer == key && p.retired);
        retired
            || self
                .enrollments()
                .iter()
                .any(|e| e.state.replaces() == Some(key))
    }
    pub fn cancel(&mut self, id: Id) -> Result<()> {
        let mut v = self.vault.clone();
        let n = v.enrollments.len();
        v.enrollments
            .retain(|e| e.invite.id != id || matches!(e.state, Stage::Won { .. }));
        ensure!(v.enrollments.len() < n, "Invitation already closed.");
        self.commit(v)
    }
    pub fn mark_submitted(&mut self, id: Id, tx: Id) -> Result<()> {
        let mut v = self.vault.clone();
        let e = v
            .enrollments
            .iter_mut()
            .find(|e| e.invite.id == id && e.deadline() > now())
            .context("Invitation expired.")?;
        let Stage::Joining {
            transaction,
            ref mut submitted,
            ..
        } = e.state
        else {
            bail!("Not joining.")
        };
        ensure!(tx == transaction, "Wrong transaction.");
        if *submitted {
            return Ok(());
        }
        *submitted = true;
        self.commit(v)
    }
    pub fn accept_claim(
        &mut self,
        id: Id,
        tx: Id,
        peer: Key,
        label: String,
    ) -> Result<(Key, bool)> {
        label_ok(&label)?;
        let mut v = self.vault.clone();
        let e = v
            .enrollments
            .iter_mut()
            .find(|e| e.invite.id == id && e.deadline() > now())
            .context("Invitation expired or revoked.")?;
        if let Stage::Won {
            transaction,
            peer: winner,
            material,
        } = e.state
        {
            ensure!(
                winner == peer && transaction == tx,
                "Invitation already used."
            );
            ensure!(
                v.pairs.iter().any(|p| p.peer == peer && !p.retired),
                "Location forgotten."
            );
            return Ok((material, false));
        }
        ensure!(
            matches!(e.state, Stage::Issued) && e.invite.expires > now(),
            "Invitation is closed."
        );
        ensure!(
            peer != self.public()
                && !self.blocked(peer)
                && !self.enrollments().iter().any(|r| r.invite.author == peer
                    && matches!(
                        r.state,
                        Stage::Review { .. } | Stage::Joining { old: Some(_), .. }
                    )),
            "A replacement key requires explicit confirmation."
        );
        // Simultaneous invitations in opposite directions must elect the same transaction.
        ensure!(
            self.public() < peer
                || !self
                    .enrollments()
                    .iter()
                    .any(|r| r.invite.author == peer && matches!(r.state, Stage::Joining { .. })),
            "Reciprocal invitation in progress."
        );
        let existing = v.pairs.iter().find(|p| p.peer == peer);
        let secret = existing.map(|p| p.secret).unwrap_or_else(Key::random);
        let new = existing.is_none();
        e.state = Stage::Won {
            material: secret,
            transaction: tx,
            peer,
        };
        v.enrollments
            .retain(|r| !(r.invite.author == peer && matches!(r.state, Stage::Joining { .. })));
        if new {
            v.pairs.push(Pair {
                peer,
                secret,
                label,
                verified: false,
                retired: false,
                legacy_awaiting: false,
                enrollment_id: Some(id),
            });
        }
        self.commit(v)?;
        Ok((secret, new))
    }
    pub fn finish_join(
        &mut self,
        id: Id,
        tx: Id,
        peer: Key,
        secret: Key,
        label: String,
    ) -> Result<()> {
        label_ok(&label)?;
        let mut v = self.vault.clone();
        let e = v
            .enrollments
            .iter()
            .find(|e| e.invite.id == id && e.invite.author == peer && e.deadline() > now())
            .context("Invitation cancelled or expired.")?;
        let Stage::Joining {
            transaction,
            submitted: true,
            old,
        } = e.state
        else {
            bail!("No submitted claim.")
        };
        ensure!(
            transaction == tx && !self.blocked(peer),
            "Conflicting claim."
        );
        if let Some(old) = old {
            let p = v
                .pairs
                .iter_mut()
                .find(|p| p.peer == old && !p.retired)
                .context("Original location unavailable.")?;
            p.retired = true;
            p.verified = false;
        }
        v.enrollments.retain(|e| {
            !(e.invite.author == peer
                && matches!(e.state, Stage::Joining { .. } | Stage::Review { .. }))
        });
        if let Some(pair) = v.pairs.iter_mut().find(|p| p.peer == peer) {
            pair.secret = secret;
            pair.enrollment_id = Some(id);
        } else {
            v.pairs.push(Pair {
                peer,
                secret,
                label,
                verified: false,
                retired: false,
                legacy_awaiting: false,
                enrollment_id: Some(id),
            });
        }
        self.commit(v)
    }
    pub fn acknowledge(&mut self, id: Id, tx: Id, peer: Key) -> Result<()> {
        let mut v = self.vault.clone();
        let count = v.enrollments.len();
        v.enrollments.retain(|e| {
            let acknowledged=matches!(e.state,Stage::Won{transaction,peer:winner,..} if transaction==tx && winner==peer);
            e.invite.id!=id || !acknowledged
        });
        ensure!(v.enrollments.len() < count, "Unknown completion record.");
        self.commit(v)
    }
    pub fn verify(&mut self, peer: Key) -> Result<()> {
        ensure!(!self.blocked(peer), "Location key changed.");
        let mut v = self.vault.clone();
        v.pairs
            .iter_mut()
            .find(|p| p.peer == peer)
            .context("Unknown location.")?
            .verified = true;
        self.commit(v)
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
        v.enrollments.retain(|e| {
            let committed = matches!(e.state,Stage::Won{peer:winner,..} if winner==peer);
            e.invite.author != peer && e.state.replaces() != Some(peer) && !committed
        });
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
