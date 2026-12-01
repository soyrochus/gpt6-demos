// SPDX-License-Identifier: GPL-2.0-or-later
import { spawn } from "node:child_process";
import { once } from "node:events";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { createInterface } from "node:readline";

export async function server(args = []) {
  const cwd = await mkdtemp(join(tmpdir(), "wander-server-"));
  const local = (path) => fileURLToPath(new URL(path, import.meta.url));
  const binary =
    process.env.TEMBLOR_SERVER ?? local("../target/release/temblor-server");
  const release = process.env.TEMBLOR_SERVER
    ? []
    : ["--assets", local("../release")];
  const proc = spawn(binary, [...release, "--bind", "127.0.0.1:0", ...args], {
    cwd,
    stdio: ["ignore", "pipe", "pipe"],
  });
  let error = "";
  proc.stderr.on("data", (data) => (error += data));
  const closed = once(proc, "close");
  try {
    const [line] = await Promise.race([
      once(createInterface({ input: proc.stdout }), "line"),
      closed.then(() => {
        throw Error(error || "Server exited at startup");
      }),
    ]);
    return {
      url: line.match(/http:\/\/[^ ]+/)[0],
      async close() {
        proc.kill();
        await closed;
        await rm(cwd, { recursive: true, force: true });
      },
    };
  } catch (e) {
    await rm(cwd, { recursive: true, force: true });
    throw e;
  }
}
