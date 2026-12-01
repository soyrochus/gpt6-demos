// SPDX-License-Identifier: GPL-2.0-or-later
mod assets;
mod duel;
use assets::{Assets, Config, Selection};
use axum::{
    body::Body,
    extract::{
        ws::{Message, WebSocket},
        State, WebSocketUpgrade,
    },
    http::{header, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::get,
    Json, Router,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use temblor::duel::Sample;
use temblor::{game::Game, movement::Body as WalkerBody, walker::Pose};
use tokio::{
    sync::{watch, Semaphore},
    time::{interval, timeout, Instant, MissedTickBehavior},
};

#[derive(Clone, Serialize)]
struct Walker {
    id: u64,
    name: String,
    model: String,
    pose: Pose,
    #[serde(skip)]
    seq: u64,
    #[serde(skip)]
    ack: u64,
    #[serde(skip)]
    queue: VecDeque<Sample>,
}
struct Room {
    round: duel::Round,
    world: Game,
    tick: u64,
    players: BTreeMap<u64, Walker>,
    next_id: u64,
    capacity: usize,
}
impl Room {
    fn snapshot(&self) -> Value {
        let walkers: Vec<_> = self
            .players
            .values()
            .cloned()
            .map(|mut w| {
                w.pose.pos = self.world.walker_position(&w.pose).to_array();
                w.pose.support = None;
                w
            })
            .collect();
        let mut frame =
            json!({"tick":self.tick,"walkers":walkers,"movers":self.world.mover_fractions()});
        if self.fighting() {
            frame["duel"] = json!(self.combat_frame());
        }
        frame
    }
    fn join(&mut self, model: &str) -> Result<u64, &'static str> {
        if self.players.len() >= self.capacity {
            return Err("Arena full");
        }
        let id = self.next_id;
        let pose = if self.fighting() {
            self.world.add_server_player();
            let a = self.world.actors.last().unwrap();
            Pose::from_body(&a.body, a.cut)
        } else {
            let (p, yaw) = self
                .world
                .clear_walker_spawn((id - 1) as usize)
                .ok_or("Spawn temporarily blocked")?;
            Pose::from_body(&WalkerBody::new(p, yaw), 0)
        };
        self.next_id += 1;
        self.players.insert(
            id,
            Walker {
                id,
                name: format!("{} {id}", if self.fighting() { "Player" } else { "Walker" }),
                model: model.into(),
                seq: 0,
                pose,
                ack: 0,
                queue: VecDeque::new(),
            },
        );
        if self.fighting() {
            self.record_spawns();
        }
        Ok(id)
    }
    fn step(&mut self) {
        self.tick += 1;
        if self.fighting() {
            self.step_fight();
            return;
        }
        let positions = self
            .players
            .values()
            .map(|w| self.world.walker_position(&w.pose))
            .collect::<Vec<_>>();
        self.world.advance_shared_movers(self.tick * 8, &positions);
    }
}
#[derive(Clone)]
struct Arena {
    assets: Arc<Assets>,
    room: Arc<Mutex<Room>>,
    updates: watch::Sender<String>,
    connections: Arc<Semaphore>,
}
#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum Request {
    Join { selection: Selection },
    Pose { seq: u64, pose: Pose },
    Input { round: u64, commands: Vec<Sample> },
    Rematch { round: u64 },
}
async fn info(State(arena): State<Arena>) -> Json<Value> {
    let room = arena.room.lock().unwrap();
    Json(
        json!({"selection":arena.assets.selection,"title":arena.assets.title,"occupancy":room.players.len(),"capacity":room.capacity}),
    )
}

async fn asset(State(arena): State<Arena>, uri: Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    let name = if path.is_empty() || path == "index.html" {
        "together.html"
    } else {
        path
    };
    let Some(bytes) = arena.assets.files.get(name) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let mime = match name.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("css") => "text/css",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        Some("jpg") => "image/jpeg",
        _ => "application/octet-stream",
    };
    (
        [
            (header::CONTENT_TYPE, mime),
            (header::CACHE_CONTROL, "no-cache"),
        ],
        Body::from(bytes.clone()),
    )
        .into_response()
}
async fn ws(State(arena): State<Arena>, ws: WebSocketUpgrade) -> Response {
    let Ok(permit) = arena.connections.clone().try_acquire_owned() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    ws.max_message_size(4096)
        .max_frame_size(4096)
        .write_buffer_size(0)
        .max_write_buffer_size(256 * 1024)
        .on_upgrade(move |mut socket| async move {
            let _permit = permit;
            if let Err(message) = session(&arena, &mut socket).await {
                let _ = send(
                    &mut socket,
                    json!({"type":"error","message":message}).to_string(),
                )
                .await;
            }
        })
}
async fn send(socket: &mut WebSocket, text: String) -> Result<(), &'static str> {
    timeout(
        Duration::from_secs(2),
        socket.send(Message::Text(text.into())),
    )
    .await
    .map_err(|_| "Slow connection")?
    .map_err(|_| "Disconnected")
}
struct Membership<'a> {
    arena: &'a Arena,
    id: u64,
}
impl Drop for Membership<'_> {
    fn drop(&mut self) {
        self.arena.room.lock().unwrap().depart(self.id);
    }
}
async fn session(arena: &Arena, socket: &mut WebSocket) -> Result<(), &'static str> {
    send(
        socket,
        json!({"type":"hello","selection":arena.assets.selection}).to_string(),
    )
    .await?;
    let Some(Ok(Message::Text(text))) = timeout(Duration::from_secs(10), socket.recv())
        .await
        .map_err(|_| "Join timed out")?
    else {
        return Err("Join expected");
    };
    let Ok(Request::Join { selection }) = serde_json::from_str(&text) else {
        return Err("Invalid join");
    };
    if selection != arena.assets.selection {
        return Err("Incompatible protocol or arena assets. Reload and retry.");
    }
    let mut updates = arena.updates.subscribe();
    let (id, initial) = {
        let mut room = arena.room.lock().unwrap();
        let id = room.join(&selection.model)?;
        (id, room.snapshot())
    };
    let _membership = Membership { arena, id };
    send(
        socket,
        json!({"type":"joined","id":id,"snapshot":initial}).to_string(),
    )
    .await?;
    let mut rate_start = Instant::now();
    let mut messages = 0;
    let mut last_input = Instant::now();
    loop {
        tokio::select! {
            incoming = socket.recv() => {
                let Some(Ok(message)) = incoming else { break };
                if rate_start.elapsed() >= Duration::from_secs(1) {
                    rate_start = Instant::now();
                    messages = 0;
                }
                messages += 1;
                if messages > 80 {
                    return Err("Input rate exceeded");
                }
                match message {
                    Message::Text(text) => {
                        let request = serde_json::from_str(&text).map_err(|_| "Invalid pose or command")?;
                        let mut room = arena.room.lock().unwrap();
                        match request {
                            Request::Pose {seq, pose} if !room.fighting() && pose.valid() => {
                                let player = room.players.get_mut(&id).unwrap();
                                if seq > player.seq {
                                    player.seq = seq;
                                    player.pose = pose;
                                    last_input = Instant::now();
                                }
                            }
                            Request::Input {round, commands} => {
                                room.inputs(id, round, commands)?;
                                last_input = Instant::now();
                            }
                            Request::Rematch {round} => room.rematch(round)?,
                            _ => return Err("Invalid pose or command for arena mode"),
                        }
                    }
                    Message::Close(_) => break,
                    Message::Ping(_) | Message::Pong(_) => {},
                    _ => return Err("Text message expected"),
                }
            }
            changed = updates.changed() => {
                if changed.is_err() { break; }
                if last_input.elapsed() > Duration::from_secs(10) {
                    return Err("Connection timed out");
                }
                let latest = updates.borrow_and_update().clone();
                send(socket, latest).await?;
            }
        }
    }
    Ok(())
}
#[tokio::main]
async fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1).peekable();
    if args.peek().is_some_and(|s| s == "--help" || s == "-h") {
        println!("{}", assets::USAGE);
        return Ok(());
    }
    let config = Config::parse(args)?;
    let (assets, world) = Assets::load(&config)?;
    let listener = tokio::net::TcpListener::bind(&config.bind)
        .await
        .map_err(|e| format!("{}: {e}", config.bind))?;
    let arena = Arena {
        assets: Arc::new(assets),
        room: Arc::new(Mutex::new(Room {
            world,
            round: duel::Round::first(),
            tick: 0,
            players: BTreeMap::new(),
            capacity: config.capacity,
            next_id: 1,
        })),
        updates: watch::channel(String::new()).0,
        connections: Arc::new(Semaphore::new(config.capacity + 32)),
    };
    let clock = arena.clone();
    tokio::spawn(async move {
        let mut timer = interval(Duration::from_millis(8));
        timer.set_missed_tick_behavior(MissedTickBehavior::Burst);
        loop {
            timer.tick().await;
            let mut room = clock.room.lock().unwrap();
            room.step();
            if room.tick.is_multiple_of(6) && !room.players.is_empty() {
                clock
                    .updates
                    .send_replace(json!({"type":"state","snapshot":room.snapshot()}).to_string());
            }
        }
    });
    println!(
        "{} on http://{} — {} ({} places)",
        if config.duel {
            "Duel Together"
        } else {
            "Wander Together"
        },
        listener.local_addr().map_err(|e| e.to_string())?,
        config.map,
        config.capacity
    );
    let router = Router::new()
        .route("/api/arena", get(info))
        .route("/ws", get(ws))
        .fallback(get(asset))
        .with_state(arena);
    axum::serve(listener, router)
        .await
        .map_err(|e| e.to_string())
}
