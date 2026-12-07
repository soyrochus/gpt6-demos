use anyhow::{Context, Result, ensure};
use ed25519_dalek::SigningKey;
use futures_util::{SinkExt, StreamExt};
use std::{process::Stdio, sync::Arc, time::Duration};
use tincanclub_core::{
    connection::{Connected, Endpoints, Status, supervise},
    transport::Incoming,
};
use tincanclub_protocol::{Control, Fixed, Id, Key, WS_MAX, Wire, pairing::public};
use tokio::{
    net::{TcpListener, TcpStream},
    process::{Child, Command},
    sync::{mpsc, watch},
    time::{sleep, timeout},
};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite::Message};

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;
async fn event(ws: &mut Socket) -> Result<Wire> {
    let frame = timeout(Duration::from_secs(2), ws.next())
        .await?
        .context("socket closed")??;
    Wire::decode(&frame.into_data())
}
async fn join(addr: &str, room: Key, role: u8) -> Result<Socket> {
    let (mut ws, _) = connect_async(format!("ws://{addr}/v1/ws")).await?;
    ws.send(Message::Binary(Wire::Join { room, role }.encode()?.into()))
        .await?;
    Ok(ws)
}
fn opaque() -> Wire {
    Wire::Signal {
        nonce: Fixed::random(),
        ciphertext: Key::random().encode(),
    }
}
#[tokio::test]
async fn rooms_limits_and_transient_forwarding() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?.to_string();
    let limits = tincanclub_rendezvous::Limits {
        signals_per_minute: 2,
        ..Default::default()
    };
    let server = tokio::spawn(tincanclub_rendezvous::serve(listener, limits));
    let room = Key::random();
    let mut a = join(&addr, room, 0).await?;
    let mut other = join(&addr, Key::random(), 1).await?;
    let send = opaque().encode()?;
    a.send(Message::Binary(send.clone().into())).await?;
    ensure!(matches!(event(&mut a).await?, Wire::PeerAbsent));
    let mut duplicate = join(&addr, room, 0).await?;
    ensure!(matches!(
        event(&mut duplicate).await?,
        Wire::RoomUnavailable
    ));
    let mut b = join(&addr, room, 1).await?;
    for ws in [&mut a, &mut b] {
        ensure!(matches!(event(ws).await?, Wire::PeerPresent));
    }
    ensure!(
        timeout(Duration::from_millis(100), b.next()).await.is_err(),
        "unexpected backlog"
    );
    a.send(Message::Binary(send.clone().into())).await?;
    ensure!(event(&mut b).await?.encode()? == send);
    ensure!(
        timeout(Duration::from_millis(100), other.next())
            .await
            .is_err(),
        "cross-room event"
    );
    a.send(Message::Binary(send.clone().into())).await?;
    ensure!(matches!(event(&mut b).await?, Wire::PeerLeft));
    let mut replacement = join(&addr, room, 0).await?;
    ensure!(matches!(event(&mut replacement).await?, Wire::PeerPresent));
    ensure!(matches!(event(&mut b).await?, Wire::PeerPresent));
    replacement
        .send(Message::Binary(vec![0; WS_MAX + 1].into()))
        .await?;
    ensure!(matches!(event(&mut b).await?, Wire::PeerLeft));
    server.abort();
    Ok(())
}
async fn server(addr: &str, wd: &std::path::Path) -> Result<Child> {
    let binary = env!("CARGO_BIN_EXE_tincanclub-rendezvous");
    let mut launch = if std::env::var_os("TCC_READ_ONLY").is_some() {
        let mut command = Command::new("setpriv");
        command.args(["--no-new-privs","--landlock-access","fs:write-file,truncate,remove-dir,remove-file,make-char,make-dir,make-reg,make-sock,make-fifo,make-block,make-sym,refer",binary]);
        command
    } else {
        Command::new(binary)
    };
    let mut child = launch
        .env("TCC_LISTEN", addr)
        .current_dir(wd)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()?;
    timeout(Duration::from_secs(5), async {
        loop {
            if TcpStream::connect(addr).await.is_ok() {
                break;
            }
            ensure!(child.try_wait()?.is_none(), "service stopped");
            sleep(Duration::from_millis(15)).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    Ok(child)
}
async fn stop(mut child: Child) -> Result<()> {
    child.start_kill()?;
    let output = child.wait_with_output().await?;
    ensure!(
        output.stdout.is_empty() && output.stderr.is_empty(),
        "unexpected service log"
    );
    Ok(())
}
fn watch_peer(
    origins: Vec<String>,
    key: Arc<SigningKey>,
    peer: Key,
    secret: Key,
) -> mpsc::Receiver<Connected> {
    let (status, _) = watch::channel(Status::Disconnected);
    let (tx, rx) = mpsc::channel(1);
    tokio::spawn(supervise(
        Endpoints {
            origins,
            stun: vec![],
            local_test: true,
        },
        key,
        peer,
        secret,
        Default::default(),
        status,
        tx,
    ));
    rx
}
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn backup_origin_restart_and_no_common_origin() -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir()?;
    std::fs::set_permissions(tmp.path(), std::fs::Permissions::from_mode(0o500))?;
    let unused = TcpListener::bind("127.0.0.1:0").await?;
    let addr = unused.local_addr()?.to_string();
    drop(unused);
    let child = server(&addr, tmp.path()).await?;
    let other = TcpListener::bind("127.0.0.1:0").await?;
    let other_addr = other.local_addr()?;
    let other_server = tokio::spawn(tincanclub_rendezvous::serve(other, Default::default()));
    let a = Arc::new(SigningKey::from_bytes(&Key::random().0));
    let b = Arc::new(SigningKey::from_bytes(&Key::random().0));
    let secret = Key::random();
    let main = format!("http://{addr}");
    let other = format!("http://{other_addr}");
    let mut ar = watch_peer(vec![other.clone()], a.clone(), public(&b), secret);
    let mut br = watch_peer(vec![main.clone()], b.clone(), public(&a), secret);
    ensure!(
        timeout(Duration::from_millis(750), ar.recv())
            .await
            .is_err()
    );
    drop(ar);
    let mut ar = watch_peer(vec![other, main], a, public(&b), secret);
    let connect = |mut ar: mpsc::Receiver<Connected>, mut br: mpsc::Receiver<Connected>| async move {
        let (a, b) = tokio::join!(ar.recv(), br.recv());
        Ok::<_, anyhow::Error>((
            a.context("peer A closed")?,
            b.context("peer B closed")?,
            ar,
            br,
        ))
    };
    let (a, mut b, rx, ry) = timeout(Duration::from_secs(24), connect(ar, br)).await??;
    stop(child).await?;
    let id = Id::random();
    a.session
        .send(Control::Chat {
            id,
            text: "service is down".into(),
        })
        .await?;
    ensure!(
        matches!(timeout(Duration::from_secs(2),b.session.recv()).await??,Incoming::Control(Control::Chat{id:x,..}) if x==id)
    );
    let child = server(&addr, tmp.path()).await?;
    a.session.close().await;
    b.session.close().await;
    drop(a.release);
    drop(b.release);
    (ar, br) = (rx, ry);
    let (a, b, _, _) = timeout(Duration::from_secs(35), connect(ar, br))
        .await
        .context("rejoin after restart timed out")??;
    a.session.close().await;
    b.session.close().await;
    stop(child).await?;
    other_server.abort();
    ensure!(
        std::fs::read_dir(tmp.path())?.next().is_none(),
        "service created application state"
    );
    Ok(())
}

#[tokio::test]
async fn room_capability_alone_cannot_start_a_session() -> Result<()> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let addr = listener.local_addr()?.to_string();
    let origin = format!("http://{addr}");
    let server = tokio::spawn(tincanclub_rendezvous::serve(listener, Default::default()));
    let mut keys = [
        SigningKey::from_bytes(&Key::random().0),
        SigningKey::from_bytes(&Key::random().0),
    ];
    keys.sort_by_key(public);
    let [offerer, answerer] = keys;
    let secret = Key::random();
    let bind = tincanclub_protocol::signal::Binding::new(
        origin.clone(),
        secret,
        public(&answerer),
        public(&offerer),
    )?;
    let mut sessions = watch_peer(vec![origin], Arc::new(answerer), public(&offerer), secret);
    let mut stranger = join(&addr, bind.room, 0).await?;
    ensure!(matches!(event(&mut stranger).await?, Wire::PeerPresent));
    stranger
        .send(Message::Binary(opaque().encode()?.into()))
        .await?;
    ensure!(
        timeout(Duration::from_millis(600), sessions.recv())
            .await
            .is_err()
    );
    server.abort();
    Ok(())
}
