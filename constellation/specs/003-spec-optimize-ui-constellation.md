# 003 · Inspector readability and the node editor

**Status** Proposed · 5 December 2026  
**Applies to** The native Constellation desktop workbench on Linux and macOS. All dimensions below are logical pixels.

## 1. Objective and evidence

A user inspecting a selected node must be able to read every property and retrieve its complete value at any supported Inspector width. Opening **Edit…** must keep the graph visibly behind the editor. Closing it should bring the user back to the entity and place they were inspecting. Implement the Inspector fix first. [Workbench specification, §9.4](001-constellation-implementation-spec.md#94-inspector-and-editing-dialogs)

The Linux release review used the 18-node walkthrough with **New native IDs map to every source entity** selected (ID `out-import`). Its properties reproduce two distinct faults. At the default 240 px Inspector width, the scrollbar covers the end of `baseline-01`. The unbroken `sourceHash` draws over its own key. Ordinary words also collide at 150 px, and the hash still overlaps at the maximum 340 px. The current row divides space in a fixed 4-to-5 ratio, aligns the value to the right, and silently limits its preview to 400 characters. [Walkthrough graph](../demos/jsongraph/01-constellation/00-start-here.graphjson) · [Inspector implementation](../crates/constellation-desktop/src/app/ui.rs)

At both 1280 × 820 and the minimum 740 × 520, **Edit → Edit Selection…** replaces the document body. The graph, Explorer, Inspector and selection ring disappear. The property list has a fixed height of 90 px even when the window has ample room below it. Node and relationship creation and editing share this form, so all four entry points should use the same modal. [Form construction and editing commands](../crates/constellation-desktop/src/app.rs)

## 2. Inspector layout

1. **Measure the usable width.** Reserve the vertical scrollbar gutter and its spacing before laying out any row. Use the same gutter with the scrollbar idle or hovered so text stays in place. Keep the existing 150–340 px preference range and 240 px default.
2. **Fit the row to its contents.** A short key and a short scalar such as `revision` and `1` may share a line when both fit at the current text scale. Otherwise put the key and its quieter type label above a left-aligned, full-width value. Descriptions, paths, hashes and structured values use this stacked layout. At the narrowest width even the key, type and row actions must be able to wrap onto separate lines.
3. **Keep long values readable.** Wrap prose at word boundaries and allow a break within a token that exceeds the available width. Apply the same rule to long keys, captions, IDs and relationship endpoint labels. Give hashes, paths and structured values a bounded preview, with an ellipsis wherever content was omitted. Offer **Expand** and **Collapse** on shortened values. Expansion reveals the complete displayable value within the pane’s vertical scroll flow.
4. **Provide the exact value on demand.** **Copy full value** on a shortened property copies that property alone. For a string, preserve the original Unicode, whitespace and line breaks. For a supported non-string value, use its complete GraphJSON value representation and keep its type visible in the Inspector. Obtain the value from the selected entity at activation time. The preview limit and visual line breaks must never affect the clipboard payload. Preserve the existing read-only summaries for unsupported database values.
5. **Keep interactions local.** Expand, collapse and copy must work by keyboard and pointer, including in read-only documents. These actions must preserve selection and camera position. Associate expansion with the selected entity and property so selecting a different node cannot expand an unrelated value with the same key.

## 3. Document-modal editor

### Placement and visual hierarchy

Center one modal surface over its owning document. Measure against the full application-drawn client area, including the in-window menu on Linux. OS title bars and the macOS system menu are outside that rectangle. The default size is **85% of client width and 85% of client height**, rounded to the nearest logical pixel. **Maximize** leaves a **16 px inset on each side**. **Restore** returns to 85% of the current client size. Recompute after a resize or display-scale change, keeping the draft and keyboard focus.

| Document client area | Default editor | Maximized editor |
|---|---:|---:|
| 1280 × 820 | 1088 × 697 | 1248 × 788 |
| 740 × 520 | 629 × 442 | 708 × 488 |

Keep the live workbench mounted beneath a translucent scrim. The exposed margins must show recognizable parts of the document in both themes and both editor sizes. Use an opaque, rounded Material-style surface with a distinct border or elevation. A fixed header identifies the operation and entity, for example **Edit node · New native IDs map to every source entity**, and contains the labeled **Maximize** or **Restore** control. For a new entity, use **New node** or **New relationship**. Keep the canonical ID available inside the form.

### Form and interaction

- Keep **Apply** and **Cancel** visible in a fixed footer. Let the body scroll and the property list use the available height. At the minimum window size, stack key, type and value controls as needed. All fields, validation messages and actions must remain reachable at both editor sizes.
- Retain the shared typed-property draft, label or relationship-type fields, and relationship endpoint and direction controls. Give long string values a wrapping, multiline editing field. Keep the existing raw typed-JSON editing capability available through an **Advanced** disclosure so the structured property list can be the primary editing surface.
- Move focus into the editor on opening. Tab and Shift+Tab cycle through its controls. The scrim consumes outside clicks and wheel events. Suppress commands targeting the covered graph from pointer input, keyboard shortcuts and the owning window’s menus. A second document window remains independently operable. Route system close requests through the existing document lifecycle.
- **Cancel** and **Escape** dismiss the draft and return focus to the invoking control, or to the selection if that control is unavailable. Outside clicks leave the draft open. **Apply** uses the existing validation and commit path. A validation or pre-commit write failure keeps the draft open with its error visible. Prevent duplicate submissions during a database write and retain the existing committed-but-refresh-failed recovery path.
- On dismissal, preserve the perspective, camera, Explorer and Inspector scroll positions, and selection wherever the edited entity remains visible. Reflect an accepted edit in the Inspector and preserve existing selection behavior for newly created entities. Clamp a restored scroll position only if the updated content has become shorter.

## 4. Implementation and verification

Build the workbench as a stable base layer and attach the scrim and form above it. The current confirmation dialog and menu stack provide local examples. Keep modal size mode, draft and focus ownership per document. Check command routing as well as widget hit testing, including the native macOS menu. Reuse the existing graph cache and software compositor. Typing in a field, expanding an Inspector value or moving across the modal must not invalidate stationary graph geometry. [Workbench view](../crates/constellation-desktop/src/app/ui.rs) · [Window and menu routing](../crates/constellation-desktop/src/app/desktop.rs) · [Repaint specification](002-spec-optimize-performance.md)

| Check | Passing result |
|---|---|
| Inspector at 150, 240 and 340 px | On `out-import`, read `baseline-01`, the description and the hash at each width. Text stays clear of adjacent keys and the scrollbar. Expand the hash and compare the copied value with the fixture. |
| Content boundaries | Exercise a short number, empty string, long unbroken key, multiline Unicode string longer than 400 characters, and a structured property. Every shortened value announces the omission and expands fully. Clipboard comparisons use the original value. |
| Geometry and context | At both client sizes in the table, open, maximize, resize and restore. Verify the four margins and the visible underlying document in light and dark themes. Scroll to the last field with the header and footer still visible. Repeat at a fractional display scale. |
| Modal ownership and editing | Open from the Inspector and the Edit menu. Exercise Tab, Shift+Tab, Escape, an outside click, a graph shortcut and switching document windows. Test node and relationship creation and editing, successful Apply, a rejected draft, and Cancel. Only an accepted edit changes data in its owning document. |
| Return to work | Pan the graph, select a node, scroll both sidebars and edit a property. Check selection, camera, scroll and focus after Cancel and again after Apply. Compare the dismissed overlay against a full repaint for the same final state. |
| Responsiveness | Repeat the release-build selection, sidebar-scroll, menu-latency and idle checks on the same walkthrough and host. Compare p50 and p95 with the pre-change release. Check that an open, stationary editor schedules no continuous redraw apart from normal caret activity. |

Record the tested build, platform, display scale, before/after captures and timings with the existing acceptance evidence. Use native Linux and macOS interaction runs where available and identify any platform verified only by compilation. [Native regression tests](../crates/constellation-desktop/tests/repaint_x11.rs) · [Acceptance evidence](../docs/acceptance.md)
