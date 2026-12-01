# Temblor

Temblor lets you fight a bot, play against other people or explore a Quake III Arena map on foot. The browser and native desktop clients share a Rust simulation and wgpu renderer. Both include OpenArena’s *Trial by Error* and support the four ways to play below. [Canonical source on GitHub](https://github.com/soyrochus/gpt6-demos/tree/main/temblor)

## Choose a mode

**Single-player** gives you a private arena in your browser or native app. You choose the map and play **Duel** or **Wander** from the local lobby. **Server mode** means a standalone process hosts **Wander Together** or **Duel Together**. Each person joins that arena with either client, and browser and native players can see one another.

| Lobby choice | Who is in the arena? | What do you do? | What happens when you press Esc? |
| --- | --- | --- | --- |
| **Duel** · single-player | You and one local bot | Collect weapons, ammunition, health and armor. First to five frags wins. | The match pauses, including the bot. **Resume** continues the same score. |
| **Wander** · single-player | You alone | Explore unarmed. Doors, lifts, jump pads and teleporters work. There are no bots, pickups, or scores. | Your arena pauses. **P** also pauses and opens **Peek** to show your position. |
| **Wander Together** · server | Everyone who joins the same server | Explore as unarmed walkers. See other players move and ride the same lifts. There are no bots, weapons, or rounds. You can start walking as the first player. | Your controls are released. Other players and the world keep moving, including a lift you are standing on. **Leave arena** frees your place. |
| **Duel Together** · server | Everyone who joins, all playing for themselves | Fight with the Duel weapons and shared pickups. The first player to five frags wins. You can move and fire while alone. | Your controls are released. You stay in the round and can take damage or respawn while the menu is open. |

In all four modes, press **R** to release the mouse. You can switch windows while the arena stays active. Click inside the arena to take control again. That click only captures the mouse. **Esc** opens the usual pause or server menu.

**0 · Explore** is a bot level within Duel. The bot still walks around and picks up items, but does not attack. You keep your weapons and can win the match. Choose **Wander** to have the arena to yourself.

## Play

Run these commands from the `temblor/` directory.

| Where you want to play | Browser | Native desktop |
| --- | --- | --- |
| **Local Duel or Wander** | Run `./play`, then open the [local single-player lobby](http://127.0.0.1:8080/). | Run `./play-native` to open the local lobby. |
| **Shared arena on this computer** | Start the [server in your chosen mode](#host-wander-together-or-duel-together), then run `./play-client.sh` in another terminal and click **Join**. | With the same server running, run `./play-native-client.sh` and click **Join**. |
| **Shared arena on someone else’s server** | Open the host’s HTTPS URL directly, or pass it to `./play-client.sh`. | Pass the same URL to `./play-native-client.sh`, or enter it in the native lobby. |

### Local Duel and Wander

In the local lobby, choose **Duel** and click **Play**, or choose **Wander** and click **Wander**. Both start on *Trial by Error*. To use your own map, select the mode first, then open **Load local game files**. During a session, **Esc** opens the pause menu and **Return to lobby** lets you change modes.

Use **WASD** to move, the mouse to look, **Space** to jump and **C** to crouch. In Duel, the primary mouse button fires and the number keys select weapons. In solo Wander, you can use the same movement controls to explore a supported map with a single clear spawn.

![A first-person view from the upper walkway, with a grenade launcher in hand and water below the red arena banner](../images/temblor-atrium.png)

For local browser play, `./play` uses Python 3 to serve the game files. Each browser runs its own arena, even when two people open the same page. Any HTTPS static host can serve `release/`. The [preview gallery](http://localhost:3000/portal/) launched by `./run-all.sh` and the Temblor `bun run dev` command also serve this single-player lobby. The gallery uses base port + 15. If the static demo is already using port 3015, stop it or start the multiplayer server on a different port with `./run-server.sh --bind 127.0.0.1:3016` and pass `http://127.0.0.1:3016/` to either client launcher.

### Host Wander Together or Duel Together

Choose one mode and leave its server running.

```sh
./run-server.sh                       # Wander Together
./run-server.sh --mode duel-together  # Duel Together
```

To join either mode on the same computer, run `./play-client.sh` for the browser or `./play-native-client.sh` for the desktop app. For a remote arena, append its URL to either command. Click **Join**. The server runs without a game window. The default [multiplayer lobby](http://127.0.0.1:3015/) is on the host computer’s loopback address. For other computers, share a reachable URL as described below.

![Two Temblor windows show opposing first-person views, with the other player visible in each.](../images/temblor-multiplayer.png)

*Duel Together on a local network. Each window shows one player’s view of the other across the arena.*

The operator selects one mode, map, player model and capacity at startup. The headless server uses no player slot. To play as the host, join with a client. The default is *Trial by Error* with four places and the Major model for every player. Each client loads the server’s selected assets. Anyone who can reach the server can join without an account. Leaving frees your place. Rejoining gives you a fresh identity and, in Duel Together, a score of zero. Press **Ctrl+C** in the host terminal to close the arena for everyone.

In **Duel Together**, use the primary mouse button to fire, **1–9** to select a weapon, and **Tab** to see everyone's score. Each frag earns one point. A suicide or world death costs one. If every legal start is occupied, the server reserves your place and spawns you when one clears. The winner and final standings remain visible through intermission, even if the winner leaves. Any connected player can click **Rematch** to start a fresh round for everyone.

For a relocatable distribution, run `python3 scripts/package-server.py` on the target platform. Extract the archive from `target/dist/` and keep the executable beside its `release/` directory. Run this command from the extracted directory.

```sh
./temblor-server --mode duel-together --bind 127.0.0.1:3015 --map maps/oa_rpg3dm2.bsp --max-players 4 --model major
```

The packaged host needs only the executable and its files. The operator can select 1–64 places and a map from the installed pack, or supply a self-contained replacement with `--arena /path/to/level.pk3 --map maps/level.bsp`. Major is the installed player model.

**Share a URL.** Keep Temblor on loopback and run Caddy on the same host. For a public hostname, point DNS at that host, allow inbound TCP ports 80 and 443, and run the command below with your hostname. Share the resulting HTTPS URL. Caddy proxies both the browser files and the WebSocket on that origin. [Caddy reverse proxy](https://caddyserver.com/docs/quick-starts/reverse-proxy) · [Automatic HTTPS](https://caddyserver.com/docs/automatic-https)

```sh
caddy reverse-proxy --from arena.example.org --to 127.0.0.1:3015
```

For a private LAN, use a hostname that resolves to the proxy on each client. With the example Caddyfile below, run `caddy run --config Caddyfile`, install Caddy’s local **root certificate** as trusted on each participating machine, and visit `https://temblor.home.arpa`. A certificate already trusted by the participants also works. Remote WebGPU requires a trusted HTTPS origin. [Caddy local HTTPS](https://caddyserver.com/docs/automatic-https#local-https)

```caddyfile
temblor.home.arpa {
    tls internal
    reverse_proxy 127.0.0.1:3015
}
```

## Play on desktop

The native app has a **Local modes** button in the multiplayer lobby and a **Join server** button in the local lobby. If you are already in a shared arena, press **Esc** and choose **Leave arena** to reach **Local modes**.

Use Rust 1.100.0. On Ubuntu, install the native build dependencies with `sudo apt install build-essential pkg-config libgtk-3-dev libssl-dev libasound2-dev libwayland-dev libxkbcommon-dev libx11-dev`. On an Apple Silicon Mac, install the Xcode Command Line Tools with `xcode-select --install`. The first build needs internet access to fetch crates. The executable at `target/release/temblor-desktop` embeds the arena and actor packs for offline Duel and solo Wander from any directory. Linux uses a Vulkan-capable graphics driver on Wayland or X11. macOS uses Metal.

In the local lobby, choose **Duel** and click **Play** for a Standard duel. The movement, weapons, bot levels and Peek controls match the browser version. While the game has the mouse, Escape or switching windows pauses the local match. Press **R** before switching windows to keep it running. **Resume** recaptures it. To play another arena, click **Load local game files**, select the map and its companion PK3s together, choose a map and click **Play selected map**. Canceling the chooser or encountering a load error keeps your previous match available.

The Linux package passed an offline Duel and rematch. On Apple Silicon, the native client played both shared modes with Chromium. The offline macOS package check and verification of both downloads from a single tagged build remain open. [Desktop verification record](evidence/README.md#native-desktop-ui)

### Download a tagged desktop build

Open a successful tagged run in [Temblor desktop builds](https://github.com/soyrochus/gpt6-demos/actions/workflows/temblor.yml). Sign in to GitHub and choose the artifact for **linux-x86_64** or **macos-arm64** in the run summary. Unzip the downloaded artifact to find the `.tar.gz` archive. In the directory containing that archive, run the commands for your platform. Substitute the downloaded release tag for `v1.2.3`.

| Platform | Extract | Launch |
| --- | --- | --- |
| Linux x86-64 | `tar -xzf temblor-v1.2.3-linux-x86_64.tar.gz` | `./temblor-v1.2.3-linux-x86_64/temblor-desktop` |
| macOS Apple Silicon | `tar -xzf temblor-v1.2.3-macos-arm64.tar.gz` | `./temblor-v1.2.3-macos-arm64/temblor-desktop` |

Both archives include the executable and license notices. With a multiplayer-capable build, choose **Join server** in the local lobby or run `./temblor-desktop --server https://arena.example.org/`. The server lobby displays the mode selected by the operator. Linux builds target Ubuntu 24.04 and compatible distributions with GTK 3, ALSA and a Vulkan driver.

## Where to download free PK3 files

A `.pk3` is a ZIP-format archive for game data. A map’s `.bsp` describes its geometry, lighting and item placement. The textures, shaders and sounds it uses can be in the same PK3 or in companion archives.

| Download | What you get | Use with Temblor |
| --- | --- | --- |
| [Trial by Error — arena.pk3](release/arena.pk3?raw=true) | The self-contained 3.7 MiB OpenArena package shipped with Temblor. | Use this file for a first import. It contains the tested map and all its dependencies. |
| [OpenArena 0.8.8 full download](https://sourceforge.net/projects/oarena/files/openarena-0.8.8.zip/download) | The free OpenArena distribution. Extract the outer ZIP and open the `baseoa/` folder to find its PK3s. | For *Trial by Error*, select the map and companion data archives together. Temblor’s bundled version draws from `pak0`, `pak1-maps`, `pak4-textures` and `pak6-misc`. |
| [OpenArena community PK3 directory](https://download.tuxfamily.org/openarena/autodownload/baseoa/) | Individual map downloads, including [Community Mappack Volume 1](https://download.tuxfamily.org/openarena/autodownload/baseoa/z_oacmp-volume1-v3.pk3). | Select a map PK3 together with any OpenArena packs it depends on. Compatibility depends on the map format, available assets and features the map uses. |

### Import a downloaded arena

1. Open the local single-player lobby and choose **Duel** or **Wander**.
2. Click **Load local game files** → **Choose PK3 archives**. For the tested example, select `arena.pk3`. For a split distribution, select all required PK3s in one file selection. Leave each PK3 intact.
3. Choose a level and click **Play selected map** for Duel or **Wander selected map** for solo Wander. The picker lists every `.bsp` under `maps/` across the selected archives. Both frontends read the selected files locally.

If the picker reports **No maps found**, include the PK3 that contains the level. Temblor reads Quake III Arena IBSP version 46. When a selected level fails to load, the dialog reports the reason. You can choose another map from the same list or add companion PK3s if an asset is missing. [Current limitations](current-limitations.md)

## Browser setup and controls

**Ubuntu and “No WebGPU adapter.”** In Chrome, open `chrome://flags/#enable-vulkan`, set **Vulkan** to **Enabled**, and click **Relaunch**. Reopen Temblor and click **Play**. On Ubuntu 26.04.1 with AMD Radeon Vega graphics and Chrome 158, graphics acceleration was already active and enabling Vulkan made the hardware adapter available. If the message persists, check **Use graphics acceleration when available** in `chrome://settings/system` and the WebGPU diagnostics in `chrome://gpu`.

![A blue lightning beam hits Major on the metal walkway in Trial by Error](../images/temblor.png)

In **Duel**, fight one bot to five frags in **Trial by Error**. Move with WASD, aim with the mouse, fire with the primary button, jump with Space and crouch with C. Switch weapons with the number row or wheel, hold Tab for scores and press Escape to pause. In **Controls**, choose **Native** (the default) for the display’s physical resolution, or **Performance** to cap rendering at 1,280 pixels wide. Mouse sensitivity and HUD size are the same at either render resolution. Collect the rocket launcher near the starting corridor and use the pillars for cover. During the round, the defeated player respawns with the starting loadout. Click **Rematch** on the final score.

### Bot level and Peek

In **Duel**, choose **Bot level** beside **Play** or at the top of **Controls**. A fresh visit starts at **3 · Standard**. Change the level on pause to continue the same score on Resume. Rematches and imported maps keep the current selection.

| Level | What to expect |
| --- | --- |
| 0 · Explore | The bot moves and collects items without attacking while you explore or practice. You can still score five frags. |
| 1 · Rookie | Slow reactions and short bursts give you time to find the opponent. |
| 2 · Easy | A faster response, with time to dodge or reach cover. |
| 3 · Standard | The original duel opponent. |
| 4 · Veteran | Leads rockets against a steady strafe, varies its dodge and contests armor and weapons. |
| 5 · Expert | Tracks direction changes more quickly and changes weapons with engagement distance. |

Press **P** during a match to pause and open **Peek**. The orange arrow marks your position and facing. The cyan diamond marks the bot. Drag to orbit the wireframe and scroll to zoom, or use the arrow keys and **+**/**−** while the map has focus. Press **P** again to resume. Opening Peek from **Controls** returns you there when it closes. [Peek screenshot](evidence/peek.png)

| Content | Runtime coverage |
| --- | --- |
| OpenArena `maps/oa_rpg3dm2.bsp` | Real BSP and AAS, four starts, one inline jump pad, shallow and deep water, health, armor, ammunition and spatial ambient speakers. Gauntlet, machinegun, shotgun, grenade launcher, rocket launcher and lightning gun. |
| Character and equipment | OpenArena’s Major uses animated lower, torso and head meshes. All six weapons use textured meshes with authored attachment tags. The bundled actor package loads for local maps as well. |
| Quake III Arena `maps/q3dm1.bsp` | Arena Gate from the demo PK3 has been tested through import, a five-frag match and rematch. The retail edition still awaits verification with an owner's archives. |
| Desktop Chromium / WebGPU | Single-threaded Rust/Wasm with wgpu. See [acceptance evidence](evidence/README.md) for the browser, adapter, frame timing and outstanding observations. |

The renderer retains each image’s source dimensions and builds mip chains down to 1 × 1. A level can use many texture sizes. Each draw binds up to 15 sizes, and all stages and animation frames of an individual material must fit within those slots. Baked lightmaps use a separate array at their original 128 × 128 resolution. Scene limits are 249 source image layers plus the white fallback, 4,096 pixels on either image axis and 192 MiB of RGBA8 material textures including mips. **Map details** lists the source dimensions.

## Local Quake III Arena files

For the demo edition, select its `pak0.pk3` in **Load local game files**, choose any of its four maps, and click **Play selected map**.

Pause and choose **Load local game files**. Select `baseq3/pak0.pk3` and installed patch PK3s together, choose `maps/q3dm1.bsp`, then **Play selected map**. The picker reads bytes locally. The engine mounts the selected packages into a fresh filesystem. Higher numeric patches override earlier ones, then map packages override patches in lexical order. **Map details** in the pause menu lists entities, handling, materials and archive origins. A failed import preserves the previous session. Run `node tests/match.mjs --retail /path/to/baseq3` with the release server running for the automated retail match. The driver writes retail evidence to a private temporary directory. For human verification, complete the route, item, frag, defeat and rematch procedure in [the acceptance notes](evidence/README.md). Keep licensed archives and captures private.

## Build and check

Use Rust 1.100.0, Python 3.11+, the wasm32-unknown-unknown target and wasm-bindgen-cli 0.2.114. For browser tests install Bun and Google Chrome.

```sh
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.114 --locked
./scripts/build.sh
./play
```

`WASM_BINDGEN=/path/to/wasm-bindgen` selects an existing matching CLI. If the system Python predates 3.11, set `PYTHON=python3.14` or another installed 3.11+ interpreter. The build checks every content input in `assets/manifest.json`, packages the static application and records the source URL and checksum for each Rust dependency. Run `cargo test --workspace --locked` to check the workspace. Inspect the map with `cargo run --release --example inspect -- maps/oa_rpg3dm2.bsp assets/arena.pk3` and replay a seeded match with `cargo run --release --example replay`.

With the release server running, use `bun install --frozen-lockfile`, then `npm run test:browser`, `node tests/import.mjs`, `node tests/route.mjs`, `node tests/standard.mjs`, `node tests/peek.mjs`, `node tests/texture-batches.mjs`, `node tests/detail.mjs` and `RENDER_MODE=performance MATCHES=6 node tests/match.mjs`. The detail check uses FFmpeg to encode the combat sequence. Set `BASELINE_URL` to a server running the previous release for paired camera captures. Set `HEADLESS=1` for a headless hardware match. The match driver uses real keyboard and relative mouse input. Set `TEMBLOR_URL` to test another static deployment. Build output hashes are in [release/build.json](release/build.json). Package provenance and source revisions are in [notices/ENGINE.md](notices/ENGINE.md).

Simulation runs in 8 ms steps, with 320 units/s ground speed, gravity 800, friction 6, ground acceleration 10 and air acceleration 1. The host consumes timestamped input at step boundaries, interpolates actor positions and caps accumulated frame debt at 120 ms. Losing focus during captured play clears controls and pauses a local session. Releasing the mouse with **R** keeps the local simulation active. Shared arenas run on the server throughout. Tests exercise the same command interface as the player and bot.

Original project code is GPL-2.0-or-later. For an older release, use the repository revision containing the matching Wasm SHA-256 in `release/build.json`.
