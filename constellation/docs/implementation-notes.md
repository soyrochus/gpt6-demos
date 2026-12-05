# Implementation notes

## Crates

| Crate | Responsibilities |
|---|---|
| constellation-core | Canonical typed data, validation, transactional document edits and history, graph algorithms, deterministic three-dimensional force computation |
| constellation-formats | Strict GraphJSON and plain JSON codecs, GraphML input and both export modes, validation budgets and atomic file operations |
| constellation-grafeo | Embedded engine configuration, native edit transactions, source and result projections, conversion preflight, WAL durability |
| constellation-desktop | Iced application, source sessions, perspectives, query console, CPU drawing and picking, saved views and headless CLI |

The Iced daemon routes events by native window ID. Each window owns its document controller, camera, history and workers. Open and save panels use a parent window handle and return an OS path to that controller. The same command definitions drive the Linux menu bar and the macOS AppKit menu.

The document store validates the candidate graph before publishing an edit batch and its inverse. Each accepted revision receives a monotonic revision number. History restores the save checkpoint independently of the revision number. Algorithm indexes are built over sorted storage IDs. Spatial layout uses exact repulsion through 500 nodes and a Barnes–Hut tree for larger scenes. A pinned node retains its coordinates in that perspective. Layout and metrics return generation-tagged results. Source changes invalidate outstanding work.

The renderer projects 3D coordinates in software, clips segments to the camera depth range, draws edges, and paints nodes back to front. In dense scenes ordinary geometry shares a CPU image. Above 6,000 relationships a deterministic drawing sample preserves highlighted edges. Data and analyses still use the full visible scope. Depth intersections are approximate. Position, pin and camera records live in the workspace.

## Grafeo 0.6.3

Writable opens require a v3 header and use synchronous WAL durability. Existing sources default to the engine's read-only configuration. Creation requires an unused path and checks for an orphaned WAL. Migration requires a separate offline copy and compatible engine tooling. The adapter limits engine memory to 512 MiB, individual queries to 128 MiB, path search to 32 MiB, spill to 512 MiB and query time to 30 seconds.

Startup requests at most 201 node IDs and 4,001 relationship IDs, then projects up to 200 nodes and 4,000 relationships with included endpoints. Ordered ID queries may require internal work in the engine. Full export is a separate transaction with limits of 20,000 nodes and 80,000 relationships. One-hop expansion queries incident native relationships. Deletion confirmation obtains authoritative incident IDs and compares them again inside the delete transaction. Native node and edge IDs are scoped to one database. Workspace binding uses the v3 file identity and asks before attaching saved positions and pins to native entities.

Imports preflight the complete document, create entities in one transaction and map source node and relationship IDs to newly allocated native IDs. Directed relationships need an explicit type. Graph properties and canonical null imports are refused. Unsupported existing native properties have read-only summaries in the inspector. An unrelated property edit preserves them. A complete export fails when values cannot be represented losslessly.

Grafeo can materialize a returned node or relationship as a map in an `Any` column. A user-created map with the same keys is indistinguishable. These columns remain table values. Returning a native path gives the adapter verified entity identities for **Show query entities**. The query display is bounded after execution, while engine memory and timeout settings limit execution itself. Writable queries require confirmation and the UI refreshes the projection afterward.
