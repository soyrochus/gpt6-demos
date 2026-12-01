# Temblor

Temblor is a Rust-based engine for Quake III Arena maps. Both the default browser demo and the native desktop application bundle the OpenArena map *Trial by Error*.

## Platform

Desktop Chromium with pointer lock, Web Audio and WebGPU. The native Linux and macOS window uses captured mouse input, desktop audio and GPU rendering.

## Stack

One Rust simulation and wgpu arena renderer serve the static WebAssembly browser release and the winit desktop application.

## Player

In single-player, the player selects the bundled arena or imports local Quake III Arena archives. **Duel** pairs the player with one bot in a first-to-five match. The arena and both scores must remain legible during movement. **Wander** gives the player the same arena to explore alone and unarmed.

In **Wander Together**, a standalone server hosts one arena and selects its map, capacity and player model. Browser and native players join anonymously and see one another exploring. Doors and lifts continue to move while a player opens the menu. In **Duel Together**, the same server hosts armed human players in a free-for-all to five frags, with shared pickups, individual respawns and a rematch for the whole arena. [Modes and launch commands](README.md#play)
