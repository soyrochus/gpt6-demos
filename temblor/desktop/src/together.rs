// SPDX-License-Identifier: GPL-2.0-or-later
use futures_util::{SinkExt, StreamExt};
use reqwest::{Client, Url};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use std::{
    collections::VecDeque,
    error::Error,
    time::{Duration, Instant},
};
use temblor::{
    game::Game,
    walker::{Pose, Selection},
};
use tokio::{
    sync::{mpsc, oneshot, watch},
    time::{sleep, timeout},
};
use tokio_tungstenite::{
    connect_async_with_config,
    tungstenite::{protocol::WebSocketConfig, Message},
};

pub const LOCAL: &str = "http://127.0.0.1:3015/";
type Result<T> = std::result::Result<T, Box<dyn Error + Send + Sync>>;
const DEADLINE: Duration = Duration::from_secs(12);

#[derive(Deserialize)]
pub struct Arena {
    pub title: String,
    pub occupancy: usize,
    pub capacity: usize,
    selection: Selection,
}
impl Arena {
    pub fn duel(&self) -> bool {
        self.selection.mode == "duel-together"
    }
}
#[derive(Deserialize)]
struct Walker {
    id: u64,
    name: String,
    pose: Pose,
}
#[derive(Deserialize)]
pub struct Snapshot {
    #[serde(default)]
    duel: Option<temblor::duel::Frame>,
    tick: u64,
    walkers: Vec<Walker>,
    movers: Vec<f32>,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Packet {
    Hello { selection: Selection },
    Joined { id: u64, snapshot: Snapshot },
    State { snapshot: Snapshot },
    Error { message: String },
}

pub enum Event {
    Lobby(Arena),
    Prepare {
        map: String,
        arena: Vec<u8>,
        actors: Vec<u8>,
        ready: oneshot::Sender<()>,
    },
    Joined(u64, Snapshot),
    State(Instant, Snapshot),
    Failed(String),
}
struct Events {
    tx: mpsc::Sender<Event>,
    wake: Box<dyn Fn() + Send>,
}
impl Events {
    async fn send(&self, event: Event) -> Result<()> {
        self.tx.send(event).await.map_err(|_| "Lobby closed")?;
        (self.wake)();
        Ok(())
    }
}

/// Dropping this handle cancels the download or socket, including a pending join.
pub struct Connection {
    _cancel: oneshot::Sender<()>,
    pub events: mpsc::Receiver<Event>,
    join: mpsc::Sender<()>,
    pub combat: watch::Sender<serde_json::Value>,
    pub rematch: mpsc::Sender<u64>,
    pub pose: watch::Sender<Option<Pose>>,
}
impl Connection {
    pub fn open(address: &str, wake: impl Fn() + Send + 'static) -> Result<Self> {
        let mut base = Url::parse(address.trim())?;
        if !matches!(base.scheme(), "http" | "https") || base.host().is_none() {
            return Err("Enter an HTTP or HTTPS arena URL".into());
        }
        base.set_fragment(None);
        base.set_query(None);

        let (cancel, stopped) = oneshot::channel();
        let (tx, events) = mpsc::channel(8);
        let (join, mut requests) = mpsc::channel(1);
        let (combat, inputs) = watch::channel(serde_json::Value::Null);
        let (rematch, mut rematches) = mpsc::channel(1);
        let (pose, poses) = watch::channel(None);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        std::thread::Builder::new()
            .name("arena-connection".into())
            .spawn(move || {
                let events = Events {
                    tx,
                    wake: Box::new(wake),
                };
                rt.block_on(async {
                    tokio::select! {
                        _ = stopped => {},
                        result = lobby(base, &events, &mut requests, poses, inputs, &mut rematches) => {
                            if let Err(error) = result {
                                let _ = events.send(Event::Failed(error.to_string())).await;
                            }
                        }
                    }
                });
            })?;
        Ok(Self {
            _cancel: cancel,
            events,
            join,
            pose,
            combat,
            rematch,
        })
    }
    pub fn join(&self) -> Result<()> {
        self.join.try_send(())?;
        Ok(())
    }
}

async fn get(http: &Client, base: &Url, path: &str, limit: usize) -> Result<Vec<u8>> {
    let mut response = http
        .get(base.join(path)?)
        .send()
        .await?
        .error_for_status()?;
    let mut bytes = Vec::new();
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(format!("{path} exceeds size limit").into());
    }
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > limit - bytes.len() {
            return Err(format!("{path} exceeds size limit").into());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
async fn arena_info(http: &Client, base: &Url) -> Result<Arena> {
    let arena: Arena = serde_json::from_slice(&get(http, base, "api/arena", 32 * 1024).await?)?;
    if !matches!(
        (arena.selection.mode.as_str(), arena.selection.protocol),
        ("duel-together", 2) | ("wander-together", 1)
    ) || arena.selection.model != "major"
    {
        return Err("Incompatible arena protocol or player model".into());
    }
    Ok(arena)
}
async fn pack(http: &Client, base: &Url, path: &str, hash: &str) -> Result<Vec<u8>> {
    let bytes = get(http, base, path, 600_000_000).await?;
    if format!("{:x}", Sha256::digest(&bytes)) != hash {
        return Err(format!("{path} does not match server selection").into());
    }
    Ok(bytes)
}
async fn lobby(
    base: Url,
    events: &Events,
    requests: &mut mpsc::Receiver<()>,
    poses: watch::Receiver<Option<Pose>>,
    inputs: watch::Receiver<serde_json::Value>,
    rematches: &mut mpsc::Receiver<u64>,
) -> Result<()> {
    let http = Client::builder()
        .connect_timeout(DEADLINE)
        .timeout(Duration::from_secs(60))
        .build()?;
    loop {
        match arena_info(&http, &base).await {
            Ok(info) => events.send(Event::Lobby(info)).await?,
            Err(e) => {
                events
                    .send(Event::Failed(format!("Could not load arena: {e}")))
                    .await?
            }
        }
        tokio::select! {
            _ = sleep(Duration::from_secs(2)) => continue,
            request = requests.recv() => {
                if request.is_none() { return Ok(()); }
            }
        }
        let result = visit(&http, &base, events, &poses, &inputs, rematches).await;
        if let Err(e) = result {
            events.send(Event::Failed(e.to_string())).await?;
        }
    }
}

type Socket =
    tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>;
async fn packet(socket: &mut Socket) -> Result<Packet> {
    loop {
        match socket.next().await.transpose()? {
            Some(Message::Text(text)) => {
                let packet = serde_json::from_str(&text)?;
                if let Packet::Error { message } = packet {
                    return Err(message.into());
                }
                return Ok(packet);
            }
            Some(Message::Ping(_) | Message::Pong(_)) => continue,
            _ => return Err("Disconnected from the arena".into()),
        }
    }
}
async fn visit(
    http: &Client,
    base: &Url,
    events: &Events,
    poses: &watch::Receiver<Option<Pose>>,
    inputs: &watch::Receiver<serde_json::Value>,
    rematches: &mut mpsc::Receiver<u64>,
) -> Result<()> {
    let arena = arena_info(http, base).await?;
    let selection = arena.selection.clone();
    events.send(Event::Lobby(arena)).await?;
    let (arena, actors) = tokio::try_join!(
        pack(http, base, "arena.pk3", &selection.arena_hash),
        pack(http, base, "actors.pk3", &selection.model_hash)
    )?;
    let (ready, loaded) = oneshot::channel();
    events
        .send(Event::Prepare {
            map: selection.map.clone(),
            arena,
            actors,
            ready,
        })
        .await?;
    loaded.await.map_err(|_| "Arena could not be loaded")?;
    let mut url = base.join("ws")?;
    url.set_scheme(if base.scheme() == "https" {
        "wss"
    } else {
        "ws"
    })
    .map_err(|_| "Invalid WebSocket URL")?;
    let limits = WebSocketConfig::default()
        .max_message_size(Some(2 << 20))
        .max_frame_size(Some(2 << 20));
    let (mut socket, _) = timeout(
        DEADLINE,
        connect_async_with_config(url.as_str(), Some(limits), true),
    )
    .await??;
    match timeout(DEADLINE, packet(&mut socket)).await?? {
        Packet::Hello { selection: hello } if hello == selection => {}
        _ => return Err("Server selection changed. Rejoin to reload the arena.".into()),
    }
    socket
        .send(Message::text(
            json!({"type":"join","selection":selection}).to_string(),
        ))
        .await?;
    let Packet::Joined { id, snapshot } = timeout(DEADLINE, packet(&mut socket)).await?? else {
        return Err("Expected initial arena snapshot".into());
    };
    let mut local = snapshot
        .walkers
        .iter()
        .find(|w| w.id == id)
        .ok_or("Missing assigned walker")?
        .pose
        .clone();
    events.send(Event::Joined(id, snapshot)).await?;
    let mut seq = 0u64;
    loop {
        let Packet::State { snapshot } = timeout(DEADLINE, packet(&mut socket)).await?? else {
            return Err("Unexpected server message".into());
        };
        let round = snapshot.duel.as_ref().map(|frame| frame.round);
        events.send(Event::State(Instant::now(), snapshot)).await?;
        let message = if let Some(round) = round {
            if rematches.try_recv().ok() == Some(round) {
                json!({"type":"rematch","round":round})
            } else {
                let input = inputs.borrow();
                if input["round"].as_u64() == Some(round) {
                    input.clone()
                } else {
                    json!({"type":"input","round":round,"commands":[]})
                }
            }
        } else {
            if let Some(pose) = poses.borrow().as_ref() {
                local = pose.clone();
            }
            seq += 1;
            json!({"type":"pose","seq":seq,"pose":local})
        };
        timeout(DEADLINE, socket.send(Message::text(message.to_string()))).await??;
    }
}

pub struct World {
    id: u64,
    samples: VecDeque<Snapshot>,
    received: Instant,
    displayed: f64,
}
impl World {
    pub fn join(id: u64, snapshot: Snapshot, game: &mut Game) -> Result<(Self, String)> {
        let walker = snapshot
            .walkers
            .iter()
            .find(|w| w.id == id)
            .ok_or("Missing local walker")?;
        let name = walker.name.clone();
        let mut world = Self {
            id,
            samples: VecDeque::new(),
            received: Instant::now(),
            displayed: snapshot.tick as f64,
        };
        game.apply_shared_movers(&snapshot.movers, false)?;
        game.spawn_walker(&walker.pose);
        world.install(Instant::now(), snapshot, game)?;
        Ok((world, name))
    }
    pub fn count(&self) -> usize {
        self.samples.back().unwrap().walkers.len()
    }
    pub fn install(&mut self, now: Instant, snapshot: Snapshot, game: &mut Game) -> Result<()> {
        if self.samples.back().is_some_and(|s| s.tick >= snapshot.tick) {
            return Ok(());
        }
        if game.mode == temblor::game::Mode::DuelTogether {
            let frame = snapshot.duel.as_ref().ok_or("Missing combat state")?;
            if game.online.hud.round != frame.round {
                self.samples.clear();
                self.displayed = snapshot.tick as f64;
            }
            game.apply_shared_movers(&snapshot.movers, false)?;
            game.apply_duel_frame(self.id, frame)?;
        }
        self.receive(now, snapshot)
    }
    pub fn receive(&mut self, now: Instant, snapshot: Snapshot) -> Result<()> {
        if self.samples.back().is_some_and(|s| s.tick >= snapshot.tick) {
            return Ok(());
        }
        if snapshot.walkers.len() > 64
            || !snapshot.walkers.iter().all(|w| w.pose.valid())
            || !snapshot.movers.iter().all(|v| (0.0..=1.0).contains(v))
            || self
                .samples
                .back()
                .is_some_and(|s| s.movers.len() != snapshot.movers.len())
        {
            return Err("Invalid arena snapshot".into());
        }
        self.received = now;
        if self.samples.len() == 4 {
            self.samples.pop_front();
        }
        self.samples.push_back(snapshot);
        Ok(())
    }
    pub fn apply(&mut self, game: &mut Game, now: Instant, avatars: bool) -> Result<()> {
        let latest = self.samples.back().unwrap();
        let tick = latest.tick as f64;
        self.displayed = self.displayed.max(
            (tick - 6.0 + now.saturating_duration_since(self.received).as_secs_f64() / 0.008)
                .min(tick),
        );
        let end = self
            .samples
            .iter()
            .position(|s| s.tick as f64 >= self.displayed)
            .unwrap_or(self.samples.len() - 1);
        let (a, b) = (&self.samples[end.saturating_sub(1)], &self.samples[end]);
        let t = if a.tick == b.tick {
            1.0
        } else {
            ((self.displayed - a.tick as f64) / (b.tick - a.tick) as f64).clamp(0.0, 1.0) as f32
        };
        if latest.duel.is_none() {
            let fractions: Vec<_> = a
                .movers
                .iter()
                .zip(&b.movers)
                .map(|(x, y)| x + (y - x) * t)
                .collect();
            game.apply_shared_movers(&fractions, true)?;
        }
        if avatars {
            game.remote_walkers(latest.walkers.iter().filter(|w| w.id != self.id).map(|w| {
                let end = b.walkers.iter().find(|p| p.id == w.id).unwrap_or(w);
                if end.pose.cut != w.pose.cut {
                    return w.pose.clone();
                }
                let mut pose = end.pose.clone();
                if let Some(start) = a
                    .walkers
                    .iter()
                    .find(|p| p.id == w.id && p.pose.cut == pose.cut)
                {
                    let p = &start.pose;
                    pose.pos = std::array::from_fn(|i| p.pos[i] + (pose.pos[i] - p.pos[i]) * t);
                    let turn = pose.yaw - p.yaw;
                    pose.yaw = p.yaw + turn.sin().atan2(turn.cos()) * t;
                    pose.pitch = p.pitch + (pose.pitch - p.pitch) * t;
                }
                pose
            }));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use temblor::{bsp::Map, game::Mode};

    // The browser driver starts an isolated two-place arena and joins first.
    #[test]
    #[ignore = "run node tests/together-native.mjs"]
    fn browser_shared_session() {
        let address = std::env::var("TEMBLOR_TEST_SERVER").unwrap();
        let connect = || Connection::open(&address, || {}).unwrap();
        let wait = |connection: &mut Connection, check: &mut dyn FnMut(Event) -> bool| {
            let deadline = Instant::now() + DEADLINE;
            while Instant::now() < deadline {
                match connection.events.try_recv() {
                    Ok(event) => {
                        if check(event) {
                            return;
                        }
                    }
                    Err(mpsc::error::TryRecvError::Disconnected) => panic!("worker stopped"),
                    _ => std::thread::sleep(Duration::from_millis(5)),
                }
            }
            panic!("timed out waiting for mixed-client state");
        };
        let join = |c: &mut Connection| {
            c.join().unwrap();
            let mut identity = None;
            wait(c, &mut |event| match event {
                Event::Prepare {
                    arena,
                    actors,
                    map,
                    ready,
                } => {
                    let mut pack = temblor::content::Vfs::default();
                    pack.mount("arena.pk3", arena).unwrap();
                    assert!(pack.read(&map).is_ok());
                    assert!(!actors.is_empty());
                    ready.send(()).unwrap();
                    false
                }
                Event::Joined(id, snapshot) => {
                    let local = snapshot
                        .walkers
                        .iter()
                        .find(|w| w.id == id)
                        .unwrap()
                        .pose
                        .clone();
                    identity = Some((id, local));
                    true
                }
                Event::Failed(s) => panic!("{s}"),
                _ => false,
            });
            identity.unwrap()
        };
        let mut native = connect();
        let (first, mut pose) = join(&mut native);
        let mut guest = connect();
        guest.join().unwrap();
        wait(&mut guest, &mut |event| match event {
            Event::Prepare { ready, .. } => {
                ready.send(()).unwrap();
                false
            }
            Event::Failed(message) => {
                assert!(message.contains("full"), "{message}");
                true
            }
            _ => false,
        });
        drop(guest);
        pose.crouch = true;
        native.pose.send_replace(Some(pose));
        wait(
            &mut native,
            &mut |event| matches!(event,Event::State(_,s) if s.walkers.len()==1),
        );
        wait(
            &mut native,
            &mut |event| matches!(event,Event::State(_,s) if s.walkers.len()==2 && s.walkers.iter().any(|w|w.id!=first && w.pose.crouch)),
        );
        drop(native);

        let mut returning = connect();
        let (next, _) = join(&mut returning);
        assert!(next > first);
    }

    #[test]
    #[ignore = "run node tests/duel-mixed.mjs"]
    fn browser_duel_session() {
        let address = std::env::var("TEMBLOR_TEST_SERVER").unwrap();
        let mut connection = Connection::open(&address, || {}).unwrap();
        connection.join().unwrap();
        let deadline = Instant::now() + Duration::from_secs(90);
        let mut game = None;
        let mut world = None;
        let mut saw_four = false;
        let mut saw_death = false;
        let mut saw_respawn = false;
        let mut won = None;
        while Instant::now() < deadline {
            let Ok(event) = connection.events.try_recv() else {
                std::thread::sleep(Duration::from_millis(6));
                continue;
            };
            match event {
                Event::Lobby(info) => assert!(info.duel()),
                Event::Prepare {
                    arena, map, ready, ..
                } => {
                    let mut pack = temblor::content::Vfs::default();
                    pack.mount("arena.pk3", arena).unwrap();
                    let bsp = Map::parse(&pack.read(&map).unwrap()).unwrap();
                    game = Some(Game::with_mode(&bsp, 1, Mode::DuelTogether).unwrap());
                    ready.send(()).unwrap();
                }
                Event::Joined(id, snapshot) => {
                    world = Some(World::join(id, snapshot, game.as_mut().unwrap()).unwrap().0);
                }
                Event::State(time, snapshot) => {
                    let game = game.as_mut().unwrap();
                    let world = world.as_mut().unwrap();
                    world.install(time, snapshot, game).unwrap();
                    world.apply(game, time, true).unwrap();
                    let hud = &game.online.hud;
                    saw_four |= hud.standings.len() == 4;
                    if game.actors[0].hp <= 0 {
                        saw_death = true;
                    }
                    if saw_death && game.actors[0].cut > 1 && game.actors[0].hp > 0 {
                        saw_respawn = true;
                    }
                    if let Some(id) = hud.winner {
                        assert_eq!(hud.standings[0].id, id);
                        assert_eq!(hud.standings[0].score, 5);
                        won = Some(hud.round);
                    } else if let Some(previous) = won {
                        assert_eq!(hud.round, previous + 1);
                        assert!(hud.standings.iter().all(|p| p.score == 0));
                        assert!(saw_four, "four-player standings");
                        assert!(saw_death, "native death");
                        assert!(saw_respawn, "native respawn");
                        connection.rematch.try_send(previous).unwrap();
                        return;
                    }
                    game.input(0., 0., 0., 0., 0, 0);
                    connection.combat.send_replace(game.online.input_message());
                }
                Event::Failed(s) => panic!("{s}"),
            }
        }
        panic!("Native client did not receive the completed match and rematch");
    }

    #[test]
    fn late_join_interpolates_peers_and_snaps_teleports_and_departures() {
        let map = Map::parse(include_bytes!("../../assets/source/maps/oa_rpg3dm2.bsp")).unwrap();
        let mut game = Game::with_mode(&map, 1, Mode::Wander).unwrap();
        let spawn = game.walker_pose();
        let movers = game.mover_fractions();
        let snapshot = |tick, x, cut, visible| {
            let mut walkers = vec![Walker {
                id: 3,
                name: "Walker 3".into(),
                pose: spawn.clone(),
            }];
            if visible {
                let mut pose = spawn.clone();
                pose.pos[0] = x;
                pose.cut = cut;
                walkers.push(Walker {
                    id: 1,
                    name: "Walker 1".into(),
                    pose,
                });
            }
            Snapshot {
                duel: None,
                tick,
                walkers,
                movers: movers.clone(),
            }
        };
        let (mut world, name) = World::join(3, snapshot(12, 10., 0, true), &mut game).unwrap();
        assert_eq!(name, "Walker 3");
        let arrival = Instant::now();
        world.receive(arrival, snapshot(18, 30., 0, true)).unwrap();
        world
            .apply(&mut game, arrival + Duration::from_millis(24), true)
            .unwrap();
        assert_eq!(game.actors[1].body.pos.x, 20.);
        assert_eq!(game.actors[0].body.pos.to_array(), spawn.pos);
        world.receive(arrival, snapshot(24, 240., 1, true)).unwrap();
        world
            .apply(&mut game, arrival + Duration::from_millis(24), true)
            .unwrap();
        assert_eq!(game.actors[1].body.pos.x, 240.);
        world.receive(arrival, snapshot(30, 0., 0, false)).unwrap();
        world.apply(&mut game, arrival, true).unwrap();
        assert_eq!(game.actors.len(), 1);
    }
}
