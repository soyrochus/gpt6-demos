# Temblor

Temblor is a first-person arena shooter with browser and native desktop versions for Linux and macOS. Play a one-on-one match against a local bot in OpenArena’s *Trial by Error*. Collect weapons, health and armor, and score five frags to win. Both versions run the same Rust simulation and draw the arena with wgpu. The bundled match requires no extra downloads or retail game files.

[Canonical source on GitHub](https://github.com/soyrochus/gpt6-demos/tree/main/temblor)

## Play

Run **`./play`**, open **http://127.0.0.1:8080**, and click **Play** in desktop Chromium with hardware WebGPU. The checked-in release needs only Python 3 to serve it. Any HTTPS static host can serve the contents of `release/`.

From the GPT6 Demos repository root, run `./run-all.sh` and choose **Temblor** in the [preview gallery](http://localhost:3000/portal/). The shared launcher serves the game at base port + 15. To run just that service, use `bun run dev` from this directory and open [localhost:3015](http://localhost:3015/). Set `PORT` to choose another port.

![A first-person view from the upper walkway, with a grenade launcher in hand and water below the red arena banner](../images/temblor-atrium.png)

### Wander alone

In either lobby, choose **Wander** under **Mode**, then click **Wander** to enter *Trial by Error*. For an imported level, choose the mode first, open **Load local game files**, then click **Wander selected map**. A supported map needs one clear player spawn.

Walk with **WASD**, look with the mouse, jump with **Space**, and crouch with **C**. Doors, lifts, jump pads, and teleporters work while you explore alone and unarmed. **P** opens Peek with your position, **Esc** pauses, and **Return to lobby** lets you choose another mode.

### Wander together

From `temblor/`, start the standalone server and leave its terminal open.

```sh
./run-server.sh
```

In a second terminal in `temblor/`, run `./play-client.sh` for the [browser lobby](http://127.0.0.1:3015/) or `./play-native-client.sh` for the native lobby. Click **Join** in either window. Both clients use the same arena, so a native player and a browser player can walk together. To join a remote arena, pass its HTTP or HTTPS URL to either script, for example `./play-native-client.sh https://arena.example.org/`. The web client requires a WebGPU-capable browser. Press **Ctrl+C** in the server terminal to stop hosting.

The default arena has four places in *Trial by Error*. Click **Join** to enter as an unarmed Major. Use **WASD**, the mouse, **Space**, and **C** as in solo Wander. **Esc** releases your controls while the other walkers, doors and lifts keep moving. **Leave arena** frees your place. Anyone with the URL can join, and each visit gets a fresh name.

For a relocatable distribution, run `python3 scripts/package-server.py` on the target platform. Extract the archive from `target/dist/` and keep the executable beside its `release/` directory. Run this command from the extracted directory.

```sh
./temblor-server --bind 127.0.0.1:3015 --map maps/oa_rpg3dm2.bsp --max-players 4 --model major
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

From `temblor/`, run the following command to open the native Wander Together lobby. It initially selects the local server. You can edit the server URL before joining. **Local modes** opens solo Wander and Duel. The original `./play-native` launcher opens the local lobby directly.

```sh
./play-native-client.sh
```

Use Rust 1.100.0. On Ubuntu, install the native build dependencies with `sudo apt install build-essential pkg-config libgtk-3-dev libssl-dev libasound2-dev libwayland-dev libxkbcommon-dev libx11-dev`. On an Apple Silicon Mac, install the Xcode Command Line Tools with `xcode-select --install`. The first build needs internet access to fetch crates. The executable at `target/release/temblor-desktop` embeds the arena and actor packs and runs offline from any directory. Linux uses a Vulkan-capable graphics driver on Wayland or X11. macOS uses Metal.

Click **Play** for a Standard duel. The movement, weapons, bot levels and Peek controls match the browser version. Escape or switching to another window pauses the match and releases the mouse. **Resume** recaptures it. To play another arena, click **Load local game files**, select the map and its companion PK3s together, choose a map and click **Play selected map**. Canceling the chooser or encountering a load error keeps your previous match available.

The Linux package has passed a local match and rematch check. Apple Silicon gameplay and the first pair of tagged downloads still await verification. [Desktop verification record](evidence/README.md#native-desktop-ui)

### Download a tagged desktop build

Open a successful tagged run in [Temblor desktop builds](https://github.com/soyrochus/gpt6-demos/actions/workflows/temblor.yml). Sign in to GitHub and choose the artifact for **linux-x86_64** or **macos-arm64** in the run summary. Unzip the downloaded artifact to find the `.tar.gz` archive. In the directory containing that archive, run the commands for your platform. Substitute the downloaded release tag for `v1.2.3`.

| Platform | Extract | Launch |
| --- | --- | --- |
| Linux x86-64 | `tar -xzf temblor-v1.2.3-linux-x86_64.tar.gz` | `./temblor-v1.2.3-linux-x86_64/temblor-desktop` |
| macOS Apple Silicon | `tar -xzf temblor-v1.2.3-macos-arm64.tar.gz` | `./temblor-v1.2.3-macos-arm64/temblor-desktop` |

Both archives include the executable and license notices. With a build that includes Wander Together, choose it in the lobby or run the executable with `--server https://arena.example.org/`. Linux builds target Ubuntu 24.04 and compatible distributions with GTK 3, ALSA and a Vulkan driver.

## Where to download free PK3 files

A `.pk3` is a ZIP-format archive for game data. A map’s `.bsp` describes its geometry, lighting and item placement. The textures, shaders and sounds it uses can be in the same PK3 or in companion archives.

| Download | What you get | Use with Temblor |
| --- | --- | --- |
| [Trial by Error — arena.pk3](release/arena.pk3?raw=true) | The self-contained 3.7 MiB OpenArena package shipped with Temblor. | Use this file for a first import. It contains the tested map and all its dependencies. |
| [OpenArena 0.8.8 full download](https://sourceforge.net/projects/oarena/files/openarena-0.8.8.zip/download) | The free OpenArena distribution. Extract the outer ZIP and open the `baseoa/` folder to find its PK3s. | For *Trial by Error*, select the map and companion data archives together. Temblor’s bundled version draws from `pak0`, `pak1-maps`, `pak4-textures` and `pak6-misc`. |
| [OpenArena community PK3 directory](https://download.tuxfamily.org/openarena/autodownload/baseoa/) | Individual map downloads, including [Community Mappack Volume 1](https://download.tuxfamily.org/openarena/autodownload/baseoa/z_oacmp-volume1-v3.pk3). | Select a map PK3 together with any OpenArena packs it depends on. Compatibility depends on the map format, available assets and features the map uses. |

### Import a downloaded arena

1. Start Temblor, click **Play**, then press **Escape** to pause.
2. Click **Load local game files** → **Choose PK3 archives**. For the tested example, select `arena.pk3`. For a split distribution, select all required PK3s in one file selection. Leave each PK3 intact.
3. Choose a level and click **Play selected map**. The picker lists every `.bsp` under `maps/` across the selected archives. Both frontends read the selected files locally.

If the picker reports **No maps found**, include the PK3 that contains the level. Temblor reads Quake III Arena IBSP version 46. When a selected level fails to load, the dialog reports the reason. You can choose another map from the same list or add companion PK3s if an asset is missing. [Current limitations](current-limitations.md)

## Browser setup and controls

**Ubuntu and “No WebGPU adapter.”** In Chrome, open `chrome://flags/#enable-vulkan`, set **Vulkan** to **Enabled**, and click **Relaunch**. Reopen Temblor and click **Play**. On Ubuntu 26.04.1 with AMD Radeon Vega graphics and Chrome 158, graphics acceleration was already active and enabling Vulkan made the hardware adapter available. If the message persists, check **Use graphics acceleration when available** in `chrome://settings/system` and the WebGPU diagnostics in `chrome://gpu`.

![A blue lightning beam hits Major on the metal walkway in Trial by Error](../images/temblor.png)

Fight one bot to five frags in **Trial by Error**. Move with WASD, aim with the mouse, fire with the primary button, jump with Space and crouch with C. Switch weapons with the number row or wheel, hold Tab for scores and press Escape to pause. In **Controls**, choose **Native** (the default) for the display’s physical resolution, or **Performance** to cap rendering at 1,280 pixels wide. Mouse sensitivity and HUD size are the same in both modes. Collect the rocket launcher near the starting corridor and use the pillars for cover. Both actors respawn after a frag. Click **Rematch** on the final score.

### Bot level and Peek

Choose **Bot level** beside **Play** or at the top of **Controls**. A fresh visit starts at **3 · Standard**. Change the level on pause to continue the same score on Resume. Rematches and imported maps keep the current selection.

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

`WASM_BINDGEN=/path/to/wasm-bindgen` selects an existing matching CLI. If the system Python predates 3.11, set `PYTHON=python3.14` or another installed 3.11+ interpreter. The build checks every content input in `assets/manifest.json`, packages the static application and records the source URL and checksum for each Rust dependency. Run `cargo test --workspace --locked` to check both crates. Inspect the map with `cargo run --release --example inspect -- maps/oa_rpg3dm2.bsp assets/arena.pk3` and replay a seeded match with `cargo run --release --example replay`.

With the release server running, use `bun install --frozen-lockfile`, then `npm run test:browser`, `node tests/import.mjs`, `node tests/route.mjs`, `node tests/standard.mjs`, `node tests/peek.mjs`, `node tests/texture-batches.mjs`, `node tests/detail.mjs` and `RENDER_MODE=performance MATCHES=6 node tests/match.mjs`. The detail check uses FFmpeg to encode the combat sequence. Set `BASELINE_URL` to a server running the previous release for paired camera captures. Set `HEADLESS=1` for a headless hardware match. The match driver uses real keyboard and relative mouse input. Set `TEMBLOR_URL` to test another static deployment. Build output hashes are in [release/build.json](release/build.json). Package provenance and source revisions are in [notices/ENGINE.md](notices/ENGINE.md).

Simulation runs in 8 ms steps, with 320 units/s ground speed, gravity 800, friction 6, ground acceleration 10 and air acceleration 1. The host consumes timestamped input at step boundaries, interpolates actor positions and caps accumulated frame debt at 120 ms. Focus loss clears controls and freezes simulation time. Tests exercise the same command interface as the player and bot.

Original project code is GPL-2.0-or-later. For an older release, use the repository revision containing the matching Wasm SHA-256 in `release/build.json`.
