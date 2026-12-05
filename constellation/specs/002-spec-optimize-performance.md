# 002 · Optimize interactive repaint performance

**Status** Implemented · 5 December 2026 · [Release measurements and verification](../docs/acceptance.md#interactive-repaint-performance) · [Explorer and Inspector follow-up](../docs/acceptance.md#explorer-and-inspector-responsiveness)
**Applies to** The native Constellation desktop workbench, using Iced 0.14.0 and its Tiny-Skia software backend.

## 1. Objective

Make panning, orbiting and selecting a node feel immediate on the [18-node import walkthrough](../demos/jsongraph/01-constellation/00-start-here.graphjson). The implementation must keep the workbench’s gradients, dotted grid, text labels, directed edges and selection ring visible throughout interaction. The target is a roughly 60 Hz experience on the primary Linux reference configuration. This specification supplements the larger-graph, idle and memory targets in [specification 001, §21.1](001-constellation-implementation-spec.md#211-performance-targets-native-primary-build).

## 2. Evidence and diagnosis

The walkthrough is a 28,334-byte GraphJSON document with 18 nodes and 18 relationships. On a warm local filesystem, reading and decoding it took 0.22 ms at the median. A 300-iteration 2D force layout took 0.25 ms. The long delay occurred between an interaction and the visible update.

| Interaction | Packaged 0.1.0, p50 / p95 | Experimental single-region repaint, p50 / p95 |
|---|---:|---:|
| Continuous 2D pan | 63.84 / 85.64 ms | 15.52 / 16.87 ms |
| Continuous 3D orbit | 92.62 / 134.65 ms | 15.62 / 17.09 ms |
| Node click to visibly changed inspector | 90.0 ms median | 19.3 ms median |

These are observations from release binaries on an isolated Linux X11 display. The camera measurements cover 300 redraw intervals after ten warm-up intervals at 1440 × 900 logical pixels. The click measurements cover 16 warm alternating selections in a 1280 × 820 window. The experiment changed how the compositor groups repaints and used the same graph and visual assets. The packaged archive used for the baseline is identified by [its checksum](../dist/SHA256SUMS) at commit `a51ba6a`.

In the small-graph path, Constellation draws a gradient across the canvas and places the grid, edges, nodes and labels over it. When the scene changes, Iced produces *damage rectangles*, the areas whose pixels need updating. The Tiny-Skia backend traverses the intersecting layers once for each grouped rectangle. The instrumented baseline produced a median of six such rectangles per pan frame and nine per orbit frame. A median pan frame spent about 63 ms painting, including 26 ms on the canvas gradient. Combining the rectangles eliminated repeated passes while keeping the artwork intact. [Canvas implementation](../crates/constellation-desktop/src/scene.rs)

## 3. Implementation

Make the change at presentation time in `iced_tiny_skia` 0.14.1, in the free function `window::compositor::present` in `src/window/compositor.rs`. At this point the backend has already compared the current layers with the layers appropriate to the acquired buffer’s age. It knows about changes to both the graph and the rest of the window. The existing `damage::group` call clips the rectangles in logical coordinates to the current viewport.

1. Keep the existing layer comparison, buffer-age history and full-viewport fallback. A new surface or a buffer with unknown contents still requires a full paint.
2. Immediately after `damage::group`, reduce its output to the smallest axis-aligned rectangle enclosing every grouped rectangle. An empty list contributes no paint region, a single rectangle passes through, and multiple rectangles produce one bounding rectangle.
3. Pass that zero-or-one-element slice to the existing `renderer.draw` call. Keep the existing empty-damage history update, pre-present callback and buffer presentation. The renderer applies the viewport scale factor once when it paints.
4. Compute the rectangle for the current window and frame only. The rule covers a node changing position, its old label disappearing, and an inspector or menu changing in the same frame. Keep widget layout, hit testing, camera updates and graph operations on their existing paths.

The optional rectangle can supply the renderer’s damage slice directly.

```rust
let grouped = damage::group(damage, Rectangle::with_size(viewport.logical_size()));
let repaint = grouped.into_iter().reduce(|a, b| a.union(&b));
// Supply repaint.as_slice() as the damage argument to renderer.draw.
```

The bounding rectangle can include untouched pixels between distant updates. Use the measured single-rectangle policy for the first implementation. Benchmark disjoint UI changes as described below before considering a more complicated grouping rule. Background caching, label suppression during motion, and switching rendering backends are outside this change.

### Dependency delivery

Carry the small compositor change in a pinned, reviewable Cargo patch. One reproducible route is a workspace-relative copy of `iced_tiny_skia` 0.14.1 selected through `[patch.crates-io]` in the [workspace manifest](../Cargo.toml). Record the upstream version, original source, patch rationale and license notices. Include those notices in the distributed archive even when Cargo reports the dependency as a local path. Commit the resulting lockfile and verify that a clean locked release build and the file-only build resolve the patched crate. An upstream release can replace the patch after it passes the same checks.

## 4. Acceptance criteria

The following are **proposed release targets** for the walkthrough. Report p50 and p95 in milliseconds for each run. Use the same host, display backend, scale, window size and release build settings for baseline and candidate.

| Scenario | Required outcome |
|---|---|
| 2D pan and 3D orbit, measured separately | Each achieves p50 ≤ 20 ms and p95 ≤ 33 ms on the reference run. |
| Click to visible inspector update | p50 ≤ 25 ms and p95 ≤ 50 ms. The inspector must identify the newly selected node. |
| Paint passes and idle behavior | Each changed frame passes at most one nonempty damage rectangle to the software renderer. An unchanged frame requires no repaint. A stationary graph schedules no continuous animation. |
| Visual correctness | The presented window matches a full repaint of the same state. Check old and new node positions, labels, edges, selection rings, inspector text and any dismissed overlay. |
| Larger graphs and other UI updates | Rerun the 500/2,000, 1,000/4,000 and 5,000/20,000 benchmarks and report p95 against §21.1. Compare isolated caret edits and updates at opposite edges of the window against the original build. Investigate repeatable regressions before packaging. |

## 5. Verification and release evidence

Run the existing camera benchmarks from the `constellation/` directory. Execute the same commands with the baseline and candidate executables, alternating builds for three runs per mode. Keep labels enabled, start each run with the default camera, and retain all runs. Record the commit or archive digest, CPU, OS, renderer, display backend and scale. Report Xvfb and native desktop results separately. [Benchmark entry points](../crates/constellation-desktop/src/main.rs)

```sh
cargo build --release --workspace --locked
graph=demos/jsongraph/01-constellation/00-start-here.graphjson
target/release/constellation bench-view "$graph"
target/release/constellation bench-view "$graph" --spatial
```

For selection latency, use a release window with Explorer and Inspector open. Alternate clicks on two visible nodes with different captions. Start a monotonic timer at native input dispatch and stop when the inspector displays the expected caption. Sample the stable text area so a cursor or hover change cannot end the measurement early. Discard two warm-up clicks and record at least 50 timed clicks per build for the acceptance percentiles.

Add unit coverage for empty, single, overlapping, nested and widely separated damage regions. In a native rendering test, compare the **presented partial-update buffer** against a full repaint for the same final state. Exercise pan, orbit, selection, deselection, menu dismissal, sidebar collapse, resize and a scale change. Include two open document windows to catch stale pixels or damage leaking between surfaces.

Record timings and visual checks in [the acceptance evidence](../docs/acceptance.md). Verify the packaged Linux executable with the walkthrough and repeat the window and selection smoke checks on available native platforms. Identify the exact platform and backend for each result so a compile check or isolated-display timing cannot be mistaken for a native interaction test.
