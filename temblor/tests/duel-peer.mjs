// SPDX-License-Identifier: GPL-2.0-or-later
import { setTimeout as sleep } from "node:timers/promises";

// A protocol participant with an idle input stream. Keep only the latest full frame.
export async function connect(url, overrides = {}) {
  const ws = new WebSocket(url.replace("http", "ws") + "/ws");
  const peer = { ws, active: true };
  peer.send = (message) => ws.send(JSON.stringify(message));
  peer.wait = async (predicate, timeout = 5000) => {
    const end = Date.now() + timeout;
    while (Date.now() < end) {
      if (predicate(peer)) return;
      if (peer.error) throw Error(peer.error);
      await sleep(12);
    }
    throw Error("Timed out waiting for a Duel Together update");
  };
  ws.onmessage = ({ data }) => {
    const msg = JSON.parse(data);
    if (msg.type === "hello") {
      peer.selection = msg.selection;
      peer.send({
        type: "join",
        selection: { ...msg.selection, ...overrides },
      });
    } else if (msg.type === "error") peer.error = msg.message;
    else if (msg.snapshot) {
      peer.id ??= msg.id;
      peer.snapshot = msg.snapshot;
      peer.frame = msg.snapshot.duel;
      if (peer.active && msg.type === "state")
        peer.send({ type: "input", round: peer.frame.round, commands: [] });
    }
  };
  await peer.wait((p) => p.frame || p.error);
  return peer;
}
