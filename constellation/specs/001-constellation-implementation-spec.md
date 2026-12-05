# Constellation — A native graph workbench

**Implementation specification 001 · v1.0 · 4 December 2026**  
**Status:** implementation baseline; not a claim that the integrations have already been executed.  
**Audience:** software engineers and autonomous coding agents (Codex, Claude Code and equivalent tools).  
**Working product name:** Constellation. Repository and executable: `constellation`.

## 0. Instructions for the implementing agent

This document is the authoritative specification of the first releasable version of Constellation. Build a functional, native Rust application, not a mockup, a web frontend, a collection of unconnected prototypes, or an architecture document. Implement vertical slices in the order specified in §22. The final product must create, open, edit, query, visualize and persist real graphs. Use real files and the real embedded Grafeo engine in integration tests.

The terms MUST, MUST NOT, SHOULD and MAY have their usual normative meanings. Examples of the product's own interfaces are proposed contracts; examples of upstream APIs must be reconciled with the pinned crate source during implementation. Do not invent a Grafeo method, assume feature flags from its development branch, or replace a missing integration with an in-memory imitation. If an upstream capability cannot be made to work, record the reproducible failure, expose the capability as unavailable, and do not claim the corresponding acceptance test passed. Core requirements cannot be waived merely because a dependency is difficult.

Keep the design as a modular desktop monolith. Do not introduce HTTP APIs, a local web server, an application service process, a plugin host, an event broker, a custom query parser, a generic ORM, or a framework for future frameworks. All ordinary operation is offline. The graph model, codecs and algorithms must remain independently testable without launching a GUI. Implement the essential product first; extensions listed as deferred are not part of the completion definition.

Commit `Cargo.lock`, actual test fixtures, and a concise `README.md`. Maintain `docs/implementation-notes.md` with upstream API checks, choices made where the specification permits alternatives, measured performance and unresolved defects. Maintain `docs/acceptance.md` mapping test IDs to reproducible evidence. Never claim successful compilation, portability, persistence or performance without evidence.

## 1. Product and scope

Constellation is a local-first, native, storage-independent workbench for labelled property graphs. It runs as a normal desktop application and provides a precise 2D editor, an interactive spatial 3D explorer, a graph data perspective and a query console. It is not a Grafeo-only client. It must open and edit graph files even when compiled without Grafeo.

### 1.1 User scenarios

- A software architect opens a GraphML representation of services and dependencies, reorganizes it visually, edits relationships and exports it to GraphJSON.
- A graph database developer opens an existing `.grafeo` database, inspects labels and property types, executes GQL or Cypher, visualizes a query result, and modifies selected data without creating a shadow database.
- An analyst opens a dataset containing hundreds or thousands of nodes, explores communities and paths in two and three dimensions, saves distinct views of the same graph and later resumes work.
- A user creates a graph from scratch, saves it as a file, and subsequently imports it into a new Grafeo database after reviewing conversion constraints.

### 1.2 Required first release

| Area | Required behavior |
|---|---|
| Native application | Rust + Iced, ordinary local GUI, no browser or server required |
| Graph files | New, open, edit, save, Save As, GraphJSON v1 and GraphML import/export |
| Database | Embedded persistent Grafeo LPG, new/open, read-only when supported, direct CRUD, GQL and Cypher |
| Visualization | 2D and perspective 3D views sharing selection and visible graph; native software renderer |
| Editing | Nodes, labels, typed properties, edges, direction where supported, deletion, document undo/redo |
| Exploration | Search, filters, neighborhood expansion, path highlighting, tables, inspector |
| Analysis | Degree, weak/strong components, unweighted/weighted shortest path, PageRank |
| Layout | Manual, circular, deterministic force-directed 2D and 3D; pinned nodes and cancellation |
| Workspaces | Saved views, layout positions, styling, filters, camera and query history, separate from graph data |
| Interchange | Explicit compatibility checks; no silent truncation or coercion |
| Reliability | Atomic document saves, durable Grafeo writes with WAL, bounded resource consumption |
| Packaging | Native Linux, macOS and Windows build configurations; independently usable file-only build |

### 1.3 Not required for 1.0

Remote database clients (including Grafeo Server/Bolt), RDF/SPARQL and named graph switching, vector search UI, temporal browsing, graph schema/index administration, collaborative editing, database-to-database live sync, arbitrary executable plugins, AI integration, full 3D mesh rendering, edge bundling and automatic community detection beyond connected components are deferred. A full query language for document-only mode is not required; an optional disposable Grafeo query snapshot is specified in §12.8 as a follow-on. No Unkernel or `unproc` work is required to ship Constellation. Do not create a browser-specific core abstraction just for a possible port.

### 1.4 Product principles

1. Graph data and visual representation are distinct. Layout, color and camera changes never alter a domain property without an explicit user request.
2. The authoritative source remains authoritative. File documents are editable in memory until saved; a Grafeo database is written transactionally, and the canvas holds only a projection of it.
3. Storage capabilities are discoverable and reflected in the UI. Unsupported actions are disabled with a reason, not implemented as destructive approximations.
4. Local-first does not mean disposable data. Explicitly protect unsaved edits, database commits, imports and exports.
5. Prefer working features with transparent limits over elaborate architecture. No placeholder buttons or invented query results in the release build.

## 2. Technology baseline and dependency policy

Use Rust edition 2024. The chosen baseline is Rust **1.100.0 or a compatible later stable toolchain**; pin the actual verified toolchain in `rust-toolchain.toml`, record it in CI and document it. Grafeo v0.6.3 requires 1.100 or later according to its tagged release notes [R1]. Verify that the exact toolchain is available and that dependencies build on target platforms before implementing the GUI integration. Do not silently downgrade Grafeo or use its main branch to work around issues.

| Concern | Initial dependency / decision |
|---|---|
| GUI | `iced = =0.14.0`, native, `canvas`, `tiny-skia`, `thread-pool`; Linux Wayland/X11 as appropriate |
| Optional native acceleration | Iced `wgpu` feature; later opt-in build, not a dependency of core or first release |
| Database | `grafeo = =0.6.3`, optional integration, explicit persistence and query features |
| Graph structures and analysis | `petgraph` stable compatible version; use an ephemeral algorithm graph, not as the persistent store |
| Spatial math | `glam`, f64 world coordinates where appropriate |
| Parallel work | Standard threads + bounded channels initially; `rayon` only when measured useful |
| Serialization | `serde`, `serde_json` |
| GraphML | `quick-xml`, streaming parser/writer; no external entity resolution |
| Native file dialogs | `rfd` or a comparably small platform implementation behind a local interface |
| Identifier generation | `uuid` v4; deterministic fixture IDs |
| File hashing | `sha2` (SHA-256) |
| Errors and diagnostics | `thiserror`, `tracing`, `tracing-subscriber` |
| CLI | `clap` |
| Testing | `tempfile`, `proptest`, deterministic seeded RNG, integration tests |

Pin Iced and Grafeo exactly for this baseline; choose compatible published releases of other crates and commit the resolved lockfile. Prefer crates with permissive licenses and no unneeded runtime components. The project is intended to be open source; use Apache-2.0 as the initial proposed license unless the maintainer selects otherwise. Include third-party notices and verify dependency licenses. Do not invent a package registry release or claim name availability.

### 2.1 Iced build features

Start with the following manifest shape, adjusting target-specific feature activation without enabling the default feature bundle. The upstream 0.14 manifest documents `canvas`, `tiny-skia`, `wayland`, `x11` and `thread-pool` [R2].

```toml
[dependencies]
iced = { version = "=0.14.0", default-features = false, features = [
    "canvas", "tiny-skia", "thread-pool"
] }

[target.'cfg(target_os = "linux")'.dependencies]
iced = { version = "=0.14.0", default-features = false, features = [
    "wayland", "x11"
] }
```

A future minimal Linux distribution may disable X11 through product features; for native desktop usability both window systems are appropriate. Iced's feature unification behavior must be checked using `cargo tree -e features`. A default software build MUST NOT pull in WGPU or GTK as GUI frameworks. Native OS integrations may have system dependencies; select the file-dialog backend deliberately and document Linux dependencies. The 3D renderer must work in the software build. Do not use a WebView, Electron, Tauri or embedded browser.

### 2.2 Grafeo build features

Use a feature-controlled adapter. The tagged Grafeo v0.6.3 manifest defines `lpg`, `storage`, `gql`, `cypher`, `wal`, `grafeo-file`, `vector-index`, `text-index`, `triple-store` and other features [R3]. In this version the default profile does not include WAL; enabling it is mandatory for writable persistent databases [R4]. Use a baseline such as:

```toml
[dependencies]
grafeo = { version = "=0.6.3", default-features = false, features = [
    "lpg", "vector-index", "text-index", "triple-store"
] }
```

The extra index/RDF storage features are intended to avoid unnecessarily refusing existing databases that contain such objects; they do not imply an RDF or vector UI. Verify the actual tagged feature graph, storage compatibility and license footprint; use `wal` explicitly if not provided by the selected profile. If an existing database cannot be opened safely with the chosen build, fail without modification. Never strip its indexes or RDF data to make it open. Document the subset of database structures safely supported by the adapter. `grafeo` is an optional dependency at the application level, with the feature enabled by default for the full desktop build.

### 2.3 Supported platforms

Primary development/acceptance target: Linux x86_64 (Wayland or X11). Also provide native macOS ARM64 and Windows x86_64 CI compile/test jobs where the pinned dependencies support them. Linux ARM64 is a useful additional target; do not claim runtime support without executing the application there. Document tested OS/toolchain versions. File-only build and core tests must be independent of database feature. No musl, WebAssembly or Unkernel compatibility is a release gate.

## 3. Architecture

```mermaid
flowchart TD
  UI[Iced desktop / 2D / 3D / Data] --> APP[Application state and use cases]
  APP --> CORE[Canonical graph + commands + storage contract]
  APP --> VIS[Scene / camera / layouts / analyses]
  VIS --> CORE
  DOC[Document store] --> CORE
  FMT[GraphJSON and GraphML codecs] --> CORE
  DOC --> FMT
  DB[Embedded Grafeo adapter] --> CORE
  DB --> G[(Grafeo file + WAL)]
  DOC --> F[(Graph documents)]
  APP --> WS[(Workspace metadata)]
```

The core defines types and contracts; adapters implement them. A document session owns its graph; a database session owns an engine handle and maps graph identity. The desktop controls use cases and receives immutable, versioned snapshots from background jobs. The scene uses compact arrays and ephemeral adjacency indexes, never database handles. Neither the Grafeo adapter nor file codecs can import Iced.

### 3.1 Repository layout

```text
constellation/
  Cargo.toml
  Cargo.lock
  rust-toolchain.toml
  README.md
  LICENSE
  crates/
    constellation-core/
      src/{lib,model,ids,value,validate,command,history,store,projection,analysis,layout}.rs
    constellation-formats/
      src/{lib,graphjson,graphml,report,atomic_file}.rs
      tests/
    constellation-grafeo/
      src/{lib,adapter,identity,convert,query,open}.rs
      tests/
    constellation-desktop/
      src/{main,app,message,worker,workspace,dialogs,theme,cli}.rs
      src/views/{mod,toolbar,explorer,inspector,data,query,settings}.rs
      src/scene/{mod,camera2d,camera3d,picking,canvas,style}.rs
      assets/
  fixtures/
    architecture.graphjson
    architecture.graphml
    mixed.graphml
    malformed/
    generated/
  docs/{implementation-notes,acceptance,formats,user-guide}.md
  .github/workflows/ci.yml
```

Files may be split when warranted. Core depends on no adapter, no GUI and no application filesystem path. Formats depends on core. Grafeo adapter depends on core. Desktop depends on core and formats and optionally the Grafeo adapter. The product binary is `constellation`; a file-only build should use `cargo build -p constellation-desktop --no-default-features --features software,linux-wayland` (adapt platform features and document exact commands). A single process is sufficient; do not create a separate process unless a future measured isolation need warrants it.

### 3.2 Source of truth by session

| Session | Authoritative data | Persistence | Visible graph |
|---|---|---|---|
| New/GraphJSON/GraphML | In-memory `DocumentGraph` | User Save or Save As | Whole graph or filtered subset |
| Grafeo | Embedded engine | Commit per edit batch | Bounded, explicitly scoped snapshot |
| Workspace | Separate local metadata | Atomic sidecar save | References graph IDs, never a graph backup |
| Algorithm job | Immutable graph snapshot | None | Results are visual overlays |

Do not try to serialize a live Grafeo session as a document. Export reads a consistent snapshot, performs conversion validation and writes a new file without changing the source. Import into Grafeo is an explicit transaction, not a hidden copy when a document opens.

## 4. Canonical graph semantics

### 4.1 Types and invariants

Represent a mixed labelled property multigraph. Nodes and edges have separate namespaces. Both parallel edges and self-loops are valid. Edges connect exactly two nodes and may be directed or undirected. An edge has at most one optional relationship type. Nodes may have zero or more labels. IDs are opaque, case-sensitive strings, not necessarily UUIDs or numbers. Keep source identity distinct from display labels.

The following is a normative conceptual interface; use validated newtypes and private fields where useful:

```rust
pub struct NodeId(String);
pub struct EdgeId(String);
pub type PropertyMap = BTreeMap<String, PropertyValue>;

pub struct Node {
    pub id: NodeId,
    pub labels: BTreeSet<String>,
    pub properties: PropertyMap,
}

pub enum Direction { Directed, Undirected }

pub struct Edge {
    pub id: EdgeId,
    pub source: NodeId,
    pub target: NodeId,
    pub relationship: Option<String>,
    pub direction: Direction,
    pub properties: PropertyMap,
}

pub struct GraphData {
    pub nodes: BTreeMap<NodeId, Node>,
    pub edges: BTreeMap<EdgeId, Edge>,
    pub properties: PropertyMap,
}
```

Use deterministic ordering in serialization and fixtures. Secondary indexes (adjacency, labels, degree, search) are derived and updated atomically with document edits; do not maintain a second mutable `petgraph` as another source of truth. Implement adjacency by ID; self-loop appears once in incident edge enumeration, even though its degree contribution can be two. Parallel edges remain distinct. All graph snapshots must be endpoint-closed: every edge references two present nodes. A projection may be partial but cannot contain dangling edges. If edge endpoints are outside a limit, include both within budget or omit the edge and report truncation.

Reject empty IDs, labels, relationship names when present, and property keys. Preserve case, Unicode code points and whitespace without normalization or trimming imported data. Reject NUL and nonrepresentable XML characters during the relevant codec's preflight, not by altering strings. Newly created IDs use UUID v4 with a `n:` or `e:` prefix; check uniqueness. Preserve imported IDs in document round-trips. Duplicate IDs in the same kind or duplicate labels in a serialized record are invalid; node and edge IDs may be equal across kinds in the canonical model. Maximum ID/label/key length: 1 KiB UTF-8 initially. All structural validation errors include a location and actionable reason.

### 4.2 Typed values

```rust
pub enum PropertyValue {
    Null,
    Bool(bool),
    I64(i64),
    F64(f64), // finite only; checked constructor
    String(String),
    Date(String), // validated YYYY-MM-DD
    Timestamp(String), // validated RFC 3339, normalized UTC, <=6 fractional digits
    List(Vec<PropertyValue>),
    Map(BTreeMap<String, PropertyValue>),
    Vector(Vec<f32>), // finite components
}
```

Null is distinct from an absent key. Integer 1, floating point 1.0 and string `"1"` are distinct. Floating point is finite; preserve negative zero and round-trip numeric value. Do not implicitly parse strings as dates, convert integers through JavaScript numbers, or stringify lists for persistence. Dates and timestamps are canonical validated representations; leap seconds and precision not supported by the canonical model are rejected explicitly. Date ranges and supported timestamp conversion must be verified by the adapter. Reject nonfinite vectors and limit vector dimensions to 4096 for document editing; do not silently truncate existing database values. Arbitrary Grafeo-specific value variants outside this set (e.g. unsupported temporal types, bytes or specialized values) are surfaced as unsupported in the inspector and conversion report. They MUST NOT be overwritten, removed or flattened by editing an unrelated property. Use a typed read projection with `UnsupportedValue { type_name, display_summary }` distinct from `PropertyValue` for such database values; no guessed lossless representation. Such a graph cannot be exported as a complete lossless document until the unsupported values are resolved. Query results may show bounded display representations without treating them as editable properties.

Limits: max nesting depth 32, max collection length 100,000, max individual string 1 MiB, max cumulative property bytes 32 MiB for a visible projection, with diagnostics. Reject malformed or oversize values before committing a document import. Enforce limits in editor input and decoder. Database inspection should show a bounded summary when values exceed projection limits; this is not data deletion.

### 4.3 Identity and revision

A `SourceId` UUID identifies the opened source within a workspace. A `GraphRevision` is a monotonically increasing session-local counter incremented after accepted changes or refresh; it is not a database commit ID. A `SessionId` changes on open/close/reopen. All worker responses carry session and revision identifiers. Graph handles and selection are scoped to the current source, not global. For database IDs see §11.4. Layout coordinates are associated with IDs and a source identity, not with array positions or display names. Handle invalidated IDs by clearing selection or orphaning a saved position, never by assigning it to the nearest node.

### 4.4 Display conventions

Caption resolution: nonempty string property `name`, then `title`, then `label`, then first sorted label, then short ID. All labels remain visible in inspector. Unlabelled nodes get a neutral color; multi-label nodes choose the first sorted label for default color unless an explicit style rule overrides it. Display values are formatted without modifying underlying values. Undirected edges have no arrow; directed edges have a clear arrow. Empty graphs are valid and editable.

## 5. Storage contract and document implementation

### 5.1 Capabilities

Do not create a giant universal database abstraction. Define a small core interface whose operations correspond to actual use cases. Distinguish graph retrieval, editing, document save and native query execution. A capability set includes `read`, `edit_nodes`, `edit_edges`, `edit_labels`, `edit_edge_direction`, `edit_edge_type`, `edit_edge_endpoints`, `supports_undirected`, `supports_untyped_edges`, `supports_null`, `supports_graph_properties`, `native_query_languages`, `atomic_batches`, `partial_reads`, `explicit_save`, `undo_policy`, `read_only`. Property types and constraints may vary by entity and operation; capability checks are not a guarantee of transaction success.

Conceptual synchronous worker-side interface (the desktop dispatches it asynchronously):

```rust
pub trait GraphStore {
    fn capabilities(&self) -> Capabilities;
    fn info(&mut self) -> Result<SourceInfo, StoreError>;
    fn page_nodes(&mut self, req: NodePageRequest) -> Result<NodePage, StoreError>;
    fn page_edges(&mut self, req: EdgePageRequest) -> Result<EdgePage, StoreError>;
    fn get_node(&mut self, id: &NodeId) -> Result<Option<NodeView>, StoreError>;
    fn get_edge(&mut self, id: &EdgeId) -> Result<Option<EdgeView>, StoreError>;
    fn project(&mut self, req: ProjectionRequest) -> Result<GraphProjection, StoreError>;
    fn apply(&mut self, batch: EditBatch) -> Result<EditReceipt, StoreError>;
}
```

`NodeView` and `EdgeView` can contain bounded unsupported-value summaries. `SourceInfo` includes graph name, kind, read-only status, revision and optional known counts. `ProjectionRequest` includes explicit seed IDs or a bounded initial sample, direction and label/type filters, hop limit and node/edge caps. `GraphProjection` contains endpoint-closed records, `coverage` (`Complete`, `Partial`, or `Truncated`), reason, source revision, and requested versus returned counts. It may include nodes with unavailable properties but must identify them. `NodePage` and `EdgePage` carry cursor/offset, counts if known, and revision. Stable sort by source-native ID with deterministic tie breaking. Cursor validity ends when revision changes. No fabricated total counts.

`QueryExecutor` is a separate optional worker service, not a method that every store must implement. File-specific save is handled by the document store/controller, not by `GraphStore::apply`. No trait-object requirements such as `Send + Sync` for Grafeo sessions: the dedicated worker may own them without sharing. These signatures are product contracts, not assertions about external APIs.

### 5.2 Projection and pagination rules

Default graph view opens a complete graph only if below **1,000 nodes and 4,000 edges**; otherwise display a deterministic initial subset, with a persistent badge describing scope. Initial node sample 200; request edges between included nodes up to cap. If counts are expensive or unavailable, use cap+1 detection rather than materializing everything. User may expand to a hard configurable cap (default 5,000 nodes, 20,000 edges); there is no unlimited render button. Node and edge tables use 100-row pages (25–500 configurable) and retain selection by ID. Document store supports a complete in-memory graph independently of the visible subset. Grafeo queries must be bounded by API and engine settings; do not fetch all graph records on open. Expand selected nodes by one hop, deduplicate by ID, and report omitted neighbors when capped. No hidden inference of edges from a filtered node list unless explicitly requested via an induced-subgraph action.

### 5.3 Edit batches and validation

Represent edits as explicit commands, not arbitrary mutable data binding. Required variants: create/delete node, add/remove label, set/remove node property, create/delete edge, set/remove edge property, change document edge type, direction and endpoints; optionally set/remove graph property for document sources. A `DeleteNode` specifies `Restrict` or `Cascade`; default restrict when incident edges exist, confirmation before cascade including full incident count when available. Create commands carry a request-local ID or temporary handle; adapter returns final canonical IDs and changed/deleted IDs. Multiple operations can reference handles created earlier in the batch. Validate against expected session/revision, capabilities, IDs, value types and endpoint closure. Validate sequentially against the prospective state. If any command fails, nothing in the batch is accepted; return an error with command index. For a database, use one actual engine transaction. For a document, stage changes and publish atomically (copy-on-write touched records or validate/rollback journal; a whole graph clone is permissible only in early small-fixture prototype, not on every keystroke).

`EditReceipt` contains committed revision, generated ID mapping, affected IDs, invalidated projections and an optional inverse batch for undo. Editing UI remains in a pending state until receipt arrives. No optimistic graph mutation that could diverge from storage. `StoreError` distinguishes invalid input, not found, conflict, read-only, unsupported capability, constraint violation, conversion failure, resource limit, I/O, engine and cancellation. Preserve source errors for logs without leaking sensitive property content by default.

### 5.4 Documents and history

`DocumentStore` owns a canonical `GraphData` and indexes. On load, parse/validate before changing current session. Each accepted command batch updates data, marks graph dirty and enters undo history. Undo/redo stores inverse operations including cascade-deleted edges, exact prior property presence, direction and labels. Undo a node deletion restores the exact node and edge IDs; redo repeats original intent. Undo/redo bounded to 100 batches or 64 MiB history, oldest entries evicted with notification. New changes after undo clear redo. Graph revision always increments even on undo; dirty flag compares a saved history state token (not revision) or content fingerprint. Save establishes a new clean checkpoint. Do not conflate workspace dirty state with graph dirty state. Closing a dirty graph prompts Save / Discard / Cancel; failed save keeps the source open and dirty. Closing the workspace with unsaved view edits prompts separately.

### 5.5 Save and external modification

Graph file save serializes to a sibling temporary file, validates output if practical, flushes, syncs file, performs atomic platform-appropriate replacement, and syncs parent directory where supported. Do not delete the destination first; on Windows use a verified replacement strategy or fail safely. Preserve original permissions as appropriate, and reject unsafe symlink replacement unless user explicitly resolves the target. Store a fingerprint (size, mtime and SHA-256 when necessary) on open/save. If disk content changed since open, refuse overwrite by default and offer Save As, reload after confirmation, or explicit overwrite with backup. Avoid promising concurrency guarantees against hostile simultaneous changes; detect ordinary edits immediately before replacement. New files never overwrite silently. Partial files and import failures leave originals intact. Atomicity tests must include injected I/O failures. No periodic autosave of graph documents in 1.0; workspace metadata can autosave separately.

## 6. GraphJSON document format

GraphJSON is a descriptive name, not a single universal standard. Constellation defines a versioned, lossless dialect (`constellation.graphjson`, version 1), plus a separate importer for a common plain JSON nodes/edges shape. Do not market the latter as universally compatible. The native format is documented publicly in `docs/formats.md` and an accompanying JSON Schema file. Use UTF-8. Extensions: `.graphjson`, `.json` (inspect content, never infer from extension alone).

### 6.1 Native schema

```json
{
  "format": "constellation.graphjson",
  "version": 1,
  "graph": {
    "properties": {"title": {"type": "string", "value": "Commerce"}},
    "nodes": [
      {"id": "order", "labels": ["Aggregate", "Entity"], "properties": {
        "name": {"type": "string", "value": "Order"},
        "priority": {"type": "i64", "value": "9223372036854775807"},
        "active": {"type": "bool", "value": true},
        "score": {"type": "f64", "value": 0.9},
        "created": {"type": "date", "value": "2026-11-15"}
      }},
      {"id": "payment", "labels": ["Service"], "properties": {
        "name": {"type": "string", "value": "Payment"}
      }}
    ],
    "edges": [
      {"id": "rel-1", "source": "order", "target": "payment",
       "relationship": "USES", "directed": true, "properties": {}},
      {"id": "rel-2", "source": "order", "target": "payment",
       "relationship": null, "directed": false, "properties": {}}
    ]
  }
}
```

All top-level fields, graph fields and record fields shown are required. Empty arrays/maps are allowed. Unknown fields in a native v1 document are rejected unless explicitly defined in a future backward-compatible extension; this avoids silently discarding unknown domain data. Unknown format or version is an error. Duplicate JSON object keys at any level are errors, including property keys; use a custom serde visitor or equivalent that detects duplicates before collecting into a map. Duplicate IDs, dangling endpoints, malformed typed values and duplicate labels are errors. Node/edge order is canonical lexicographic ID order; labels and property keys sorted. Preserve semantics, not byte-identical whitespace. Export pretty-printed UTF-8 with LF and terminal newline.

### 6.2 Typed value encoding

| Type | JSON value field |
|---|---|
| `null` | Field `value` is JSON null |
| `bool` | JSON boolean |
| `i64` | Canonical decimal string, no leading plus, no leading zeros except zero; checked i64 |
| `f64` | JSON number, finite, round-trip precision, negative zero preserved |
| `string` | JSON string |
| `date` | Canonical date string |
| `timestamp` | UTC RFC 3339 string, at most six fractional digits |
| `list` | Array of typed value objects |
| `map` | Object with typed value objects |
| `vector` | Array of finite JSON numbers converted with checked f32 semantics |

A value has exactly `type` and `value` fields. `null` must be explicit, not omitted. Reject fractional integer strings, numbers beyond bounds, and vector components outside finite f32 range. Generate round-trip f32 values, not arbitrary rounded decimal approximations. Verify the serde_json configuration round-trips finite f64 bit patterns, including signed zero. Use custom serialization where necessary. Tests must exercise i64 extrema, mixed lists, nested maps, Unicode, dates, null and vectors.

### 6.3 Plain JSON importer

Recognize only a documented shape with top-level `nodes` and `edges`, optional graph `properties`; node fields `id`, optional `label` or `labels`, optional `properties`; edge fields optional `id`, `source`, `target`, optional `type` or `relationship`, optional `directed` (default true), optional `properties`. Strings and signed integer IDs are accepted; normalize integer IDs to decimal strings and reject collisions such as `1` versus `"1"`. If both singular/plural labels or type aliases occur, require semantically equal definitions or reject. IDs absent on edges get deterministic generated IDs based on input order, avoiding collisions with explicit IDs. Missing node ID is invalid. No implicit graph inferred from endpoints. Plain JSON properties map null/bool/string/number/list/map recursively; integral JSON tokens become i64 if representable, other finite numeric tokens f64; out-of-range integers are rejected rather than rounded. Dates and vectors remain strings/lists unless explicitly typed through native v1. Unknown input keys cause an actionable report and abort strict import; do not silently flatten arbitrary D3-style objects or Cytoscape data. Additional dialects can be added as codecs later. Save imported documents as native GraphJSON by default, explicitly offering Save As instead of silently rewriting a plain source into a different format. Show the source dialect in status.

## 7. GraphML codec

Implement the ordinary single-graph subset of GraphML 1.0, following the specification and primer [R5, R6]. Use a streaming, namespace-aware parser and an explicit structural state machine. Do not parse XML via regular expressions. Accept default namespace or prefixed GraphML namespace, and XML declarations; reject DTDs, external entities, external graph references and attempts at network resolution. Support UTF-8, including BOM; if another encoding is unsupported, report it explicitly. Enforce file size, depth, element counts and attribute lengths.

### 7.1 Supported ordinary GraphML

- One top-level `graph`, optional graph `id`, mandatory `edgedefault` of `directed` or `undirected`. Accept edges declared before nodes via a validation pass after parsing. Per-edge `directed` overrides the graph default.
- `node id`, `edge source/target`, optional edge `id`; generate deterministic IDs for missing edge IDs, avoiding explicit ones. Preserve GraphML node and edge IDs as canonical document IDs. Map mixed directions, loops and parallel edges exactly.
- `key` declarations with `id`, `for` (`node`, `edge`, `graph`, `all`), `attr.name`, `attr.type`, optional `default`. Missing type uses string; missing name uses key ID with a diagnostic. Use `data key` values by scope. Reject duplicate key IDs, unknown data keys, repeated property assignments and overlapping key declarations that ambiguously map to the same property. Apply defaults to relevant entities lacking data. Defaults become effective values in the canonical model; report that key/default declarations themselves are not preserved as XML structure.
- Types: `boolean` (XML true/false/1/0), `int` (i32), `long` (i64), `float` (finite f32 widened to f64), `double` (finite f64), `string`. Preserve string whitespace; trim only numeric/boolean lexical whitespace permitted by XML types. Strictly check integer bounds. `NaN` and infinities are unsupported by the canonical model.
- Graph-level data is preserved as graph properties. Plain GraphML has no standardized LPG labels or relationship type; ordinary data named `label` or `type` is preserved as a property, not silently elevated to a label/type. Provide an explicit optional import mapping dialog for those fields only if implemented and tested; default is no inference.

Nested graphs, ports, hyperedges, multiple top-level graphs, endpoint ports, complex XML children in data, yFiles graphics and other extension semantics are outside the ordinary subset. In strict mode, report and refuse unsupported content before opening an editable session. Permit an explicitly labeled **lossy import** for nonstructural unknown graphics/metadata only if the user can see exactly what will be omitted; no flattening of nested graphs, ports or hyperedges. The MVP may omit lossy import entirely. Never silently omit graph structure. Comments, XML prefix choices and formatting are not round-tripped; document semantic equivalence, not XML identity. Treat descriptions as nonstructural metadata that requires an explicit warning when discarded or preserve via a documented codec metadata field. Do not confuse XML parse success with complete GraphML support.

### 7.2 Export modes

**Extended GraphML (default for lossless Constellation exchange).** Produce standard GraphML structure with XML-safe generated IDs if canonical IDs cannot legally be represented in GraphML. Store original IDs in reserved keys where required, including IDs colliding across node/edge namespaces. Use reserved key declarations with `attr.name` `constellation.version` (graph, value `1`), `constellation.original-id` (node/edge), `constellation.labels` (node), `constellation.relationship` (edge), `constellation.typed-properties` (graph/node/edge). Reserve these names only when the graph version marker is recognized. Values are XML-escaped text: original ID string, JSON array of labels, JSON string or null for relationship, JSON object of typed values as in §6.2. Include typed-properties even if empty; include labels and relationship even if empty/null. No ordinary properties may be duplicated outside the typed-properties map in the extended v1 writer; third-party viewers see graph topology plus extension data, not a conventional flat property table. This is a deliberate trade-off for deterministic lossless interchange. The reader must not treat a plain input containing names beginning `constellation.` as an extension without the version marker. When marker is present, reject malformed or ambiguous extension records; do not silently mix conflicting ordinary and extended properties. Unknown extension versions fail. Preserve edge directions using standard GraphML attributes. Map XML node references to canonical node IDs before resolving edges. Graph ID is generated unless preserved in separate codec metadata; it is not graph data identity.

**Portable GraphML.** Produce standard keys/data for representable scalar properties only. A property's type must be uniform per key per scope; i64 and f64 remain distinct, and `long`/`double` are used for their respective types. Validate XML characters and identity. Reject null, lists, maps, vectors, dates, timestamps, labels and relationship types if preserving them would require an extension; show conversion report. Offer explicit user-approved transforms only if implemented: e.g. encode dates as strings, drop labels, copy type into a nominated property. Do not perform conversions automatically. The report lists affected entities/keys and counts. Strict mode writes nothing on incompatibility. If the user saves a loaded portable GraphML document and their edits introduce extended features, ask whether to Save As Extended GraphML or native GraphJSON, not silently change its format.

### 7.3 GraphML example

```xml
<?xml version="1.0" encoding="UTF-8"?>
<graphml xmlns="http://graphml.graphdrawing.org/xmlns">
  <key id="d0" for="node" attr.name="name" attr.type="string"/>
  <key id="d1" for="edge" attr.name="weight" attr.type="double">
    <default>1.0</default>
  </key>
  <graph id="G" edgedefault="directed">
    <node id="n1"><data key="d0">Orders</data></node>
    <node id="n2"><data key="d0">Payment</data></node>
    <edge id="e1" source="n1" target="n2"/>
    <edge id="e2" source="n1" target="n2" directed="false"/>
  </graph>
</graphml>
```

Expected: two nodes, two edges, one directed and one undirected, both weight f64 1.0. No automatic labels or relationship types. Round-trip to native GraphJSON and extended GraphML must be semantically identical.

## 8. Conversion, import and export use cases

Distinguish opening a source from importing another graph into the current source, and exporting a copy from saving. Use a single `ConversionReport` type with severity, code, location/entity ID, field/type, count and proposed resolution. Show the first 100 details plus aggregate counts; allow saving complete report as JSON. Errors prevent writing. Warnings require explicit confirmation where they imply data loss or incompatible semantics. Always perform a preflight before starting a destination transaction.

Required operations:

| Operation | Behavior |
|---|---|
| Open file | New independent document session; parse and validate first |
| Open Grafeo | Native database session; do not import a copy |
| Import file into document | Append with ID collision check; default reject collisions; optional explicit remap with complete endpoint mapping |
| Import file into Grafeo | Convert supported graph subset, transactional insert, show source-to-native ID mapping |
| Export current view | Export endpoint-closed visible projection, explicitly mark that it is a subset in dialog |
| Export whole graph | Read consistent complete graph or refuse if over export limits; never label a sample as complete |
| Save document | Save full document, not visible view |
| Save workspace | Save visual settings only |

For Grafeo import, initial compatibility rules: only directed edges with explicit nonempty type; no graph-level properties unless there is a verified native representation; labels and property types must be representable by the pinned engine; verify null-versus-absence, vectors, nested types and temporal conversion by round-trip tests. Do not assume that canonical values are all supported. Native internal IDs are allocated by the engine; never force imported string IDs into native numeric IDs. Import report maps source IDs to committed target IDs. No implicit merge by display name. An explicit normalization option may assign a user-selected type to untyped edges or orient undirected edges from serialized source to target, but must show semantic changes and require confirmation. Do not create two directed edges as a silent approximation to an undirected edge. A lossless import may legitimately fail because storage capabilities differ. No insertion of reserved Constellation metadata into arbitrary existing databases without explicit opt-in (deferred). Large imports exceeding configured transaction memory limits must be refused with a clear message; no silent non-atomic batching. Provide a bounded transactional import (default max 20,000 nodes, 80,000 edges or 64 MiB input) with progress and rollback on failure. Import into a new database uses a fresh path; if import fails, close and retain or clean up only files known to have been created by this operation, never delete an existing database or its WAL.

## 9. Desktop UX and visual design

The [interactive workbench mockup](constellation-workbench.html) is the visual and interaction reference. Its graph and table are example data. Production commands operate on the active source through the existing document and Grafeo adapters.

### 9.1 Main window and document lifecycle

Use a native single-document interface. Each top-level window owns a source, selection, undo history, saved views, camera, query editor, results and pending operations. New Window opens Welcome. Open uses an empty window when available for that operation and opens a new window when invoked from a populated document. Selecting an already open source brings its window forward. New Graph creates an editable untitled document. Opening another graph preserves unsaved work in the original window. Close applies the dirty-document and workspace checks to the selected window. Route asynchronous results, native dialogs, keyboard events and close requests to their originating window.

| Region | Contents |
|---|---|
| Application menu | File, Edit, View, Workspace, Tools, Window and Help. Linux and Windows show an in-window menu bar. macOS uses the system menu for the focused document. Window lists the open documents. |
| Document header | Source name, source kind, a text label for the current access mode, an **Enable editing** action for read-only sources, and grouped 2D, 3D and Data selectors with a visible active state. |
| Explorer | Saved views, label and relationship filters, and searchable entities. Filter swatches use the canvas colors. |
| Canvas | The largest surface. Show the active view, visible scope, frame/fit controls, and directional edges. Use soft highlights on nodes and a distinct ring for selection. Dense scenes keep the bounded renderer. |
| Inspector | Selection caption, labels, ID, typed property rows and incident relationships with direction and endpoint names. |
| Console | A collapsible center-column dock below the canvas for database sessions. It contains query text, dialect execution, parameters and results. |
| Status | Source access, operation feedback and visible graph counts. Qualify database counts by the projection scope. |

Use Material-inspired tonal surfaces, rounded controls, charcoal panels, a violet selection accent, mint query actions and distinct node-label colors. Provide a light appearance and visible keyboard focus. Preserve space for the canvas at 1024 × 768. Side panels and the console can be collapsed independently. Keep labels or shapes alongside semantic colors. Maintain the native software renderer and local fonts.

### 9.2 Menu, keyboard and file selection

| Action | Shortcut (Cmd on macOS, Ctrl elsewhere) |
|---|---|
| New graph / new window | Cmd/Ctrl+N / Cmd/Ctrl+Shift+N |
| Open graph, workspace or database | Cmd/Ctrl+O |
| Close current window | Cmd/Ctrl+W |
| Save / Save As | Cmd/Ctrl+S / Cmd/Ctrl+Shift+S |
| Undo / redo | Cmd/Ctrl+Z / Cmd/Ctrl+Shift+Z |
| Search | Cmd/Ctrl+F |
| Fit graph | F (canvas focused) |
| Delete selection | Delete (canvas focused, confirmation as necessary) |
| Cancel gesture/dialog | Esc |
| Run query | Cmd/Ctrl+Enter (query focused) |
| Select all visible | Cmd/Ctrl+A (canvas focused) |

Open, Save As, workspace save, append, native database create/open/import and exports launch an operating-system file chooser directly, parented to the invoking window. Use operation-specific titles, file filters and suggested output names. Cancel returns to the same view, selection and draft. The chooser handles path entry and browsing. After selection, apply the existing conversion preflight, source fingerprint and overwrite rules. Keep native file selection separate from editing a node or confirming a database mutation. Respect native text editing and IME.

Existing graph files, Grafeo databases and workspace sources open read-only by default. New sources start writable. **Open for Editing…** and `open --writable` request write access to the underlying source, including through a workspace. A denied request shows the reason and the resulting access mode. Switching perspective preserves access. Returning to an already-open document preserves its session, and **Enable editing** upgrades the open document in place.

### 9.3 Source explorer

Display source type, basename, mode (read-only or writable), graph revision/dirty status, known total counts and visible counts separately. Show labels and relationship types with counts; for partial database views, label them as **visible** counts unless a separate bounded database-wide aggregation has succeeded. Search by label, ID and scalar caption/property text in loaded projection; separate explicit search against the whole database through a bounded adapter operation if supported. Search is case-insensitive Unicode text matching for labels/captions, exact ID lookup supported. No regex search requirement. Clicking result focuses node, selects it, and opens inspector; if outside view, request bounded neighborhood expansion. Label/type checkboxes filter visible graph; hiding a node hides incident edges, without deleting anything. Empty selection and empty graph have explicit empty states. Saved views list can create, rename, duplicate and delete views, with confirmation where required.

### 9.4 Inspector and editing dialogs

Node inspector: immutable canonical ID, labels as editable chips/list, properties table with key/type/value, add/edit/remove controls, incident relationships grouped by incoming/outgoing/undirected. For database sources, fetch full incident counts separately if possible; never treat visible incident edges as the full set when deleting. Edge inspector: ID, endpoints with navigate action, type, direction, properties. Editing operations have explicit Apply/Cancel or commit on confirmation, not on each keystroke. A property key rename is atomic remove+set and checks collision. Null is a distinct option. Provide editors for boolean, i64, finite f64, text, date, timestamp, vector (numeric list with dimension preview), list/map (typed JSON editor with validation). Unsupported database value shows read-only summary and type; do not serialize it back as a string. Multi-selection inspector shows counts and common type, supports delete and optionally bulk set of a property through a single edit batch. Mixed property values show `Multiple values`, not empty-string substitution.

Node creation: toolbar opens dialog for labels and optional name; on success place near canvas center or clicked location. Edge creation: toggle mode, select source then target, show dialog for direction and relationship type; confirm, with loop/parallel edges explicitly allowed. In 2D, dragging from an edge handle is optional; the explicit mode is required. In 3D, creation of a node/edge can use the same dialogs; 3D manual reposition is not required (see §14). Delete prompts specify affected entities, cascade consequences and whether database undo is unavailable. Graph mutations through forms are applied only after store acceptance.

## 10. Application state, worker and synchronization

Use Iced's Elm-style message/update/view architecture. Keep a single authoritative desktop state plus store worker. The UI thread performs layout of widgets, handles gestures and renders prepared scene data. It MUST NOT perform unbounded file IO, database queries, graph parsing, large imports, layout iterations or graph analysis. Small state updates and cheap projection/style calculations are fine.

```rust
struct AppState {
    session: Option<SessionState>,
    scene: SceneState,
    workspace: WorkspaceState,
    selection: Selection,
    inspector: InspectorState,
    jobs: JobRegistry,
    dialogs: DialogState,
    notifications: Vec<Notification>,
    theme: AppTheme,
}
```

State machine: `Welcome -> Opening -> Ready -> Closing -> Welcome`; opening failure returns to previous Ready/Welcome without data loss. Store worker serializes source operations (single owner, bounded request/response queues). Layout and algorithm work use a separate compute worker or bounded thread pool, immutable graph snapshots, cancellation tokens and generation numbers. No sharing mutable database sessions with render code. Use Iced `Task`/subscription integration with nonblocking delivery. Choose a simple tested bridge (e.g. bounded async channel and worker threads); do not introduce a full async server runtime for desktop state. All jobs carry `SessionId`, requested revision and unique `JobId`. On close or source change, invalidate outstanding jobs; late results are discarded. On revision change, stale analysis/layout results are discarded or shown as stale without applying coordinates to changed data. At most one active store mutation or query per session; disallow conflicting actions until it completes. Worker panics/errors must restore a coherent UI state, not leave indefinite spinners. Use bounded queues, coalesce refreshes and viewport updates; report queue saturation rather than unbounded memory growth.

### 10.1 Projection reconciliation

After accepted edits, reconcile by stable IDs or request a fresh projection. Preserve camera and positions of unchanged IDs. New nodes get deterministic nearby positions (or center) then optional local layout. Deleted nodes remove incident edges and selections. Raw database queries may change arbitrary graph state: invalidate projection and table cursors, reset undo barrier, refresh using prior surviving seeds, and show that counts/layout may have changed. If refresh fails after a successful commit, report **commit succeeded, refresh failed**, mark view stale and disable further destructive editing until refresh succeeds. Never report a transaction as rolled back solely because refreshing the UI failed. Explicit Refresh increments revision and clears stale projections.

## 11. Grafeo embedded adapter

### 11.1 Integration spike before UI work

Build a real adapter test executable against the exact tagged v0.6.3 source/crate. Validate the following in a temporary directory: create/open/close persistent database, WAL recovery after process termination, open existing database without writing, enumerate nodes and edges with bounded paging, retrieve nodes/edges and incident relationships, create multiple labels, create parallel edges/self-loops, set/remove properties, add/remove labels, transaction rollback, cascade delete, execute both GQL and Cypher with parameters, decode entity-valued results, reopen and identify native IDs, and inspect unsupported properties without modifying them. Record actual method signatures and capability results in `docs/implementation-notes.md`. Some online rustdoc pages may describe older releases; tagged source and compiled tests are definitive. Do not depend on private internal structures unless explicitly justified and pinned; prefer documented public API [R1, R3, R7, R8].

### 11.2 Open/create lifecycle

`GrafeoDB::new_in_memory()` is useful for tests; `GrafeoDB::open(path)` is the documented persistent entry point [R4, R7]. Create and open are distinct UI commands. Create requires a nonexistent destination path; do not pre-create a directory where the `.grafeo` file should be. Opening requires an existing path and verified supported file format, not a potentially auto-creating call for a typo. Use explicit read-only engine mode where available and tested; otherwise do not advertise read-only safety (block read-only open until supported). Default existing database open is read-only, with an explicit reopen writable action and clear warning that edits commit immediately. For older databases, upstream 0.6 may migrate on writable open. Never perform silent migration: detect version using supported metadata or require user confirmation and verified backup before any potentially migrating open. If format detection cannot be made safe, refuse unsupported/ambiguous files and tell user how to migrate externally. Do not attempt to open a live database copied without its WAL; document safe backup procedure using the engine or closed consistent files. Detect lock conflicts using supported engine/filesystem behavior; no bypass of locks. Warn that database and sidecars require a writable parent directory for writable mode. Preserve WAL/spill sidecars. Do not edit the file directly. Close by waiting for active work, closing/checkpointing via the engine, surfacing failures and releasing handles. Record actual durability behavior, including the distinction between committed data and checkpointed file contents. No automatic deletion of engine sidecars.

### 11.3 Data model and compatibility

MVP adapter operates on default LPG graph only. If the engine supports additional named graphs/RDF, do not erase them or falsely claim they are visible. Clearly display that scope; if catalog/model cannot be safely determined, refuse unsupported access. Native relationship direction is treated as directed and type required unless the spike proves otherwise; capabilities must match engine. Support direct creation/deletion, property modifications, label add/remove where proven. No direct in-place endpoint/type/direction modification unless verified native atomic support; disable unsupported actions and explain that deleting/recreating changes identity. Do not implement as hidden delete/recreate. Native graph-level metadata is not assumed. Respect constraints and schema validation; expose engine errors and roll back failed batch. Opening an existing graph must not inject labels, properties or application IDs.

### 11.4 Identity mapping

Map Grafeo node/edge identity to opaque canonical IDs using a stable lossless encoding of the native ID type, e.g. `g:n:<native-id>` / `g:e:<native-id>`, scoped by the current database source and graph. The exact encoding must be verified against the tagged ID API, including full range; do not use unsafe casts, array indices or display names. If a native ID is reused after deletion or not guaranteed stable across reopens, treat affected saved positions/bookmarks conservatively: document engine behavior, never claim permanent cross-database identity, invalidate unresolved mappings after destructive raw queries, migration or source replacement. New entity IDs come from actual create results. Document export uses these opaque IDs as stable IDs within that exported graph; reimport allocates new native IDs and reports mapping. Native IDs and arbitrary source IDs are distinct, not mapped by adding reserved data to the graph. Use source fingerprint/identity plus read validation for workspace association; if uncertain, retain camera/style settings but require explicit rebind before applying entity-specific positions. A single projection cannot accidentally merge nodes from different sources or graph scopes.

### 11.5 Read paths

Use a bounded, deterministic query or documented scan/page API to enumerate records; avoid materializing unbounded results, especially on startup. If native snapshot facility exists, use a consistent snapshot for multi-read projection/whole export; otherwise use a verified read transaction. Use direct get-by-ID and neighbor APIs where documented. Bind parameters for generated queries (filters and IDs), not string interpolation of labels or values; identifiers require supported escaping/validation if they cannot be bound. For read-only generated queries use fixed templates. Select nodes first, then include edges only when both endpoints can be included; no dangling relations. Cap+1 detects truncation. For huge-degree nodes, bounded server/engine-side iteration is required; if a native method returns every neighbor, use limited query rather than fetching a potentially enormous vector. Count queries may be asynchronous and bounded; no unbounded statistics on open. Distinguish read failure from absence. Database property conversion must preserve types where supported, surface unsupported values and never round-trip whole entities merely to modify one field.

### 11.6 Writes and transactions

Use real sessions, explicit `begin_transaction`, `commit`, `rollback` (documented [R8]); exact direct operation signatures are established in spike. Use transaction-scoped APIs (not database-level auto-commit convenience methods) for each mutation. All operations in a batch commit together or roll back. Create nodes before dependent edges, and delete incident edges before node when cascading; retrieve full incident edge IDs, deduplicate loops, enforce a configurable cascade limit (default 10,000 edges) and confirmation. A single-node restrict delete must fail if any incident edge exists, including hidden ones. Use per-property set/remove APIs rather than replacing entire maps, preserving unknown values. If an engine constraint rejects a write, propagate it and leave projection unchanged. Verify rollback on an intentionally invalid second command. Do not keep a transaction open while awaiting UI dialogs. Native commits are persisted according to verified WAL settings. A failure during commit is not automatically known to be rolled back; if uncertain, reopen/refresh and surface indeterminate status rather than retrying potentially duplicate writes. No hidden retries of writes.

### 11.7 Undo policy

Document history is full as specified. For Grafeo 1.0, **no global undo/redo of database commits**; show explicit notice in database edit mode. An inverse transaction would not necessarily restore native identity or concurrent database state. Disable undo/redo for committed Grafeo changes rather than pretend they are reversible. Before deletion show database-specific confirmation. Uncommitted dialog edits can be cancelled normally. Optional later property-only undo requires preconditions and verified engine transaction semantics. This is a deliberate product choice, not a limitation of storage abstraction.

### 11.8 Limits and durability

Set actual supported engine memory, query-memory, path-search and spill configuration to documented values (baseline 512 MiB engine target; adjustable to 2 GiB with explicit warning); verify APIs and semantics, including what is a soft versus hard limit. Avoid relying on process address space alone. Reserve sufficient space for checkpoints, which may temporarily need a second copy of data [R4]. Surface disk-full and WAL errors. Store database file and sidecar location in user-selected directory. No app-wide database copy for ordinary operations. No benchmark or platform claim until demonstrated. Optional feature-off build does not depend on `grafeo` or link its engine.

## 12. Query workbench

### 12.1 UI

Show query editor with multiline native text input/editor, language dropdown (GQL, Cypher according to capability), parameter panel (JSON object of typed values), Run, Clear, Copy, history and results. Default sample for GQL/Cypher: `MATCH (n) RETURN n LIMIT 100`. Validate editor nonempty and query size <= 64 KiB; actual parsing is engine responsibility. No custom syntax parser required; optional syntax highlighting is nonblocking enhancement. Keep query text on errors, show engine error message with line/column when available, duration, rows returned/displayed, graph result counts and truncation reason. Do not include property values in logs by default. Parameter decoding uses typed model; unsupported parameter types fail before execution. Use verified engine parameter binding and native language selection; no manual string replacement.

### 12.2 Read-only and write safety

Read-only existing database uses actual engine read-only access. A query console is arbitrary code in the graph query language and may mutate graph/catalog/session state. Do not implement a keyword-based safety check and call it read-only. On writable sources, running arbitrary console statements requires an explicit confirmation that the statement may mutate data or schema and cannot be undone. If a verified engine-enforced read-only transaction/session is available, expose a default read-only query mode and explicit writable mode; otherwise require confirmation on every arbitrary writable console execution. Generated bounded browsing queries use fixed known read operations. Do not enable file-loading procedures or external-network features unless explicitly documented and tested safe; default no outbound network. Accept only one user execution request at a time; use native statement semantics, refuse multi-statement/session/catalog-changing commands if the engine API provides reliable classification or separate safe mode. If classification unavailable, treat every writable console execution as unrestricted for that database, warn clearly, and invalidate scope on any result. No automatic rerun. Raw query changes do not enter document history.

### 12.3 Query result types

Represent results as column names and ordered cells; columns may repeat, never collapse them into a map and lose data. Cell variants: scalar typed value, graph node reference, edge reference, path/sequence of graph entities where identifiable, list/map of results, null, unsupported bounded display. Use tagged upstream result variants, not regexes on debug strings. Preserve original engine IDs and use adapter fetch to resolve endpoints if necessary. Table supports copying cell/row and exporting visible results as JSON; no CSV required. Result counts may be truncated; do not label them total if unknown. Default max rows 1,000, max displayed cells 20,000, result payload budget 16 MiB. Prefer supported streaming/bounded result API; note that post-execution row truncation does not bound engine memory. Configure engine resource limits and reject/query-confirm operations whose execution cannot be safely bounded. For arbitrary nonstreamable query, engine-configured memory limits are mandatory; document actual restrictions and provide test evidence. Do not blindly append `LIMIT` to arbitrary statements because it changes syntax/meaning.

### 12.4 Graph visualization of results

For entity-valued rows, recursively gather node/edge/path results, deduplicate by canonical identity, include edge endpoints through bounded lookups; ignore scalar values for graph extraction. If typed path extraction is not supported, retain table result and mark paths not visualizable, rather than fabricating graph edges. Result graph is endpoint-closed and subject to view caps. Present buttons `Show as graph` (replace current view projection) and `Add to view` (union within caps). Query returning scalar values such as `count(n)` shows table only. If an edge returned alone has endpoints not available, show omission reason. Do not infer adjacency from two returned nodes absent an actual edge. Query results are a view, not a new persistent graph unless exported explicitly. After a potentially mutating query refresh source/IDs first; if result refers to deleted entities, mark stale and exclude them from visualization.

### 12.5 Job cancellation and resource behavior

Run queries in worker; UI stays responsive. If engine supports genuine cooperative cancellation, wire it and verify cancellation behavior. Otherwise show `Stop waiting` or `Discard result` (not `Cancel query`) to discard eventual UI display while engine continues; keep source busy and do not close handle prematurely. A writable query may commit even after result discarded; always reconcile source. No killing worker threads or aborting process to simulate rollback. Warn before closing during a long operation and wait for safe completion or explicit process exit with documented risk. File imports/layouts/analyses implement genuine cooperative cancellation before publish; database transaction imports check cancellation between batches/records and rollback before commit.

### 12.6 History

Retain up to 100 query texts per source, with language/time and success/error status, local workspace only. Parameters not persisted by default (may contain sensitive values). Provide clear-history control and setting to disable history. Never auto-execute on reopen. Saved queries are explicit names and text, separately from transient history.

### 12.7 Example integration scenario

Create a temporary database with `Order` and `Payment` entities and one `USES` edge. Run GQL query `MATCH (a)-[r]->(b) RETURN a, r, b LIMIT 100` (verify syntax with pinned engine), confirm entity extraction and directed topology. Run scalar count query and confirm no fabricated graph. Execute a controlled write query in writable mode, verify committed changes and view refresh. Repeat representative Cypher query. Use actual result decoding from engine; UI tests may consume recorded test fixtures but the adapter integration tests must execute real queries.

### 12.8 Optional document query snapshot (post-1.0)

When a file document is open and Grafeo feature enabled, offer an explicit `Query snapshot` command: validate document compatibility, load into an independent in-memory database, map temporary native IDs back to document IDs, execute read-only queries using verified engine enforcement, display results as projections. Snapshot revision invalidates on document edit. Writes are not propagated back; no hidden conversion or persistent DB creation. This feature is not required for opening, editing or analyzing files and is not part of MVP gates.

## 13. Visualization architecture

The canvas is a graph editor, not a static plot. Use Iced Canvas and the Tiny-Skia backend. All geometry is computed in Rust. Build an immutable `SceneSnapshot` from the current `GraphProjection` and visual state. Dense arrays use stable index-to-ID mappings: positions, radii, colors, flags, edges as endpoint indices, optional label text. Store selected IDs separately. Avoid cloning property maps or rebuilding a graph database for each frame. Render with a consistent coordinate system, independent of OS window dimensions and DPI. Iced canvas coordinates are logical pixels; convert once when device scaling is required. Respect canvas bounds and clipping.

### 13.1 Visual state

```rust
struct ViewState {
    id: ViewId,
    name: String,
    scope: ViewScope,
    positions_2d: BTreeMap<NodeId, Vec2d>,
    positions_3d: BTreeMap<NodeId, Vec3d>,
    pinned_2d: BTreeSet<NodeId>,
    pinned_3d: BTreeSet<NodeId>,
    camera_2d: Camera2d,
    camera_3d: Camera3d,
    filters: FilterSpec,
    style: StyleSpec,
    mode: ViewMode,
}
```

Coordinates are finite f64, bounded absolute value (initially 1e9). All matrix operations must handle degenerate input. A node has independent 2D and 3D positions; switching perspective does not destroy either. Initialize missing 3D positions from 2D x/y with seeded z jitter; initialize missing 2D positions from x/y of existing 3D layout or deterministic placement. This initial projection happens only when positions for target mode do not exist. Separate pin sets. Selection is shared between views and data table, including selected edge IDs. The active selection can contain hidden IDs only if explicitly represented as such; editing a hidden selection requires count confirmation. Filters do not mutate saved graph. Active source revision and scene generation accompany every layout/analysis output.

### 13.2 Style and level of detail

Default node radius 7 logical pixels at normal zoom, with bounded degree/metric scaling (e.g. 3–22 pixels, excluding camera scaling). Color by label; deterministic palette assignment, with legend. Edge color muted; arrowheads and selected state clear. Draw self-loops as offset circular arcs and parallel edges as separated curves or offsets in 2D, ordered by edge ID; no overlapping indistinguishable parallel edges at normal zoom. Render edge type labels only on hover, selection or sufficiently high zoom. In 3D, parallel edge paths use small deterministic screen-space offsets; draw loops as projected arcs anchored to the node. Direction visible in both modes. Label level of detail: always selected/hovered, otherwise when zoom and visible density permit; cap ordinary labels to 150 at default and avoid expensive text layout per frame by caching. Cull outside viewport with margin; selected nodes remain legible. Use separate geometry caches for graph edges/nodes and transient overlay when useful. Invalidate based on scene/camera/style revision; don't cache a stale projection. At high density, allow simplified edges without arrowheads except selected/highlighted edges, visibly indicate LOD. Provide toggles for node labels, edge labels, arrows and graph grid/axis.

### 13.3 Hit testing and selection

Maintain a spatial index or screen-space bins for projected node circles; a linear scan is acceptable initially below 1,000 visible nodes if benchmarks pass. Hit radius = rendered radius plus 4 logical pixels. Pick nearest eligible node in 2D by screen distance, tie by ID; in 3D prefer nearest visible depth, then distance, then ID. Nodes take precedence over edges. Edge selection uses point-to-segment distance (or sampled curved path) with 5 px tolerance, handles self-loops and parallel offsets. In 3D, approximate edge depth consistently and prioritize nearest visible edge where overlapping. No invisible clipped geometry can be selected. Hover updates inspector tooltip, not persistent selection. Click selects one; Ctrl/Cmd-click toggles; Shift-click adds; click empty clears unless modifier. In 2D marquee selection selects node centers inside rectangle; in 3D use click/multi-select, no marquee requirement. Selection in table updates graph highlights and vice versa. A selected edge highlights endpoints; selecting endpoints does not automatically select all connecting edges.

## 14. 2D editor and 3D spatial explorer

### 14.1 2D camera and interaction

World coordinates use +x right, +y up. Screen coordinates use +x right, +y down. For viewport center `c`, camera center `p`, zoom `s`:

```text
screen_x = c.x + (world.x - p.x) * s
screen_y = c.y - (world.y - p.y) * s
```

Implement exact inverse; test round-trip to tolerance. Zoom range 0.02–100 logical pixels per world unit; fit computes center/zoom from visible node bounds plus padding (minimum extent for singleton). Mouse wheel zoom about cursor: calculate world point before zoom, then adjust camera center to keep that point at same pixel. Pan with middle drag or Space+left drag, optional empty-canvas drag when not selecting. Left-drag selected node moves all selected nodes by inverse camera delta; a drag threshold of 4 px prevents accidental movement. Position movement is a visual command, not graph mutation. Pin moved nodes in manual mode; automatic layout respects pins. Ctrl/Cmd-click toggles selection; Shift-drag marquee (or explicit select tool). Esc cancels pending gestures. Mouse double-click node focuses it and reveals inspector; neighbor expansion via explicit action. Fit, zoom in/out, reset and center selection available through toolbar controls. No continuous animation when idle; request redraw only on state changes or active gesture/layout.

### 14.2 3D camera model

3D uses actual 3D coordinates, not fake isometric offsets or a pre-rendered image. Do not add Bevy, WGPU or OpenGL dependency to implement it. CPU project points and lines onto Iced Canvas. Use `glam` f64 vectors/quaternions or a tested equivalent. Choose a right-handed world with +Y up, orbit camera looking toward a target. Default yaw 30°, pitch 20°, distance determined by fit, vertical FOV 45°. Orbit yaw wraps continuously; pitch clamps to ±89° to avoid singularities. Maintain target, distance, yaw/pitch, near/far and viewport. Construct orthonormal forward/right/up basis:

```text
eye = target + distance * (cos(pitch)*sin(yaw), sin(pitch), cos(pitch)*cos(yaw))
f = normalize(target - eye)
r = normalize(cross(f, world_up))
u = cross(r, f)
q = world - eye
x = dot(q, r); y = dot(q, u); z = dot(q, f)
focal = viewport_height / (2 * tan(fov_y / 2))
screen = (cx + focal*x/z, cy - focal*y/z)
```

Visible if `near <= z <= far`; clip edges crossing near/far planes in camera space before projecting, rather than dividing by zero or dropping an otherwise visible segment wholesale. Clamp zoom distance to safe finite range relative to scene extent; choose near plane conservatively (e.g. max(1e-3, distance*1e-4)), far large enough for scene, validate after fit. FOV configurable 25–70° or fixed 45° for MVP. Clip to viewport; never emit NaN/infinite geometry. Projected node radius based on world radius and focal/z with clamp to sensible screen range. Sort nodes back-to-front by z with deterministic ID tie; draw edges behind node glyphs and adjust edge opacity by depth, highlighted paths above ordinary edges where legible. This is a graph-oriented painter's algorithm, not a depth-buffered general-purpose renderer. Occlusion at crossing edges is approximate and should be documented. Use shaded circles (flat fill plus subtle highlight/rim) for spatial depth. Do not claim mesh rendering or physically accurate lighting.

### 14.3 3D interaction

- Left drag empty canvas or explicit orbit tool: rotate around target. Use 0.25° per logical pixel as initial sensitivity. A click without drag selects a node or edge.
- Middle drag / Space+left drag: pan target along camera right/up using distance/focal scaling.
- Wheel: multiplicative dolly toward/away from target (e.g. exp(-delta*0.1)), never move past target or inside invalid near plane.
- Fit graph: compute bounding sphere center and radius, choose distance to fit both vertical/horizontal FOV with 15% padding. Test narrow and wide viewport and singleton.
- Focus selection: center on chosen node or selected nodes; preserve yaw/pitch. Reset restores default orientation and fit.
- Small orientation axes in corner with labels; optional toggle. Show 3D mode and projection type in status.
- Inspector editing works in 3D. Manual geometric editing (dragging nodes in a 3D plane, gizmos and fly-through WASD navigation) is deferred; the first release supports orbit, pan, dolly, focus, selection and automatic spatial layout. A `Pin selected` action retains current 3D coordinate in future layouts; unpin explicit.

The 3D view is not a separate graph. Switching to 2D preserves current selection and graph scope. All graph editing uses the same commands and store capabilities. Test a known tetrahedron with non-coplanar coordinates: rotating must change occlusion and relative projected separations; zoom/pan/fit must be finite. Test points behind camera, near-plane crossing and extreme aspect ratios.

## 15. Layout algorithms

Implement layouts as pure worker computations taking a graph snapshot, initial positions, pins and parameters. Deterministic output for same input, order, seed and iteration budget on the same target (allow small floating tolerance across platforms). Never persist a layout result over a more recent manual move; track view/layout generation and source revision. Do not mutate graph data. Provide progress and actual cooperative cancellation checked at least once per iteration and within long loops. Default layout begins on explicit user action; on first open use inexpensive seeded placement/circular layout and optionally start force layout for modest graph, without blocking initial rendering.

### 15.1 Required layouts

| Layout | Implementation |
|---|---|
| Manual | Existing positions unchanged; new nodes seeded near neighbors or view center |
| Circular 2D | Sorted IDs evenly spaced; radius scales with count, preserve pins |
| Force-directed 2D | Repulsion, spring attraction, damping, gravity and cooling |
| Force-directed 3D | Same physical model in R³, noncoplanar initial positions, same pin behavior |

Optional later grid, hierarchical/DAG, radial and community-specific layouts; not completion criteria.

### 15.2 Force model

Use deterministic seeded coordinates in a small disk/sphere when absent (e.g. seeded PRNG from graph/view ID). Distinct nodes start with non-identical coordinates; deterministic epsilon jitter resolves coincident positions. Use a simple Fruchterman–Reingold style force model or equivalent, documented with units and parameter values. Suggested initial model for `N` nodes:

```text
k = 70 world units                         # desired separation
repulsion(i,j) = k*k / max(distance, eps)  # away from j
attraction(i,j) = distance*distance / k  # toward j for each non-loop edge
accel(i) = force(i) + gravity*(center - position(i))
velocity(i) = damping * (velocity(i) + dt*accel(i))
step(i) = clamp_length(dt*velocity(i), temperature)
position(i) += step(i)
```

Start dt/damping/temperature/force clamps by tuning against fixture. Default iterations 300, max 1,000, gravity low, cooling monotonic, convergence by max movement <0.1 world units for 10 iterations. Record actual chosen values in docs. Clamp positions/velocities, handle NaNs as explicit layout failure with prior state preserved. Ignore self-loops for attraction; parallel edges contribute multiple attractions up to configurable cap to avoid domination. Edge direction irrelevant to geometric forces, not to graph semantics. Optional weight mapping only with explicit positive finite property. Pinned nodes contribute forces but do not move. Isolated nodes remain separated via repulsion/gravity. Handle disconnected components without collapse or unbounded drift. Zero/one/two-node cases must be graceful. 3D initialization and repulsion must not force z=0.

For N<=500, pairwise repulsion is acceptable. For larger views, implement bounded approximate repulsion using a quadtree (2D) / octree (3D), Barnes–Hut criterion `cell_size / distance < theta` (initial theta 0.7), or a documented tested spatial-grid approximation meeting benchmarks. Required: no quadratic full iteration on the default hard cap without explicit measured justification. Tree has finite depth/bucket size to handle coincident points, includes mass and center of mass, never approximates a cell containing the target as self-mass; use exact local contributions. Fixed insertion order; stable outputs. Expose a `Quality` preset only if actual behavior differs. If implementation cannot complete approximation within release budget, cap force layout size explicitly at measured safe threshold and record unmet larger-layout target; do not claim algorithm scales beyond tests.

Worker emits preview no more than 10 Hz, final positions on success, never applies cancelled final state. Preview may be displayed transiently and discarded on cancellation. Save view captures committed layout coordinates, not half-computed preview. Starting another layout cancels previous job; manual drag cancels active preview or increments layout generation. Provide reset positions, pin/unpin, pause/cancel and layout parameters (iterations/spacing at minimum). Use no perpetual physics simulation at idle. Layout history (undo last visual operation) separate from graph undo; at minimum reset/cancel preserves last committed positions.

## 16. Analysis and graph exploration

Algorithms run over an explicitly selected graph scope: `Visible subgraph` (default), or `Whole graph` only when a complete bounded snapshot can be acquired. Always show scope and counts. An analysis result from a partial graph must never be labelled database-wide. Do not mutate properties unless user performs an explicit later save-as-property operation (deferred). Use `petgraph` or well-tested custom algorithms. Construct transient dense index keyed by node ID; preserve original edge IDs for paths, including parallel edges. Undirected edges contribute traversal both ways; self-loop handling explicit. Deterministic tie break by sorted edge/node ID.

### 16.1 Required algorithms

| Algorithm | Semantics and output |
|---|---|
| Degree | In/out counts for directed edges; undirected incident count with self-loop contribution 2; total = in + out + undirected degree |
| Weak components | Ignore edge direction; component ID derived from smallest sorted node ID, isolated nodes included |
| Strong components | Directed arcs; undirected edges contribute both directions; deterministic component IDs |
| Shortest path (unweighted) | BFS by directed traversal by default; optional ignore direction; return exact ordered node and edge IDs, hops, no-path state |
| Shortest path (weighted) | Dijkstra with explicitly chosen numeric edge property; missing value default 1 only if user approves, otherwise error; reject negative/nonfinite weights; allow 0 |
| PageRank | Damping 0.85, uniform start, redistribute dangling mass uniformly, directed arcs + two arcs for undirected nonloop, parallel edges contribute independently, self-loop contributes one transition per stored loop; stop L1 difference <=1e-6 or 100 iterations; output convergence status |

For weighted path, convert i64 to f64 only if exact or clearly warn/reject precision loss; use f64 finite accumulation with overflow detection. Define empty graph results, no path when target unreachable, source=target path length zero. In/out for directed self-loop each increment 1. For undirected self-loop PageRank uses one self-transition per edge by explicit convention; degree counts two. Use tests with known small results, cycles, disconnected graph, parallel edges, undirected loop, zero-weight edges and ties. PageRank should sum to 1 within 1e-6 for nonempty graph, no NaNs for dangling graph, report nonconvergence without silently presenting exact result.

### 16.2 UI integration

Algorithm panel: select algorithm, scope, parameters and Run; progress/cancel. Degree/PageRank output sortable table and option to map metric to radius/color with legend. Components map component IDs to distinct colors. Shortest path uses two selected nodes or explicit source/target pickers, highlights nodes and exact edge path, shows cost/hops and traversal direction. Reverse traversal of a directed edge under ignore-direction mode is clearly annotated, not stored as reversed edge. User can clear overlay or export results table (JSON sufficient). Selection remains intact. Results carry revision and are invalidated on topology edits or relevant property changes. Layout movement alone does not invalidate analysis. Full-graph analysis limit defaults to 20,000 nodes, 80,000 edges and configured memory budget; larger graph requires explicit limit adjustment or scope reduction.

## 17. Data perspective and saved views

Data perspective is a first-class alternative to canvas, not merely a query table. Provide Nodes and Relationships tables, paginated, with columns ID, labels/type, caption/endpoints, property summary. Click row selects entity in shared inspector; double-click focuses graph if visible, otherwise offer expansion. Sort by ID and basic columns for document data; for database only expose sortable columns supported by actual bounded queries. Filter by label/type and search scope. Keep row indices independent of identity. Display loading, empty and error states. Query results are a separate table retaining column order and types. Avoid building a widget per row for entire database; page or virtualize. Multi-select rows supports deletion with same confirmation and batch semantics as canvas.

### 17.1 Workspace format

Workspace metadata is stored as `.constellation.json`, separate from graph files and database. A source may be referenced by multiple workspaces. Use a versioned schema and atomic writes. No hidden persistent copy of graph data. Example (abbreviated only for demonstration; implement full schema with required fields documented):

```json
{
  "format": "constellation.workspace",
  "version": 1,
  "source": {
    "id": "0da17b50-2e5a-4f82-a4ee-1b0e1adecf41",
    "kind": "graphjson",
    "path": "architecture.graphjson",
    "fingerprint": {"sha256": "<64 hex digits for file source>"},
    "graph_scope": "default"
  },
  "active_view": "overview",
  "views": [
    {
      "id": "overview", "name": "Commerce overview", "mode": "3d",
      "scope": {"kind": "all_or_bounded_initial"},
      "positions_2d": {"order": [0.0, 0.0]},
      "positions_3d": {"order": [0.0, 0.0, 0.0]},
      "pinned_2d": [], "pinned_3d": ["order"],
      "camera_2d": {"center": [0.0, 0.0], "zoom": 1.0},
      "camera_3d": {"target": [0.0, 0.0, 0.0], "yaw": 30.0,
                    "pitch": 20.0, "distance": 300.0},
      "filters": {"labels": [], "relationship_types": [], "search": ""},
      "style": {"color_by": "label", "show_labels": true, "show_edges": true}
    }
  ],
  "saved_queries": [], "query_history": []
}
```

Use a typed `ViewScope`: whole-or-bounded-initial, explicit seed IDs + hops, explicit visible IDs, or saved query text reference (re-execution always manual). Do not persist a query result as authoritative graph. Store explicit view caps, filters, style overrides and settings with documented defaults for backward compatibility. Validate finite coordinates, camera bounds, max counts, duplicate IDs and version. Limit 100 saved views, 5,000 stored positions per view by default (or an explicit adjustable limit); do not silently truncate on save. Workspace size cap 64 MiB. Source path relative to workspace where possible; source path relocation dialog validates kind and identity. Workspace metadata may include sensitive file paths/query text; no telemetry, no sync, no passwords/tokens. User can disable history and clear recents.

### 17.2 Workspace behavior

A new document starts with one Overview view. Save Workspace/Save Workspace As explicit; optional debounced autosave only after user chose a workspace path, with errors visible. Opening a workspace resolves referenced graph without mutation, validates fingerprint/identity, loads visual metadata. For changed documents, match surviving canonical IDs only after user confirms source association; warn about missing IDs and keep orphans separately until user removes them. For databases, file hash changes normally after writes; use a documented engine identity if available, otherwise conservative path/file identity and revision validation (§11.4), not a whole-file SHA-256 on every commit. On ambiguous replacement, do not auto-apply entity-specific state. Source Save As changes path only after successful write, prompts to update workspace association; export does not. Reopening a workspace never runs stored query automatically. Multiple view positions independent; switching saves current view state in memory. Graph edits propagate through shared source and invalidate affected stored positions as needed. Workspace save cannot mark graph edits saved. User may choose to close source but retain standalone workspace metadata only after dirty prompts. App preferences (theme, pane widths, recent paths, limits) use platform-standard config directory, versioned JSON, independent of workspace.

## 18. Resource management, security and error handling

Constellation opens potentially untrusted local graph data. Data is inert: no evaluation of property strings, no HTML/WebView, no external resource fetching from GraphML or GraphJSON, no arbitrary command execution, no shell interpolation. Query execution is explicit against user-chosen database. No network listener, telemetry, update check or outgoing network in default build. Treat unknown format/version and unsupported extension as errors. No file traversal through import data: graph properties are not file paths unless user explicitly chooses file operation. Native paths from file dialogs use OS path types, not lossy UTF-8 conversion for I/O. Logs rotate or bounded per session; avoid raw query texts, parameter values and full properties by default. Display actionable errors with operation, path (local UI), reason, recovery option; no panic on invalid input. Clipboard operations explicit; do not copy hidden properties inadvertently.

### 18.1 Default limits (configurable with bounds)

| Resource | Default |
|---|---:|
| Input document bytes | 64 MiB |
| Document graph nodes / edges | 100,000 / 400,000 |
| XML/JSON structural depth | 64 (property depth 32) |
| Visible nodes / edges hard cap | 5,000 / 20,000 |
| Initial graph sample | 200 nodes, max 4,000 edges |
| Full analysis/export/import transaction | 20,000 nodes / 80,000 edges by default |
| Query display | 1,000 rows, 20,000 cells, 16 MiB |
| Layout iterations | 300 default, max 1,000 |
| Worker requests | bounded queue 32 |
| Graph undo history | 100 batches or 64 MiB |

These are initial engineering choices, not validated safe maxima for every platform. Enforce checked arithmetic, `try_reserve` where material, no unchecked indexing with input IDs. Enforce cumulative decoded data budgets as well as file size; XML defaults can amplify memory. Reject excessive inputs before publication; allow explicit limit adjustment with warning, not arbitrary bypass. Resource limits should appear in Settings and errors. File-only build still enforces limits. Use time/memory telemetry locally for benchmark jobs. No hidden heavy work on every redraw.

## 19. CLI and distribution

The GUI executable accepts explicit source paths for desktop integration:

```bash
constellation
constellation open ./architecture.graphml
constellation open ./example.grafeo --read-only
constellation open ./overview.constellation.json
constellation new
constellation validate ./architecture.graphjson
constellation convert ./architecture.graphml ./architecture.graphjson
constellation convert ./architecture.graphjson ./architecture.graphml --graphml-mode extended
```

Opening starts GUI; `validate` and `convert` are headless commands reusing actual codec/validation services. `convert` supports document formats only for 1.0; database import/export through GUI, not shell scripts. `validate` prints counts, format/version and diagnostics; `--json` for machine-readable report. Exit codes: 0 success, 2 invalid/unsupported data or conversion, 3 I/O/permission/conflict, 4 internal error. `--help` and `--version` work without display. No overwrite by default; `--force` explicit only for headless destination replacement with safe atomic file behavior. Lossy transform flags optional and never default. File path with unknown extension uses content sniffing for documents; database detection relies on engine-safe recognition, not random bytes. Desktop integration includes icon and file associations where appropriate, `.graphjson`, `.graphml`, `.grafeo`, `.constellation.json` without forcibly taking default ownership of generic JSON files.

Deliver actual release-mode binary for primary tested platform, instructions for others and CI build artifacts. `cargo build --workspace --locked`, `cargo test --workspace --locked`, `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings` should succeed under documented environment. Native platform dependency installation listed explicitly. For no-Grafeo build, use documented no-default-features command and test; avoid enabling feature through workspace default accidentally. Build scripts do not download hidden executable assets or require network after dependencies are cached. Release builds include software renderer. GUI should launch natively without additional services. License and checksums for release artifacts. Package formats (AppImage/MSI/dmg) optional; do not delay MVP for installer polish.

## 20. Fixtures and demo data

Ship original, deterministic, synthetic graph data, not copyrighted or externally dependent datasets. Provide generator (Rust test utility or simple documented fixture generator) with fixed seed. All files load in file-only build. Provide sample Grafeo dataset via explicit `Create demo database` action or integration-test generation; do not ship version-incompatible binary DB files as sole fixtures.

### 20.1 Software architecture graph (principal demo)

Graph of a fictional commerce system, with labels `Domain`, `Service`, `Entity`, `Event`, `ExternalSystem`, `Team`; types `OWNS`, `EXPOSES`, `USES`, `CONTAINS`, `EMITS`, `CONSUMES`. Include domains Ordering, Payment, Fulfillment, Customer; services Order API, Payment Gateway, Inventory Service, Shipping Service; entities Order, LineItem, Invoice, Shipment, Customer; events OrderCreated, PaymentAuthorized, OrderShipped. Include metadata name, owner, criticality (i64), active (bool), weight (f64) on relevant relations. Small hand-authored fixture 20–40 nodes; expanded deterministic version ~150 nodes/300 edges, clusters and bridging edges. All directed and typed for Grafeo-compatible import. Explicit expected shortest path(s), component count and known IDs for tests. Use as default demo from Welcome without overwriting user files.

### 20.2 Other fixtures

- Mixed graph: loops, directed/undirected parallel edges, untyped relationship, zero labels, multi-label nodes, Unicode, duplicate node/edge namespaces, null, large integers, date/timestamp, nested list/map and vector. Used to test exact GraphJSON/extended GraphML round-trip and Grafeo conversion rejection.
- Ordinary GraphML with edge before node, defaults, mixed directions, numeric boundaries and escaped text. Expected semantic graph committed as native fixture.
- Spatial constellation: synthetic solar-system-inspired relationship graph or abstract star clusters, noncoplanar positions, no claim of astronomically accurate scale. Useful 3D demonstration, independent of any astrophysical dataset.
- Invalid fixtures: duplicate JSON keys/IDs, unknown version/type, dangling edges, nonfinite values, invalid XML namespaces/keys, hyperedges/nesting, DTD/external entity, excessive depth, malformed UTF-8, truncated file.
- Performance fixtures: deterministic 100/300, 500/2,000, 1,000/4,000, 5,000/20,000 visible graphs; large 20,000/80,000 source. Include hubs, disconnected components and parallel edges.

### 20.3 Demonstration script (must work without developer tools)

1. Start Constellation. Choose bundled architecture graph, explore labels, fit 2D view.
2. Add a Service node and a `USES` edge, edit `criticality` as integer; undo/redo file edit.
3. Switch to 3D, run spatial layout, orbit, focus selected node, return to 2D; show positions remain distinct and selection persists.
4. Calculate shortest path and PageRank, show exact path and size/color legend; clear overlay.
5. Save GraphJSON and workspace, close/reopen, verify graph and saved view persistence.
6. Export to extended GraphML, reopen, compare data. Attempt portable export of incompatible labels and observe preflight rather than silent loss.
7. Create a fresh Grafeo database; import compatible architecture fixture in one transaction. Execute GQL and Cypher and show query results as graph/table. Edit a node property, close and reopen DB, verify persisted value. Open read-only and show mutation disabled.
8. Launch file-only build and open the same documents; demonstrate that database feature is optional. No web server or `unproc` involved.

## 21. Verification and measurable acceptance criteria

Every requirement has a reproducible test or manual verification. Use unit tests for pure logic, property-based tests for codecs/invariants, adapter integration tests against real Grafeo, deterministic Iced controller tests and GUI smoke/manual test scripts. Do not mark GUI behavior as automated if only underlying logic is tested. For Linux GUI smoke use actual Wayland/X11 environment or Xvfb where suitable; do not assume Playwright drives a native Iced app. Run actual native UI and record OS, renderer and observed behavior. Screen captures optional evidence, not substitutes for functional tests.

| ID | Test | Required pass condition |
|---|---|---|
| C01 | Build matrix | Primary Linux release binary launches; native macOS/Windows CI results documented; file-only build has no Grafeo dependency |
| C02 | Dependency check | Default software build has Iced canvas/Tiny-Skia and no WGPU; core has no GUI or database dependencies |
| C03 | Graph invariants | Duplicate IDs, dangling endpoints, empty IDs and malformed values rejected; loops and parallel edges preserved |
| C04 | Typed JSON round-trip | Every canonical value incl. i64 extrema, signed zero, Unicode, vectors and nested types equal after encode/decode |
| C05 | JSON strictness | Duplicate object keys, unknown version/fields, excessive depth, invalid numeric encodings rejected with diagnostics |
| C06 | Plain JSON import | Documented plain dialect imported; ID collisions after conversion rejected; default Save As native avoids source overwrite |
| C07 | GraphML standard read | Keys/defaults, edges before nodes, mixed direction, loops, int/long/float/double/string/boolean verified |
| C08 | GraphML extended round-trip | Arbitrary legal canonical IDs, labels, types, nested properties and graph properties survive semantically |
| C09 | GraphML strict portable export | Incompatible semantics produce report and no output; compatible fixture interoperable with standard parser |
| C10 | XML safety | DTD/external reference, unsupported structures, oversize input fail without network or partial graph |
| C11 | File atomicity | Injected write/replace failures preserve original; external modification prevents unapproved overwrite |
| C12 | Document transaction | Invalid final command rolls back preceding edits; indexes match graph after random valid batches |
| C13 | History | Undo/redo exact cascade restores IDs/edges/types; save checkpoint/dirty state and redo clearing correct |
| C14 | UI edit | Create/edit/delete nodes and relationships, validate typed properties, confirm cascades, cancel dialogs; view reflects accepted operations only |
| C15 | Scope correctness | Partial DB/file views clearly labeled; filter and neighborhood caps endpoint-closed; hidden edges not ignored on delete |
| C16 | Camera 2D | Inverse transform, cursor-anchored zoom, fit, pan, drag and marquee verified incl. empty/singleton |
| C17 | Camera 3D | True noncoplanar rotation, depth ordering, near clipping, fit, focus, pick, pan/dolly finite for extreme viewports |
| C18 | Shared state | Selection, edits and graph scope shared across 2D/3D/table, layouts preserved independently |
| C19 | Layout | 2D/3D deterministic within tolerance, pins exact, cancellation discards preview, no NaN with coincident/disconnected nodes |
| C20 | Algorithms | Known BFS/Dijkstra paths, edge identities, components, degree, PageRank incl. loops and zero-weight verified |
| C21 | Analysis scope | Visible scope stated, no database-wide claim for partial graph; stale results invalidated after mutation |
| C22 | Workspace | Reopen view metadata/camera/pins/query history; graph properties unmodified; source replacement handled conservatively |
| C23 | Grafeo lifecycle | Create real persistent v0.6.3 DB, close/reopen, existing read-only open does not write/migrate; safe migration/unsupported file policy |
| C24 | Grafeo WAL | Child process commits data and exits without close/checkpoint; parent reopens and verifies committed data through real engine |
| C25 | Grafeo atomic edits | Real transaction creates nodes/edges and edits properties; invalid second operation rolls back all; constraints surfaced |
| C26 | Grafeo identity | Native IDs preserved within verified scope, new IDs correctly returned, import mapping not hidden metadata |
| C27 | Grafeo conversion | Mixed/typeless or unsupported value import rejected before writes unless explicitly approved transform; no source mutation |
| C28 | Native queries | Real GQL and Cypher execute, parameters bound, scalar/table and entity graph extraction correct; raw write refreshes source |
| C29 | Query safety | Read-only enforced by engine; writable arbitrary query confirmed; bounded results, errors and cancellation semantics truthful |
| C30 | Worker correctness | UI remains interactive during slow operations; late job discarded on session/revision change, postcommit refresh error reported |
| C31 | CLI | Validate/convert run without GUI, exit codes and overwrite protection correct |
| C32 | Demo | Full §20.3 script executes against actual files and Grafeo on primary platform |
| C33 | Document windows and file dialogs | Open two sources, focus each through Window, verify independent selections/history, cancel a chooser on a dirty document, close one window, and verify the other remains operable. On each desktop platform check menu placement and chooser parenting. |

C24 is critical: use a dedicated test subprocess whose successful commit is signaled via pipe/file and then terminate without normal DB destructor, not a clean exit that checkpoints on drop. Test isolated temp directory; don't kill arbitrary external process. Verify with a second process and record actual WAL recovery. For read-only test compare file and relevant sidecars before/after, accounting for documented transient spill outside database directory; prove mutations fail using real engine. If a capability is unavailable, document unmet acceptance rather than skip or replace with stub.

### 21.1 Performance targets (native primary build)

All timings are targets, not measured claims. Establish reproducible baseline: release build, software renderer, 1440×900 logical viewport, Linux x86_64 on documented contemporary 4+ core machine, no remote display. Report CPU, RAM, OS, compositor, scaling, graph density, crate versions. Use monotonic timing for worker durations and actual frame measurements for rendering; report p50/p95 over a meaningful sample (e.g. 300 frames during continuous orbit/pan), not only peak FPS. Measure rendering separately from layout and DB work.

| Scenario | Initial target |
|---|---|
| Cold launch to Welcome | <=2 s |
| Open 1,000-node/4,000-edge file to interactive view | <=2 s |
| 500 nodes/2,000 edges, 2D pan and 3D orbit | p95 frame time <=33 ms (30 FPS) |
| 1,000/4,000 interactive view | p95 <=50 ms (20 FPS), LOD enabled |
| 5,000/20,000 visible | Navigable with LOD; p95 <=100 ms target, or explicit documented safe cap |
| 500-node 300-iteration layout | <=3 s, UI stays responsive |
| 1,000-node 300-iteration layout | <=8 s, UI remains responsive |
| Open 20,000/80,000 Grafeo database initial view | <=5 s on warm local storage, no complete materialization |
| Idle | No continuous animation or busy polling |
| Memory | File-only idle RSS target <=150 MiB; 1,000/4,000 view <=300 MiB; Grafeo measured separately with declared engine limit |

If targets fail, profile before adding architecture. Optimize scene allocations, cache, labels, culling, layout worker and dependency features. Publish measured values and failures. Primary functional tests C01–C33 are release gates; performance misses are visible limitations and require maintainer approval for release, not fabricated passes. These targets do not apply to a possible Unkernel deployment, which needs separate measurement.

## 22. Implementation order and gates

Implement sequential vertical slices. Each stage leaves a testable product and includes regression coverage; do not scaffold all features without functional behavior. Commit logically, update acceptance evidence.

### Gate 0 — Toolchain and real integration probes

Initialize workspace, pin Iced/Grafeo/toolchain, confirm release and feature graph, compile software Iced canvas with simple 2D/3D projection test; launch native window. Separately execute Grafeo probe §11.1 including persistent WAL and query result representation. Verify native storage format and capabilities. Select actual file-dialog backend. Record findings. If Grafeo or Iced API differs, adjust adapter/local glue, not product semantics without recording deviation. No substitute database or GPU-only renderer. Exit: actual Iced window and real Grafeo persistent create/reopen tests pass, unresolved upstream constraints explicitly identified.

### Gate 1 — File workbench vertical slice

Canonical model, strict GraphJSON, document store/edit batches/history, native open/save, 2D canvas pan/zoom/pick, inspector and node/edge CRUD. Open real architecture fixture, edit, save, reopen, undo. Atomic save tests. Exit: C03–C06, C11–C14, basic C16/C31 pass. Product usable without Grafeo.

### Gate 2 — Interoperability and data perspective

GraphML read/portable/extended write, conversion reports, import/export, data tables, graph filtering/selection and partial projections. Test mixed graph and failure paths. Exit: C07–C10, relevant C15 and C18 pass. No silent loss.

### Gate 3 — Spatial workbench

Independent 3D camera/positions, orbit/pan/dolly/picking, automatic 2D/3D layouts, level of detail, cancellation, analysis and overlays, workspace files and saved views. Exit: C16–C22 pass; native interaction benchmarks recorded. A real user can navigate and edit the same graph in both perspectives. Do not postpone 3D to future release.

### Gate 4 — Database workbench

Real Grafeo adapter feature, native existing database open/create, read-only policy, bounded projections, direct edits in real transactions, import preflight and native IDs, GQL/Cypher console and typed graph result extraction. Test actual WAL crash recovery and scope/refresh failures. Exit: C23–C30 pass, with no silent migration, no fabricated queries and no unbounded startup reads. Grafeo feature can be disabled independently.

### Gate 5 — Release

Complete demo script, integration test matrix, documented limitations and benchmarks, packaging/build instructions, licenses, accessibility basics, keyboard and window sizing smoke. Regression all tests. Exit: C01–C33 pass for applicable primary target; explicit platform-specific gaps and performance deviations approved. Ship usable binary and source. No placeholder actions in enabled UI. A feature outside completed scope is either absent or visibly disabled with explanation.

## 23. Future portability and product evolution

Constellation is independent of `unproc`. No dependency, shared workspace or required packaging integration. The software renderer, native Rust architecture, optional Grafeo feature and separation of file-dialog interfaces help preserve a path to ARM64 Linux/musl. A later port may build a Wayland-only configuration and evaluate filesystem semantics, font dependencies, Grafeo WAL/spill behavior and performance under Unkernel. Porting must not weaken native product behavior, replace 3D with HTML or require a browser front end. A future accelerated desktop renderer may add Iced WGPU or an instanced custom 3D backend while maintaining scene/camera contracts. Future backend adapters can support remote Grafeo or other graph engines via capabilities, not rewrite core. RDF introduces genuinely different semantics and deserves an explicit model extension, not a naive triple-to-LPG conversion. Add community detection, graph schema/index editing, optional in-memory query snapshots, vector search and larger-scene rendering only after core is stable.

## 24. Upstream references, decisions and uncertainties

References verified against public documentation during preparation (4 December 2026). Prefer tagged source and compiled tests to current main-branch documentation. Links are supplied for implementing agents; the specifications of our own formats/interfaces above are product decisions, not claims that upstream already provides those abstractions.

- **[R1] Grafeo v0.6.3 release (15 November 2026):** https://github.com/GrafeoDB/grafeo/releases/tag/v0.6.3 — version changes, Rust 1.100 minimum, query and resource behavior.
- **[R2] Iced 0.14.0 feature manifest:** https://docs.rs/crate/iced/0.14.0/features and https://docs.rs/crate/iced/0.14.0/source/Cargo.toml.orig — software renderer, Canvas, native window features. API documentation: https://docs.rs/iced/0.14.0/iced/
- **[R3] Grafeo exact tagged feature manifest:** https://raw.githubusercontent.com/GrafeoDB/grafeo/v0.6.3/crates/grafeo/Cargo.toml — dependency/feature policy. Tagged source: https://github.com/GrafeoDB/grafeo/tree/v0.6.3
- **[R4] Grafeo persistent storage and installation:** https://docs.grafeo.dev/operate/persistence/persistent/ and https://docs.grafeo.dev/get-started/install/ — database and sidecars, WAL, migration, features. Verify against pinned version rather than unversioned future docs.
- **[R5] GraphML formal specification:** https://graphml.graphdrawing.org/specification.html — standard structure/schema and base attributes.
- **[R6] GraphML primer:** https://graphml.graphdrawing.org/primer/graphml-primer.html — mixed direction, keys, defaults, extensions and advanced constructs.
- **[R7] Grafeo Rust API / database setup:** https://docs.grafeo.dev/languages/rust/ and https://docs.grafeo.dev/languages/rust/database/ — embedded and persistent API, configuration.
- **[R8] Grafeo Rust sessions:** https://docs.grafeo.dev/languages/rust/sessions/ — transaction lifecycle; exact version-specific signatures checked at Gate 0.
- **[R9] Grafeo versioning:** https://docs.grafeo.dev/project/versioning/ — compatibility expectations for pre-1.0 engine.
- **[R10] Library references:** https://docs.rs/petgraph/ ; https://docs.rs/glam/ ; https://docs.rs/quick-xml/ ; https://docs.rs/serde_json/ — select compatible locked versions.

### 24.1 Important choices made in this specification

| Choice | Reason |
|---|---|
| CPU perspective projection in first release | Genuine spatial exploration without a full 3D engine; independent of future browser deployment |
| Native Iced software renderer | Small dependency footprint, testable baseline; optional GPU acceleration later |
| Embedded Grafeo v0.6.3, explicit WAL | Modern native engine; pinned API and crash durability |
| LPG mixed multigraph canonical model | Accommodates graph documents and typed database entities without conflating storage |
| Versioned typed GraphJSON | No universal GraphJSON schema; explicit interoperable contract and exact numeric types |
| GraphML standard + lossless extension | Standard format lacks all canonical property types/labels; no silent degradation |
| No committed DB undo in 1.0 | Native identity and transaction semantics cannot be safely generalized |
| Bounded DB projections, independent visual workspace | Preserve authoritative storage and responsive exploration |
| No remote adapters, RDF UI or unproc coupling in MVP | Keep a complete native product feasible rather than build a platform |

### 24.2 Unvalidated integration points

This specification has been researched, not implemented or compiled. Exact Grafeo v0.6.3 Rust API details (especially read-only opening, stable ID behavior, typed entity results, label changes, bounded scanning/cancellation, null and temporal/list/map/vector conversion, WAL recovery) require the real Gate 0 probe. Iced native software Canvas interaction and file-dialog behavior require actual platform tests. Grafeo cross-platform compilation and native dependency closure are not established by documentation alone. The 3D projection is deliberately graph-specific and does not provide general-purpose depth-buffered rendering. Performance targets are proposed engineering criteria, not measured benchmarks. Product name and license are proposed; no trademark or registry clearance has been performed. If any capability cannot be verified, explicitly document the limitation and update release evidence; do not silently change the product requirements.

---

**Definition of done:** A user can create or open a graph document, manipulate its nodes and relationships in a native graphical workbench, switch between independent 2D and genuine 3D spatial views, run graph analysis, preserve visual workspaces, interchange supported graph data without silent loss, and open/query/edit a real persistent Grafeo graph with verified transaction durability. The graph-file editor remains functional without Grafeo. The product runs natively and does not require Unkernel, a browser or a backend server.
