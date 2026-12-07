use crate::transport::{Adapter, Session, validate_stun};
use anyhow::{Context, Result, bail, ensure};
use ed25519_dalek::SigningKey;
use futures_util::{SinkExt, StreamExt};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
    time::Duration,
};
use tincanclub_protocol::{
    Id, Key, WS_MAX, Wire, now,
    pairing::public,
    signal::{Binding, OfferOrAnswer, ReplayCache, hash, origin},
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    task::JoinSet,
    time::{self, Instant},
};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{Message, protocol::WebSocketConfig},
};

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Endpoints {
    pub origins: Vec<String>,
    pub stun: Vec<String>,
    #[serde(default)]
    pub local_test: bool,
}
impl Endpoints {
    pub fn load(path: &std::path::Path, local: bool) -> Result<Self> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)?
            .take(8193)
            .read_to_end(&mut bytes)?;
        ensure!(bytes.len() <= 8192, "endpoint configuration too large");
        let mut endpoints: Self = serde_json::from_slice(&bytes)?;
        endpoints.local_test = local;
        endpoints.validate()?;
        Ok(endpoints)
    }
    pub fn validate(&mut self) -> Result<()> {
        ensure!(
            self.origins.len() <= 8 && self.stun.len() <= 8,
            "too many endpoints"
        );
        for service in &mut self.origins {
            *service = origin(service, self.local_test)?;
        }
        if self.local_test {
            ensure!(
                self.stun.is_empty(),
                "local development uses loopback ICE only"
            );
            for service in &self.origins {
                let host = service.split_once("://").unwrap().1;
                ensure!(
                    ["127.0.0.1", "localhost", "[::1]"]
                        .iter()
                        .any(|h| host == *h
                            || host
                                .strip_prefix(h)
                                .is_some_and(|port| port.starts_with(':'))),
                    "local development requires a loopback origin"
                );
            }
        }
        self.origins.sort();
        self.origins.dedup();
        for endpoint in &self.stun {
            validate_stun(endpoint)?;
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Disconnected,
    Present,
    Negotiating,
    Direct,
    NoPath,
}
impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Self::Disconnected => "Disconnected",
            Self::Present => "Peer present",
            Self::Negotiating => "Negotiating",
            Self::Direct => "Connected direct",
            Self::NoPath => "Online, but no direct path",
        }
    }
}
enum Activity {
    Present(mpsc::Sender<Wire>),
    Gone,
    Signal(Wire),
}
type Notice = (usize, Activity);
async fn socket(index: usize, bind: &Binding, notices: &mpsc::Sender<Notice>) -> Result<()> {
    let url = format!("{}/v1/ws", bind.origin.replacen("http", "ws", 1));
    let cfg = WebSocketConfig::default()
        .max_message_size(Some(WS_MAX))
        .max_frame_size(Some(WS_MAX));
    let (mut ws, _) = time::timeout(
        Duration::from_secs(10),
        connect_async_with_config(url, Some(cfg), true),
    )
    .await??;
    ws.send(Message::Binary(
        Wire::Join {
            room: bind.room,
            role: bind.role,
        }
        .encode()?
        .into(),
    ))
    .await?;
    let (tx, mut out) = mpsc::channel::<Wire>(4);
    loop {
        tokio::select! {
            _ = notices.closed() => return Ok(()),
            Some(signal) = out.recv() => ws.send(Message::Binary(signal.encode()?.into())).await?,
            incoming = time::timeout(Duration::from_secs(45),ws.next()) => {
                let frame = match incoming?.context("rendezvous disconnected")?? {
                    Message::Ping(b) => {ws.send(Message::Pong(b)).await?;continue},
                    Message::Pong(_) => continue,
                    Message::Binary(b) => Wire::decode(&b)?,
                    Message::Text(s) => Wire::decode(s.as_bytes())?,
                    _ => bail!("rendezvous disconnected"),
                };
                let event = match frame {
                    Wire::PeerPresent => Activity::Present(tx.clone()),
                    Wire::PeerLeft | Wire::PeerAbsent => Activity::Gone,
                    signal @ Wire::Signal{..} => Activity::Signal(signal),
                    _ => bail!("room unavailable"),
                };
                notices.send((index,event)).await.map_err(|_|anyhow::anyhow!("closed"))?;
            }
        }
    }
}
async fn registration(index: usize, bind: Binding, notices: mpsc::Sender<Notice>) {
    let mut backoff = 1;
    loop {
        let since = Instant::now();
        let _ = socket(index, &bind, &notices).await;
        if notices.send((index, Activity::Gone)).await.is_err() {
            return;
        }
        if since.elapsed() > Duration::from_secs(45) {
            backoff = 1;
        }
        let delay = rand::thread_rng().gen_range(1000..=(backoff * 1500).min(30000));
        time::sleep(Duration::from_millis(delay)).await;
        backoff = (backoff * 2).min(30);
    }
}

async fn offer(
    bind: Binding,
    key: Arc<SigningKey>,
    config: Endpoints,
    tx: mpsc::Sender<Wire>,
    answer: oneshot::Receiver<Wire>,
) -> Result<Session> {
    let mut pc = Adapter::new(&config.stun, config.local_test, true).await?;
    let id = Id::random();
    let sdp = pc.local_sdp(true).await?;
    let signed = bind.sign(&key, id, now(), &sdp, None)?;
    tx.send(bind.seal(&signed)?)
        .await
        .map_err(|_| anyhow::anyhow!("origin lost"))?;
    let answer = bind.open(answer.await?, Some((id, hash(&signed))), now())?;
    pc.remote_sdp(answer.sdp, false).await?;
    pc.ready(id).await
}
async fn answer(
    bind: Binding,
    key: Arc<SigningKey>,
    config: Endpoints,
    tx: mpsc::Sender<Wire>,
    offer: OfferOrAnswer,
) -> Result<Session> {
    let mut pc = Adapter::new(&config.stun, config.local_test, false).await?;
    pc.remote_sdp(offer.sdp, true).await?;
    let sdp = pc.local_sdp(false).await?;
    let signed = bind.sign(&key, offer.session, now(), &sdp, Some(offer.hash))?;
    tx.send(bind.seal(&signed)?)
        .await
        .map_err(|_| anyhow::anyhow!("origin lost"))?;
    pc.ready(offer.session).await
}

pub struct Connected {
    pub session: Session,
    pub release: oneshot::Sender<()>,
}
/// Owns all origin registrations and exactly one negotiation or established lease.
pub async fn supervise(
    mut config: Endpoints,
    key: Arc<SigningKey>,
    peer: Key,
    secret: Key,
    seen_offers: Arc<std::sync::Mutex<ReplayCache>>,
    status: watch::Sender<Status>,
    sessions: mpsc::Sender<Connected>,
) -> Result<()> {
    config.validate()?;
    let binds: Vec<_> = config
        .origins
        .iter()
        .map(|s| Binding::new(s.clone(), secret, public(&key), peer))
        .collect::<Result<_>>()?;
    let (notices, mut events) = mpsc::channel(32);
    let mut workers = JoinSet::new();
    for (index, bind) in binds.iter().cloned().enumerate() {
        workers.spawn(registration(index, bind, notices.clone()));
    }
    let mut present = BTreeMap::new();
    let mut cooldown = HashMap::new();
    let mut attempts = JoinSet::new();
    let mut active = None;
    let mut pending_answer: Option<oneshot::Sender<Wire>> = None;
    let mut released: Option<oneshot::Receiver<()>> = None;
    let mut tick = time::interval(Duration::from_millis(150));
    let limit = Duration::from_secs(20);
    loop {
        tokio::select! {
            _ = sessions.closed() => return Ok(()),
            _ = async {
                match &mut released {
                    Some(rx) => { let _ = rx.await; }
                    None => std::future::pending().await,
                }
            } => {
                released = None;
                status.send_replace(if present.is_empty() { Status::Disconnected } else { Status::Present });
            }
            Some((index, event)) = events.recv() => match event {
                Activity::Present(tx) => {
                    present.insert(index, tx);
                    if active.is_none() && released.is_none() {
                        status.send_replace(Status::Present);
                    }
                }
                Activity::Gone => {
                    present.remove(&index);
                    cooldown.remove(&index);
                    if active == Some(index) {
                        attempts.abort_all();
                    }
                    if present.is_empty() && released.is_none() {
                        status.send_replace(Status::Disconnected);
                    }
                }
                Activity::Signal(signal) => {
                    if released.is_some() { continue; }
                    if active == Some(index) && let Some(tx) = pending_answer.take() {
                        let _ = tx.send(signal);
                        continue;
                    }
                    if active.is_some() || binds[index].role != 1 { continue; }
                    let Some(tx) = present.get(&index).cloned() else { continue };
                    let Ok(offer) = binds[index].open(signal, None, now()) else { continue };
                    if seen_offers.lock().unwrap().accept(offer.session).is_err() { continue; }
                    let future = answer(binds[index].clone(), key.clone(), config.clone(), tx, offer);
                    attempts.spawn(time::timeout(limit, future));
                    active = Some(index);
                    status.send_replace(Status::Negotiating);
                }
            },
            Some(result) = attempts.join_next(), if !attempts.is_empty() => {
                let index = active.take().context("missing attempt")?;
                pending_answer = None;
                if let Ok(Ok(Ok(session))) = result {
                    let (release, rx) = oneshot::channel();
                    released = Some(rx);
                    sessions.send(Connected { session, release }).await.map_err(|_| anyhow::anyhow!("closed"))?;
                    status.send_replace(Status::Direct);
                } else {
                    cooldown.insert(index, Instant::now() + Duration::from_secs(25));
                    status.send_replace(if present.is_empty() { Status::Disconnected } else { Status::NoPath });
                }
            }
            _ = tick.tick(), if active.is_none() && released.is_none() => {
                // Index order follows the sorted list of canonical origins.
                let candidate = present.iter().find(|(i, _)| {
                    binds[**i].role == 0 && cooldown.get(*i).is_none_or(|t| *t <= Instant::now())
                });
                let Some((&index, tx)) = candidate else { continue };
                let (reply, rx) = oneshot::channel();
                let future = offer(binds[index].clone(), key.clone(), config.clone(), tx.clone(), rx);
                attempts.spawn(time::timeout(limit, future));
                pending_answer = Some(reply);
                active = Some(index);
                status.send_replace(Status::Negotiating);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio_rustls::{
        TlsAcceptor,
        rustls::{ServerConfig, pki_types::PrivatePkcs8KeyDer},
    };

    #[tokio::test]
    async fn untrusted_tls_fails_before_join() -> Result<()> {
        let cert = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(
                vec![cert.cert.der().clone()],
                PrivatePkcs8KeyDer::from(cert.key_pair.serialize_der()).into(),
            )?;
        let tls = TlsAcceptor::from(Arc::new(config));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await?;
        let origin = format!("https://localhost:{}", listener.local_addr()?.port());
        let server = tokio::spawn(async move {
            let (tcp, _) = listener.accept().await.unwrap();
            tls.accept(tcp).await.is_err()
        });
        let binding = Binding::new(origin, Key::random(), Key::random(), Key::random())?;
        let (tx, _) = mpsc::channel(1);
        let rejected = socket(0, &binding, &tx).await.unwrap_err();
        assert!(
            matches!(rejected.downcast_ref::<tokio_tungstenite::tungstenite::Error>(),
            Some(tokio_tungstenite::tungstenite::Error::Io(e)) if e.kind()==std::io::ErrorKind::InvalidData)
        );
        assert!(server.await?);
        Ok(())
    }
}
