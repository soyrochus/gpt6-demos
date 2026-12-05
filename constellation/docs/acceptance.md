# Acceptance evidence

Linux x86_64 was tested on 4 December 2026 with Rust 1.100.0, Iced 0.14.0, Tiny-Skia and embedded Grafeo 0.6.3. The native X11 window displayed the architecture graph in 2D and perspective 3D and showed PageRank and component results. The packaged binary, the file-only binary and the headless commands were exercised separately. The table distinguishes programmatic coverage from hands-on verification.

## Repeat the checks

Run these commands from `constellation/`.

```sh
cargo build --workspace --locked
cargo test --workspace --locked
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --locked -p constellation-desktop --no-default-features --features software
cargo build --release --workspace --locked
cargo tree -p constellation-desktop -e normal,build --locked
cargo tree -p constellation-desktop --no-default-features --features software -e normal,build --locked
```

| Specification | Evidence and extent of verification |
|---|---|
| C01–C02 · Build and dependencies | Full Linux release and software-only file build. The active dependency graphs have 320 and 277 packages respectively. Both contain Tiny-Skia. WGPU and GTK are absent, and the file-only graph excludes Grafeo. Native Windows and macOS results are outstanding. The build matrix lives inside the requested subtree. GitHub Actions only discovers workflow files at the repository root, so this scoped copy does not run automatically in the monorepo. |
| C03–C06 · Model and JSON | Interchange tests exercise duplicate keys and IDs, topology, invalid tags, overflow, Unicode, deeply nested inputs, plain-ID collisions and round trips. Bitwise float checks include negative zero. The plain importer requires a separate save destination. |
| C07–C10 · GraphML | Ordinary keys and defaults, forward references, missing IDs, mixed direction, loops, extended typed round trips, structural rejection and portable export refusal are exercised in `interchange.rs`. A separate XML parser checks the portable fixture during release verification. |
| C11 · File writes | Tests inject an error after a partial temporary write and verify the original bytes and directory contents. Also covered are no-clobber creation, external edits and explicit forced conversion. Windows replacement behavior needs a native run. |
| C12–C13 · Transactions and history | Failed batches leave the source intact. Tests exercise cascade delete and restore, appending, dirty checkpoints and incident-index agreement across 120 deterministic edit/undo sequences. |
| C14–C15 · Editing and scope | Controller tests add a node and edge, edit a typed property, undo/redo, cancel deletion and check filtered endpoint closure. Native integration rechecks authoritative incident edge IDs inside the deleting transaction. |
| C16–C18 · Perspectives | Linux GUI smoke covered both graph views. Controller and geometry tests check cursor anchoring, signed drag and pin, empty fit, noncoplanar rotation, near-plane crossing and extreme aspect ratio. A saved workspace restores the independent camera and selected perspective. Full input-device, accessibility and platform coverage remains open. |
| C19–C21 · Layout and analysis | Tests exercise deterministic pinned layout, cancellation, coincident/disconnected points, known path IDs and cost, components, rank normalization, closure and stale worker output. Visible analysis states its scope. Whole-graph metrics require a bounded complete snapshot. |
| C22 · Workspace | Controller tests save and restore a workspace and detect a replaced source. Native database binding uses the v3 file identity and an explicit ID-rebind prompt. Query history is inert when a workspace opens. |
| C23–C24 · Persistence | Integration tests create/reopen an actual v3 database, reject an incompatible writable header and exercise real read-only enforcement. A subprocess commits, exits without Rust destructors, and leaves WAL files. A separate process opens it read-only, checks the committed node, attempts a forbidden write, closes, and compares database and sidecar bytes. |
| C25–C27 · Native edits and conversion | Tests include invalid-second-operation rollback, checked cascades, stable native IDs, import mappings, persisted label/property changes and preflight rejection. Unrepresentable values are retained in the source. |
| C28–C29 · Queries | Native GQL and Cypher tests bind parameters, return scalar and path values, export an exact i64 query cell and refresh the projection. Plain entity-shaped maps in untyped columns remain table-only because the engine supplies insufficient identity information. |
| C30 · Background work | Open, graph writes, layouts, metrics, imports, queries and native edit transactions run on workers. Results carry session or generation checks where concurrent changes are possible. A failure to refresh after a commit requires an explicit refresh. A controller test injects a postcommit snapshot failure, verifies that editing is blocked, refreshes the projection, and discards a late completion from an old session. Concurrent external engine writers and native UI timing interleavings need further coverage. |
| C31 · CLI | A separate process runs validate and convert with display variables removed. Tests check JSON diagnostics, exit codes, no-clobber, incompatible portable conversion and forced replacement. |
| C32 · Demonstration | `commerce_demo_through_workers_and_native_database` drives the Iced controller and awaits real worker results through file save/reopen, workspace, GraphML exchange, Grafeo import, both query dialects, graph extraction and persisted edits. Complementary controller tests exercise node/edge creation, history and cancellation. The native GUI smoke was narrower than the complete manual walkthrough. |
| C33 · Document windows and file dialogs | On 5 December 2026, an X11 session with the GTK desktop portal exercised opening a second document, cancelling native Open and Save As panels, requesting focus through Window, and closing windows independently. Controller tests also exercise cancellation on a dirty document and its undo history. The Apple Silicon target passed a Rust cross-check. Native macOS menu and panel behavior awaits a macOS run. |

Primary evidence lives in [interchange tests](../crates/constellation-formats/tests/interchange.rs), [controller tests](../crates/constellation-desktop/src/app/tests.rs), [CLI tests](../crates/constellation-desktop/tests/cli.rs), [engine integration tests](../crates/constellation-grafeo/tests/persistence.rs) and the [WAL subprocess test](../crates/constellation-grafeo/src/lib.rs).

## Performance

Debian 13 cloud desktop, AMD EPYC 9V74, five visible logical CPUs, four-CPU cgroup quota and 32 GiB memory limit. The benchmark requested a 1440 × 900 logical window on the shared X11 display. Values include native event and redraw scheduling. This shared display differs from the specification's dedicated physical desktop baseline. The deterministic inputs have approximately four relationships per node.

| Visible nodes / edges | 2D pan p50 / p95 | 3D orbit p50 / p95 | Target p95 |
|---:|---:|---:|---:|
| 500 / 2,000 | 18.24 / 24.56 ms | 29.07 / 194.29 ms | 33 ms |
| 1,000 / 4,000 | 24.51 / 28.59 ms | 35.19 / 41.66 ms | 50 ms |
| 5,000 / 20,000 | 35.16 / 39.68 ms | 49.82 / 66.72 ms | 100 ms |

Each cell uses 300 redraw intervals after ten warm-up intervals. The 500-node orbit missed the 33 ms target in this run. An earlier run returned 36.89 ms at 500 nodes and 55.19 ms at 1,000 nodes, so the 1,000-node orbit also exceeded its target in one run. At 20,000 edges the renderer draws one in four ordinary relationships, plus selected and path edges. Data and analyses retain all 20,000. Earlier drawing of all edges took 109.33 ms p95 in 2D and 138.22 ms p95 in 3D at this size.

The 300-iteration spatial layout worker took 0.168 s at 500/2,000 and 0.507 s at 1,000/4,000. A fresh read-only Grafeo handle opened a warm local 20,000/80,000 database and obtained its sample in 0.113 s, returning 200 nodes and 38 relationships with included endpoints. Idle mode subscribes to window and input events. Continuous redraw is enabled explicitly by benchmark mode.

```sh
python3 fixtures/generated/generate.py 1000 4000 target/1000.graphjson
target/release/constellation bench-view target/1000.graphjson
target/release/constellation bench-view target/1000.graphjson --spatial
target/release/constellation bench-startup
target/release/constellation bench-startup target/1000.graphjson
cargo run --release --locked -p constellation-core --example layout_bench
python3 fixtures/generated/generate.py 20000 80000 target/20000.graphjson
cargo run --release --locked -p constellation-grafeo --example open_bench -- target/20000.graphjson
```

Fresh-process startup to the second native frame took 0.134 s on Welcome and 0.203 s with all 1,000 nodes and 4,000 edges visible. RSS at those frames was 17.2 and 36.1 MiB. The file-only build took 0.179 and 0.227 s, with 16.6 and 34.8 MiB RSS. Each startup measurement is one launch with the OS disk cache available. Frame intervals come from the release renderer before a final change to path highlighting and metrics JSON export. Cold filesystem caches, a dedicated compositor, prolonged idle memory and native macOS/Windows measurements remain unverified. The full cross-platform release gate remains open.

## Interactive repaint performance

On 5 December 2026 the release comparison used the [18-node, 18-relationship walkthrough](../demos/jsongraph/01-constellation/00-start-here.graphjson) on Ubuntu 26.04.1 x86_64, AMD Ryzen 9 5900HX, 16 logical CPUs and 30.3 GiB RAM. Both binaries used the Tiny-Skia software renderer. The baseline was the Linux archive at `dc3b5b2`, with executable SHA-256 `0a3e79cca242d1b75d28574c36af3f5eec10a1bd5a64fab3532b9869e04aa6f1`. The optimized executable built with Rust 1.100.0 has SHA-256 `6189e8731d5c6c2ae842366deb2e5dd2beb8560fa9b70e5c910f1b73135767a4`. The [sidebar follow-up](#explorer-and-inspector-responsiveness) identifies the subsequent Linux release.

### Isolated X11 display

`bench-view` ran at its default 1440 × 900 logical pixels, on a private 1600 × 1000 Xvfb screen at 100% scale. Each trial starts a fresh process at the default camera, allows ten warm-up intervals and measures the next 300 native redraw intervals with labels enabled. Each mode runs the baseline and optimized executables consecutively. All table entries below are milliseconds.

| Walkthrough trial | Baseline pan p50 / p95 | Optimized pan p50 / p95 | Baseline orbit p50 / p95 | Optimized orbit p50 / p95 |
|---|---:|---:|---:|---:|
| 1 | 61.55 / 80.09 | 17.37 / 17.83 | 89.83 / 136.09 | 17.64 / 18.40 |
| 2 | 62.06 / 80.88 | 17.20 / 17.59 | 88.83 / 132.26 | 17.40 / 17.93 |
| 3 | 61.42 / 80.71 | 17.27 / 17.84 | 90.04 / 133.01 | 17.27 / 17.89 |

Both camera modes met the walkthrough targets of 20 ms p50 and 33 ms p95 in all three trials.

The input benchmark uses a 1280 × 820 workbench with Explorer and Inspector open. It times native input dispatch until the expected pixels appear, after calibrating the two target states. For node selections it matches the inspector caption for the chosen node. For disjoint edits it types in Explorer and waits for the status counts across the window. For local edits it types into a filter that already has zero matches.

| Interaction | Samples | Baseline p50 / p95 | Optimized p50 / p95 |
|---|---:|---:|---:|
| Click to newly selected node in Inspector | 50 | 89.26 / 223.48 | 22.04 / 22.95 |
| Filter edit to updated status counts | 30 | 36.58 / 51.68 | 19.69 / 24.03 |
| Local text edit | 30 | 13.48 / 15.49 | 15.44 / 16.45 |

Selection met the 25 ms p50 and 50 ms p95 targets. The isolated text edit cost 1.96 ms more at p50 and 0.96 ms more at p95. During development the unmasked quad fast path left different antialiased pixels after a partial repaint. Using a consistent mask fixed those pixels. Caching the static header emblem reduced the local-edit p50 from 17.32 ms to 15.44 ms with that fix in place.

The deterministic larger graphs use the same camera benchmark, one paired run per size. At 5,000 nodes Constellation uses its existing dense-scene edge sampling. The p95 target is from specification 001 §21.1.

| Nodes / relationships | Baseline pan p50 / p95 | Optimized pan p50 / p95 | Baseline orbit p50 / p95 | Optimized orbit p50 / p95 | Target p95 |
|---|---:|---:|---:|---:|---:|
| 500 / 2,000 | 23.90 / 25.33 | 23.07 / 23.55 | 191.03 / 581.40 | 26.59 / 28.46 | 33 |
| 1,000 / 4,000 | 28.36 / 29.68 | 27.76 / 28.23 | 198.47 / 303.38 | 33.29 / 63.91 | 50 |
| 5,000 / 20,000 | 35.12 / 36.86 | 34.97 / 36.96 | 259.61 / 367.05 | 39.81 / 41.93 | 100 |

The first 1,000-node orbit exceeded its 50 ms p95 target. A separate run of the same optimized executable on an otherwise idle Xvfb display measured 31.51 / 32.83 ms. Both runs are retained because the slower tail was observed once. The 500- and 5,000-node runs met their respective p95 targets in both modes.

### Wayland and platform coverage

On a private GNOME Shell / Mutter 50.1 Wayland compositor with a virtual 1920 × 1080, 60 Hz monitor at 100% scale, the optimized walkthrough measured 18.02 / 19.24 ms for pan and 18.33 / 19.23 ms for orbit. Each mode used the same 1440 × 900 benchmark window and 300 redraw intervals. The physical GNOME session was locked and supplied no comparable frame series. Apple Silicon passed `cargo check --locked --target aarch64-apple-darwin -p constellation-desktop`. Interactive macOS and Windows results remain open.

### Correctness and reproduction

The [native regression test](../crates/constellation-desktop/tests/repaint_x11.rs) samples the presented X11 window after an interaction. A resize and restore forces a fresh full repaint of the same state. The test compares every RGB pixel and checks that the interaction actually changed the expected part of the window. It passed for selection, deselection, pan, orbit, menu dismissal, Explorer collapse, resize, and orbit after a live change from 100% to 125% scale. Updating a second document window also preserved the first window’s pixels. An idle process with the walkthrough open accrued zero CPU ticks over four seconds at 100 ticks per second. The [damage-region unit tests](../vendor/iced_tiny_skia/src/window/compositor/repaint_tests.rs) cover empty and clipped damage and the single-region bound on each changed frame.

The extracted Linux package validated all 18 nodes and 18 edges and passed all three native acceptance tests. The package repeat measured 22.09 / 23.44 ms for selection, 20.10 / 23.71 ms for a filter change across the window, and 16.00 / 17.60 ms for a local text edit. Its executable matched the benchmark binary byte for byte, and its bundled renderer license matched the vendored MIT license. Full and file-only locked release builds, workspace and renderer unit tests, formatting and Clippy also passed.

Run the following from `constellation/` on Linux with Xvfb and its XTEST extension available. Set `CONSTELLATION_TEST_BINARY` to compare an extracted release. The integration tests create their own isolated displays. The camera commands below reproduce the isolated-display settings. To repeat on a desktop compositor, run `bench-view` directly in that session.

```sh
cargo test --locked -p iced_tiny_skia --lib
cargo build --release --workspace --locked
tar -xzf dist/constellation-0.1.0-linux-x86_64.tar.gz -C dist
export CONSTELLATION_TEST_BINARY="$PWD/dist/constellation-0.1.0-linux-x86_64/constellation"
cargo test --release --locked -p constellation-desktop --test repaint_x11 -- --ignored --nocapture --test-threads=1
graph=demos/jsongraph/01-constellation/00-start-here.graphjson
xvfb-run -a -s '-screen 0 1600x1000x24' env -u WAYLAND_DISPLAY WINIT_X11_SCALE_FACTOR=1 "$CONSTELLATION_TEST_BINARY" bench-view "$graph"
xvfb-run -a -s '-screen 0 1600x1000x24' env -u WAYLAND_DISPLAY WINIT_X11_SCALE_FACTOR=1 "$CONSTELLATION_TEST_BINARY" bench-view "$graph" --spatial
```

## Explorer and Inspector responsiveness

The follow-up on 5 December 2026 compares the release immediately above with the updated Linux package, using the same 18-node walkthrough. The tests select a node with scrollable properties and use a private 1280 × 820 X11 window at 100% scale on the Ryzen 9 5900HX host. CPU measurements count the application process’s user and system time at 100 ticks per second. They exclude the test driver and display server.

A sidebar hover or wheel event previously rebuilt the graph geometry. Even while the drawing was stationary, the software compositor considered those new paths damaged. A separate trace showed that blinking a roughly 3 × 19 pixel caret in Explorer’s search field invalidated a 1,258 × 695 region. Inserting or removing the caret shifted otherwise identical rectangles in the draw list.

| Both panels open on X11 | Previous release | Updated release |
|---|---:|---:|
| Explorer wheel to visible scroll, p50 / p95 | 19.55 / 21.71 ms | 4.55 / 5.22 ms |
| Inspector wheel to visible scroll, p50 / p95 | 21.48 / 21.94 ms | 6.65 / 6.83 ms |
| Pointer sweep over Explorer, 120 moves | 1.04 CPU s | 0.09 CPU s |
| Explorer scrolling, 48 wheel notches | 0.86 CPU s | 0.26 CPU s |
| Inspector scrolling, 48 wheel notches | 0.23 CPU s | 0.06 CPU s |
| Search focused with blinking caret, six seconds | 0.27 CPU s | 0.02 CPU s |
| Stationary, search unfocused, two seconds | 0.00 CPU s | 0.00 CPU s |

Scroll latency uses 30 alternating wheel actions per panel and waits for the expected rows to appear. The pointer sweep crosses control rows at about 60 events/s. With Explorer hidden the same left-side sweep used 0.02 CPU s in both builds. With only Explorer visible the sweep fell from 1.19 to 0.10 CPU s. With only Inspector visible 48 wheel notches fell from 0.25 to 0.05 CPU s. All four panel configurations were idle within the clock resolution when stationary and unfocused. These measurements cover application CPU time. Fan speed and temperature were not sampled.

A separate GNOME Shell / Mutter 50.1 Wayland run used a private 1280 × 720 virtual monitor and a virtual pointer and keyboard. For the same 120 Explorer moves, application CPU fell from 0.80 to 0.09 CPU s. Six seconds with search focused used 0.13 CPU s before and 0.01 CPU s after. Both builds registered zero ticks during the two-second stationary check.

The camera benchmark used both panels and a 1440 × 900 window, with 300 redraw intervals per cell after ten warm-up frames. On the walkthrough the previous package measured 17.81 / 19.30 ms for pan and 17.80 / 18.85 ms for orbit on this host.

| Nodes / edges | Updated pan p50 / p95 (ms) | Updated orbit p50 / p95 (ms) |
|---|---:|---:|
| 18 / 18 | 10.67 / 11.25 | 10.95 / 12.06 |
| 500 / 2,000 | 19.48 / 20.79 | 20.17 / 21.19 |
| 1,000 / 4,000 | 24.02 / 26.27 | 25.67 / 27.17 |
| 5,000 / 20,000 | 30.59 / 31.70 | 34.18 / 36.22 |

The updated binary has SHA-256 `765814bf312c1400122564aad382a5b12d9137e173cf7637aec1070971d6fc25`. For a repeat, select the extracted binary with `CONSTELLATION_TEST_BINARY` and run the [native acceptance tests](../crates/constellation-desktop/tests/repaint_x11.rs) using the command above. The new checks are `panel_pointer_cpu` and `panel_scroll_latency`. The pixel test also scrolls each sidebar with a node selected, checks that the graph stayed stationary and compares the entire presented window to a full repaint. The [layer regression](../vendor/iced_tiny_skia/src/layer.rs) checks caret insertion and removal independently. A scene test covers dense-image reuse, resize and invalidation. Captures of the graph area also matched the previous release pixel for pixel on both the walkthrough and a 500-node graph. Selecting a node took 19.29 / 21.76 ms p50 / p95. Editing a search that already had zero matches took 2.33 / 2.56 ms.

## Linux menu responsiveness

On the 18-node `00-start-here.graphjson` walkthrough, opening a menu used to discard the Explorer widget’s scroll position. The old menu also gave the software renderer a window-sized area to repaint for a change as small as a hovered heading. The updated workbench keeps the document mounted, opens a menu on mouse-down, and switches an open menu when the pointer enters another heading.

The native X11 test timed input to the first matching pixels in a 1280 × 820 window at 100% scale, with both sidebars visible. Each cell gives the median and 95th percentile across 30 samples, in milliseconds.

| Menu action | Previous Linux package | Updated Linux package |
|---|---:|---:|
| Open File | 23.74 / 40.52 | 6.62 / 6.80 |
| Switch from File to View | 15.06 / 17.45 | 4.58 / 6.83 |
| Dismiss View with Escape | 23.46 / 24.07 | 2.34 / 2.90 |
| Move between two File menu rows | 15.03 / 17.29 | 2.28 / 2.57 |

A private GNOME Wayland session verified the open popup by sampling its background color. Moving across File menu rows 120 times at 16 ms intervals used 1.09 seconds of application CPU in the previous package and 0.18 seconds in the updated package. Both recorded zero CPU ticks over two seconds with the menu open and the pointer stationary.

Run `menu_latency` and `menu_preserves_explorer_scroll` with the native X11 test command above. The second test holds the button down to verify when the menu appears, moves across headings, and compares the presented window against a full repaint after opening, switching and dismissing. The graph pan benchmark on the same walkthrough measured 10.44 / 11.32 ms before and 10.28 / 11.43 ms after the menu change.

## Remaining functional verification

The Data perspective uses ID-ordered, paginated lists. Database browsing begins with a bounded sample. One-hop expansion and native queries reach records beyond it. The arbitrary query display truncates large cells and provides explicit native summaries where a lossless table type is unavailable. Some operations, including workspace writes and neighborhood requests, still run on the UI thread. Layout cancellation is tested, but interactive progress previews, full keyboard/pointer coverage and the entire native manual walkthrough have not been verified.
