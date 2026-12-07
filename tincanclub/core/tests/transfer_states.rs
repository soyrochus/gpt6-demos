use anyhow::{Context, Result, ensure};
use ed25519_dalek::SigningKey;
use std::{path::PathBuf, sync::Arc, time::Duration};
use tempfile::tempdir;
use tincanclub_core::{
    connection::{Endpoints, Status, supervise},
    conversation::{Action, Conversation},
    history::History,
    transport::Incoming,
};
use tincanclub_protocol::{Control, Id, Key, pairing::public};
use tokio::{
    net::TcpListener,
    sync::{mpsc, watch},
    time::{sleep, timeout},
};

async fn receive(c: &mut Conversation, h: &History) -> Result<()> {
    let msg = c.session.recv().await?;
    c.receive(h, msg).await
}
async fn file_offer(
    c: &mut Conversation,
    h: &History,
    receiver: &mut Conversation,
    rh: &History,
    path: PathBuf,
) -> Result<Id> {
    c.act(h, Action::Attach(path)).await?;
    let id = loop {
        c.tick(h).await?;
        if let Some((id, _)) = c.progress().first() {
            break *id;
        }
        sleep(Duration::from_millis(5)).await;
    };
    receive(receiver, rh).await?;
    Ok(id)
}
async fn transitions() -> Result<()> {
    let root = tempdir()?;
    let a_dir = root.path().join("a");
    let b_dir = root.path().join("b");
    std::fs::create_dir(&a_dir)?;
    std::fs::create_dir(&b_dir)?;
    let ha = History::open(&a_dir)?;
    let hb = History::open(&b_dir)?;
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let config = Endpoints {
        origins: vec![format!("http://{}", listener.local_addr()?)],
        stun: vec![],
        local_test: true,
    };
    let server = tokio::spawn(tincanclub_rendezvous::serve(listener, Default::default()));
    let keys = [
        Arc::new(SigningKey::from_bytes(&Key::random().0)),
        Arc::new(SigningKey::from_bytes(&Key::random().0)),
    ];
    let secret = Key::random();
    let connect = |i: usize| {
        let (tx, rx) = mpsc::channel(1);
        let (status, _) = watch::channel(Status::Disconnected);
        tokio::spawn(supervise(
            config.clone(),
            keys[i].clone(),
            public(&keys[1 - i]),
            secret,
            Default::default(),
            status,
            tx,
        ));
        rx
    };
    let mut ar = connect(0);
    let mut br = connect(1);
    let a = ar.recv().await.context("handshake")?;
    let b = br.recv().await.context("handshake")?;
    let ka = public(&keys[0]);
    let kb = public(&keys[1]);
    let source = root.path().join("empty");
    std::fs::write(&source, b"")?;
    let mut a = Conversation::new(a.session, kb, a_dir);
    let mut b = Conversation::new(b.session, ka, b_dir);
    let id = file_offer(&mut a, &ha, &mut b, &hb, source.clone()).await?;
    ensure!(
        timeout(Duration::from_millis(100), b.session.recv())
            .await
            .is_err(),
        "data before acceptance"
    );
    b.act(&hb, Action::Reject(id)).await?;
    receive(&mut a, &ha).await?;
    ensure!(ha.recent(kb, 1)?[0].state == "Rejected");
    let id = file_offer(&mut a, &ha, &mut b, &hb, source.clone()).await?;
    ensure!(
        b.act(&hb, Action::Accept(id, source.clone()))
            .await
            .is_err()
    );
    receive(&mut a, &ha).await?;
    ensure!(ha.recent(kb, 1)?[0].state == "Failed");
    let id = file_offer(&mut a, &ha, &mut b, &hb, source.clone()).await?;
    a.act(&ha, Action::Cancel(id)).await?;
    receive(&mut b, &hb).await?;
    ensure!(hb.recent(ka, 1)?[0].state == "Cancelled");
    let id = file_offer(&mut a, &ha, &mut b, &hb, source).await?;
    let dest = root.path().join("saved");
    b.act(&hb, Action::Accept(id, dest.clone())).await?;
    receive(&mut a, &ha).await?;
    a.tick(&ha).await?;
    receive(&mut b, &hb).await?;
    // Drop the real receipt at the receiving API boundary before the sender commits its status.
    ensure!(
        matches!(a.session.recv().await?,Incoming::Control(Control::FileReceipt{id:x,..}) if x==id)
    );
    a.disconnect(&ha)?;
    b.disconnect(&hb)?;
    ensure!(
        ha.recent(kb, 1)?[0].state == "Unconfirmed"
            && hb.recent(ka, 1)?[0].state == "Saved"
            && dest.metadata()?.len() == 0
    );
    server.abort();
    Ok(())
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn decline_cancel_storage_failure_and_lost_zero_byte_receipt() -> Result<()> {
    timeout(Duration::from_secs(25), transitions()).await?
}
