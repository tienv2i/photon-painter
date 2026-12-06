# Plan: Layer Multi-Select, Merge, Flatten & Rasterize

**Partially implemented.** Flatten Image, Rasterize Layer, Merge Down and Merge Visible are available in the Layer menu with one-step Undo/Redo. Merge Down bakes the target’s masks/effects and applies the source blend mode; Merge Visible preserves hidden subtrees. Flatten uses the visible composite and retains the document background and transparency. Rasterize converts the active visible, unlocked Vector layer, including any text objects it contains. Multi-select Merge Layers, object-level Rasterize Text and panel multi-select remain open.

## Goal

Add professional layer operations to Photon Painter:

- **Multi-select layers**: Ctrl/Shift click rows in the Layers panel (Tier 2
  `sidebar`), with a `selection: BTreeSet<u64>` on the document/protocol side so
  headless + MCP can drive it. Active layer remains the anchor for range
  selection.
- **Merge Layers** (`Ctrl+E`): composite the selected paint layers (bottom to
  top) into the bottom-most target layer; keep the target's blend/opacity,
  delete the others. Vector layers must be rasterized first or rejected.
- **Merge Down** (`Ctrl+Shift+E`): single-layer variant against the layer below.
- **Merge Visible** (`Ctrl+Alt+E`): composite all visible paint layers into one
  new layer; hide-or-remove sources per preference.
- **Flatten Image**: composite the whole visible document (including valid
  masks/effects) into a single Paint layer, dropping transparency rules per
  preference (Flatten vs. Merge Visible semantics).
- **Rasterize Layer**: convert a Vector layer ("Rasterize Layer") or a Text
  object ("Rasterize Text") into pixels at document resolution, honoring the
  layer transform and clipping.

## Architecture constraints

- **Tier 1** (`crates/core`): layer compositing/merge math, new
  `UndoDelta`/`HistoryTransaction` variants for multi-layer replacement
  (`RemovedLayers` + `AddedLayerSubtree` in one transaction, reuse
  `PixelPatchUndo` where only pixels change). Must stay headless, no egui.
- **Tier 1** (`crates/protocol`): multi-selection IDs on `DocumentTab`
  (or a per-document `layer_selection`), serialized to `.ora` metadata.
- **Tier 2** (`crates/ui-components/sidebar.rs`): shift/ctrl row selection,
  selection highlight using `sharp_palette`, `PainterIcon` only, tooltips for
  shortcuts. No prose in the panel; menu actions in a `sharp_popup_frame`.
- **Tier 3** (`crates/gui`): bind menu items/keybindings to `AppCommand` and
  dispatch. Keep the shell thin.

## Rules to respect

- Merge/Flatten/Rasterize must be **one undo step** and must preserve the
  document size/DPI.
- Locked/hidden layers: respect `resolve_apply_targets`; skip hidden in
  "Merge Visible", reject locked in explicit selection with an explanation
  tooltip.
- Group layers: merging across a Group boundary must be rejected or resolved to
  a common parent (decide in design review).
- All UI through `sharp_*` components; `CornerRadius::ZERO`, `Shadow::NONE`,
  `sharp_palette`, `PainterIcon`; shortcuts live in `.on_hover_text`.
- Verification: `cargo fmt --all -- --check`, `cargo clippy --workspace
  --all-targets -- -D warnings`, `cargo test --workspace`.

## Suggested order

1. Extend the core layer operations to support the remaining merge cases.
2. Define object-level Rasterize Text behavior and add rendering tests.
3. Tier 2 sidebar multi-select + context menu actions.
4. Tier 3 command wiring + keybindings + docs.
5. Optional: MCP/headless commands for merge/flatten/rasterize.

## Open questions

- Precedence when selecting a mix of Paint/Vector/Group layers.
- Whether to offer additional Flatten options for the document background.
- Whether multi-select survives Undo and project save/reopen.
