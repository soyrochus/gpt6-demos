# 006 — Single-player Wander

**Status** Implemented in the browser release and native desktop client. Chromium and macOS native walkthroughs are recorded below. A Linux desktop walkthrough remains open.

Choose **Wander** to explore an arena alone and unarmed. The player can walk beneath a jump pad, ride it to another floor, stop to look around, and leave whenever they choose. The session has one human, no bot, no weapons, and no victory condition.

## Entering an arena

Offer **Wander** in the existing browser and desktop lobbies alongside the duel. It opens the bundled *Trial by Error* arena by default and also works with the existing local PK3 map picker. Make the selected mode clear when launching an imported map. A failed or canceled import leaves the previous session available. Returning to the lobby lets the player choose either mode again. [Browser controls and map imports](../README.md) · [Desktop behavior](005-native-desktop-ui.md)

Wander needs one usable player spawn. Accept the deathmatch and player-start entities the engine already understands. Report a map-loading error if none provides a clear starting position. An arena with one clear spawn and no bot navigation data is sufficient for this mode.

## Walking through the map

| Situation | Player experience |
| --- | --- |
| Moving around | Use the existing mouse look, movement, jump, crouch, and sensitivity settings. Preserve stairs, slopes, swimming, and solid-world collision. |
| Using the arena | Doors and lifts respond to the walker. Lifts carry a standing player. Jump pads and teleporters take the player to their destinations. Keep map lighting and ambient audio. |
| Entering a hazard | Lava, slime, and damage triggers are harmless. Falling below the map returns the player to a clear spawn, clears velocity, and resets the camera interpolation at the destination. |
| Looking at the world | Draw the arena without a first-person weapon, crosshair, pickups, or combat HUD. Fire and weapon-selection inputs have no effect. Bot controls and rematch actions belong to the duel. |
| Taking a break | Escape or focus loss releases the mouse and pauses solo time. Resume clears held input. Peek shows the map and the walker's marker and returns to the previous play or pause state. |

## Shared engine work

Use a Wander session containing the loaded world, its traversal mechanisms, and one player body. Reuse the Rust movement step, collision traces, spawn parsing, mover logic, and fixed 8 ms update across both hosts. Separate traversal triggers from damage handling so that disabling damage still leaves jump pads and teleports operational. Initialize only the entities Wander can use. Its simulation must never create a second actor, run bot navigation, grant a weapon, or accumulate combat events. [Movement](../src/movement.rs) · [Current duel and trigger handling](../src/game.rs) · [Session loading](../src/session.rs)

Let the renderer take a viewpoint and the set of visible actors. For solo Wander that set is empty. World geometry, animated materials and mover transforms still render. This also gives [Wander Together](007-multiplayer-wander.md) a place to supply visible walkers later. Spec 006 requires no server or network protocol. [Current actor and weapon drawing](../src/draw.rs)

## Acceptance

1. Enter Wander from both the browser and native desktop lobbies. Walk, look, jump, crouch, use the bundled map's jump pad, pause, inspect Peek, and resume. Verify the route and controls in each client.
2. Exercise a supported door, lift, teleporter, damage volume, and fall recovery using maps or small fixtures that contain them. Check that a lift carries a stationary walker and that teleport and recovery produce a clean camera cut.
3. Import a supported map with one valid spawn and no AAS file. Enter Wander. Try a map with no valid spawn and confirm the error leaves the prior session playable.
4. Run a recorded movement sequence with fire held and weapon keys pressed. Verify one player body, zero bots, pickups, weapons, shots, damage, or score events, and continued exploration. Inspect a frame and the pause menu in each client for combat UI or models.
5. Return to the lobby and start a duel. Exercise level 0 Explore, then a scored duel and rematch. Run the existing movement, duel, and import regression checks. Record automated results separately from browser and desktop playthroughs.

## Verification record

- **Shared engine.** All 21 release-mode Rust workspace tests passed. The Wander fixtures cover a single spawn, absent navigation, weapon inputs, harmless damage volumes, a moving door, a lift carrying a stationary walker, teleport interpolation, and void recovery. The bundled jump-pad test runs in both modes. The existing recorded duel, five-frag finish, and rematch checks passed. [Runtime tests](../tests/runtime.rs)
- **Browser.** Chromium exercised movement, Peek from play and Controls, pause and resume, a one-spawn PK3 without AAS, a rejected zero-spawn replacement, and a return to a level 0 duel. A browser route reached the bundled jump pad. Gameplay and pause captures showed the arena and Wander controls without combat elements. The existing import, Peek/rematch, and scored replay checks also passed. Run `node tests/wander.mjs` from the Temblor directory against the running release. [Browser walkthrough](../tests/wander.mjs)
- **Native desktop.** On macOS, the release executable opened Wander from the lobby. Walking, jumping, crouching, opening and closing Peek, pausing, and returning to the lobby were exercised through the window. The gameplay view was unarmed, Peek showed one **You** marker, and the pause menu identified solo exploration. Jump-pad traversal and local import error recovery were exercised through the shared engine or browser. Linux native gameplay was not exercised during this change.
