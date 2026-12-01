// SPDX-License-Identifier: GPL-2.0-or-later
import { execFileSync } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
import { server } from "./together-server.mjs";
import { connect } from "./duel-peer.mjs";

for (const capacity of [1, 4, 64]) {
  const args = ["--mode", "duel-together"];
  if (capacity !== 4) args.push("--max-players", String(capacity));
  const arena = await server(args),
    peers = [];
  try {
    const info = await (await fetch(arena.url + "/api/arena")).json();
    assert.equal(info.capacity, capacity);
    assert.deepEqual(
      [info.selection.mode, info.selection.protocol],
      ["duel-together", 2],
    );
    assert.match(
      (await connect(arena.url, { protocol: 1 })).error,
      /incompatible/i,
    );
    const first = await connect(arena.url);
    peers.push(first);
    const round = first.frame.round;
    const cmd = {
      forward: 0,
      side: 0,
      jump: false,
      crouch: false,
      fire: true,
      weapon: 0,
      yaw: 0.5,
      pitch: 0,
    };
    const input = { type: "input", round, commands: [{ seq: 1, cmd }] };
    first.send(input);
    first.send(input);
    first.send({ ...input, round: round + 1, commands: [{ seq: 200, cmd }] });
    await first.wait((p) => p.frame.players[0].ack === 1);
    assert.equal(first.frame.players[0].actor.ammo[2], 99);
    for (let i = 1; i < capacity; i++) peers.push(await connect(arena.url));
    await first.wait((p) => p.frame.players.length === capacity);
    assert.equal(first.frame.standings.length, capacity);
    assert.equal(new Set(first.frame.players.map((p) => p.id)).size, capacity);
    if (capacity === 64)
      assert(first.frame.players.some((p) => p.actor.waiting));
    assert.match((await connect(arena.url)).error, /full/i);
    const last = peers.pop();
    last.ws.close();
    if (peers.length)
      await first.wait((p) => p.frame.players.length === capacity - 1);
    const fresh = await connect(arena.url);
    peers.push(fresh);
    assert(fresh.id > last.id);
    assert.equal(
      fresh.frame.players.find((p) => p.id === fresh.id).actor.score,
      0,
    );
    if (capacity === 1) {
      assert(fresh.frame.round > round);
      fresh.active = false;
      await fresh.wait((p) => p.error?.includes("timed out"), 14000);
    }
    console.log("PASS Duel Together protocol, capacity", capacity);
  } finally {
    for (const p of peers) p.ws.close();
    await arena.close();
  }
}

// A travelling lift, an unavailable pickup and an in-flight rocket must all
// belong to the same arena when another participant arrives.
const tmp = await mkdtemp(join(tmpdir(), "duel-lift-"));
const pk3 = join(tmp, "court.pk3");
let arena, rider, late, replacement, timer;
try {
  execFileSync("python3", [
    fileURLToPath(new URL("./wander-together-map.py", import.meta.url)),
    pk3,
    "--rocket",
  ]);
  arena = await server([
    "--mode",
    "duel-together",
    "--arena",
    pk3,
    "--map",
    "maps/lift-court.bsp",
  ]);
  rider = await connect(arena.url);
  await rider.wait((p) => p.frame.players[0].actor.gun === 5);
  let seq = 0,
    forward = 1,
    fire = false;
  timer = setInterval(() => {
    rider.send({
      type: "input",
      round: rider.frame.round,
      commands: Array.from({ length: 6 }, () => ({
        seq: ++seq,
        cmd: {
          forward,
          side: 0,
          jump: false,
          crouch: false,
          fire,
          yaw: 0,
          pitch: fire ? 1.5 : 0,
          weapon: 0,
        },
      })),
    });
  }, 48);
  await rider.wait((p) => p.snapshot.movers[0] > 0.05);
  forward = 0;
  late = await connect(arena.url);
  assert(late.snapshot.movers[0] > 0 && late.snapshot.movers[0] < 1);
  assert(late.frame.items[0] > late.frame.time);
  assert.deepEqual(
    late.frame.standings.map((p) => p.score),
    [0, 0],
  );
  fire = true;
  await late.wait((p) => p.frame.missiles.some((m) => m.owner === rider.id));
  clearInterval(timer);
  rider.ws.close();
  await late.wait(
    (p) => p.frame.players.length === 1 && p.frame.missiles.length === 0,
  );
  replacement = await connect(arena.url);
  assert(replacement.id > late.id && replacement.frame.missiles.length === 0);
  console.log(
    "PASS mid-round mover and pickup state, stable projectile owner, departure cleanup",
  );
} finally {
  clearInterval(timer);
  for (const p of [rider, late, replacement]) p?.ws.close();
  await arena?.close();
  await rm(tmp, { recursive: true, force: true });
}
