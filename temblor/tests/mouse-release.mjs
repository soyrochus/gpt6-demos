// SPDX-License-Identifier: GPL-2.0-or-later
// Serve the local release with ./play and build the release server before running.
import assert from "node:assert/strict";
import { launchChrome } from "./chromium.mjs";
import { server } from "./together-server.mjs";

const browser = await launchChrome({ headless: true });
try {
  for (const mode of ["duel", "wander", "duel-together", "wander-together"]) {
    const shared = mode.endsWith("-together");
    const arena = shared ? await server(["--mode", mode]) : null;
    const page = await browser.newPage();
    try {
      await page.goto(arena?.url ?? process.env.TEMBLOR_URL ?? "http://127.0.0.1:8080");
      if (!shared) await page.selectOption("#mode", mode);
      // Observe the actual commands delivered to the game in both hosts.
      await page.evaluate(async () => {
        const { Engine } = await import("./pkg/temblor.js");
        const tick = Engine.prototype.tick;
        window.inputs = { ticks: 0, shots: 0, movement: 0 };
        Engine.prototype.tick = function (forward, side, dx, dy, buttons, weapon) {
          window.inputs.ticks++;
          if (buttons & 4) window.inputs.shots++;
          if (forward || side) window.inputs.movement++;
          return tick.call(this, forward, side, dx, dy, buttons, weapon);
        };
      });
      const play = shared ? "#join" : "#play";
      const captured = () => page.waitForFunction(() =>
        document.pointerLockElement === document.querySelector("#arena") && document.querySelector("#menu").hidden);
      const released = () => page.waitForFunction(() => !document.pointerLockElement &&
        !document.querySelector("#recapture").hidden && document.querySelector("#menu").hidden);
      await page.click(play);
      await captured();
      await page.keyboard.down("w");
      await page.waitForFunction(() => inputs.movement > 0);
      await page.keyboard.press("r");
      await released();
      // Focus loss after R must leave the arena running and inputs neutral.
      await page.evaluate(() => dispatchEvent(new Event("blur")));
      const before = await page.evaluate(() => ({ ...inputs }));
      await page.keyboard.up("w");
      await page.keyboard.press("p");
      await page.keyboard.press("w");
      await page.waitForFunction(n => inputs.ticks > n + 4, before.ticks);
      assert.equal(await page.evaluate(() => inputs.movement), before.movement);
      await page.mouse.click(100, 100);
      await captured();
      await page.waitForFunction(n => inputs.ticks > n + 10, before.ticks);
      assert.equal(await page.evaluate(() => inputs.shots), before.shots);
      await page.keyboard.down("w");
      await page.waitForFunction(n => inputs.movement > n, before.movement);
      await page.keyboard.up("w");
      await page.keyboard.press("Escape");
      await page.locator("#menu").waitFor();
      await page.click(play);
      await captured();
      await page.keyboard.press("r");
      await released();
      await page.keyboard.press("Escape");
      await page.locator("#menu").waitFor();
      assert(await page.locator("#recapture").isHidden());
      console.log("PASS release, recapture and Escape in", mode);
    } finally {
      await page.close();
      await arena?.close();
    }
  }
} finally {
  await browser.close();
}
