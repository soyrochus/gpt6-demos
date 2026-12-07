use crate::history::History;
use anyhow::{Context, Result, ensure};
use bytes::Bytes;
use sha2::{Digest as _, Sha256};
use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, Write},
    os::unix::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use tempfile::{Builder, NamedTempFile};
use tincanclub_protocol::{CHUNK, Control, Digest, FILE_MAX, Fixed, Id, file_frame, valid_name};

#[derive(Clone)]
pub struct Offer {
    pub id: Id,
    pub name: String,
    pub length: u64,
    pub digest: Digest,
}
impl Offer {
    pub fn message(&self) -> Control {
        Control::FileOffer {
            id: self.id,
            name: self.name.clone(),
            length: self.length,
            sha256: self.digest,
        }
    }
}
pub fn basename(path: &Path) -> Result<String> {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .context("invalid file name")?;
    ensure!(valid_name(name), "invalid file name");
    Ok(name.into())
}
pub struct Snapshot {
    pub offer: Offer,
    file: File,
    pub offset: u64,
}
impl Snapshot {
    pub fn stage(dir: &Path, source: &Path, id: Id, cancel: &AtomicBool) -> Result<Self> {
        let name = basename(source)?;
        let mut input = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(source)?;
        let m = input.metadata()?;
        ensure!(
            m.is_file() && m.len() <= FILE_MAX,
            "select a regular file up to 100 MiB"
        );
        let mut file = tempfile::tempfile_in(dir)?;
        let mut digest = Sha256::new();
        let mut length = 0;
        let mut buf = [0; CHUNK];
        loop {
            ensure!(!cancel.load(Ordering::Relaxed), "cancelled");
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            length += n as u64;
            ensure!(length <= FILE_MAX, "file exceeds 100 MiB");
            file.write_all(&buf[..n])?;
            digest.update(&buf[..n]);
        }
        file.rewind()?;
        Ok(Self {
            offer: Offer {
                id,
                name,
                length,
                digest: Fixed(digest.finalize().into()),
            },
            file,
            offset: 0,
        })
    }
    pub fn next_frame(&mut self) -> Result<Option<Bytes>> {
        let n = (self.offer.length - self.offset).min(CHUNK as u64) as usize;
        if n == 0 {
            return Ok(None);
        }
        let mut bytes = Vec::with_capacity(n + 24);
        bytes.extend(self.offer.id.0);
        bytes.extend(self.offset.to_be_bytes());
        bytes.resize(n + 24, 0);
        self.file.read_exact(&mut bytes[24..])?;
        self.offset += n as u64;
        Ok(Some(bytes.into()))
    }
}
pub struct Partial {
    pub offer: Offer,
    dest: PathBuf,
    temp: NamedTempFile,
    pub offset: u64,
    hash: Sha256,
    pub finished: bool,
}
impl Partial {
    pub fn create(offer: Offer, dest: &Path, history: &History) -> Result<Self> {
        let parent = dest
            .parent()
            .context("choose a destination")?
            .canonicalize()?;
        let dest = parent.join(dest.file_name().context("choose a file")?);
        ensure!(!dest.try_exists()?, "destination exists");
        let temp = Builder::new()
            .prefix(".tincanclub-part-")
            .rand_bytes(16)
            .tempfile_in(parent)?;
        history.track_partial(temp.path(), temp.as_file())?;
        Ok(Self {
            offer,
            dest,
            temp,
            offset: 0,
            hash: Sha256::new(),
            finished: false,
        })
    }
    pub fn path(&self) -> &Path {
        self.temp.path()
    }
    pub fn write(&mut self, bytes: &[u8]) -> Result<()> {
        let (id, offset, chunk) = file_frame(bytes)?;
        ensure!(
            id == self.offer.id
                && offset == self.offset
                && offset + chunk.len() as u64 <= self.offer.length,
            "invalid chunk sequence"
        );
        self.temp.write_all(chunk)?;
        self.hash.update(chunk);
        self.offset += chunk.len() as u64;
        Ok(())
    }
    pub fn complete(&self) -> bool {
        self.finished && self.offset == self.offer.length
    }
    pub fn publish(self) -> Result<()> {
        ensure!(
            self.complete() && self.hash.finalize().as_slice() == self.offer.digest.0,
            "file verification failed"
        );
        self.temp.as_file().sync_all()?;
        self.temp.persist_noclobber(&self.dest)?;
        File::open(self.dest.parent().context("destination directory")?)?.sync_all()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn write_failure_cannot_publish_or_advance_offset() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let history = History::open(dir.path())?;
        let dest = dir.path().join("result");
        let id = Id::random();
        let offer = Offer {
            id,
            name: "result".into(),
            length: 1,
            digest: tincanclub_protocol::signal::hash(b"x"),
        };
        let mut partial = Partial::create(offer, &dest, &history)?;
        let (_, path) = partial.temp.into_parts();
        // Linux's full device returns ENOSPC on the first actual data write.
        partial.temp =
            NamedTempFile::from_parts(OpenOptions::new().write(true).open("/dev/full")?, path);
        let mut frame = id.0.to_vec();
        frame.extend(0u64.to_be_bytes());
        frame.push(b'x');
        assert!(partial.write(&frame).is_err());
        assert_eq!(partial.offset, 0);
        drop(partial);
        assert!(!dest.exists());
        Ok(())
    }
}
