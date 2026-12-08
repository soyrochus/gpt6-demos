use anyhow::{Context, Result, ensure};
use futures_util::SinkExt;
use futures_util::StreamExt;
use std::{
    env,
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tempfile::tempdir;
use tincanclub_core::{
    connection::Status,
    conversation::Action,
    profile::Profile,
    worker::{self, Command, Event},
};
use tincanclub_protocol::Wire;
use tokio::{
    io::AsyncWriteExt,
    net::TcpListener,
    process::Command as Process,
    sync::mpsc,
    time::{sleep, timeout},
};
use tokio_tungstenite::{accept_async, connect_async, tungstenite::Message};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn peer_process() -> Result<()> {
    let Some(root) = env::var_os("TCC_HARNESS_ROOT").map(PathBuf::from) else {
        return Ok(());
    };
    let name = env::var("TCC_HARNESS_PEER")?;
    timeout(Duration::from_secs(180), exercise(&root, &name))
        .await
        .context("file/chat peer deadline")?
}
async fn exercise(root: &Path, name: &str) -> Result<()> {
    let src = root.join(format!("{name}.bin"));
    let dest = root.join(format!("{name}.received"));
    let mut f = tokio::fs::File::create(&src).await?;
    let block = vec![if name == "studio" { 0x71 } else { 0x93 }; 65536];
    let maximum = env::var_os("TCC_HARNESS_MAX").is_some() && name == "studio";
    for _ in 0..if maximum { 1600 } else { 128 } {
        f.write_all(&block).await?;
    }
    drop(f);
    let (ui, commands) = mpsc::channel(16);
    let (evt, mut events) = mpsc::channel(16);
    let profile = root.join(name);
    let rt = tokio::runtime::Handle::current();
    let work = tokio::task::spawn_blocking(move || {
        rt.block_on(worker::run(profile, true, None, None, commands, evt))
    });
    let crash = root.join("interrupt-receiver").exists();
    let mut offered = false;
    let mut accepted = false;
    let mut chatted = false;
    let mut acknowledged_during_file = false;
    while let Some(e) = events.recv().await {
        let v = match e {
            Event::View(v) => v,
            Event::Notice("Location paired.") => continue,
            Event::Fatal(reason) | Event::Notice(reason) => anyhow::bail!(reason),
            _ => continue,
        };
        if crash
            && name == "home"
            && v.items.iter().any(|i| {
                !i.mine
                    && i.state == "Receiving"
                    && v.progress
                        .iter()
                        .any(|(id, n)| *id == i.id && *n > 0 && *n < i.length)
            })
        {
            std::process::exit(77);
        }
        if crash
            && name == "studio"
            && v.epoch.is_none()
            && v.items
                .iter()
                .any(|i| i.mine && i.file && i.state == "Unconfirmed")
        {
            drop(ui);
            work.await??;
            return Ok(());
        }
        let Some(epoch) = v.epoch else { continue };
        let peer = v.selected.context("missing pair")?;
        ensure!(v.status == Status::Direct && v.route == Some(("host".into(), "host".into())));
        let act = |action| Command::Act {
            peer,
            epoch,
            action,
        };
        if !offered && (!crash || name == "studio") {
            ui.send(act(Action::Attach(src.clone())))
                .await
                .ok()
                .context("worker closed")?;
            offered = true;
        }
        if !accepted
            && let Some(i) = v
                .items
                .iter()
                .find(|i| i.file && !i.mine && i.state == "Offered")
        {
            ui.send(act(Action::Accept(i.id, dest.clone())))
                .await
                .ok()
                .context("worker closed")?;
            accepted = true;
        }
        let bulk = v
            .items
            .iter()
            .any(|i| i.mine && i.file && i.state == "Sending");
        if bulk && !chatted {
            ui.send(act(Action::Chat(format!("hello from {name}"))))
                .await
                .ok()
                .context("worker closed")?;
            chatted = true;
        }
        let ack = v
            .items
            .iter()
            .any(|i| i.mine && !i.file && i.state == "Received");
        acknowledged_during_file |= ack && bulk;
        if ack
            && v.items
                .iter()
                .any(|i| i.file && i.mine && i.state == "Received")
            && v.items
                .iter()
                .any(|i| i.file && !i.mine && i.state == "Saved")
        {
            ensure!(
                acknowledged_during_file,
                "chat acknowledgement arrived after bulk finished"
            );
            // Both processes must observe the final receipt before either closes.
            tokio::fs::write(root.join(format!("{name}.done")), b"").await?;
            let other = if name == "studio" { "home" } else { "studio" };
            while !root.join(format!("{other}.done")).exists() {
                sleep(Duration::from_millis(15)).await;
            }
            drop(ui);
            work.await??;
            return Ok(());
        }
        ensure!(
            !v.items.iter().any(|i| i.state == "Failed"),
            "transfer failed"
        );
    }
    anyhow::bail!("worker stopped")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn two_processes_bulk_chat_and_restart() -> Result<()> {
    run_pair(false).await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn terminate_receiver_mid_transfer() -> Result<()> {
    run_pair(true).await
}

// Observe only frames entering the real rendezvous during this test. The fixture monitor
// checks them in memory, forwards them unchanged, and retains only a signal count.
async fn observe_signaling(
    listener: TcpListener,
    upstream: String,
    private_markers: Vec<String>,
    count: std::sync::Arc<std::sync::atomic::AtomicUsize>,
) -> Result<()> {
    let mut peers = tokio::task::JoinSet::new();
    loop {
        tokio::select! {
            Some(done)=peers.join_next()=>{done??;},
            accepted=listener.accept()=>{
                let (tcp,_)=accepted?;
                let backend=upstream.clone();let markers=private_markers.clone();let count=count.clone();
                peers.spawn(async move{
                    let mut client=accept_async(tcp).await?;
                    let (mut upstream,_)=connect_async(backend.as_str()).await?;
                    loop{
                        tokio::select! {
                            incoming=client.next()=>{
                                let Some(Ok(frame))=incoming else {break};
                                if let Message::Binary(bytes)=&frame {
                                    let text=std::str::from_utf8(bytes)?;
                                    ensure!(!markers.iter().any(|m|text.contains(m)),"private fixture in signaling");
                                    match Wire::decode(bytes)? {
                                        Wire::Join{..}|Wire::JoinEnrollment{..}=>{},
                                        Wire::Signal{..}=>{count.fetch_add(1,std::sync::atomic::Ordering::Relaxed);},
                                        _=>anyhow::bail!("unexpected client frame"),
                                    }
                                }
                                if upstream.send(frame).await.is_err(){break;}
                            }
                            incoming=upstream.next()=>{
                                let Some(Ok(frame))=incoming else {break};
                                if client.send(frame).await.is_err(){break;}
                            },
                            else=>break,
                        }
                    }
                    Ok::<(),anyhow::Error>(())
                });
            }
        }
    }
}
async fn run_pair(crash: bool) -> Result<()> {
    let tmp = tempdir()?;
    let root = tmp.path();
    if crash {
        std::fs::write(root.join("interrupt-receiver"), b"")?;
    }
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let upstream = format!("ws://{}/v1/ws", listener.local_addr()?);
    let observer = TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", observer.local_addr()?);
    let server = tokio::spawn(tincanclub_rendezvous::serve(listener, Default::default()));
    ensure!(
        Process::new(env!("CARGO_BIN_EXE_tcc-local-pair"))
            .arg(root)
            .arg(&origin)
            .status()
            .await?
            .success()
    );
    let mut private_markers = vec![
        "studio.bin".into(),
        "home.bin".into(),
        "hello from".into(),
        "v=0".into(),
        "a=fingerprint".into(),
        "qqqqqqqqqqqq".into(),
    ];
    for name in ["studio", "home"] {
        let profile = Profile::open(&root.join(name), true)?;
        private_markers.push(profile.public().encode());
        let invite = &profile.enrollments()[0].invite;
        private_markers.push(invite.secret.encode());
        if invite.author == profile.public() {
            private_markers.push(invite.token(&profile.key()));
        }
    }
    let count = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let monitor = tokio::spawn(observe_signaling(
        observer,
        upstream,
        private_markers,
        count.clone(),
    ));
    let child = |name: &str| -> Result<_> {
        Ok(Process::new(env::current_exe()?)
            .args(["--exact", "peer_process", "--nocapture"])
            .env("TCC_HARNESS_ROOT", root)
            .env("TCC_HARNESS_PEER", name)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .spawn()?)
    };
    let mut a = child("studio")?;
    let mut b = child("home")?;
    let (a, b) = tokio::try_join!(a.wait(), b.wait())?;
    ensure!(
        a.success()
            && if crash {
                b.code() == Some(77)
            } else {
                b.success()
            },
        "headless peer failed"
    );
    ensure!(
        !monitor.is_finished() && count.load(std::sync::atomic::Ordering::Relaxed) >= 2,
        "signaling capture failed"
    );
    monitor.abort();
    server.abort();
    for (name, other) in [("studio", "home"), ("home", "studio")] {
        let profile = Profile::open(&root.join(name), true)?;
        let history = profile.history.recent(profile.pairs()[0].peer, 10)?;
        if crash {
            let state = if name == "studio" {
                "Unconfirmed"
            } else {
                "Cancelled"
            };
            ensure!(history.iter().any(|i| i.file && i.state == state));
            continue;
        }
        ensure!(
            history.len() == 4
                && history
                    .iter()
                    .all(|i| i.state == "Received" || i.state == "Saved"),
            "restart history"
        );
        let digest = |path: PathBuf| -> Result<[u8; 32]> {
            use sha2::{Digest, Sha256};
            let mut hash = Sha256::new();
            std::io::copy(&mut std::fs::File::open(path)?, &mut hash)?;
            Ok(hash.finalize().into())
        };
        ensure!(
            digest(root.join(format!("{name}.received")))?
                == digest(root.join(format!("{other}.bin")))?,
            "saved bytes differ"
        );
    }
    if crash {
        ensure!(
            !root.join("home.received").exists()
                && !std::fs::read_dir(root)?.flatten().any(|e| e
                    .file_name()
                    .to_string_lossy()
                    .starts_with(".tincanclub-part-"))
        );
    } else {
        println!(
            "Two processes: host/host, simultaneous verified files, chat acknowledged during bulk, restart history verified."
        );
    }
    Ok(())
}
