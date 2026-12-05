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

## Remaining functional verification

The Data perspective uses ID-ordered, paginated lists. Database browsing begins with a bounded sample. One-hop expansion and native queries reach records beyond it. The arbitrary query display truncates large cells and provides explicit native summaries where a lossless table type is unavailable. Some operations, including workspace writes and neighborhood requests, still run on the UI thread. Layout cancellation is tested, but interactive progress previews, full keyboard/pointer coverage and the entire native manual walkthrough have not been verified.
