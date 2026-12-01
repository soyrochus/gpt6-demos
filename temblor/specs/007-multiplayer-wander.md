# 007 — Wander Together

**Status** Implemented for browser and native desktop clients. The packaged server and three-browser walkthrough, and a mixed macOS native and Chromium session, were verified on one Mac. The two-machine walkthrough remains open. Movement, traversal, and rendering build on [006 — Single-player Wander](006-singleplayer-wander.md).

The operator starts one headless Temblor server and shares its URL. Anyone who can reach it can click **Join** and walk through the same arena. The first visitor can explore immediately. Subsequent visitors see the people already there and can follow them through the map. The arena stays open as people come and go. All walkers are human and unarmed. There are no accounts, passwords, bots, pickups, firing, or rounds.

## Running and joining

The launch command below starts the bundled *Trial by Error* map with four places and assigns the bundled Major model to every player.

```sh
temblor-server --bind 0.0.0.0:3015 --map maps/oa_rpg3dm2.bsp --max-players 4 --model major
```

Package the Rust executable, browser release, matching map and actor assets, and their notices together. It must run on a headless host from outside the source checkout, independently of the demos portal, Bun, and a GPU. The operator selects one installed map, the permitted player count, and the model at startup. Major with its default skin is sufficient for this release. Validate the configuration and assets before accepting joins and identify an invalid selection in the startup error. [Current static host](../scripts/serve.ts) · [Bundled asset manifest](../release/build.json) · [Character loader](../src/models.rs)

Serve the browser client, selected assets, and a same-origin WebSocket endpoint. Document a working HTTPS/WSS launch path for remote browsers, including LAN users. TLS may terminate at a reverse proxy. Browser WebGPU requires a secure context. The acceptance target is a supported desktop browser on another machine using its normal security settings. The native desktop client joins the same HTTP(S) arena through the same protocol and also supports the local modes from the solo spec. [WebGPU browser interface](https://www.w3.org/TR/webgpu/#navigator-gpu)

| When | What the player sees |
| --- | --- |
| Opening the URL | The selected map, current occupancy, and a Join action. Map and appearance are server choices. |
| Joining | Load the matching assets before entering the world. The server assigns a temporary player ID, display name, model, and spawn. Show other walkers as animated third-person characters with empty hands. Keep the local first-person view unobstructed. |
| Walking together | People see one another move, turn, jump, and crouch. Walkers pass through each other, including at a shared spawn or narrow doorway. Each collides with the level and its moving surfaces. |
| Opening the menu | Release the local player's controls and clear held input. Other people, doors, and lifts continue moving. A player standing on a lift still travels with it. |
| Leaving and returning | Leaving or timing out removes the avatar and frees its slot. Rejoining assigns a fresh identity and the current world state. If the server is full, show that state and allow a retry. On connection loss, show a disconnected state and offer Rejoin. |

## Who advances the world

- **Each client moves its own walker.** Run the Spec 006 movement step locally so turning and walking respond immediately. Send sequenced poses containing position, facing, velocity, stance, and grounded state. The server accepts poses only for the sending connection. This design trusts visitors with their own movement and gives them no control over another walker or the map configuration.
- **The server advances doors and lifts.** Run the shared mover simulation on a fixed clock using the latest accepted walker positions. Refactor the current two-actor activation input to handle the active walkers. Publish timestamped mover transforms or equivalent motion state. The browser uses the same mover state for drawing, collision, and carrying its local rider. Apply platform displacement once, including while the player's controls are released. Local jump-pad and teleport effects remain part of the walker's traversal. [Mover implementation](../src/mover.rs) · [Movement and platform interaction](../src/game.rs)
- **Each client draws the other walkers.** Interpolate remote poses between updates. Flag teleports, fall recoveries, and new spawns as discontinuities so avatars appear at their destination without sliding across the map. Reuse Major's orientation and movement animation with an unarmed pose. Omit the weapon attachment. [Character animation](../src/models.rs) · [Actor drawing](../src/draw.rs)

## Joining a running world

On connection, identify the protocol version and the selected map and model assets by content hash. Report an incompatible client or unavailable asset before spawning it. On Join, check capacity atomically and send the assigned identity and a full snapshot containing the server tick, active walkers and current mover state. Start displaying the world from that snapshot. A late arrival must see an already-open door or moving lift in its current position.

For the first release, start with full snapshots at approximately 20 updates per second over WebSocket. Include the current roster so departures are reflected in subsequent snapshots. Ignore stale pose sequence numbers, reject non-finite coordinates, and bound message size, input rate, and pending output per connection. A slow or disconnected visitor must not delay the world clock or other players. No persistent player identity or database is required.

## Acceptance

1. Start the packaged server on a headless host from a clean directory. Open the shared URL on two separate machines. Join from fresh browser sessions without credentials. The first visitor can already walk while the second is loading.
2. Meet at a recognizable landmark. Have each person turn, crouch, jump, and pass through the other in a doorway. Confirm that each sees one unarmed remote avatar, that movement responds locally, and that fire and weapon keys have no effect.
3. On a map or distributable fixture with a door and lift, have one person open the door while another watches. Ride the lift together, release one rider's controls, then have a third person join during travel. Verify the riders, platform surface, and door agree across clients. Repeat with added network delay and record the conditions and any visible correction.
4. Use a teleporter or recover from a fall while someone watches. Verify the remote avatar appears at the destination without interpolating through intervening rooms.
5. Fill the configured places and try another join. Disconnect one visitor abruptly, verify their avatar disappears and their slot becomes available, then rejoin. Confirm that other visitors keep walking throughout and that the returning player sees the current roster and map state.
6. Exercise an incompatible client, a missing selected asset, and a stalled connection. Verify a clear error or disconnect for the affected visitor and continued service for healthy clients. Record protocol checks, packaged launch results, and the two-machine walkthrough separately.

## Verification record

- **Packaged launch.** The Apple Silicon archive ran from a fresh working directory with its adjacent release files. Three independent Chrome 158 processes joined the generated Lift Court map. The bundled *Trial by Error* map also passed a browser join, full-arena response, leave and retry. Both maps used the packaged Major model and browser Wasm.
- **Movement and traversal.** The first walker moved while the second browser's model download was held. The walkers turned, crouched, jumped and crossed in the passage over the lift. The client with its menu open continued riding. A third walker saw both riders and the moving lift on entry, then observed the door opening. The first remote pose after teleport appeared at the destination near x = −230. Closing a browser removed its avatar. Rejoining assigned a new identity.
- **Delay.** The same walkthrough passed over loopback and with 60 ms added to each direction of WebSocket traffic. The third walker joined at 33% and 37% of lift travel respectively. In the delayed run, both local riders and their remote representations were within 0.2 map units of the expected standing height at the sampled instant. The test measures positions supplied to the renderer. Human assessment of motion on a physical LAN remains open.
- **Protocol and transport.** The protocol checks covered startup with invalid map, model, capacity or missing pack, selection mismatches, capacity enforcement, stale poses, pose ownership, input bounds, the 10-second silent-peer timeout and slot reuse. The browser rejected a corrupted model download before occupying a slot. A separate local TLS check verified HTTPS delivery and two WSS joins through Apache using a test CA trusted by the clients. The Rust workspace passed all 21 tests.
- **Native and browser together.** The macOS native window and Chromium joined Lift Court through the same server. The native window showed both places occupied and rendered the browser player as an unarmed remote avatar. The repeatable mixed-client check runs the native transport against a real Chromium session. It verifies a full-arena rejection, stance updates in both directions, leave, roster removal, and a fresh identity on rejoin. A Rust presentation test covers interpolation, teleport cuts and immediate departures.
- **Two-machine walkthrough.** Still pending with two physical machines using a trusted shared HTTPS URL and normal browser security settings. [Remote and LAN setup](../README.md#host-wander-together-or-duel-together)

To repeat the packaged checks from `temblor/`, extract the archive, set `TEMBLOR_SERVER` to the absolute path of its executable, and run the commands below. The browser checks use the repository's Playwright dependency, desktop Chrome and Python 3 to generate the fixture.

```sh
node tests/together-protocol.mjs
node tests/together-browser.mjs
node tests/together-native.mjs
WANDER_DELAY_MS=60 node tests/together-browser.mjs
```
