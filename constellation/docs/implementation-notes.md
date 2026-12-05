# Implementation notes

## Crates

| Crate | Responsibilities |
|---|---|
| constellation-core | Canonical typed data, validation, transactional document edits and history, graph algorithms, deterministic three-dimensional force computation |
| constellation-formats | Strict GraphJSON and plain JSON codecs, GraphML input and both export modes, validation budgets and atomic file operations |
| constellation-grafeo | Embedded engine configuration, native edit transactions, source and result projections, conversion preflight, WAL durability |
| constellation-desktop | Iced application, source sessions, perspectives, query console, graph assistant, CPU drawing and picking, saved views and headless CLI |

The Iced daemon routes events by native window ID. Each window owns its document controller, camera, history and workers. Open and save panels use a parent window handle and return an OS path to that controller. The same command definitions drive the Linux menu bar and the macOS AppKit menu.

The document store validates the candidate graph before publishing an edit batch and its inverse. Each accepted revision receives a monotonic revision number. History restores the save checkpoint independently of the revision number. Algorithm indexes are built over sorted storage IDs. Spatial layout uses exact repulsion through 500 nodes and a Barnes–Hut tree for larger scenes. A pinned node retains its coordinates in that perspective. Layout and metrics return generation-tagged results. Source changes invalidate outstanding work.

The renderer projects 3D coordinates in software, clips segments to the camera depth range, draws edges, and paints nodes back to front. In dense scenes ordinary geometry shares a CPU image. Above 6,000 relationships a deterministic drawing sample preserves highlighted edges. Data and analyses still use the full visible scope. Depth intersections are approximate. Position, pin and camera records live in the workspace.

The software compositor groups changes to the document into one repaint rectangle and rounds it outward to whole physical pixels. Each Linux dropdown sits above a stable document widget tree. While a popup covers stationary artwork, the compositor can keep one temporary window bitmap and restore only the pixels under changing menu rows. It checks the document drawing commands before each restore so a worker update can invalidate the snapshot. Rounded controls use consistent clip-mask blending. The static workbench emblem reuses its canvas geometry at a given size, keeping the header outside the damage caused by a camera move. See the [renderer patch](../vendor/iced_tiny_skia/README.md) and [repaint measurements](acceptance.md#interactive-repaint-performance).

Each document keeps its graph geometry and dense image across widget-local redraws. Camera, selection, layout, theme and projection changes invalidate the scene. Resizing rebuilds it at the new canvas size. The marquee remains a separate overlay. The renderer clips glyph bitmaps at their actual ink bounds and reuses rectangular masks between shapes with the same clip. When a blinking caret inserts a rectangle into the draw list, comparison skips the identical trailing rectangles. [Sidebar measurements](acceptance.md#explorer-and-inspector-responsiveness)

## Graph assistant

Each chat turn reads a snapshot of the open document or Grafeo database. The native Rust agent calls the OpenAI Responses API and handles graph queries locally. Its tools can count labels and relationship types, search by name or exact label, inspect a selection or its properties, follow neighbors and find a shortest directed path. [Graph tools](../crates/constellation-desktop/src/app/assistant/graph.rs) · [Agent runtime](../crates/constellation-desktop/src/app/assistant/runtime.rs)

For visual requests, `show_in_view` resolves 1–96 node or relationship references against that snapshot. An explicit relationship brings in both endpoints. The preview includes the relationships between the displayed nodes, up to 512 edges. A larger result asks for a narrower selection. The window applies the preview when the turn succeeds and keeps the previous view for **Back to view**. [Assistant specification](../specs/004-spec-openai-agent.md)

## Grafeo 0.6.3

Writable opens require a v3 header and use synchronous WAL durability. Existing sources default to the engine's read-only configuration. Creation requires an unused path and checks for an orphaned WAL. Migration requires a separate offline copy and compatible engine tooling. The adapter limits engine memory to 512 MiB, individual queries to 128 MiB, path search to 32 MiB, spill to 512 MiB and query time to 30 seconds.

Startup requests at most 201 node IDs and 4,001 relationship IDs, then projects up to 200 nodes and 4,000 relationships with included endpoints. Ordered ID queries may require internal work in the engine. Full export is a separate transaction with limits of 20,000 nodes and 80,000 relationships. After a node or relationship edit, the workbench refreshes the displayed native IDs and includes the committed ID. Creating an entity in a full sample displaces the oldest sampled ID of that kind. View filters still apply. One-hop expansion queries incident native relationships. Deletion confirmation obtains authoritative incident IDs and compares them again inside the delete transaction. Native node and edge IDs are scoped to one database. Workspace binding uses the v3 file identity and asks before attaching saved positions and pins to native entities.

Imports preflight the complete document, create entities in one transaction and map source node and relationship IDs to newly allocated native IDs. Directed relationships need an explicit type. Graph properties and canonical null imports are refused. Unsupported existing native properties have read-only summaries in the inspector. An unrelated property edit preserves them. A complete export fails when values cannot be represented losslessly.

Grafeo can materialize a returned node or relationship as a map in an `Any` column. A user-created map with the same keys is indistinguishable. These columns remain table values. Returning a native path gives the adapter verified entity identities for **Show query entities**. The query display is bounded after execution, while engine memory and timeout settings limit execution itself. Writable queries require confirmation and the UI refreshes the projection afterward.
