# 008 — Duel Together

**Status** Implemented for the standalone server, browser and native desktop clients. Builds on the existing local Duel rules and the standalone server, browser client and native client from [007 — Wander Together](007-multiplayer-wander.md).

Use **Duel Together** in the browser and native lobbies, on the scoreboard and in the operator documentation. In local **Duel**, one human plays a bot. In **Duel Together**, every participant is human and everyone plays in the same round. With four people connected, each has three opponents. Each player keeps an individual score. The first to five frags wins.

## Hosting and joining

The operator starts one arena in one mode. Add `--mode duel-together` to the existing server command. Starting the server without a mode continues to host Wander Together. From `temblor/`, this command starts Duel Together with the default capacity.

```sh
./run-server.sh --mode duel-together
```

Use the existing `--max-players` setting exactly as it works today. It defaults to **4** and accepts **1 through 64**, inclusive. This is the total number of human places in the arena. There is no two-player ceiling, pairing queue, reserved host player or bot filling a vacancy. A one-place configuration is valid. The headless server itself consumes no place. Reuse the current bind address, map, PK3, model and HTTPS/WSS deployment options. [Server configuration](../server/src/assets.rs)

Players open the server URL, run `./play-client.sh`, or run `./play-native-client.sh`. Both scripts accept the same remote server URL. The lobby shows **Duel Together**, map, occupancy, capacity and **Join**. The client loads the server-selected arena and armed player assets before admission. Joining is anonymous. A successful join assigns a temporary ID and display name. A full arena reports its capacity and offers retry. [Existing launchers and hosting guide](../README.md#play)

## Playing a round

| Situation | Required behavior |
| --- | --- |
| First player joins | Spawn immediately with the local Duel starting loadout. The player can move, collect items and fire while alone. A later arrival joins the same round with zero frags. |
| Several opponents are present | Every living opponent can be hit. Use the existing weapon, ammunition, armor, health, pickup and hazard rules. A pickup is available once to the whole arena and returns on its shared timer. Doors, lifts, jump pads and teleporters work for all players. |
| A player dies | Award one frag to the killer for eliminating another player. Apply the local Duel one-point penalty for a suicide or world death. Record each death once. Respawn only the dead player after the existing delay, with the starting loadout and their round score. |
| A player opens the menu or loses focus | Release the controls and clear held movement and fire. The player stays in the arena and can take damage. The server clock, opponents and respawn timers continue. |
| A player leaves, times out or rejoins | Free the place and remove the player from the live roster. Cancel their outstanding projectiles on departure. Other players keep their scores. A returning connection receives a fresh identity and starts at zero. |
| Someone reaches five frags | End scoring immediately and show every client the same winner and final standings. Resolve same-tick outcomes in a stable server order. Preserve the final standings if the winner leaves. |
| A new round starts | During intermission, any connected player may press **Rematch**. The first valid request starts one new round for everyone still connected. Reset scores, loadouts, positions, pickups, projectiles and movers. A late join during intermission sees the result and enters play on rematch. An empty server resets for the next arrival. |

Use the selected map’s legal player starts for joins and respawns. Check live players and moving geometry before placing a body. Maps with fewer starts than configured places must still admit players up to capacity. If all starts are occupied, keep the admitted player waiting for a clear spawn, include them in occupancy and retry automatically. A spawn must never overwrite another player or put two solid bodies in the same spot.

## Engine and network contract

1. **Run combat on the server.** Reuse the Rust Duel simulation on the existing 8 ms clock. Each connection sends sequenced movement, view, jump, crouch, weapon-selection and fire inputs for its assigned player. The server determines positions, legal shots, hits, damage, pickups, deaths, scores and the winner. Apply a fire press at most once and enforce the existing firing cadence for held fire. Consume input against the server clock so sending more messages cannot grant extra movement or shots. Ignore stale or duplicate input. Clear stale held controls if input stops.
2. **Generalize the two-actor rules.** Current local Duel code calls the bot each tick, finds an opponent with `1 - i`, and reports two fixed scores. Drive each server actor from its connection. Movement and shot traces must consider all eligible bodies and world geometry. Hitscan selects the first obstruction, and splash can affect multiple players. Use stable player IDs for damage attribution, projectiles, scores and presentation across joins, deaths and departures. Duel Together requires no bot initialization, navigation generation or AAS file. [Game rules](../src/game.rs) · [Collision traces](../src/collision.rs)
3. **Identify the mode before joining.** Include the mode in arena discovery and the versioned handshake alongside the map, model and asset hashes. Reject incompatible clients before spawning them. Keep the existing atomic capacity check, disconnect handling, input limits and bounded outbound updates. Duel Together accepts player inputs. Wander Together retains its walker-pose protocol. [Room and connection handling](../server/src/main.rs)
4. **Send a coherent view of the round.** The join snapshot includes the round ID and phase, assigned player, roster, scores, life and spawn state, equipped weapons, local inventory, active projectiles, pickup timers and mover state. Continue with updates at the existing roughly 20 Hz snapshot rate. Include the last processed input sequence for the receiving player. Use round and event IDs so a delayed shot, frag or rematch request cannot replay in a later round.
5. **Present the same match in both clients.** Predict local movement and reconcile it to acknowledged server state. Interpolate remote movement and snap across teleports and respawns. Show the local first-person weapon and HUD, each remote player’s equipped weapon, a kill feed with player names, and a scoreboard containing every participant. The scoreboard identifies the local player and remains usable at the configured maximum. Both clients expose the same Join, Resume, Leave, Rejoin and Rematch actions. Bot difficulty belongs to local Duel. [Browser client](../web/together.js) · [Native client](../desktop/src/together.rs)

When shipping the feature, update the mode guide and launcher examples to show how to start a local **Duel**, host **Duel Together** and join the shared match from either client.

## Acceptance

1. Start the packaged server with `--mode duel-together` and no capacity override. Join with four anonymous players, including browser and native clients. Verify all four see **Duel Together**, three opponents and the same scores. A fifth join reports full. Repeat the capacity check with limits of 1 and 64 using protocol clients for the high-count run. Confirm the lone player can play and a departure frees exactly one place.
2. Put three humans in one fight. Shoot an opponent other than the first one in the roster. Verify cover blocks a shot, splash can damage two opponents, a contested pickup has one recipient, and all clients agree on kills, suicide penalties and respawns. Exercise joins on a map with fewer starts than places.
3. Join mid-round while an item is unavailable and a mover is travelling. Verify the newcomer sees the current scores, items and mover position. Open one player’s menu, then disconnect a player with a projectile in flight. Confirm the other clients continue playing and a new connection never inherits the departed player’s score or projectile.
4. Reach five frags. Verify one winner and identical standings on both clients. Join during intermission, issue simultaneous rematch requests and replay a request from the old round. Verify exactly one fresh round starts and everyone receives the reset state.
5. Repeat a mixed browser/native session with added latency. Check responsive local movement, reconciliation after a respawn, and consistent damage and score. Exercise duplicate input, a stale round ID, an incompatible handshake and a stalled peer. Record protocol/load results separately from rendered-client walkthroughs.
6. Run the existing local Duel bot and rematch checks, solo Wander checks, and browser/native Wander Together checks. Verify that starting the server without `--mode duel-together` still opens the unarmed Wander Together lobby.

## Verification

- **Packaged server.** Run `node tests/duel-protocol.mjs` with `TEMBLOR_SERVER` set to the extracted server executable. The Apple Silicon package passed the 1-, 4- and 64-place checks, overflow, reconnect, incompatible handshake, duplicate input, stale round and stalled-peer timeout. A late joiner saw a moving lift and a previously collected pickup. Disconnecting the shooter removed their in-flight rocket. The 64-place run used protocol clients.
- **Combat and reconciliation.** `cargo test --locked --workspace` covers three-player hitscan, cover, splash, pickup contention, suicide, blocked respawns, acknowledged movement and a winning player leaving before rematch. The round tests check stable identities and reject rematches from a previous round.
- **Mixed clients.** `node tests/duel-mixed.mjs` exercises a rendered Chromium client, the native transport and simulation, and two protocol participants. Both clients observed five frags and the same winner. The native participant died and respawned. A late arrival received the frozen standings and simultaneous rematch requests produced one new round. The test also passed with `DUEL_DELAY_MS=80`, which delays the browser's incoming and outgoing messages by 80 ms each.
- **Rendered desktop walkthrough.** Chromium and the macOS desktop executable shared the packaged arena on one Mac with two additional protocol participants and 80 ms of browser delay each way. The native window showed its first-person weapon, health, ammunition, identity and score. At intermission it displayed the same winner and four final scores as Chromium. The next round showed zero scores and the replacement participant.
- **Existing modes.** The local Duel browser run completed a player win, a bot win and a rematch. Solo Wander, the default Wander Together protocol, the three-browser traversal test and the mixed native/browser Wander session passed.
