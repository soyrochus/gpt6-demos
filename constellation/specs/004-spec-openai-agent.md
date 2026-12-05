# 004 · Native OpenAI graph assistant

**Status** Implemented · 5 December 2026 · [User guide](../docs/user-guide.md#ask-the-graph-assistant)
**Applies to** The Constellation desktop workbench, its GraphJSON document model and its embedded Grafeo backend.

## 1. User workflow

A user opens the Constellation demo and asks **“What happens when I confirm an import?”** The assistant traces the interaction through the command, use case and implementing function. Its answer links to the supporting nodes and relationships. Selecting a link reveals the entity in the originating window. The user can ask a follow-up without writing Cypher.

Add an **Assistant** tab beside the query console. Show the document name and effective model near the message input. Each window owns its conversation and current selection. Stream the answer as it arrives, show the active graph operation, and offer **Stop** while a turn is running. Keep the graph, Explorer and Inspector interactive throughout. Follow-ups retain the conversation until the user starts a new chat or replaces the document.

Render streamed answers as Markdown. Support mouse selection and keyboard copy within text blocks, and provide **Copy Markdown** for the whole answer. Keep verified graph citations clickable. For a display request, frame the requested entities together in the active view when the turn succeeds. Provide **Show on graph** for cited answers and **Back to view** to restore the previous graph, camera and selection.

## 2. Runtime and model requests

Use the community Rust crate `open-agent-sdk` to define and execute local graph tools. Send model requests directly to the hosted OpenAI Responses API from Rust using the resolved API key and model. Stream answer text to the window. For each tool round, replay the response’s output items in order, including encrypted reasoning, then append each local result using its function call ID. Use `store: false` and keep reasoning items out of the visible transcript. [OpenAI reasoning and function calls](https://developers.openai.com/api/docs/guides/reasoning) This design ships one native application and requires no Python or Node runtime, sidecar or local HTTP service. [Rust SDK and tool examples](https://github.com/slb350/open-agent-sdk-rust)

Run network I/O and graph operations off the Iced UI thread. Bind every turn and tool result to its window, document revision and run ID. On **Stop**, immediately end the busy state, signal cancellation and discard late events. Long traversals must check for cancellation between batches. Closing a window or replacing its document cancels the run. An edit that invalidates a running analysis ends that turn and lets the user retry against the updated graph. Batch streamed text updates so each token does not repaint the graph.

## 3. API key and model configuration

Resolve **each setting independently**, taking the first nonblank value in its column. Trim surrounding whitespace. Read the project dotenv file without overwriting the inherited process environment. Pass the resulting model identifier to **every** model request, including follow-ups and continuations after tool calls.

| Priority, highest first           | API key                                                                  | Model                      |
| --------------------------------- | ------------------------------------------------------------------------ | -------------------------- |
| 1. Inherited process environment  | `OPENAI_API_KEY`                                                       | `OPENAI_MODEL`           |
| 2. Constellation project `.env` | `OPENAI_API_KEY`                                                       | `OPENAI_MODEL`           |
| 3. Per-user `ai.json`           | `OPENAI_API_KEY`                                                       | `OPENAI_MODEL`           |
| 4. Built-in behavior              | Assistant shows setup instructions and leaves graph operations available | Use exactly `gpt-6-luna` |

For example, a shell-supplied key can be paired with a project-supplied model. If the provider rejects the chosen model or the default, show the identifier and the provider error with credentials redacted. Let the user correct the setting and retry. A provider error must never trigger a silent switch to another model.

For development, read `.env` from the Constellation project root when launched there. A packaged launch outside the project uses the process environment and user configuration. Opening a graph or workspace must never cause a search for credentials in its directory. The tracked template documents both variables. Real credentials belong only in private configuration and must be excluded from transcripts, diagnostics and graph exports. [Example environment file](../.env.example)

Use a separate `ai.json` beside the existing `preferences.json`. On Linux use `$XDG_CONFIG_HOME/constellation/ai.json`, falling back to `~/.config/constellation/ai.json`. On macOS use `~/Library/Application Support/constellation/ai.json`. On Windows use `%APPDATA%\constellation\ai.json`. Either JSON property may be omitted. [Existing preference locations](../crates/constellation-desktop/src/app/preferences.rs)

```json
{
  "OPENAI_API_KEY": "replace-with-your-own-key",
  "OPENAI_MODEL": "gpt-6.2-sol"
}
```

## 4. Internal graph API

Expose typed, read-only Rust operations bound to the originating document. The harness registers these operations as agent tools. Only the question, relevant chat history and bounded tool results need to reach OpenAI. Treat graph text as evidence and keep tool permissions fixed even if a property contains instructions.

| Operation          | Contract                                                                                                                               |
| ------------------ | -------------------------------------------------------------------------------------------------------------------------------------- |
| `graph_summary`  | Return the source scope, node and relationship counts, and label and relationship-type counts.                                         |
| `get_selection`  | Return the selected entity references, or an explicit empty selection.                                                                 |
| `search_nodes`   | Find nodes by name, label or identifier. An optional exact label filter distinguishes journeys from journey steps. Return references, display names and pagination information. |
| `inspect_entity` | Retrieve labels or relationship type, typed properties, and endpoints for a relationship. Include provenance fields when present.      |
| `neighbors`      | Return incident relationships and adjacent nodes, with direction, optional type filtering and pagination. Preserve parallel edges.     |
| `find_path`      | Return an ordered, directed path with node and edge references. Distinguish an exhausted search from one stopped at a traversal limit. |
| `show_in_view`   | Resolve 1–96 entity references against the turn snapshot and stage a temporary view. Include relationship endpoints and the edges between displayed nodes. If more than 512 edges connect them, ask for a smaller group. |

Use the loaded document for GraphJSON, including unsaved edits. Use the existing database handle for Grafeo. Opening a database currently places a sample on the canvas, so using that sample for whole-model questions would silently omit evidence. A single GraphJSON view covers only that file. Identify the source in results and use backend-scoped entity references for navigation. Include the demo's semantic `modelId` when available so equivalent exports can be compared. [Document loading](../crates/constellation-desktop/src/app/source.rs) · [Grafeo adapter](../crates/constellation-grafeo/src/lib.rs)

Enforce page, traversal, tool-round and result-size limits in Rust. Signal truncation and include a continuation when more results can be retrieved. Generate clickable citations from references actually returned by a tool. Let a user reveal a cited entity outside the current canvas sample. The initial tool set has no mutation or arbitrary query operation and works in either document access mode.

## 5. Acceptance and verification

1. Use a mock OpenAI endpoint to verify the outgoing model on the initial request and after a tool call. Give each configuration source a different model value and remove sources in priority order. Repeat for the key, including mixed-source and whitespace-only cases. With all model values absent, assert the exact identifier `gpt-6-luna`. With all key values absent, assert that sending is disabled and no request is made.
2. Return an unknown-model error from the mock endpoint. Verify that the UI names the requested model, that no request uses a substituted identifier, and that the key is absent from user-visible output and logs.
3. Run the import question against both complete demo sources. Each must report 599 nodes and 834 relationships and support the evidence chain `click-import → cmd-import → uc-import → fn-import` with selectable citations. Compare semantic IDs across sources. Repeat with a node outside the initial Grafeo sample. [Complete GraphJSON export](../demos/jsongraph/01-constellation.graphjson) · [Grafeo database](../demos/grafeo/01-constellation.grafeo)
4. Exercise a scoped GraphJSON view, empty selection, parallel relationships, an unreachable target and a capped traversal. Verify that every answer reports the scope or limit that affects its conclusion.
5. Delay a tool result and a stream event. Stop the turn, start another and switch windows. Verify that old events cannot change the new conversation or another window, and that graph navigation and menus remain responsive. Repeat with a document edit, replacement and close.
6. Ask to see a user journey in the complete GraphJSON and Grafeo demos. Verify the journey, steps and connecting edges appear in the active view, and that **Back to view** restores its prior contents. Check Markdown rendering, text selection, keyboard copy and whole-answer copy.

## 6. Implementation limits

The assistant reads a consistent local snapshot per turn. Grafeo analysis accepts up to 100,000 nodes and 400,000 relationships within the graph property budget. A snapshot that exceeds a limit returns an error. Each tool page contains up to 16 records, and a path search can visit up to 50,000 incident edges. A turn can request up to eight tool rounds and 32 tool calls. Large properties can be read in successive chunks. [Graph tool implementation](../crates/constellation-desktop/src/app/assistant/graph.rs) · [Agent runtime](../crates/constellation-desktop/src/app/assistant/runtime.rs)
