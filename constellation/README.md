# Constellation

Constellation is a native Rust workbench for labeled property multigraphs. Open a graph, edit typed properties, switch between a 2D editor and a perspective 3D view, or query a local Grafeo database. The bundled commerce architecture opens from the Welcome screen.

## Linux build

The [Linux x86_64 archive](dist/constellation-0.1.0-linux-x86_64.tar.gz) contains the native executable, fixtures, documentation and dependency licenses. In the source tree, run:

```sh
cd dist
sha256sum --check SHA256SUMS
tar -xzf constellation-0.1.0-linux-x86_64.tar.gz
./constellation-0.1.0-linux-x86_64/constellation
```

## Run

From the repository root, enter `constellation/`. Install Rust through rustup. The checked-in toolchain selects Rust 1.100.0. Linux builds require a C compiler, linker and pkg-config. On Debian or Ubuntu, install `build-essential pkg-config libxkbcommon-dev libwayland-dev libx11-dev`. Launch from a graphical session with X11 or Wayland, a system font and a working keyboard configuration. Native file browsing uses an XDG desktop portal on Linux. Open and Save use the system file chooser. Each document has its own window, accessible from the Window menu. macOS requires the Xcode command-line tools. Windows requires the MSVC Rust target and Visual Studio C++ Build Tools with a Windows SDK.

```sh
cargo build --release --locked
./target/release/constellation
./target/release/constellation open fixtures/architecture.graphjson
```

The full build includes Grafeo 0.6.3. To build the independent file editor in its own output directory:

```sh
cargo build --release --locked -p constellation-desktop --no-default-features --features software --target-dir target/file-only
./target/file-only/release/constellation open fixtures/mixed.graphml
```

## Command line

```sh
constellation new
constellation open example.grafeo --read-only
constellation open overview.constellation.json --writable
constellation validate fixtures/architecture.graphjson --json
constellation convert fixtures/mixed.graphml mixed.graphjson
constellation convert mixed.graphjson exchange.graphml --graphml-mode extended
```

Existing sources open read-only by default. Choose **Enable editing** beside the filename or pass `--writable` to edit a graph file, a database or the source of a workspace.

Validation and conversion run headlessly. Conversion creates a new file by default. Supply `--force` to replace an existing destination. Extended GraphML preserves canonical values. Portable mode refuses incompatible input before writing. Run `constellation --help` for the installed commands.

## Documentation

- [Demo 01 · Explore Constellation’s own system design](demos/README.md)
- [Using the workbench and walking through the demo](docs/user-guide.md)
- [GraphJSON, plain JSON and GraphML interchange](docs/formats.md)
- [Implementation and database behavior](docs/implementation-notes.md)
- [Acceptance evidence, performance and open release gates](docs/acceptance.md)
- [Interactive workbench mockup](specs/constellation-workbench.html)
- [Implementation specification](specs/001-constellation-implementation-spec.md)

The workspace contains independent core, format, database and desktop crates. The desktop uses Iced 0.14 and Tiny-Skia for native software rendering. The Linux desktop entry and icon are in [packaging](packaging/). Source is distributed under [Apache-2.0](LICENSE). See the [dependency notices](docs/third-party-notices.md).
