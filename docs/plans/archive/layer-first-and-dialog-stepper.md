# Plan: UI Kit Numeric Stepper, Dialog Standardization, Apply to Duplicate & Layer-First Architecture

> Active multi-step plan (5 Waves). Commit 1 atomic commit per Wave after passing `cargo xtask ci`.

---

## Goal

1. **Standardized Numeric Controls in UI Kit + Skill (`L1` / `L4` / `L5` + `photon-desktop-ui`)**:
   - **Slider Stepper (2-row)** for bounded parameters (`Rotation`, `Scale`, `Skew`, `Opacity`, `Blur`...):
     ```text
     Label                    < [ number (editable) ] > [unit]
     |-----------o-------------------------------------------|
     ```
   - **Inline Numeric Input (1-row)** for coordinates / wide-range inputs (`Offset X/Y`, `Pivot X/Y`, `Copies`, `Width/Height`...):
     ```text
     Label                                [ editable ][px/%]
     ```
   - Fix `DialogFieldGroupKind::Generic` (`generic_group` in `ui-iced-kit`) to render full labeled rows inside `WidgetCard`.
2. **Standardize `Transform Each` & `Step and Repeat` Dialogs + `Apply to Duplicate` & Smart Repeat (`L1` + `L2` + `L6`)**:
   - Group flat fields into 3 `WidgetCard` sections (`field_groups`), set `preferred_width`, attach units (`px`, `%`, `°`), enable `Live Preview` (undimmed canvas, Cancel restores pristine/latest committed doc), dynamically disable `Pivot X/Y` vs `Anchor` based on `pivot_mode`, and provide Reset.
   - **CorelDRAW-style `Apply to Duplicate`** in `Transform Each`: footer `[Reset]` (Left) | `[Cancel] [Apply to Duplicate] [OK]` (Right), `close_on_success: false`, Undo-safe re-baselining + automatic post-commit live preview re-trigger in `engine-ui::cmd_dialog_press_button`.
   - **Smart Repeat**: `Ctrl+Shift+T` / `Edit > Transform > Repeat Last Transform` omits `duplicate` so it inherits `last_transform_op.with_copy` (in-place after normal ops, duplicate after `Apply to Duplicate` / `Alt+Drag` / `Step and Repeat`); `Ctrl+Alt+Shift+T` always forces `duplicate: true`.
3. **Layer-First Architecture — Remove `FloatingSelection` (Option 1) (`L2` + `L6`)**:
   - **Paste Raster (`Ctrl+V` / `Ctrl+Shift+V`)**: always creates a new Raster Layer above the active layer.
   - **Vector Tools (`Shape`, `Grid`, `Pen`/`CurvaturePen`, `VectorBrush`)**: remove auto-float onto Raster Layer. When active layer is non-vector → create 1 new Vector Layer (`Group { vector_layer: true }`); when active layer is already a Vector Layer (container, child, or standalone `LayerKind::Vector`) → **reuse the active Vector Layer without creating an extra top-level Vector Layer**.
   - **Remove `FloatingSelection` (`active_float`) completely**: extract and preserve `ActiveSelectionMove` (`painter.select.outlineMove*`) for dragging marching-ants outlines; replace raster selection-drag float with automatic **Layer via Cut / Copy** (`painter.layer.viaCut` / `painter.layer.viaCopy`).
   - **Unified Selection-Aware Duplicate & Repeat**: `Ctrl+J` (`painter.layer.duplicate`), `painter.transform.repeat`, `painter.transform.each`, and `painter.transform.stepRepeat` automatically detect `doc.selection` on Raster Layers and operate on the selected pixels only.

---

## Wave 1 — Numeric Stepper & Inline Input (`L1` / `L4` / `L5` / Skill & Docs)

### Changes
- **`crates/engine-ui/src/lib.rs` & `crates/engine-ui/src/handlers.rs`**:
  - Add `NumericFieldStyle` (`Auto`, `SliderStepper`, `InlineInput`, default `Auto`).
  - Add `#[serde(default)] pub unit: Option<String>` and `#[serde(default)] pub numeric_style: NumericFieldStyle` to `DialogFieldSpec`.
  - Update `ui.dialog.open` `params_schema`.
- **`crates/ui-kit/src/dialog.rs`**:
  - Propagate `unit` and `numeric_style` into `DialogFieldModel` + helper `uses_slider_stepper()`.
  - Add unit tests for style resolution and unit roundtrip.
- **`crates/ui-iced-kit/src/kit.rs` & `crates/ui-iced-kit/src/kit/contour_group.rs`**:
  - Implement shared `numeric_slider_stepper_field` (2-row: `Label ... < [editable] > [unit]` + full-width `slider`, `IconId::ChevronLeft`/`ChevronRight` `ButtonVariant::Ghost` `22×22 px`) and `numeric_inline_field` (1-row: `Label ... [editable][unit]`).
  - Update `dialog_field_row`, dialog body rendering, and `generic_group` so `WidgetCard` generic groups and flat dialogs render labeled rows cleanly without duplicating labels.
- **`.agents/skills/photon-desktop-ui/SKILL.md`, `.agents/skills/photon-desktop-ui/references/widget-map.md`, `docs/UI_GUIDELINES.md`**:
  - Document both standard numeric control patterns and their `L1`/`L5` APIs.

### DoD
- `cargo xtask ci` passes; `L1`/`L4` unit tests cover `SliderStepper`, `InlineInput`, and `unit`.

---

## Wave 2 — Standardize `Transform Each` & `Step and Repeat` Dialogs + `Apply to Duplicate` & Smart Repeat (`L1` + `L2` + `L6`)

### Changes
- **`crates/engine-ui/src/handlers.rs`**:
  - In `cmd_dialog_press_button`: when `!btn.close_on_success && dialog.live_preview`, re-trigger `dialog.preview_command` after `btn.command_id` succeeds (keeps Undo snapshots clean).
- **`crates/engine-painter/src/tools.rs`, `transform_batch_handlers.rs`, `commands/paint.rs`, `i18n.rs`**:
  - Add `TransformBatchPreviewSession` in `PainterState`.
  - **`Transform Each`** (`painter.dialog.transform.each`): 3 `WidgetCard` groups (`Position & Scale`, `Rotation & Skew`, `Pivot & Options`), `preferred_width: 460.0`, units (`px`, `%`, `°`), `show_live_preview: true`, `live_preview: true`, footer `[Reset]` | `[Cancel] [Apply to Duplicate] [OK]` (removing `Transform Copy` toggle from dialog body while retaining `duplicate` param for CLI/MCP).
  - **`Step and Repeat`** (`painter.dialog.transform.stepRepeat`): 3 `WidgetCard` groups (`Repeat & Offset`, `Scale & Rotation`, `Pivot & Output`), `preferred_width: 460.0`, units (`px`, `%`, `°`), `show_live_preview: true`, `live_preview: true`, dynamic disable of `pivot_x`/`pivot_y` when `pivot_mode != "custom"` and `anchor` when `pivot_mode == "custom"`, Reset support.
  - Register `painter.transform.batchPreview`, `painter.transform.batchCancel`, `painter.transform.batchReset` (`undoable: false`, strict `params_schema`).
  - Support `keep_preview_session` on `painter.transform.each` so `Apply to Duplicate` commits 1 atomic Undo step, re-baselines preview, and stays open.
- **`crates/ui-iced-painter/src/dialog_handlers.rs`, `shortcuts.rs`, `menus.rs`**:
  - Wire `painter.transform.batchPreview` to hot-path live preview & undimmed backdrop.
  - Switch `Ctrl+Shift+T` / `Edit > Transform > Repeat Last Transform` to `{}` (Smart Repeat inheriting `last_op.with_copy`); keep `Ctrl+Alt+Shift+T` as `{ "duplicate": true }`.

### DoD
- `cargo xtask ci` passes; headless tests verify `field_groups`, `preferred_width`, live preview, `Apply to Duplicate` chained clicks + Cancel + Undo, Smart Repeat (`{}` vs explicit `duplicate`), and conditional pivot disable.

---

## Wave 3 — Vector-on-Vector Layer Reuse & Remove Auto-Float (`L2` + `L6` call sites)

### Changes
- **`crates/engine-painter/src/doc.rs`**:
  - Update `resolve_vector_insert_target()` and `insert_into_vector_layer()` so:
    - Active `Group { vector_layer: true }` or any child inside it inserts into `Existing` (no new Vector Layer).
    - Active top-level standalone `LayerKind::Vector(_)` is upgraded in place to `Group { vector_layer: true, children: [existing, new_child] }` (no extra top-level Vector Layer, each shape keeps its own fill/stroke/live_shape).
    - Active non-vector layer creates 1 new `Vector Layer` container above it.
- **`crates/engine-painter/src/vector_handlers.rs`, `path_paint_ops.rs`, `commands/vector.rs`, tests**:
  - Remove `VectorTargetMode` and all auto-float / `apply_source_vector_edit` paths.
  - Switch `create_grid_impl` from `doc.layers.push` to `doc.insert_into_vector_layer`.
- **Clean up `target_mode` call sites across `L2` tests & `L6`** (`input.rs`, `studio_handlers.rs`, `options_snapshot.rs`, `input/selection.rs`, `lib.rs`, `command_schema_tests.rs`, `path_edit_shape_ops.rs`, `move_lifecycle.rs`, `pen_curve_tests.rs`) so `cargo xtask ci` stays green.

### DoD
- `cargo xtask ci` passes; tests verify Shape, Grid, Pen, and VectorBrush all reuse the active Vector Layer without spawning extra layers.

---

## Wave 4 — Extract Outline Move, Add `Layer via Copy/Cut` & Selection-Aware Repeat (`L2` Additive)

### Changes
- **Extract Outline Move**:
  - New `crates/engine-painter/src/selection_outline_move.rs` keeping `ActiveSelectionMove` and `painter.select.outlineMove{Begin,Step,End,Cancel}`.
- **Layer via Copy/Cut (`crates/engine-painter/src/selection_handlers/clipboard.rs`, `layer_ops_handlers.rs`, `commands/layer.rs`, `i18n.rs`)**:
  - Add `painter.layer.viaCopy` and `painter.layer.viaCut` (extracts selected raster pixels into a new Raster Layer above active, clears selection, selects new layer, 1 atomic Undo step).
  - Make `painter.layer.duplicate` (`Ctrl+J`) delegate to `viaCopy` when an active Raster Layer has a non-empty `doc.selection`.
- **Selection-Aware Repeat & Transform Batch (`crates/engine-painter/src/transform_batch_handlers.rs`)**:
  - Make `painter.transform.repeat`, `painter.transform.each` (including `Apply to Duplicate` and `OK`), and `painter.transform.stepRepeat` automatically extract selected raster pixels as source when `doc.selection` is active on a single Raster Layer.

### DoD
- `cargo xtask ci` passes; headless tests verify `viaCopy`, `viaCut`, `Ctrl+J` on selection, `repeat` / `each` / `Apply to Duplicate` / `stepRepeat` on selection, and `outlineMove*`.

---

## Wave 5 — Remove `FloatingSelection` Across `L2` & `L6` + Final Verification

### Changes
- **Delete `crates/engine-painter/src/float_selection.rs`** and remove `active_float`, `origin_float`, `painter.select.{float,drop,floatCancel}`, and all `commit_active_float` / `delete_active_float` hooks across `L2` (`tools.rs`, `lib.rs`, `move_lifecycle.rs`, `handlers.rs`, `selection_handlers.rs`, `selection_handlers/clipboard.rs`, `selection_extra_handlers.rs`, `transform.rs`, `transform_handlers.rs`, `commands/selection.rs`, `smart_guides.rs`, `i18n.rs`, tests).
- **`crates/ui-iced-painter/src/input/move_input.rs`, `input/transform_input.rs`, `input.rs`, `gpu_cache.rs`, `snapshot.rs`, `studio_handlers.rs`, `menus.rs`, `shortcuts.rs`, `lib.rs`**:
  - Remove `has_floating_selection`, `moving_selection_float`, GPU float preview.
  - When dragging Move tool on a Raster Layer with active selection: invoke `painter.layer.viaCut` (or `viaCopy` with `Alt`), then immediately begin `painter.layer.moveBegin` / `moveStep` with GPU Move Preview.
  - Wire arrow-key nudge on raster selection through `viaCut`/`viaCopy` + `layer.move`.
  - Wire `Ctrl+Shift+J` (`painter.layer.viaCut`) and menu items `Layer via Copy` / `Layer via Cut`.
  - Update existing `L6` tests and add regression tests for the new Layer-first flows.

### DoD
- `cargo xtask ci` passes with 0 warnings/failures.
- Visual verification (`photon-dialog-verify` with isolated `XDG_CONFIG_HOME`) on `Transform Each` & `Step and Repeat` in `En` + `Vi`, `Dark` + `Light`, normal + `640×420`.
- Move this plan to `docs/plans/archive/layer-first-and-dialog-stepper.md` upon completion.
