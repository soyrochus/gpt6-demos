// SPDX-License-Identifier: GPL-2.0-or-later
// Run from temblor/ after building the release server.
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { launchChrome } from "./chromium.mjs";
import { server } from "./together-server.mjs";

const arena = await server(["--max-players", "2"]);
let browser, native;
try {
  browser = await launchChrome({ headless: true });
  const page = await browser.newPage();
  await page.goto(arena.url);
  await page.evaluate(async () => {
    const { Engine } = await import("./pkg/temblor.js");
    const render = Engine.prototype.remote_walkers;
    Engine.prototype.remote_walkers = function (poses) {
      window.peers = JSON.parse(poses);
      return render.call(this, poses);
    };
  });
  const join = async () => {
    await page.click("#join");
    await page.waitForFunction(() => document.querySelector("#menu").hidden);
  };
  await join();
  native = spawn(
    "cargo",
    [
      "test",
      "--locked",
      "-p",
      "temblor-desktop",
      "browser_shared_session",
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
  const closed = once(native, "exit");
  await page.waitForFunction(() => window.peers?.some((w) => w.crouch), null, {
    timeout: 120000,
  });
  await page.keyboard.press("Escape");
  await page.click("#leave");
  // Wait for this departure to reach the native client in a server snapshot.
  await page.waitForTimeout(250);
  await join();
  await page.keyboard.down("c");
  const [code] = await closed;
  assert.equal(code, 0);
  await page.waitForFunction(() => window.peers?.length === 0);
  console.log(
    "PASS mixed browser/native roster, stance, capacity, departures and fresh rejoin",
  );
} finally {
  native?.kill();
  await browser?.close();
  await arena.close();
}
