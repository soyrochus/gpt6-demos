// SPDX-License-Identifier: GPL-2.0-or-later
import assert from "node:assert/strict";
import { spawn, execFileSync } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as sleep } from "node:timers/promises";
import { launchChrome } from "./chromium.mjs";
import { server } from "./together-server.mjs";
import { connect } from "./duel-peer.mjs";

const tmp = await mkdtemp(join(tmpdir(), "duel-court-"));
const pk3 = join(tmp, "court.pk3");
execFileSync("python3", [
  fileURLToPath(new URL("./wander-together-map.py", import.meta.url)),
  pk3,
  "--duel",
]);
const arena = await server([
  "--mode",
  "duel-together",
  "--arena",
  pk3,
  "--map",
  "maps/lift-court.bsp",
]);
const delay = Number(process.env.DUEL_DELAY_MS ?? 0),
  peers = [];
let browser, native, page;
try {
  browser = await launchChrome({ headless: true });
  page = await browser.newPage();
  const errors = [];
  page.on("pageerror", (e) => errors.push(String(e)));
  await page.addInitScript((ms) => {
    const Socket = WebSocket;
    window.WebSocket = class extends Socket {
      set onmessage(handler) {
        super.onmessage = (e) => setTimeout(() => handler(e), ms);
      }
      send(text) {
        setTimeout(() => {
          if (this.readyState === 1) super.send(text);
        }, ms);
      }
    };
  }, delay);
  await page.goto(arena.url);
  await page.waitForFunction(
    () => document.querySelector("h1").textContent === "Duel Together",
  );
  await page.click("#join");
  await page.waitForFunction(
    () => !document.querySelector("#combat-hud").hidden,
  );
  await page.waitForFunction(() =>
    document.querySelector("#combat-stats").textContent.includes("Railgun"),
  );
  native = spawn(
    "cargo",
    [
      "test",
      "--locked",
      "-p",
      "temblor-desktop",
      "browser_duel_session",
      "--",
      "--ignored",
      "--nocapture",
    ],
    {
      cwd: new URL("../", import.meta.url),
      env: { ...process.env, TEMBLOR_TEST_SERVER: arena.url },
      stdio: "inherit",
    },
  );
  const result = once(native, "exit");
  const info = async () => (await fetch(arena.url + "/api/arena")).json();
  const end = Date.now() + 60000;
  while ((await info()).occupancy < 2) {
    assert(Date.now() < end, "native join timed out");
    await sleep(100);
  }
  // Keep the second start available for the native player's first respawn.
  await page.mouse.down();
  await page.waitForFunction(() =>
    document
      .querySelector("#combat-feed")
      .textContent.includes("fragged Player 2"),
  );
  await page.mouse.up();
  await sleep(2200);
  for (let i = 0; i < 2; i++) peers.push(await connect(arena.url));
  const observer = peers[0];
  assert(observer.frame.items.some((t) => t > observer.frame.time));
  await observer.wait((p) => p.frame.players.length === 4);
  assert.match((await connect(arena.url)).error, /full/i);
  await page.keyboard.down("Tab");
  await page.waitForFunction(
    () =>
      !document.querySelector("#combat-board").hidden &&
      document.querySelectorAll("#combat-board li").length === 4,
  );
  assert.match(
    await page.locator("#combat-board").innerText(),
    /Player 1 \(you\)/,
  );
  await page.keyboard.up("Tab");
  await page.keyboard.down("c");
  await observer.wait((p) => p.frame.players[0].actor.body.crouch);
  await page.keyboard.up("c");
  await observer.wait((p) => !p.frame.players[0].actor.body.crouch);
  await page.mouse.down();
  await observer.wait((p) => p.frame.winner, 65000);
  await page.mouse.up();
  const { round, winner, standings } = observer.frame;
  assert.equal(winner, 1);
  assert.equal(standings[0].score, 5);
  await page.waitForFunction(() => !document.querySelector("#rematch").hidden);
  assert.match(await page.locator("#status").innerText(), /Player 1 wins/);
  peers.pop().ws.close();
  await observer.wait((p) => p.frame.players.length === 3);
  const late = await connect(arena.url);
  peers.push(late);
  assert.deepEqual(late.frame.standings, standings);
  assert(late.frame.players.at(-1).actor.waiting);
  await page.click("#rematch");
  late.send({ type: "rematch", round });
  await observer.wait((p) => p.frame.round === round + 1);
  late.send({ type: "rematch", round });
  assert(observer.frame.standings.every((p) => p.score === 0));
  assert.equal((await result)[0], 0);
  await page.waitForFunction(() => !document.querySelector("#join").hidden);
  await page.click("#join");
  await page.waitForFunction(() => document.querySelector("#menu").hidden);
  assert.deepEqual(errors, []);
  console.log(
    "PASS mixed Duel Together browser/native round, death, respawn, intermission and rematch; browser delay each way (ms)",
    delay,
  );
} catch (error) {
  console.error(
    "Last browser state",
    await page
      ?.locator("body")
      .innerText()
      .catch(() => ""),
    "Last standings",
    peers[0]?.frame?.standings,
  );
  throw error;
} finally {
  for (const p of peers) p.ws.close();
  native?.kill();
  await browser?.close();
  await arena.close();
  await rm(tmp, { recursive: true, force: true });
}
