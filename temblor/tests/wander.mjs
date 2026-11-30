// SPDX-License-Identifier: GPL-2.0-or-later
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { launchChrome } from "./chromium.mjs";

const dir = await mkdtemp(join(tmpdir(), "temblor-wander-"));
const browser = await launchChrome({ headless: true });
try {
  // Preserve the BSP lump lengths and all map art while varying the spawn count.
  execFileSync("python3", ["-c", `
import pathlib, sys, zipfile
with zipfile.ZipFile("assets/arena.pk3") as source:
    for count in (0, 1):
        with zipfile.ZipFile(pathlib.Path(sys.argv[1]) / f"spawn-{count}.pk3", "w") as dest:
            for name in source.namelist():
                if name.endswith(".aas"):
                    continue
                data = source.read(name)
                if name.endswith(".bsp"):
                    old = b"info_player_deathmatch"
                    data = data.replace(old, b"x" * len(old), data.count(old) - count)
                dest.writestr(name, data)
`, dir]);
  const page = await browser.newPage({ viewport: { width: 1280, height: 720 } });
  const errors = [], requests = [];
  page.on("pageerror", e => errors.push(String(e)));
  page.on("request", r => requests.push(r.url()));
  await page.goto(process.env.TEMBLOR_URL || "http://127.0.0.1:8080");
  const active = () => page.waitForFunction(() => temblorReport.active);
  const state = () => page.evaluate(() => temblorReport.state);
  const pause = async () => {
    await page.keyboard.press("Escape");
    await page.waitForFunction(() => !temblorReport.active);
  };
  await page.selectOption("#mode", "wander");
  await page.click("#play");
  await active();
  assert.equal((await state()).mode, "wander");
  assert.equal(await page.locator("#hud").isVisible(), false);
  assert.equal(await page.evaluate(async () => (await import("./host.js")).inspectItems().length), 0);
  const start = (await state()).pos;
  await page.mouse.down();
  await page.keyboard.press("5");
  await page.mouse.wheel(0, 90);
  await page.keyboard.down("w");
  await page.keyboard.press("Space");
  await page.keyboard.down("c");
  await page.waitForFunction(p => Math.hypot(...temblorReport.state.pos.map((x,i) => x-p[i])) > 15, start);
  await page.keyboard.up("c");
  await page.keyboard.up("w");
  await page.mouse.up();
  await page.keyboard.press("p");
  await page.locator("#peek[open]").waitFor();
  assert.equal(await page.locator("#peekYou i").isVisible(), true);
  assert.equal(await page.locator("#peekBot i").isVisible(), false);
  const frozen = await state();
  await page.waitForTimeout(100);
  assert.deepEqual(await state(), frozen);
  await page.keyboard.press("p");
  await active();
  await pause();
  await page.click("#help");
  assert.equal(await page.locator("#controlsLevel").isVisible(), false);
  await page.click("#peekButton");
  await page.click("#closePeek");
  assert.equal(await page.locator("#controls").isVisible(), true);
  await page.click("#controls .close");
  await page.click("#import");
  await page.locator("#archives").setInputFiles(join(dir, "spawn-1.pk3"));
  await page.getByRole("button", { name: "Wander selected map" }).click();
  await active();
  assert.equal(await page.evaluate(() => temblorReport.info.archive), "spawn-1.pk3");
  await pause();
  await page.click("#import");
  await page.locator("#archives").setInputFiles(join(dir, "spawn-0.pk3"));
  await page.click("#enter");
  await page.waitForFunction(() => document.querySelector("#importStatus").textContent.includes("one clear player spawn"));
  await page.click("#files .close");
  await page.click("#play");
  await active();
  assert.equal(await page.evaluate(() => temblorReport.info.archive), "spawn-1.pk3");
  assert(!requests.some(url => url.endsWith("/actors.pk3")));
  await pause();
  await page.click("#leave");
  await page.selectOption("#mode", "duel");
  await page.selectOption("#lobbyLevel", "0");
  await page.click("#play");
  await active();
  assert.equal((await state()).botLevel, 0);
  assert(await page.locator("#hud").isVisible());
  assert.deepEqual(errors, []);
  console.log("PASS solo Wander, movement, unarmed inputs, both Peek paths, one-spawn import, failed import recovery, and return to Explore duel");
} finally {
  await browser.close();
  await rm(dir, { recursive: true, force: true });
}
