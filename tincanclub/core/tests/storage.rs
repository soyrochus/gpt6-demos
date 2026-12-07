use anyhow::Result;
use std::{
    fs::{self, File},
    io::Write,
    os::unix::fs::PermissionsExt,
    sync::atomic::AtomicBool,
};
use tempfile::tempdir;
use tincanclub_core::{
    history::History,
    profile::Profile,
    transfer::{Offer, Partial, Snapshot},
};
use tincanclub_protocol::{fingerprint, signal::hash, *};

#[test]
fn pairing_pinning_one_time_forget_and_recovery() -> Result<()> {
    let root = tempdir()?;
    let a_dir = root.path().join("a");
    let mut a = Profile::open(&a_dir, true)?;
    let mut b = Profile::open(&root.path().join("b"), true)?;
    let mut c = Profile::open(&root.path().join("c"), true)?;
    let invite = a.invite()?;
    assert!(a.inspect(&invite).is_err());
    assert!(b.confirm(&invite, "incorrect", "a".into()).is_err());
    let (_, reply) = b.confirm(&invite, &fingerprint(a.public()), "Studio".into())?;
    let (_, other) = c.confirm(&invite, &fingerprint(a.public()), "Studio".into())?;
    let (peer, _) = a.confirm(&reply.unwrap(), &fingerprint(b.public()), "Home".into())?;
    assert!(
        a.confirm(&other.unwrap(), &fingerprint(c.public()), "Other".into())
            .is_err()
    );
    let mine = a.public();
    let id = Id::random();
    a.history.chat(peer, false, id, "hello")?;
    a.history.chat(peer, false, id, "hello")?;
    assert!(a.history.chat(peer, false, id, "changed").is_err());
    let secret = a.pairs()[0].secret;
    assert!(
        !fs::read(a_dir.join("history.sqlite"))?
            .windows(32)
            .any(|w| w == secret.0)
    );
    a.forget(peer, false)?;
    assert_eq!(a.history.recent(peer, 10)?.len(), 1);
    let invite = a.invite()?;
    a.revoke()?;
    assert!(
        tincanclub_protocol::pairing::Invitation::parse(&invite, b.public(), now() + 86401)
            .is_err()
    );
    drop(a);
    let a = Profile::open(&a_dir, true)?;
    assert!(a.public() == mine && a.pairs().is_empty());
    assert_eq!(
        fs::metadata(a_dir.join("private.json"))?
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    drop(a);
    fs::write(a_dir.join("private.json"), b"corrupt")?;
    assert!(Profile::open(&a_dir, true).is_err());
    Ok(())
}
fn offer(bytes: &[u8]) -> Offer {
    Offer {
        id: Id::random(),
        name: "sample.bin".into(),
        length: bytes.len() as u64,
        digest: hash(bytes),
    }
}
fn frame(id: Id, offset: u64, bytes: &[u8]) -> Vec<u8> {
    let mut b = id.0.to_vec();
    b.extend(offset.to_be_bytes());
    b.extend(bytes);
    b
}
#[test]
fn verified_publish_offset_finish_collision_and_cleanup() -> Result<()> {
    let root = tempdir()?;
    let dir = root.path();
    let h = History::open(dir)?;
    let data = b"verified";
    let o = offer(data);
    let dest = dir.join("output");
    let mut p = Partial::create(o.clone(), &dest, &h)?;
    p.finished = true;
    assert!(!p.complete());
    assert!(p.write(&frame(o.id, 1, data)).is_err());
    assert!(p.write(&frame(Id::random(), 0, data)).is_err());
    p.write(&frame(o.id, 0, data))?;
    assert!(p.complete());
    fs::write(&dest, b"already there")?;
    assert!(p.publish().is_err());
    assert_eq!(fs::read(&dest)?, b"already there");
    let wrong = dir.join("wrong");
    let mut p = Partial::create(o.clone(), &wrong, &h)?;
    p.finished = true;
    p.write(&frame(o.id, 0, b"tampered"))?;
    assert!(p.publish().is_err() && !wrong.exists());
    let zero = dir.join("zero");
    let mut p = Partial::create(offer(b""), &zero, &h)?;
    p.finished = true;
    p.publish()?;
    assert_eq!(fs::metadata(zero)?.len(), 0);
    assert!(Partial::create(o.clone(), &dir.join("missing/file"), &h).is_err());
    let p = Partial::create(o, &dir.join("interrupted"), &h)?;
    let path = p.path().to_owned();
    // Simulate process death before NamedTempFile's destructor runs.
    std::mem::forget(p);
    drop(h);
    let _h = History::open(dir)?;
    assert!(!path.exists());
    Ok(())
}
#[test]
fn snapshot_size_limits_and_stability() -> Result<()> {
    let root = tempdir()?;
    let src = root.path().join("source");
    let file = File::create(&src)?;
    file.set_len(FILE_MAX + 1)?;
    let cancel = AtomicBool::new(false);
    assert!(Snapshot::stage(root.path(), &src, Id::random(), &cancel).is_err());
    file.set_len(FILE_MAX)?;
    let mut snap = Snapshot::stage(root.path(), &src, Id::random(), &cancel)?;
    assert_eq!(snap.offer.length, FILE_MAX);
    File::create(&src)?.write_all(b"replaced")?;
    let mut size = 0;
    while let Some(bytes) = snap.next_frame()? {
        let (_, offset, payload) = file_frame(&bytes)?;
        assert_eq!(offset, size);
        assert!(payload.iter().all(|b| *b == 0));
        size += payload.len() as u64;
    }
    assert_eq!(size, FILE_MAX);
    Ok(())
}
