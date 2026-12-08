use anyhow::{Context, Result, ensure};
use futures_util::{SinkExt, StreamExt};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tempfile::tempdir;
use tincanclub_core::{
    connection::{Endpoints, Status},
    profile::{Profile, Stage},
    worker::{self, Command, Event, View},
};
use tincanclub_protocol::Wire;
use tokio::{
    net::TcpListener,
    sync::{Notify, mpsc},
    task::JoinHandle,
    time::timeout,
};
use tokio_tungstenite::{accept_async, connect_async, tungstenite::Message};

struct Device {
    ui: mpsc::Sender<Command>,
    events: mpsc::Receiver<Event>,
    task: JoinHandle<Result<()>>,
}
impl Device {
    fn open(path: &Path, origins: Vec<String>) -> Self {
        let (ui, commands) = mpsc::channel(16);
        let (tx, events) = mpsc::channel(32);
        let dir = path.to_owned();
        let runtime = tokio::runtime::Handle::current();
        let task = tokio::task::spawn_blocking(move || {
            runtime.block_on(worker::run(
                dir,
                true,
                Some(Endpoints {
                    origins,
                    stun: vec![],
                    local_test: true,
                }),
                Some("Workbench".into()),
                commands,
                tx,
            ))
        });
        Self { ui, events, task }
    }
    async fn view(&mut self, ready: impl Fn(&View) -> bool) -> Result<Box<View>> {
        timeout(Duration::from_secs(30), async {
            while let Some(event) = self.events.recv().await {
                match event {
                    Event::View(v) if ready(&v) => return Ok(v),
                    Event::Fatal(reason) => anyhow::bail!(reason),
                    Event::EnrollmentNotice(reason) => anyhow::bail!(reason),
                    _ => {}
                }
            }
            anyhow::bail!("worker stopped")
        })
        .await?
    }
    async fn invite(&mut self) -> Result<String> {
        self.ui.send(Command::Invite).await.ok().context("closed")?;
        Ok(self
            .view(|v| v.pending.iter().any(|p| p.token.is_some()))
            .await?
            .pending[0]
            .token
            .clone()
            .unwrap())
    }
    async fn join(&self, token: &str) -> Result<()> {
        self.ui
            .send(Command::Join {
                token: token.into(),
                replace: None,
            })
            .await
            .ok()
            .context("closed")
    }
    async fn stop(self) -> Result<()> {
        drop(self.ui);
        drop(self.events);
        self.task.await?
    }
}
async fn service() -> Result<(String, JoinHandle<Result<()>>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    Ok((
        format!("http://{}", listener.local_addr()?),
        tokio::spawn(tincanclub_rendezvous::serve(listener, Default::default())),
    ))
}

// Drop the encrypted commit on its way to the service. Neither endpoint sees a successful
// delivery. Holding the proxy closed until both clients restart makes the fault deterministic.
async fn drop_commit(
    listener: TcpListener,
    upstream: String,
    interrupted: Arc<Notify>,
    offline: Arc<AtomicBool>,
) -> Result<()> {
    let armed = Arc::new(AtomicBool::new(true));
    let mut connections = tokio::task::JoinSet::new();
    loop {
        let (tcp, _) = listener.accept().await?;
        if offline.load(Ordering::SeqCst) {
            continue;
        }
        let (upstream, armed, interrupted, offline) = (
            upstream.clone(),
            armed.clone(),
            interrupted.clone(),
            offline.clone(),
        );
        connections.spawn(async move{
            let mut client=accept_async(tcp).await?;
            let (mut service,_)=connect_async(upstream).await?;
            let mut inviter=false;let mut signals=0;
            loop {tokio::select!{
                msg=client.next()=>{
                    let Some(Ok(frame))=msg else{break};
                    if let Message::Binary(b)=&frame{match Wire::decode(b)? {
                        Wire::JoinEnrollment{role,..}=>inviter=role==0,
                        Wire::Signal{..} if inviter=>{
                            signals+=1;
                            if signals==3 && armed.swap(false,Ordering::SeqCst) {
                                offline.store(true,Ordering::SeqCst);interrupted.notify_one();break
                            }
                        }
                        _=>{}
                    }}
                    if service.send(frame).await.is_err(){break}
                }
                msg=service.next()=>{
                    let Some(Ok(frame))=msg else{break};if client.send(frame).await.is_err(){break}
                }
            }}
            Ok::<(),anyhow::Error>(())
        });
        while connections.try_join_next().is_some() {}
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 3)]
async fn offline_join_and_lost_commit_recover_after_both_restart() -> Result<()> {
    let root = tempdir()?;
    let a = root.path().join("a");
    let b = root.path().join("b");
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let origins = vec![format!("http://{}", listener.local_addr()?)];
    let mut sender = Device::open(&a, origins.clone());
    let token = sender.invite().await?;
    sender.stop().await?;
    let (upstream, server) = service().await?;
    let interrupted = Arc::new(Notify::new());
    let offline = Arc::new(AtomicBool::new(false));
    let proxy = tokio::spawn(drop_commit(
        listener,
        format!("{}/v1/ws", upstream.replacen("http", "ws", 1)),
        interrupted.clone(),
        offline.clone(),
    ));
    let mut recipient = Device::open(&b, origins.clone());
    recipient.join(&token).await?;
    recipient
        .view(|v| {
            v.channels.is_empty() && v.pending.iter().any(|p| p.status == "Waiting for inviter")
        })
        .await?;
    recipient.stop().await?;
    let sender = Device::open(&a, origins.clone());
    let recipient = Device::open(&b, origins.clone());
    timeout(Duration::from_secs(30), interrupted.notified()).await?;
    sender.stop().await?;
    recipient.stop().await?;
    let material = {
        let sender = Profile::open(&a, true)?;
        let recipient = Profile::open(&b, true)?;
        ensure!(sender.pairs().len() == 1 && recipient.pairs().is_empty());
        ensure!(matches!(sender.enrollments()[0].state, Stage::Won { .. }));
        ensure!(matches!(
            recipient.enrollments()[0].state,
            Stage::Joining {
                submitted: true,
                ..
            }
        ));
        ensure!(sender.pairs()[0].secret != sender.enrollments()[0].invite.secret);
        sender.pairs()[0].secret
    };
    offline.store(false, Ordering::SeqCst);
    for _ in 0..2 {
        let mut sender = Device::open(&a, origins.clone());
        let mut recipient = Device::open(&b, origins.clone());
        let direct =
            |v: &View| v.status == Status::Direct && v.channels.len() == 1 && v.pending.is_empty();
        tokio::try_join!(sender.view(direct), recipient.view(direct))?;
        recipient.join(&token).await?;
        recipient
            .view(|v| v.channels.len() == 1 && v.pending.is_empty())
            .await?;
        sender.stop().await?;
        recipient.stop().await?;
    }
    for path in [&a, &b] {
        let p = Profile::open(path, true)?;
        ensure!(p.pairs().len() == 1 && p.pairs()[0].secret == material);
    }
    proxy.abort();
    server.abort();
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn competing_devices_on_different_origins_commit_one_winner() -> Result<()> {
    let root = tempdir()?;
    let (one, s1) = service().await?;
    let (two, s2) = service().await?;
    let a = root.path().join("a");
    let b = root.path().join("b");
    let c = root.path().join("c");
    let mut sender = Device::open(&a, vec![one.clone(), two.clone()]);
    let invite = sender.invite().await?;
    let mut first = Device::open(&b, vec![one]);
    let mut second = Device::open(&c, vec![two]);
    tokio::try_join!(first.join(&invite), second.join(&invite))?;
    let direct = |v: &View| v.status == Status::Direct;
    tokio::select! {v=first.view(direct)=>{v?;},v=second.view(direct)=>{v?;}}
    sender.view(direct).await?;
    sender.stop().await?;
    first.stop().await?;
    second.stop().await?;
    let sender = Profile::open(&a, true)?;
    let b = Profile::open(&b, true)?;
    let c = Profile::open(&c, true)?;
    ensure!(sender.pairs().len() == 1 && b.pairs().len() + c.pairs().len() == 1);
    let winner = if b.pairs().is_empty() { c } else { b };
    ensure!(
        sender.pairs()[0].peer == winner.public()
            && sender.pairs()[0].secret == winner.pairs()[0].secret
    );
    s1.abort();
    s2.abort();
    Ok(())
}
