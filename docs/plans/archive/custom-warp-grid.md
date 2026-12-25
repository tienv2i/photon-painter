# Plan: Custom Warp Grid & Split Warp (`Free Transform → Warp`)

## Goal
Upgrade `Free Transform → Warp` from a fixed `1×1` (16-point) bicubic patch to a **Composite `cols × rows` Bicubic Bézier Warp Grid** with **Split Warp** (add columns/rows/crosswise splits anywhere on the warped mesh via exact De Casteljau subdivision), **auto-snapping to intersections**, and **multi-node warp dragging**.

---

## Phase 1 — Engine `L2`: Composite `WarpMesh`, De Casteljau Split & Inverse UV
- Upgrade `WarpMesh` (`crates/engine-painter/src/transform/warp.rs`) to store:
  - `u_splits: Vec<f64>` (length `cols + 1`, starts `[0.0, 1.0]`)
  - `v_splits: Vec<f64>` (length `rows + 1`, starts `[0.0, 1.0]`)
  - `points_uv: Vec<[f64; 2]>` (row-major `(3*cols + 1) * (3*rows + 1)`, backward-compatible with `1×1` = 16 points)
- Implement:
  - `eval_uv(u, v)` across composite patches (100% backward-compatible with all `WarpStyle` presets).
  - `subdivide_u(u)` and `subdivide_v(v)` using exact cubic De Casteljau subdivision (shape-preserving!).
  - `set_grid(cols, rows)` (resets or subdivides cleanly into `cols × rows` uniform patches, `1..=12`).
  - `inverse_uv(target_uv)` (coarse grid search + Newton-Raphson refinement) + `snap_split_uv(u, v, tol_u, tol_v, shift_nice)` for auto-snapping to existing grid lines / intersections.
  - `move_anchor_delta(anchor_idx, duv)` / `move_control_point(idx, new_uv)` (dragging an anchor translates its adjacent tangent handles together, keeping smooth $C^1$ continuity!).
- Extend `painter.transform.update` (`crates/engine-painter/src/transform_handlers.rs` & `commands/paint.rs`) with explicit schema:
  - `warp_grid`: `[cols, rows]`
  - `warp_split_u`: `number (0..1)`
  - `warp_split_v`: `number (0..1)`
  - `warp_point_idx` / `warp_point_doc` / `warp_point_uv` (works for arbitrary grid size!)
  - `warp_anchor_indices` + `warp_delta_doc` (multi-node drag in one step)
- Unit tests proving shape invariance under `subdivide_u`/`subdivide_v`, `set_grid`, `inverse_uv`, and `painter.transform.update`.
- **DoD**: `cargo xtask ci` passes + atomic commit.

## Phase 2 — Shared Overlay `L4`/`L5`: Generalized `WarpOverlaySpec` & GPU Tessellation
- Generalize `WarpOverlaySpec` (`crates/ui-kit/src/transform_overlay.rs`):
  - `points_uv: Vec<[f32; 2]>` (control points)
  - `anchor_indices: Vec<usize>` (intersection anchor indices `(3*c, 3*r)`)
  - `selected_anchors: Vec<usize>`
  - `grid_curves_uv: Vec<Vec<[f32; 2]>>`
  - `split_preview_curves_uv: Vec<Vec<[f32; 2]>>` (live curved split line preview)
  - `split_preview_dots_uv: Vec<[f32; 2]>` (highlighted intersection nodes about to be created/snapped)
- Update `TransformHandle::WarpPoint(u16)` (supports up to 12×12 grids = 1369 points cleanly).
- Update `draw_warp_overlay` in `crates/ui-iced-kit/src/image_stage.rs` to distinguish:
  - Anchor intersection nodes (crisp filled/outlined squares, accent-filled when selected)
  - Tangent handles (smaller circles with arms connected to active/corner anchors)
  - Split preview curve + magenta/accent intersection snap dots.
- Scale GPU `StageWarpGrid` tessellation density smoothly with `cols`/`rows`.
- **DoD**: `cargo xtask ci` passes + atomic commit.

## Phase 3 — App UI `L6`: Warp Options Bar, Split Warp Interaction & Multi-Node Drag + Visual Scan
- Options Bar in `TransformMode::Warp` (`crates/ui-iced-painter/src/options_snapshot.rs`):
  - Grid preset dropdown (`1×1`, `3×3`, `4×4`, `5×5`, `Custom`)
  - `Cols` and `Rows` scrubbers (`1..=12`)
  - Split tool buttons: `Split V`, `Split H`, `Split Cross` (with active state + hover preview on canvas + auto-snap to intersections!)
- Canvas interactions (`crates/ui-iced-painter/src/input.rs` & `transform_input.rs`):
  - In Split mode (or holding `Alt` over warp mesh): hover computes `inverse_uv` + auto-snaps to existing splits/intersections, rendering curved preview + intersection dots; click executes `warp_split_u` / `warp_split_v`.
  - In Edit mode: `Shift+Click` toggles multi-node warp selection; dragging an anchor translates all selected anchors + their tangent handles together; dragging a tangent handle adjusts curvature.
- Full `En` + `Vi` i18n keys, `cargo xtask ci` pass, real UI visual scan (`En` + `Vi`, `Dark` + `Light`, split preview & multi-node warp), commit, and archive plan.
