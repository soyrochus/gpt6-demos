# Demo 01 · Constellation models itself

How does clicking **Confirm** turn a graph document into a durable Grafeo import? Start with the [18-node import walkthrough](jsongraph/deprecated-constellation-graphjson/00-start-here.graphjson). It connects the developer's journey to the confirmation button, the command it issues, the code that commits the import and a test run that closed and reopened the database.

For whole-model questions, open either the [complete GraphJSON export](jsongraph/01-constellation.graphjson) or the [Grafeo database](grafeo/01-constellation.grafeo). Both contain **599 distinct nodes and 834 directed relationships**, including vocabulary and provenance. The 13 archived GraphJSON files each cover one part of the model. The subject is Constellation 0.1.0. The [ontology proposal, draft 0.2](system-definition-ontology-proposal.pdf) supplies the modelling vocabulary.

## Open the demo

In Constellation, choose **Open read-only…** on Welcome or in the File menu. Open the walkthrough above. Select **Confirm the pending import** and follow `issues`, `handledBy` and `invokes` to **Import one transaction**. Its inspector records the input, write effects, failure behavior and exact Rust source anchor. Follow the test branch back from the import requirement to see what was exercised.

Open the Grafeo file to explore all views together. The full desktop build opens it read-only and shows an initial sample of up to 200 nodes. Queries run against the complete database. Each GraphJSON view also opens in the file-only build. Both formats show their access mode under the filename. Choose **Enable editing** to edit the open source, or choose **File → Open for Editing…** when opening it. Grafeo commits edits on **Apply**.

With `constellation` on your PATH, run these commands from the project's `constellation/` directory. The [project README](../README.md) gives the packaged executable path and build instructions.

```sh
constellation open demos/jsongraph/01-constellation.graphjson
constellation open demos/jsongraph/deprecated-constellation-graphjson/00-start-here.graphjson
constellation open demos/grafeo/01-constellation.grafeo --read-only
```

## Explore the model with the assistant

Launch the current source build, open either complete model above and choose **Assistant** beneath the canvas. Read-only access is enough for this walkthrough. [Assistant setup](../README.md#explore-a-graph-with-ai)

1. Ask **“Which user journeys are defined in this model?”** The three journeys are **Move a graph into Grafeo**, **Revise a dependency map** and **Return to an analysis**. Click a citation to inspect its node.
2. Ask **“Show me only the ‘Move a graph into Grafeo’ journey and its steps.”** The filtered view should contain the journey and five steps, including **Correct a rejected import**. Follow the arrows to distinguish the main sequence from the retry branch.
3. Ask **“Show the directed path from ‘Confirm the pending import’ to ‘Import one transaction’.”** Follow the `issues`, `handledBy` and `invokes` relationships across the four nodes. **Show on graph** reopens a result from its answer. **Back to view** restores the view you were exploring before the assistant displayed a result.

## GraphJSON reading guide

| View | What to follow |
|---|---|
| [00 · Start here](jsongraph/deprecated-constellation-graphjson/00-start-here.graphjson) | Trace one import from a developer's need through the UI and transaction to a recorded persistence test. |
| [01 · Purpose and journeys](jsongraph/deprecated-constellation-graphjson/01-purpose-and-journeys.graphjson) | Follow an architect handing off a dependency map, a developer moving a file into Grafeo, or an analyst returning to a saved investigation. Steps include alternatives for a rejected import and a changed workspace source. |
| [02 · Domain and contexts](jsongraph/deprecated-constellation-graphjson/02-domain-and-contexts.graphjson) | Compare identity in document editing, interchange, native persistence and exploration. Follow the editable document to its single root and the invariants it protects. |
| [03 · Behaviour and process](jsongraph/deprecated-constellation-graphjson/03-behaviour-and-process.graphjson) | Inspect command handlers, function contracts, import admission, commit and refresh, document history, local worker messages and save-checkpoint transitions. |
| [04 · Information and transformations](jsongraph/deprecated-constellation-graphjson/04-information-and-transformations.graphjson) | Compare canonical values, ordinary JSON, both GraphML modes, native identity mapping and projections. Inspect the observed extended GraphML round trip and its file digests. |
| [05 · Interface and workspace](jsongraph/deprecated-constellation-graphjson/05-interface-and-workspace.graphjson) | Trace Welcome, the editor, explorer, inspector, three perspectives and query console. See which component occupies each placement, what an interaction issues and which query supplies a displayed value. |
| [06 · Architecture and trust](jsongraph/deprecated-constellation-graphjson/06-architecture-and-trust.graphjson) | Find the four Rust crates, renderer, CLI, embedded engine and file portal. Follow write authority, parser limits and native cascade confirmation to their enforcement boundaries. |
| [07 · Quality and operations](jsongraph/deprecated-constellation-graphjson/07-quality-and-operations.graphjson) | Compare the 33 ms redraw objective with the reported 500-node 2D pan and 3D orbit results. Inspect the measurement environment, release configurations and recovery procedures. |
| [08 · Delivery and verification](jsongraph/deprecated-constellation-graphjson/08-delivery-and-verification.graphjson) | Follow a delivery slice to its use cases, or a test run to the exact case, transcript, environment and release obligation. |
| [09 · Acceptance criteria](jsongraph/deprecated-constellation-graphjson/09-acceptance-criteria.graphjson) | Look up all 32 specification criteria, C01–C32, alongside the product report's evidence and qualifications. |
| [10 · Baseline and sources](jsongraph/deprecated-constellation-graphjson/10-baseline-and-sources.graphjson) | Inspect the model, selected baseline, ontology, interpretation and 30 source snapshots. One import assertion is reified so its supporting code anchor can point to the assertion itself. |
| [11 · Profiles and predicates](jsongraph/deprecated-constellation-graphjson/11-profile-and-predicate-catalogue.graphjson) | Find representative product records by profile. Inspect all 95 relationship definitions, including direction, endpoint pairs, multiplicity and whether the demo specializes or extends the proposal's catalogue. |
| [12 · Element types](jsongraph/deprecated-constellation-graphjson/12-element-types.graphjson) | Look up the meaning, required record properties and owning profile of each of the 111 node labels used in the model. |

## Three queries to try

Choose **Run Cypher** in the database console. For the first query, choose **Show query entities** to draw the four nodes and three relationships.

**Which operation handles the import confirmation?**

```cypher
MATCH p=(i:Interaction)-[:issues]->(c:CommandDefinition)
        -[:handledBy]->(u:UseCase)-[:invokes]->(f:FunctionDefinition)
WHERE u.modelId = 'uc-import'
RETURN p
```

**What order do the four main database journey steps follow?** The three rows are adjacent pairs. The import view also models the retry branch with `onFailure` and `retries`.

```cypher
MATCH (j:Journey)-[:containsStep]->(a:JourneyStep)-[:precedes]->(b:JourneyStep)
WHERE j.modelId = 'journey-db'
RETURN a.name AS step, b.name AS next_step
```

**Which recorded test exercised persistence across reopen?** The result is the test named “import create edit reopen” with outcome `passed`.

```cypher
MATCH (r:TestRun)-[:executes]->(t:TestCase)-[:checks]->(s:Scenario)
WHERE s.modelId = 'scenario-db'
RETURN t.name AS test, r.result AS result
```

## Reading the model and its evidence

The product baseline is commit `5bcb6c59c4eb31bb54a87ae2b121437625b1963d`. The [product specification](../specs/001-constellation-implementation-spec.md) supplies goals, actors, requirements and acceptance criteria. Source code and the [implementation notes](../docs/implementation-notes.md) supply contracts and implementation observations. The four bounded contexts and the journey decompositions are interpretations of those sources, recorded with proposed review status.

| Inspect this field | Meaning |
|---|---|
| `modelId`, `revision`, `baseline` | A stable semantic key, an exact record revision and its baseline. The model uses namespace `constellation.demo.01`. Shared records have identical content wherever they appear. |
| `sourcePath`, `sourceHash`, `sourceAnchor` | A path relative to `constellation/`, SHA-256 of the cited bytes, and a heading, code symbol or text fragment locating the evidence. Both nodes and relationship assertions carry these fields. |
| `claimKind` | Distinguishes requirements, model interpretations, implementation observations, reported measurements and observed test executions. The baseline links to the interpretation record. |
| `fromRevision`, `toRevision` | An assertion pins both endpoint revisions. Its native relationship name resolves to a `RelationshipTypeDefinition` in the catalogue. |
| Node label | Resolves to an `ElementTypeDefinition`. A compact node represents the element identity at its selected revision. The set of versioned records tagged `baseline-01` is the baseline membership. |

The native store allocates database-local IDs. The `modelId` property on every node and relationship preserves its GraphJSON identity, including across database rebuilds. Graphs overlap deliberately. The builder merges matching records once and rejects conflicting copies.

**Observed for this demo.** Thirteen interchange tests and four native persistence tests passed on Linux x86-64. Each execution links to its test definition and the captured transcript. A separate packaged CLI run converted the mixed-value fixture to extended GraphML and back, preserving graph properties, node and edge IDs, labels, endpoints, directions and typed values. [Integration test transcript](evidence/01-integration-tests.txt) · [GraphML round-trip transcript](evidence/01-graphml-roundtrip.txt)

**Release evidence.** The earlier Linux benchmark reported 24.56 ms p95 for 2D pan and 194.29 ms for 3D orbit at 500 nodes and 2,000 edges, against a 33 ms target on the specified baseline. The measurement used a shared X11 desktop. Native macOS and Windows verification, full accessibility coverage and the complete native walkthrough remain open. Human acceptance is unrecorded. The model records the original product baseline. The graph assistant was added afterward under specification 004. [Acceptance report](../docs/acceptance.md) · [Graph assistant specification](../specs/004-spec-openai-agent.md)

## Verify or rebuild

From `constellation/`, this command decodes each view, checks shared identities and ontology bindings, reopens the database read-only, exports the whole graph and compares every label, typed property, predicate and endpoint after resolving native IDs. It also runs the three queries above.

```sh
cargo run --locked -p constellation-grafeo --example system_design_demo -- \
  check demos/jsongraph/deprecated-constellation-graphjson demos/grafeo/01-constellation.grafeo
```

To rebuild, choose an unused destination. The [builder](../crates/constellation-grafeo/examples/system_design_demo.rs) calls Constellation's adapter for **Grafeo 0.6.3**, imports the union in one transaction, closes the writer and verifies an isolated checkpoint before publishing the new file.

```sh
cargo run --locked -p constellation-grafeo --example system_design_demo -- \
  build demos/jsongraph/deprecated-constellation-graphjson demos/grafeo/rebuilt-01.grafeo
```
