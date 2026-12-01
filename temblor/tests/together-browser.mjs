// SPDX-License-Identifier: GPL-2.0-or-later
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { launchChrome } from "./chromium.mjs";
import { server } from "./together-server.mjs";

const tmp = await mkdtemp(join(tmpdir(), "wander-court-"));
const pk3 = join(tmp, "court.pk3");
execFileSync("python3", [
  fileURLToPath(new URL("./wander-together-map.py", import.meta.url)),
  pk3,
]);
const delay = Number(process.env.WANDER_DELAY_MS || 0);
const arena = await server([
  "--arena",
  pk3,
  "--map",
  "maps/lift-court.bsp",
  "--max-players",
  "3",
]);
const browsers = [],
  errors = [];
async function visitor() {
  const browser = await launchChrome({ headless: true });
  browsers.push(browser);
  const page = await browser.newPage({ viewport: { width: 800, height: 540 } });
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.addInitScript((ms) => {
    const Native = window.WebSocket;
    class ObservedSocket extends Native {
      set onmessage(handler) {
        super.onmessage = (e) =>
          setTimeout(() => {
            const m = JSON.parse(e.data);
            if (m.type === "joined") window.myId = m.id;
            handler(e);
          }, ms);
      }
      set onclose(handler) {
        super.onclose = (event) => setTimeout(() => handler(event), ms);
      }
      send(text) {
        setTimeout(() => {
          if (this.readyState === 1) super.send(text);
        }, ms);
      }
      constructor(...args) {
        super(...args);
        window.connection = this;
      }
    }
    window.WebSocket = ObservedSocket;
  }, delay);
  await page.goto(arena.url);
  await page.evaluate(async () => {
    const { Engine } = await import("./pkg/temblor.js");
    const proto = Engine.prototype;
    const remote = proto.remote_walkers,
      pose = proto.walker_pose,
      movers = proto.shared_movers;
    proto.remote_walkers = function (json) {
      window.others = JSON.parse(json);
      const watched = window.others[0];
      if (watched && window.trackCut)
        window.trackCut.push([watched.cut, watched.pos[0]]);
      return remote.call(this, json);
    };
    proto.shared_movers = function (values, carry) {
      window.fractions = [...values];
      return movers.call(this, values, carry);
    };
    proto.walker_pose = function () {
      const json = pose.call(this);
      window.walker = JSON.parse(json);
      return json;
    };
  });
  return page;
}
const wait = (p, predicate, arg) =>
  p.waitForFunction(predicate, arg, { timeout: 10000, polling: 20 });
async function enter(p) {
  await p.click("#join");
  try {
    await wait(
      p,
      () => window.walker && document.querySelector("#menu").hidden,
    );
  } catch (e) {
    throw Error("Join failed: " + (await p.locator("#status").textContent()), {
      cause: e,
    });
  }
}
try {
  const a = await visitor();
  await a.route("**/actors.pk3", (route) =>
    route.fulfill({ body: "incomplete" }),
  );
  await a.click("#join");
  await wait(a, () =>
    document.querySelector("#status").textContent.includes("does not match"),
  );
  assert.equal(
    (await (await fetch(arena.url + "/api/arena")).json()).occupancy,
    0,
  );
  await a.unroute("**/actors.pk3");
  await enter(a);
  assert.equal(await a.evaluate(() => others.length), 0);
  const b = await visitor();
  let resumeLoad;
  const loading = new Promise((resolve) => {
    b.route(
      "**/actors.pk3",
      async (route) => {
        await new Promise((resume) => {
          resumeLoad = resume;
          resolve();
        });
        await route.continue();
      },
      { times: 1 },
    );
  });
  const joining = enter(b);
  await loading;
  await a.keyboard.down("w");
  try {
    await wait(a, () => walker.pos[0] > -172);
  } finally {
    await a.keyboard.up("w");
    resumeLoad();
  }
  await joining;
  await wait(a, () => others.length === 1);
  await wait(b, () => others.length === 1);
  // Turn in place, then restore the heading before the crossing.
  await a.evaluate(() =>
    document.dispatchEvent(new MouseEvent("mousemove", { movementX: 40 })),
  );
  await wait(b, () => Math.abs(others[0].yaw) > 0.015);
  await a.evaluate(() =>
    document.dispatchEvent(new MouseEvent("mousemove", { movementX: -40 })),
  );
  await wait(b, () => Math.abs(others[0].yaw) < 0.015);
  await a.keyboard.down("c");
  await wait(b, () => others[0].crouch);
  await a.keyboard.up("c");
  await a.mouse.down();
  await a.keyboard.press("2");
  await a.mouse.up();
  await a.keyboard.press("Space");
  await wait(b, () => others[0].pos[2] > 38);
  await wait(a, () => walker.grounded);
  // Walk from opposite sides, pass through each other, and stop on the lift.
  async function approach(p, dir) {
    await p.keyboard.down("w");
    try {
      await wait(p, (d) => walker.pos[0] * d > 4, dir);
    } finally {
      await p.keyboard.up("w");
    }
  }
  await Promise.all([approach(a, 1), approach(b, -1)]);
  await a.keyboard.press("Escape");
  await wait(a, () => !document.querySelector("#menu").hidden);
  await wait(a, () => fractions[0] > 0.12 && fractions[0] < 0.9);
  const early = await a.evaluate(() => walker.pos[2]);
  const c = await visitor();
  await enter(c);
  const late = await c.evaluate(() => ({
    fraction: fractions[0],
    avatars: others.length,
  }));
  assert(late.fraction > 0 && late.avatars === 2, JSON.stringify(late));
  await wait(a, (z) => walker.pos[2] > z + 6, early);
  await wait(b, () => fractions[0] > 0.95);
  const riders = await Promise.all(
    [a, b].map((p) =>
      p.evaluate(() => ({
        z: walker.pos[2],
        lift: fractions[0],
        remotes: others.map((w) => w.pos[2]),
      })),
    ),
  );
  for (const r of riders) {
    const standing = 24.125 + 48 * r.lift;
    assert(Math.abs(r.z - standing) < 2, JSON.stringify(r));
    assert(Math.abs(r.remotes[0] - standing) < 2, JSON.stringify(r));
  }
  // Approach the door at y=90, then leave the lift and reach the teleport at x=260.
  await b.keyboard.down("d");
  try {
    await wait(b, () => walker.pos[1] > 40);
  } finally {
    await b.keyboard.up("d");
  }
  await wait(c, () => fractions[1] > 0.05);
  await a.click("#join");
  await wait(a, () => document.querySelector("#menu").hidden);
  await b.evaluate(() => {
    window.trackCut = [];
  });
  await a.keyboard.down("w");
  try {
    await wait(a, () => walker.cut > 0);
  } finally {
    await a.keyboard.up("w");
  }
  await wait(b, () => others[0].cut > 0);
  const observed = await b.evaluate(() => trackCut.find(([cut]) => cut > 0));
  assert(observed[1] < -160, JSON.stringify(observed));
  await b.evaluate(() => connection.close());
  await wait(b, () => document.querySelector("#join").textContent === "Rejoin");
  await wait(a, () => others.length === 1);
  const old = await b.evaluate(() => myId);
  await enter(b);
  assert((await b.evaluate(() => myId)) > old);
  await wait(a, () => others.length === 2);
  await browsers.pop().close();
  await wait(a, () => others.length === 1);
  // Exercise the shipped map and the capacity/retry UI with real browser clients.
  const bundled = await server(["--max-players", "1"]);
  try {
    await Promise.all([a, b].map((p) => p.goto(bundled.url)));
    await a.click("#join");
    await wait(a, () => document.querySelector("#menu").hidden);
    await b.click("#join");
    await wait(b, () =>
      document.querySelector("#status").textContent.includes("full"),
    );
    await a.keyboard.press("Escape");
    await a.click("#leave");
    await b.click("#join");
    await wait(b, () => document.querySelector("#menu").hidden);
  } finally {
    await bundled.close();
  }
  assert.deepEqual(errors, []);
  console.log(
    JSON.stringify({
      result: "PASS",
      delayEachWayMs: delay,
      late,
      riders,
      firstRemotePoseAfterTeleport: observed,
    }),
  );
} finally {
  await Promise.all(browsers.map((b) => b.close()));
  await arena.close();
  await rm(tmp, { recursive: true, force: true });
}
