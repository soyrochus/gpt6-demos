// SPDX-License-Identifier: GPL-2.0-or-later
import assert from "node:assert/strict";
import { setTimeout as sleep } from "node:timers/promises";
import { server } from "./together-server.mjs";

for (const [args, reason] of [
  [["--map", "maps/missing.bsp"], /Map maps\/missing.bsp unavailable/],
  [["--model", "missing"], /Unknown model missing/],
  [["--arena", "missing.pk3"], /missing.pk3/],
  [["--max-players", "0"], /1\.\.64/],
]) {
  await assert.rejects(() => server(args), reason);
}
const arena = await server(["--max-players", "2"]);
const sockets = [];
async function client() {
  const ws = new WebSocket(arena.url.replace("http", "ws") + "/ws");
  sockets.push(ws);
  const queue = [];
  ws.onmessage = ({ data }) => queue.push(JSON.parse(data));
  async function next(predicate, timeout = 3000) {
    const end = Date.now() + timeout;
    while (Date.now() < end) {
      while (queue.length) {
        const msg = queue.shift();
        if (predicate(msg)) return msg;
      }
      await sleep(10);
    }
    throw Error("No matching server message");
  }
  const { selection } = await next((m) => m.type === "hello");
  const send = (msg) => ws.send(JSON.stringify(msg));
  return {
    ws,
    next,
    send,
    join: (overrides = {}) =>
      send({ type: "join", selection: { ...selection, ...overrides } }),
  };
}
try {
  assert.match(await (await fetch(arena.url)).text(), /Wander Together/);
  const info = async () => (await fetch(arena.url + "/api/arena")).json();
  assert.equal((await info()).occupancy, 0);
  for (const mismatch of [{ protocol: 0 }, { model_hash: "wrong" }]) {
    const c = await client();
    c.join(mismatch);
    assert.match(
      (await c.next((m) => m.type === "error")).message,
      /Incompatible/,
    );
  }
  const a = await client();
  a.join();
  const first = await a.next((m) => m.type === "joined");
  const initial = first.snapshot.walkers[0].pose;
  const pose = (seq, yaw) =>
    a.send({ type: "pose", seq, pose: { ...initial, yaw } });
  pose(2, 1.25);
  pose(1, 2.25);
  await a.next(
    (m) => m.type === "state" && m.snapshot.walkers[0].pose.yaw === 1.25,
  );
  const b = await client();
  b.join();
  const second = await b.next((m) => m.type === "joined");
  assert.equal(second.snapshot.walkers[0].pose.yaw, 1.25);
  assert.notEqual(first.id, second.id);
  const c = await client();
  c.join();
  assert.match((await c.next((m) => m.type === "error")).message, /full/i);
  let seq = 3;
  const alive = setInterval(() => pose(seq++, 1.25), 100);
  try {
    await b.next(
      (m) => m.type === "error" && m.message.includes("timed out"),
      13000,
    );
    await a.next((m) => m.type === "state" && m.snapshot.walkers.length === 1);
    const rejoin = await client();
    rejoin.join();
    const fresh = await rejoin.next((m) => m.type === "joined");
    assert(fresh.id > second.id);
    // Each connection can update only its own pose.
    rejoin.send({ type: "pose", seq: 1, id: first.id, pose: initial });
    assert.match(
      (await rejoin.next((m) => m.type === "error")).message,
      /Invalid pose/,
    );
    await a.next(
      (m) =>
        m.type === "state" &&
        m.snapshot.walkers.length === 1 &&
        m.snapshot.walkers[0].pose.yaw === 1.25,
    );
    for (const bad of ["coordinate", "rate", "size"]) {
      const guest = await client();
      guest.join();
      await guest.next((m) => m.type === "joined");
      if (bad === "coordinate") {
        guest.send({
          type: "pose",
          seq: 1,
          pose: { ...initial, pos: [1e38, 0, 0] },
        });
        assert.match(
          (await guest.next((m) => m.type === "error")).message,
          /Invalid pose/,
        );
      } else if (bad === "rate") {
        for (let seq = 1; seq <= 85; seq++)
          guest.send({ type: "pose", seq, pose: initial });
        assert.match(
          (await guest.next((m) => m.type === "error")).message,
          /rate exceeded/,
        );
      } else {
        const closed = new Promise((resolve) =>
          guest.ws.addEventListener("close", resolve, { once: true }),
        );
        guest.ws.send("x".repeat(4097));
        await closed;
      }
    }
    await a.next((m) => m.type === "state" && m.snapshot.walkers.length === 1);
  } finally {
    clearInterval(alive);
  }
  console.log(
    "PASS packaged HTTP, anonymous joins, asset and protocol mismatch, capacity, stale input, silent peer timeout, fresh identity and pose ownership, bounded coordinates, size and rate",
  );
} finally {
  for (const s of sockets) s.close();
  await arena.close();
}
