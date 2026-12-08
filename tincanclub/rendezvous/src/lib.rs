use axum::{
    Router,
    extract::{
        ConnectInfo, State, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::get,
};
use futures_util::{SinkExt, StreamExt};
use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::Duration,
};
use tincanclub_protocol::{Key, WS_MAX, Wire};
use tokio::{
    net::TcpListener,
    sync::{mpsc, watch},
    time::{self, Instant},
};

#[derive(Clone, Copy)]
pub struct Limits {
    pub sockets: usize,
    pub per_ip: usize,
    pub signals_per_minute: usize,
    pub message_bytes: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            sockets: 512,
            per_ip: 8,
            signals_per_minute: 120,
            message_bytes: WS_MAX,
        }
    }
}
struct Slot {
    out: mpsc::Sender<Wire>,
    stop: watch::Sender<bool>,
}
impl Slot {
    fn queue(&self, event: Wire) {
        if self.out.try_send(event).is_err() {
            self.stop.send_replace(true);
        }
    }
}
#[derive(Default)]
struct Registry {
    sockets: usize,
    ips: HashMap<IpAddr, usize>,
    rooms: HashMap<Key, [Option<Slot>; 2]>,
}
type Shared = Arc<Mutex<Registry>>;
struct Lease {
    ip: IpAddr,
    shared: Shared,
    slot: Option<(Key, usize)>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        let mut s = self.shared.lock().unwrap();
        s.sockets -= 1;
        if let Some(n) = s.ips.get_mut(&self.ip) {
            *n -= 1;
            if *n == 0 {
                s.ips.remove(&self.ip);
            }
        }
        if let Some((key, role)) = self.slot
            && let Some(room) = s.rooms.get_mut(&key)
        {
            room[role] = None;
            if let Some(peer) = &room[1 - role] {
                peer.queue(Wire::PeerLeft);
            } else {
                s.rooms.remove(&key);
            }
        }
    }
}
pub async fn serve(listener: TcpListener, limits: Limits) -> anyhow::Result<()> {
    anyhow::ensure!(
        (1..=512).contains(&limits.sockets)
            && (1..=8).contains(&limits.per_ip)
            && (1..=120).contains(&limits.signals_per_minute)
            && (1..=WS_MAX).contains(&limits.message_bytes),
        "invalid caps"
    );
    let app = Router::new()
        .route("/healthz", get(|| async { "ok\n" }))
        .route("/v1/ws", get(upgrade))
        .with_state((Shared::default(), limits));
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
async fn upgrade(
    State((shared, limits)): State<(Shared, Limits)>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    ws: WebSocketUpgrade,
) -> Response {
    {
        let mut s = shared.lock().unwrap();
        if s.sockets >= limits.sockets
            || s.ips.get(&addr.ip()).copied().unwrap_or(0) >= limits.per_ip
        {
            return StatusCode::TOO_MANY_REQUESTS.into_response();
        }
        *s.ips.entry(addr.ip()).or_default() += 1;
        s.sockets += 1;
    }
    let lease = Lease {
        ip: addr.ip(),
        shared,
        slot: None,
    };
    ws.max_message_size(limits.message_bytes)
        .max_frame_size(limits.message_bytes)
        .on_upgrade(move |socket| handle(socket, lease, limits))
}
fn parse(message: Message) -> Option<Wire> {
    match message {
        Message::Text(t) => Wire::decode(t.as_bytes()).ok(),
        Message::Binary(b) => Wire::decode(&b).ok(),
        _ => None,
    }
}
fn wire(frame: Wire) -> Message {
    Message::Binary(frame.encode().expect("validated server frame").into())
}
async fn handle(mut ws: WebSocket, mut lease: Lease, limits: Limits) {
    let Ok(Some(Ok(first))) = time::timeout(Duration::from_secs(5), ws.recv()).await else {
        return;
    };
    let (key, role, enrollment) = match parse(first) {
        Some(Wire::Join { room, role }) => (room, role, false),
        Some(Wire::JoinEnrollment { room, role }) => (room, role, true),
        _ => return,
    };
    let role = role as usize;
    let (out, mut rx) = mpsc::channel(8);
    let (stop, mut stopped) = watch::channel(false);
    let joined = {
        let mut s = lease.shared.lock().unwrap();
        let room = s.rooms.entry(key).or_default();
        if room[role].is_some() {
            false
        } else {
            if enrollment {
                let _ = out.try_send(Wire::Registered);
            }
            if let Some(peer) = &room[1 - role] {
                peer.queue(Wire::PeerPresent);
                let _ = out.try_send(Wire::PeerPresent);
            }
            room[role] = Some(Slot { out, stop });
            true
        }
    };
    if !joined {
        let _ = time::timeout(Duration::from_secs(1), ws.send(wire(Wire::RoomUnavailable))).await;
        return;
    }
    lease.slot = Some((key, role));
    let (mut sink, mut stream) = ws.split();
    let mut ping = time::interval_at(
        Instant::now() + Duration::from_secs(15),
        Duration::from_secs(15),
    );
    let mut pong = Instant::now();
    let mut signals = VecDeque::new();
    loop {
        let message = tokio::select! {
            biased;
            _ = stopped.changed() => break,
            _ = ping.tick() => {
                if pong.elapsed() >= Duration::from_secs(45) { break; }
                Message::Ping(Default::default())
            },
            Some(event) = rx.recv() => wire(event),
            incoming = stream.next() => match incoming {
                Some(Ok(Message::Ping(b))) => Message::Pong(b),
                Some(Ok(Message::Pong(_))) => { pong = Instant::now(); continue; }
                Some(Ok(frame)) => {
                    let Some(signal @ Wire::Signal { .. }) = parse(frame) else { break };
                    let now = Instant::now();
                    while signals.front().is_some_and(|t| now.duration_since(*t) >= Duration::from_secs(60)) {signals.pop_front();}
                    if signals.len() >= limits.signals_per_minute { break; }
                    signals.push_back(now);
                    let s = lease.shared.lock().unwrap();
                    if let Some(peer) = &s.rooms[&key][1-role] { peer.queue(signal); continue; }
                    wire(Wire::PeerAbsent)
                }
                _ => break,
            }
        };
        if !matches!(
            time::timeout(Duration::from_secs(5), sink.send(message)).await,
            Ok(Ok(()))
        ) {
            break;
        }
    }
}
