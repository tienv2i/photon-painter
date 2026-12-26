# Plan: Krita-Style Multi-Select, Batch Vector Style Edit & Multi-Layer Free Transform

## Goal
Enable selecting multiple objects/layers (via `Move`, `PathSelect`, or Layers panel), editing their Fill/Stroke/Border styling simultaneously in one undoable operation, and interactively transforming (`Ctrl+T` / Transform Controls) multiple objects or Groups (including Vector Layer containers) together.

## Phase 1: Multi-Select Invariant & Batch Vector Fill/Stroke Edit (`L2` + `L6`)
- Add `PainterDocument::set_layer_selection` (`L2` `doc.rs`) enforcing `move_layer_selection[0] == active_layer_id` (and empty when `<= 1`).
- Fix `handle_path_select_node` (`path_edit_handlers.rs`) and `select_whole_subpaths_in_rect` (`path_multi_ops/selection.rs`) to use `set_layer_selection`.
- Fix `begin_move_gesture` (`ui-iced-painter/src/input/move_input.rs`) so `Shift+Click` always toggles via `painter.layer.pickAt` even inside the current selection bounding box.
- Add `collect_selected_vector_layer_ids` (`L2`) recursing through selected `Vector` layers and `Group` / `Vector Layer` containers.
- Update `handle_shape_recolor`, `handle_shape_set_gradient`, `handle_shape_update_live`, `handle_shape_swap_fill_stroke`, and command enabled predicates to operate on all selected unlocked vector layers atomically (single `doc.touch()` + union `dirty_rect`).
- Update `L6` `snapshot.rs` & `options_snapshot.rs`: detect vector layers across multi-selection/groups, remove hardcoded single-layer `"layer": v.layer_id` pin in `vector_color_picker_btn` when multi-selecting, and add headless + UI unit tests.
- **DoD**: `cargo xtask ci` green, atomic Phase 1 commit.

## Phase 2: Multi-Layer & Group Interactive Free Transform (`L2` + `L6`)
- Add `TransformTarget::MultiLayer` to `engine-painter/src/transform.rs` storing per-leaf `Raster` / `Vector` / `Text` base snapshots.
- Update `build_transform_session`, `apply_transform_to_doc`, `restore_transform_target`, `snap_transform_translation`, and `transform_dirty_pad` (`transform_handlers.rs`) to collect all top-selected layers (recursing into Groups) and transform them in unison around their shared `src_bounds`.
- Update `L6` `snapshot.rs` (`move_transformable`, `move_selection_box_uv`, `move_transform_controls`) to enable Free Transform & Transform Controls for multi-selection and Groups (including Vector Layers) on `Move` and `PathSelect`.
- Update `L6` `gpu_cache.rs` to handle `TransformTarget::MultiLayer` cleanly during interactive preview.
- Add headless + UI tests for multi-object & group Free Transform (scale, rotate, commit, cancel, undo).
- **DoD**: `cargo xtask ci` green, atomic Phase 2 commit.

## Phase 3: Cleanup & Archive
- Archive this plan into `docs/plans/archive/multiselect-edit-transform.md`.
