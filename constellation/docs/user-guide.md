# Using Constellation

## Working with document windows

Use **File → Open Read-only…** to choose a graph, workspace or database. Welcome opens the selection in the current window. Opening a source from an occupied window gives the new source its own window. Choosing a source that is already open focuses its window and preserves its current mode. **Open for Editing…** can upgrade that window to writable. Use **Window** to switch between documents or **New Window** to open another Welcome window. The application menu sits inside each Linux window and in the macOS menu bar.

Existing graph files, Grafeo databases and saved workspaces open **Read-only** by default, including from Recent, drag and drop, and the command line. The label under the filename shows the current mode in 2D, 3D and Data. Choose **Enable editing** in the header or **File → Open for Editing…** to request write access. If the source cannot be opened for writing, the window reports the reason. New graphs, new databases and the in-memory commerce demo start **Writable**. Graph files use **Save**. Grafeo commits edits when you choose **Apply**.

Open, Save As, import and export use the operating system’s file chooser. Cancelling a chooser keeps the current selection and edits. Closing a window with unsaved graph or view changes offers Save, Discard and Cancel. Graph data and workspace views are saved separately.

## Explore the demo

1. Choose **Explore commerce architecture** from Welcome. The **Order flow** view opens in 3D with Order API selected. Choose **Full graph** in Explorer to work with all 20 nodes and 23 directed relationships. Click a node in the canvas or Explorer to inspect its ID, labels and properties. Search by name, ID or label. Toggle a label or relationship type to filter the visible graph.
2. Choose **Edit → New Node…**, enter a service label, and use the property editor to add a name and an integer criticality. Apply the edit. Choose **Edit → New Edge…**, select its source and target, give it the relationship type `USES`, and apply. **Undo** and **Redo** operate on graph-file edits. Deleting a node shows the number of incident relationships before confirmation.
3. In **2D**, drag empty space to pan and a node to move and pin it. Scroll to zoom around the pointer. Shift-drag or right-drag to select a rectangle. **Fit** frames the visible graph. Switch to **3D**, start the force layout and drag to orbit. Middle-drag pans and the wheel changes the camera distance. **Focus** centers the selected node. The two perspectives retain separate coordinates and pins. **Data** lists the visible nodes and relationships in pages.
4. Open **Tools → Analysis and Layout Options**. Select `order-api`, click **Set path start**, select `bank` and click **Weighted** with the property `weight`. The unmodified fixture returns `e12 → e16` at cost 2.5. **PageRank & components** calculates rankings, degree and connectivity on the current visible graph. Larger glyphs represent higher rank. Toggle **Color components** to inspect membership. The original fixture has one weak component and 20 strong components. **Clear results & filters** restores the unfiltered view.
5. **File → Save As…** writes a graph document. Use **Workspace → Manage Saved Views…** to name a view, then **Workspace → Save Workspace…** to save it with the suffix `.constellation.json`. Open the workspace to restore views and their source binding. Changed document contents invalidate a previously saved workspace fingerprint. Open the graph directly to inspect the change.
6. Choose **File → Export Extended GraphML…** and reopen the output. Try **Export Portable GraphML…** on the architecture graph to see the conversion diagnostic. The architecture labels and relationship types require extended mode.
7. Choose **File → Create Database…** and an unused `.grafeo` path. Choose **File → Import Document…**, select `fixtures/architecture.graphjson` and confirm the preflight. Run the query below with **Run GQL** or **Run Cypher** and confirm execution on the writable database. Choose **Show query entities** to display the returned path. Edit a node, reopen the database and inspect the persisted property.
8. Launch the file-only binary from the README and open the saved graph or GraphML. Both perspectives, analyses and file editing work independently of the database engine.

```cypher
MATCH p=(a)-[r]->(b) RETURN p LIMIT 5
```

## Scope and persistence

A file document owns the complete graph. View filters and drawing budgets affect what is shown. Grafeo initially loads a bounded projection. **Show neighborhood** follows one hop from a selected node. **Refresh** reloads the database sample following a query or a refresh failure. Document undo applies to accepted edit batches. Database edits commit immediately. Changing positions and cameras dirties the workspace separately from the graph.

The query console sits beneath the database canvas. Click its heading to collapse or expand it. It accepts a JSON map of typed parameters. For example, enter `{"amount":{"type":"i64","value":"7"}}` and execute `RETURN $amount`. Writable sessions ask before executing arbitrary query text. **Discard result** discards the eventual display while the native query finishes. Import cancellation rolls the transaction back when observed before commit.

Use Ctrl/Cmd+O to open, Ctrl/Cmd+S to save, Ctrl/Cmd+Shift+S for Save As and Escape to cancel an editor. Ctrl/Cmd+Z and Ctrl/Cmd+Shift+Z traverse document history when focus is outside a text editor. **View** toggles Explorer and Inspector independently. **View → Settings…** adjusts their widths and the visible node limit. Ctrl/Cmd+Shift+N opens a new window and Ctrl/Cmd+W closes the current one. Ctrl/Cmd+Enter runs GQL from the query editor.

**Append document…** merges a file as an undoable batch and rejects identity or graph-property collisions. **Export visible subset…** writes the displayed topology. **Analyze whole graph** explicitly requests a bounded complete snapshot. Query results, import ID mappings and failed conversion reports can be exported as JSON.

**Settings → Save preferences** stores the theme, panel widths, page size and ten recent source paths in the platform configuration directory. Open [the spatial cluster workspace](../fixtures/star-clusters.constellation.json) for a synthetic, noncoplanar example with saved coordinates.

## Ask the graph assistant

Open **Assistant** below the canvas. Set `OPENAI_API_KEY` and `OPENAI_MODEL` in the process environment, in the Constellation project’s private `.env` when launching from that directory, or in `ai.json` beside your user preferences. The first nonblank value wins for each setting independently. The model defaults to `gpt-6-luna`. **Reload settings** picks up file changes and displays the effective model. [Example environment file](../.env.example) · [User configuration paths and example](../specs/004-spec-openai-agent.md#3-api-key-and-model-configuration)

Start with the complete system-design demo. A graph file gives the assistant the contents of that file, including unsaved edits. A Grafeo database lets it search the database beyond the initial canvas sample. Explorer filters and assistant previews affect what you see. Each follow-up can still search the whole open source. [Complete GraphJSON](../demos/jsongraph/01-constellation.graphjson) · [Grafeo database](../demos/grafeo/01-constellation.grafeo)

| To do this | Try asking |
|---|---|
| Query the contents | “How many nodes and relationships are in this model?” |
| Filter the active view | “Show me only the user journeys and their steps.” |
| Trace a dependency | “Show the shortest directed path from ‘Confirm the pending import’ to ‘Import one transaction’.” |
| Inspect a selection | Select **Confirm the pending import**, then ask “Which command does the selected interaction issue?” |

Click a citation to open the supporting node or relationship in the Inspector. **Show on graph** displays the answer’s result together in the current view. **Back to view** restores your previous graph, camera and selection. To keep the displayed nodes and relationships as a separate graph, choose **File → Export Visible Subset…** while the result is on screen.

The assistant’s graph tools are read-only in both access modes. They can change the selection and the visible graph. To add, rename or delete a node or relationship, choose **Enable editing** and use the **Edit** menu.

Graph tools run locally. Sending a question sends the question, relevant conversation history and requested graph evidence to OpenAI. **Stop** cancels the current turn. **New chat** clears this window’s conversation. [Step-by-step demo](../demos/README.md#explore-the-model-with-the-assistant)

Answers display Markdown headings, lists, emphasis and code. Drag across text within a paragraph, heading or list item and press **Ctrl+C** (**⌘C** on macOS) to copy the selection. **Copy Markdown** copies the whole answer with its formatting and readable graph names.
