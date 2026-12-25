# Plan: Arrange, Pathfinder, Multi-Node Transform & Custom Grid Sidebar

## Goal
Add a reusable **Arrange & Grid** panel available in both **Docked** and **Floating** Right Sidebar modes, combining:
1. Context-aware **Align & Distribute** and **Pathfinder** (works on Shapes/Layers AND selected Path Nodes in `DirectSelect`).
2. **Advanced Multi-Node Transform** in `DirectSelect` (bounding box + scale/rotate/skew/flip/pivot + numeric controls, 1 atomic Undo).
3. **Custom Canvas Grid** (cols/rows density controls, `−`/`+`, snap to grid) + **Interactive Vector Grid Tool** (`ShapeKind::Grid` under `Shape` tool group, `Lines`/`Cells`, `↑↓←→` during drag).
4. **Real UI visual verification** across `En`/`Vi`, `Dark`/`Light`, Docked/Floating, and normal/`640×420` windows.

---

## Phase 1 — Engine `L2`: Pathfinder (`Divide` + Direct Select Subpaths) & Node Align
- Add `painter.path.alignNodes` (`mode`: `left|center_h|right|top|center_v|bottom|distribute_h|distribute_v`, `reference`: `selection|canvas|key_node`) translating anchors together with `handle_in`/`handle_out`.
- Extend `painter.path.boolean`:
  - Add `"divide"` operation using the existing planar segment arrangement in `vector_boolean.rs`.
  - Add optional `"scope": "all" | "selected_subpaths"` so Direct Select node selections operate only on touched subpaths.
- Explicit `params_schema`, strict parameter validation, CLI/MCP parity, and headless unit tests.
- **DoD**: `cargo xtask ci` passes + atomic commit.

## Phase 2 — Engine `L2` + Canvas `L6`: Multi-Node Advanced Transform
- Add `painter.path.transformNodesBegin`, `painter.path.transformNodesStep`, `painter.path.transformNodesEnd`, `painter.path.transformNodesCancel`, and one-shot `painter.path.transformNodes` (scale, rotate, skew, flip H/V, translate around pivot).
- Transform `anchor`, `handle_in`, and `handle_out` of selected nodes only (preserving unselected neighbors' handles).
- Add `direct_select_transform_box: bool` toggle in `PainterState` (`painter.path.setTransformBox`).
- Render `TransformOverlay` on canvas when `DirectSelect` has `≥ 2` selected nodes and `direct_select_transform_box` is enabled; drag handles via hot-path `exec_path_hot_step`.
- **DoD**: `cargo xtask ci` passes + atomic commit.

## Phase 3 — Engine `L2` + `L5`/`L6`: Custom Grid Overlay, Grid Snap & Vector Grid Tool
- Extend `PainterState` and `painter.view.grid`: `custom_grid`, `grid_cols`, `grid_rows`, `grid_link`, `grid_subdivisions`, `grid_snap`, `grid_style` (`lines|cells`), plus step helpers (`delta_cols`/`delta_rows`).
- Update `canvas_grid.rs` (`L5`) to draw 2-tier custom grid (major + subdivision lines) alongside `iso_grid` and `pixel_grid`.
- Integrate `grid_snap` into `smart_guides.rs` / `SnapMode` so Move & Free Transform snap to custom grid lines when `snap_enabled && custom_grid && grid_snap`.
- Add `ShapeKind::Grid` to `shapes.rs`, `painter.shape.createGrid`, `Shape` ToolRail flyout, Options Toolbar (`Cols`, `Rows`, `Mode`), live canvas drag preview with `↑↓←→` row/col adjustment.
- **DoD**: `cargo xtask ci` passes + atomic commit.

## Phase 4 — Shared Sidebar `L4`/`L5`/`L6`: Arrange & Grid Panel (Docked & Floating) + Visual Scan
- Add `ArrangePanelSpec` (`L4` `ui-kit`) to `SidebarPanelTab` with Align, Pathfinder, Multi-Node Transform, and Grid sections.
- Build shared Iced panel widget in `L5` (`ui-iced-kit`) using `kit` controls (`Ghost` `24×24`, `CompactScrubber`, `Segmented`, `Toggle`).
- Wire into `RightSidebarSpec` in `L6` (`ui-iced-painter`) for both Docked (collapsed strip + flyout & bottom tab) and Floating sidebar modes, with full `En` + `Vi` i18n keys.
- **Visual Scan**: Capture and inspect real UI screenshots (`En` + `Vi`, `Dark` + `Light`, Docked + Floating, normal + `640×420`), fix any clipping/layout issues, pass `cargo xtask ci`, commit, and archive this plan to `docs/plans/archive/`.
