# 006 — Single-player Wander

**Status** Proposed. This mode can ship independently in the browser and native desktop clients.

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
