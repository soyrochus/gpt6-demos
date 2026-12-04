# Interchange

## Native GraphJSON v1

The envelope contains `format` equal to `constellation.graphjson`, integer `version` equal to 1, and `graph` containing `properties`, `nodes` and `edges`. Every node has a string ID, a label array and a property map. Every edge has its own string ID, source and target IDs, a direction flag, a nullable relationship type and a property map. The two entity kinds have separate ID namespaces. Parallel edges, loops and explicit nulls survive round trips.

Properties use objects with `type` and `value`. For example, `{"type":"i64","value":"9223372036854775807"}` preserves an exact integer. The other tags are `null`, `bool`, `f64`, `string`, `date`, `timestamp`, `list`, `map` and `vector`. Lists and maps contain tagged values recursively. Vector elements are finite f32 numbers. Timestamps accept RFC 3339 offsets and up to six fractional digits, and normalize to UTC. The decoder rejects unknown fields, duplicate object keys, invalid endpoints, unsupported versions and out-of-budget input. See the [schema](graphjson-v1.schema.json) and [mixed-value fixture](../fixtures/mixed-values.graphjson).

## Plain JSON

Plain input has top-level `nodes`, `edges` and optional graph `properties`. String and integer IDs become strings and must remain unique after conversion. Nodes accept `label` or `labels`. Edges accept `source`, `target`, an optional ID, type, direction and properties. Missing edge IDs are generated with collision checks. JSON numbers keep integral versus floating-point semantics. Nested objects and arrays map to canonical maps and lists. Saving a plain import requires choosing a native or GraphML destination.

## GraphML

The reader accepts one graph in the standard GraphML namespace, scalar key declarations and defaults, graph direction with per-edge overrides, and edges before nodes. It resolves endpoint references after decoding. DTDs, external entities, nested graphs, ports and hyperedges are rejected. The codec uses a streaming validation pass, bounded XML tree and cumulative decoded-property budget.

**Extended** output stores labels, relationship types, original IDs and typed properties in versioned reserved keys. A standard viewer can read the topology. Constellation can reconstruct all supported data. **Portable** output writes ordinary scalar GraphML keys with uniform types per scope. Labels, relationship types, nulls and structured values require extended mode. An incompatible portable export returns a diagnostic without creating the destination. [Ordinary GraphML fixture](../fixtures/mixed.graphml) · [Extended architecture fixture](../fixtures/architecture.graphml)

Graph files are limited to 64 MiB with at most 100,000 nodes, 400,000 edges and 32 MiB of decoded property data. Writes use a sibling temporary file and an atomic replacement or no-clobber creation. If the destination changed after opening, save to a new name. Content fingerprints detect ordinary external changes. Cross-process locking of independent document editors is outside this protocol.
