use anyhow::{Context, Result, ensure};
use std::{env, path::PathBuf};
use tincanclub_core::{connection::Endpoints, profile::Profile};
use tincanclub_protocol::fingerprint;

/// Local development bootstrap. Both profiles must be new, or both must already exist.
/// Manually forgotten channels stay forgotten across launcher restarts.
fn main() -> Result<()> {
    let mut args = env::args_os().skip(1);
    let root = PathBuf::from(
        args.next()
            .context("expected local development directory")?,
    );
    let origin = args
        .next()
        .and_then(|s| s.into_string().ok())
        .context("expected loopback origin")?;
    let manual = args.next().is_some_and(|arg| arg == "--manual");
    let mut endpoints = Endpoints {
        origins: vec![origin],
        stun: vec![],
        local_test: true,
    };
    endpoints.validate()?;
    let a = root.join("studio");
    let b = root.join("home");
    let existing = a.join("location.json").try_exists()?;
    ensure!(
        manual || existing == b.join("location.json").try_exists()?,
        "incomplete local profiles; use manual pairing or choose a fresh directory"
    );
    let home_exists = b.join("location.json").try_exists()?;
    let mut studio = Profile::open(&a, true)?;
    let mut home = Profile::open(&b, true)?;
    for (profile, initial, existing) in [
        (&mut studio, "Studio", existing),
        (&mut home, "Home", home_exists),
    ] {
        let label = if existing { profile.label() } else { initial }.to_owned();
        profile.configure(label, endpoints.clone())?;
    }
    if !existing && !manual {
        let invite = studio.invite()?;
        let (_, reply) = home.confirm(&invite, &fingerprint(studio.public()), "Studio".into())?;
        studio.confirm(
            &reply.context("missing pairing reply")?,
            &fingerprint(home.public()),
            "Home".into(),
        )?;
    }
    Ok(())
}
