// SPDX-License-Identifier: GPL-2.0-or-later
import init, { Engine, Packages } from "./pkg/temblor.js";
import { ArenaAudio } from "./audio.js";

const $ = (id) => document.getElementById(id);
const canvas = $("arena"),
  join = $("join"),
  menu = $("menu");
const audio = new ArenaAudio();
const held = new Set();
const STEP = 8,
  PROTOCOL = 1;
let config,
  engine,
  socket,
  id,
  seq,
  busy = false,
  captured = false;
let dx = 0,
  dy = 0,
  jumped = false,
  lastStep = 0;
let samples = [],
  displayedTick = 0,
  lastPacket = 0,
  selfName = "";
const status = (message) => {
  $("status").textContent = message;
};

async function read(path) {
  const response = await fetch(path, { cache: "no-cache" });
  if (!response.ok)
    throw Error(path + " unavailable (" + response.status + ")");
  return response;
}
async function refresh() {
  const data = await (await read("api/arena")).json();
  if (id || busy) return;
  if (data.selection.protocol !== PROTOCOL)
    throw Error("Incompatible server protocol. Reload to retry.");
  config = data;
  occupancy(data.occupancy);
  join.disabled = false;
}
function occupancy(n) {
  const who = id ? selfName + " · " : "";
  $("subtitle").textContent =
    who +
    config.title +
    " · " +
    n +
    " / " +
    config.capacity +
    (n === config.capacity ? " walkers · Full" : " walkers");
}
async function pack(name, expected) {
  const bytes = await (await read(name)).arrayBuffer();
  const hash = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  if (
    Array.from(hash, (b) => b.toString(16).padStart(2, "0")).join("") !==
    expected
  )
    throw Error(name + " does not match the server. Reload to retry.");
  const mounted = new Packages();
  try {
    mounted.mount(name, new Uint8Array(bytes));
    return mounted;
  } catch (e) {
    mounted.free();
    throw e;
  }
}
function resize() {
  if (!engine) return;
  const w = canvas.clientWidth * devicePixelRatio,
    h = canvas.clientHeight * devicePixelRatio;
  const scale = Math.min(1, engine.surface_limit() / Math.max(w, h, 1));
  canvas.width = Math.max(1, Math.round(w * scale));
  canvas.height = Math.max(1, Math.round(h * scale));
  engine.resize(canvas.width, canvas.height);
}
new ResizeObserver(resize).observe(canvas);

function release() {
  captured = false;
  held.clear();
  dx = dy = 0;
  jumped = false;
  if (id) engine.release_controls();
  if (document.pointerLockElement === canvas) document.exitPointerLock();
  menu.hidden = false;
  audio.pause();
}
function finish(message, reconnect) {
  const connection = socket;
  socket = null;
  if (connection) connection.close();
  release();
  id = null;
  samples = [];
  engine?.leave();
  audio.replace([]);
  menu.classList.remove("paused");
  $("leave").hidden = true;
  join.textContent = reconnect ? "Rejoin" : "Join";
  busy = false;
  join.disabled = false;
  status(message);
  refresh().catch((e) => status(String(e)));
}
function beginControls() {
  if (document.pointerLockElement !== canvas) {
    release();
    status("Click Resume to capture the mouse.");
    return;
  }
  captured = true;
  menu.hidden = true;
  lastStep = performance.now();
}

async function start() {
  if (busy) return;
  if (!config) {
    try {
      await refresh();
    } catch (e) {
      status(String(e));
    }
    return;
  }
  busy = true;
  join.disabled = true;
  try {
    if (!isSecureContext || !navigator.gpu)
      throw Error(
        "Open this arena over HTTPS or localhost in a WebGPU browser.",
      );
    const lock = canvas.requestPointerLock();
    const unlock = audio.unlock().catch(() => {});
    await lock;
    await unlock;
    if (id) {
      beginControls();
      busy = false;
      join.disabled = false;
      return;
    }
    status("Loading arena…");
    await init();
    if (!engine) {
      engine = await Engine.create(canvas);
      resize();
    }
    const selection = config.selection;
    const arena = await pack("arena.pk3", selection.arena_hash);
    try {
      const models = await pack("actors.pk3", selection.model_hash);
      try {
        const sounds = await audio.prepare(
          JSON.parse(arena.speakers(selection.map)),
          arena,
        );
        engine.load_together(arena, models, selection.map);
        audio.replace(sounds);
      } finally {
        models.free();
      }
    } finally {
      arena.free();
    }
    const url = new URL("ws", location.href);
    url.protocol = location.protocol === "https:" ? "wss:" : "ws:";
    const connection = new WebSocket(url);
    socket = connection;
    const handshake = setTimeout(() => {
      if (socket === connection && !id) finish("Connection timed out.", true);
    }, 12000);
    connection.onmessage = (event) => {
      if (socket !== connection) return;
      try {
        const msg = JSON.parse(event.data);
        if (msg.type === "error") throw Error(msg.message);
        if (msg.type === "hello") {
          if (
            Object.keys(selection).some(
              (k) => selection[k] !== msg.selection[k],
            )
          )
            throw Error(
              "Server selection changed. Rejoin to load matching assets.",
            );
          connection.send(JSON.stringify({ type: "join", selection }));
        } else if (msg.type === "joined") {
          clearTimeout(handshake);
          id = msg.id;
          seq = 0;
          const self = msg.snapshot.walkers.find((w) => w.id === id);
          selfName = self.name;
          engine.shared_movers(new Float32Array(msg.snapshot.movers), false);
          engine.spawn_walker(JSON.stringify(self.pose));
          samples = [];
          displayedTick = msg.snapshot.tick;
          lastStep = performance.now();
          receive(msg.snapshot);
          $("leave").hidden = false;
          join.textContent = "Resume";
          join.disabled = busy = false;
          menu.classList.add("paused");
          status("");
          beginControls();
        } else if (msg.type === "state" && id) {
          receive(msg.snapshot);
        }
      } catch (e) {
        finish(String(e), true);
      }
    };
    connection.onclose = () => {
      clearTimeout(handshake);
      if (socket === connection) finish("Disconnected from the arena.", true);
    };
  } catch (e) {
    if (id) {
      release();
      busy = false;
      join.disabled = false;
      status(String(e));
    } else finish(String(e), true);
  }
}

// Render about one snapshot behind the clock. Full rosters also describe joins
// and departures. A cut number prevents a buffered teleport from becoming a slide.
function receive(snapshot) {
  const now = performance.now();
  if (samples.length && snapshot.tick <= samples.at(-1).tick) return;
  samples.push(snapshot);
  if (samples.length > 4) samples.shift();
  lastPacket = now;
  occupancy(snapshot.walkers.length);
  advance(now);
  if (socket.bufferedAmount > 64 * 1024) throw Error("Connection too slow.");
  const pose = JSON.parse(engine.walker_pose());
  socket.send(JSON.stringify({ type: "pose", seq: ++seq, pose }));
}
const lerp = (a, b, t) => a + (b - a) * t;
function updateWorld(now, drawWalkers = false) {
  const latest = samples.at(-1);
  displayedTick = Math.max(
    displayedTick,
    Math.min(latest.tick, latest.tick - 6 + (now - lastPacket) / STEP),
  );
  const b = samples.find((s) => s.tick >= displayedTick) ?? latest;
  const a = samples[Math.max(0, samples.indexOf(b) - 1)];
  const t =
    a.tick === b.tick
      ? 1
      : Math.max(0, Math.min(1, (displayedTick - a.tick) / (b.tick - a.tick)));
  engine.shared_movers(
    Float32Array.from(b.movers, (v, i) => lerp(a.movers[i], v, t)),
    true,
  );
  if (!drawWalkers) return;
  const remote = latest.walkers
    .filter((w) => w.id !== id)
    .map((w) => {
      const end = b.walkers.find((x) => x.id === w.id)?.pose ?? w.pose;
      const prev = a.walkers.find((x) => x.id === w.id)?.pose;
      if (!prev || prev.cut !== end.cut) return end;
      const turn = end.yaw - prev.yaw;
      return {
        ...end,
        pos: end.pos.map((v, i) => lerp(prev.pos[i], v, t)),
        yaw: prev.yaw + Math.atan2(Math.sin(turn), Math.cos(turn)) * t,
        pitch: lerp(prev.pitch, end.pitch, t),
      };
    });
  engine.remote_walkers(JSON.stringify(remote));
}
function advance(now) {
  if (!id) return;
  if (now - lastPacket > 12000) throw Error("Connection timed out.");
  // Socket callbacks keep a background or menu rider moving when RAF is throttled.
  lastStep = Math.max(lastStep, now - 120);
  while (lastStep + STEP <= now) {
    lastStep += STEP;
    updateWorld(lastStep);
    const forward = Number(held.has("KeyW")) - Number(held.has("KeyS"));
    const side = Number(held.has("KeyD")) - Number(held.has("KeyA"));
    const buttons =
      Number(jumped || held.has("Space")) + 2 * Number(held.has("KeyC"));
    engine.tick(forward, side, dx, dy, buttons, 0);
    dx = dy = 0;
    jumped = false;
  }
  updateWorld(now, true);
}
function frame(now) {
  if (id) {
    try {
      advance(now);
      engine.frame(Math.min(1, Math.max(0, (now - lastStep) / STEP)));
      const state = JSON.parse(engine.walker_pose());
      if (captured) audio.position(state, 0.5);
      for (const e of JSON.parse(engine.events()))
        if (captured) audio.play(e, state, 0.5);
    } catch (e) {
      finish(String(e), true);
    }
  }
  requestAnimationFrame(frame);
}
join.onclick = start;
$("leave").onclick = () => finish("", false);
document.addEventListener("pointerlockchange", () => {
  if (id && captured && document.pointerLockElement !== canvas) release();
});
addEventListener("blur", () => {
  if (captured) release();
});
document.addEventListener("visibilitychange", () => {
  if (document.hidden && captured) release();
});
document.addEventListener("mousemove", (e) => {
  if (captured) {
    dx -= e.movementX * 0.0022;
    dy -= e.movementY * 0.0022;
  }
});
addEventListener("keydown", (e) => {
  if (!captured) return;
  if (e.code === "Escape") {
    release();
    return;
  }
  if (["KeyW", "KeyA", "KeyS", "KeyD", "KeyC", "Space"].includes(e.code)) {
    e.preventDefault();
    held.add(e.code);
    if (e.code === "Space" && !e.repeat) jumped = true;
  }
});
addEventListener("keyup", (e) => held.delete(e.code));
canvas.oncontextmenu = (e) => e.preventDefault();
addEventListener("pagehide", () => socket?.close());
const poll = () => {
  if (!id && !busy)
    refresh().catch((e) => {
      status(String(e));
      join.disabled = false;
    });
};
poll();
setInterval(poll, 2000);
requestAnimationFrame(frame);
