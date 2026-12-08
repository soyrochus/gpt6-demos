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
use tincanclub_protocol::{signal::hash, *};

#[test]
fn pairing_pinning_one_time_forget_and_recovery() -> Result<()> {
    let root = tempdir()?;
    let a_dir = root.path().join("a");
    let mut a = Profile::open(&a_dir, true)?;
    let mut b = Profile::open(&root.path().join("b"), true)?;
    let mut c = Profile::open(&root.path().join("c"), true)?;
    let endpoints = tincanclub_core::connection::Endpoints {
        origins: vec!["https://meet.example.org".into()],
        ..Default::default()
    };
    for p in [&mut a, &mut b, &mut c] {
        p.configure("Studio".into(), endpoints.clone())?;
    }
    let id = a.issue()?;
    let token = a.enrollments()[0].invite.token(&a.key());
    assert!(a.join(&token, None).is_err());
    c.configure(
        "Other".into(),
        tincanclub_core::connection::Endpoints {
            origins: vec!["https://other.example.org".into()],
            ..Default::default()
        },
    )?;
    assert!(c.join(&token, None).is_err() && c.enrollments().is_empty());
    b.join(&token, None)?;
    let tx = match b.enrollments()[0].state {
        tincanclub_core::profile::Stage::Joining { transaction, .. } => transaction,
        _ => unreachable!(),
    };
    b.mark_submitted(id, tx)?;
    let peer = b.public();
    let (material, first) = a.accept_claim(id, tx, peer, "Home".into())?;
    assert!(first);
    assert!(
        a.accept_claim(id, Id::random(), c.public(), "Other".into())
            .is_err()
    );
    let (retry, new) = a.accept_claim(id, tx, peer, "Home".into())?;
    assert!(!new && retry == material);
    b.finish_join(id, tx, a.public(), material, "Studio".into())?;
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
    let id = a.issue()?;
    let invite = a.enrollments()[0].invite.token(&a.key());
    a.cancel(id)?;
    assert!(a.accept_claim(id, tx, peer, "Home".into()).is_err());
    assert!(enrollment::Invite::parse(&invite, b.public(), now() + 86401).is_err());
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

fn invite_token(profile: &mut Profile) -> Result<(Id, String)> {
    let id = profile.issue()?;
    let token = profile
        .enrollments()
        .iter()
        .find(|e| e.invite.id == id)
        .unwrap()
        .invite
        .token(&profile.key());
    Ok((id, token))
}
fn submit(recipient: &mut Profile, id: Id) -> Result<Id> {
    let state = &recipient
        .enrollments()
        .iter()
        .find(|e| e.invite.id == id)
        .unwrap()
        .state;
    let tincanclub_core::profile::Stage::Joining { transaction, .. } = *state else {
        anyhow::bail!("missing attempt")
    };
    recipient.mark_submitted(id, transaction)?;
    Ok(transaction)
}
#[test]
fn explicit_key_replacement_preserves_history_and_verification_is_local() -> Result<()> {
    let root = tempdir()?;
    let open = |name: &str| -> Result<Profile> {
        let mut p = Profile::open(&root.path().join(name), true)?;
        p.configure(
            "Identical label".into(),
            tincanclub_core::connection::Endpoints {
                origins: vec!["https://one.example.org".into()],
                ..Default::default()
            },
        )?;
        Ok(p)
    };
    let mut local = open("local")?;
    let mut original = open("old")?;
    let mut replacement = open("new")?;
    let (id, token) = invite_token(&mut original)?;
    local.join(&token, None)?;
    let tx = submit(&mut local, id)?;
    let (secret, _) = original.accept_claim(id, tx, local.public(), "Identical label".into())?;
    local.finish_join(id, tx, original.public(), secret, "Identical label".into())?;
    local.verify(original.public())?;
    assert!(local.pairs()[0].verified && !original.pairs()[0].verified);
    local
        .history
        .chat(original.public(), true, Id::random(), "old history")?;
    let (id, token) = invite_token(&mut replacement)?;
    local.join(&token, None)?;
    assert!(!local.blocked(original.public()));
    local.cancel(id)?;
    local.join(&token, Some(original.public()))?;
    assert!(local.blocked(original.public()) && local.mark_submitted(id, Id::random()).is_err());
    local.confirm_replacement(id)?;
    let tx = submit(&mut local, id)?;
    let (secret, _) = replacement.accept_claim(id, tx, local.public(), "Identical label".into())?;
    local.finish_join(
        id,
        tx,
        replacement.public(),
        secret,
        "Identical label".into(),
    )?;
    drop(local);
    let local = open("local")?;
    assert!(local.blocked(original.public()) && !local.blocked(replacement.public()));
    assert_eq!(local.pairs().len(), 2);
    assert!(local.pairs().iter().all(|p| !p.verified));
    assert_eq!(local.history.recent(original.public(), 10)?.len(), 1);
    assert!(local.history.recent(replacement.public(), 10)?.is_empty());
    Ok(())
}
#[test]
fn legacy_upgrade_and_expiry_at_commit_boundary() -> Result<()> {
    let dir = tempdir()?;
    let profile_dir = dir.path().join("profile");
    let mut p = Profile::open(&profile_dir, true)?;
    p.configure(
        "Original".into(),
        tincanclub_core::connection::Endpoints {
            origins: vec!["https://one.example.org".into()],
            ..Default::default()
        },
    )?;
    let (legacy, _) = pairing::Invitation::create(&p.key(), now());
    let mine = p.public();
    let old_peer = Key::random();
    let material = Key::random();
    let file = profile_dir.join("private.json");
    drop(p);
    let read = || -> Result<serde_json::Value> { Ok(serde_json::from_slice(&fs::read(&file)?)?) };
    let mut vault = read()?;
    vault.as_object_mut().unwrap().remove("enrollment_v2");
    vault["invitations"] = serde_json::json!([legacy]);
    vault["pairs"] = serde_json::json!([
        {"peer":old_peer,"secret":material,"label":"Studio","awaiting":false},
        {"peer":Key::random(),"secret":Key::random(),"label":"Awaiting","awaiting":true,"reply":"legacy reply"}
    ]);
    fs::write(&file, serde_json::to_vec(&vault)?)?;
    let mut p = Profile::open(&profile_dir, true)?;
    assert!(
        p.migration_notice()
            && p.public() == mine
            && p.pairs().len() == 1
            && p.pairs()[0].secret == material
    );
    let (used, _) = invite_token(&mut p)?;
    let (expired, _) = invite_token(&mut p)?;
    let peer = Key::random();
    let transaction = Id::random();
    let (secret, _) = p.accept_claim(used, transaction, peer, "Winner".into())?;
    drop(p);
    let mut vault = read()?;
    for e in vault["enrollment_v2"].as_array_mut().unwrap() {
        e["invite"]["expires"] = serde_json::json!(now() - 1);
    }
    fs::write(&file, serde_json::to_vec(&vault)?)?;
    let mut p = Profile::open(&profile_dir, true)?;
    assert!(
        p.accept_claim(expired, transaction, peer, "Too late".into())
            .is_err()
    );
    assert!(
        p.accept_claim(used, transaction, Key::random(), "Other".into())
            .is_err()
    );
    assert!(
        p.accept_claim(used, Id::random(), peer, "Other transaction".into())
            .is_err()
    );
    assert!(p.accept_claim(used, transaction, peer, "Winner".into())?.0 == secret);
    assert!(p.cancel(used).is_err());
    p.acknowledge(used, transaction, peer)?;
    assert!(p.enrollments().is_empty());
    Ok(())
}
