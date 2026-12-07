use anyhow::{Context, Result, ensure};
use ed25519_dalek::SigningKey;
use std::{sync::Arc, time::Duration};
use tincanclub_core::{
    connection::{Endpoints, Status, supervise},
    transport::{Adapter, Incoming},
};
use tincanclub_protocol::{
    Control, Id, Key, now,
    pairing::public,
    signal::{Binding, hash},
};
use tokio::{
    net::TcpListener,
    sync::{mpsc, watch},
    time::timeout,
};

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn direct_rendezvous_and_chat() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let origin = format!("http://{}", listener.local_addr()?);
    let server = tokio::spawn(tincanclub_rendezvous::serve(listener, Default::default()));
    let config = Endpoints {
        origins: vec![origin],
        stun: vec![],
        local_test: true,
    };
    let a = Arc::new(SigningKey::from_bytes(&Key::random().0));
    let b = Arc::new(SigningKey::from_bytes(&Key::random().0));
    let secret = Key::random();
    let connect = |key: Arc<SigningKey>, peer| {
        let (status, _) = watch::channel(Status::Disconnected);
        let (tx, rx) = mpsc::channel(1);
        tokio::spawn(supervise(
            config.clone(),
            key,
            peer,
            secret,
            Default::default(),
            status,
            tx,
        ));
        rx
    };
    let mut ar = connect(a.clone(), public(&b));
    let mut br = connect(b, public(&a));
    let (mut a, mut b) = timeout(Duration::from_secs(23), async {
        Ok::<_, anyhow::Error>((
            ar.recv().await.context("peer A closed")?,
            br.recv().await.context("peer B closed")?,
        ))
    })
    .await
    .context("direct handshake timed out")??;
    println!(
        "loopback selected A {}/{} B {}/{}",
        a.session.types.0, a.session.types.1, b.session.types.0, b.session.types.1
    );
    server.abort();
    {
        let (sender, receiver) = (&mut a.session, &mut b.session);
        let id = Id::random();
        sender
            .send(Control::Chat {
                id,
                text: "hello".into(),
            })
            .await?;
        ensure!(
            matches!(timeout(Duration::from_secs(2),receiver.recv()).await??,Incoming::Control(Control::Chat{id:got,..}) if got==id)
        );
        receiver.send(Control::ChatAck { id }).await?;
        ensure!(
            matches!(timeout(Duration::from_secs(2),sender.recv()).await??,Incoming::Control(Control::ChatAck{id:got}) if got==id)
        );
    }
    a.session.close().await;
    b.session.close().await;
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn substituted_signed_fingerprint_cannot_reach_ready() -> Result<()> {
    let mut keys = [
        SigningKey::from_bytes(&Key::random().0),
        SigningKey::from_bytes(&Key::random().0),
    ];
    keys.sort_by_key(public);
    let secret = Key::random();
    let binding = |i: usize| {
        Binding::new(
            "https://example.invalid".into(),
            secret,
            public(&keys[i]),
            public(&keys[1 - i]),
        )
    };
    let a = binding(0)?;
    let b = binding(1)?;
    let mut pc = Adapter::new(&[], true, true).await?;
    let mut other = Adapter::new(&[], true, false).await?;
    let sdp = pc.local_sdp(true).await?;
    let original = sdp
        .lines()
        .find_map(|line| line.strip_prefix("a=fingerprint:sha-256 "))
        .context("missing fingerprint")?;
    let sdp = sdp.replace(original, &["AA"; 32].join(":"));
    let id = Id::random();
    let signed = a.sign(&keys[0], id, now(), &sdp, None)?;
    let offer = b.open(a.seal(&signed)?, None, now())?;
    other.remote_sdp(offer.sdp, true).await?;
    let answer = other.local_sdp(false).await?;
    let signed_answer = b.sign(&keys[1], id, now(), &answer, Some(offer.hash))?;
    let answer = a.open(b.seal(&signed_answer)?, Some((id, hash(&signed))), now())?;
    pc.remote_sdp(answer.sdp, false).await?;
    let (one, two) = tokio::join!(
        timeout(Duration::from_secs(4), pc.ready(id)),
        timeout(Duration::from_secs(4), other.ready(id))
    );
    ensure!(
        !matches!(one, Ok(Ok(_))) && !matches!(two, Ok(Ok(_))),
        "substituted certificate accepted"
    );
    Ok(())
}
