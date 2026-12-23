# Plan: Selection Smoothness, Dialog Fixes, Zero-Delay Preview, Vector-on-Raster & Add Layer Menu

> **Status:** Active
> **Created:** 2026-12-23

---

## Phase 1 — Zero-Delay Live Previews & Screen-Space Lasso/Selection Smoothness
- **Zero-delay preview (`0 ms`):**
  - Remove the `135 ms` slider debounce in `crates/ui-iced-painter/src/dialog_handlers.rs` (`schedule_dialog_preview_debounce` / `pending_dialog_preview` / `dialog_preview_debounce_seq`) so numeric slider changes update previews immediately.
  - Keep existing GPU LUT proxy, viewport-clipped filter preview, and `LatestWinsWorker` cancellation.
  - Reduce/remove artificial throttle in `crates/ui-iced-painter/src/input/refine.rs`.
- **Lasso & Selection smoothness when zoomed in:**
  - Replace fixed `3.0` document-pixel sampling threshold (`>= 9.0`) in `crates/ui-iced-painter/src/input.rs` with zoom-aware screen-space threshold (`min_doc_dist = (1.5 / zoom).clamp(0.15, 2.0)`).
  - Append `last_doc_pointer` to live preview polyline in `crates/ui-iced-painter/src/lib.rs` for Freehand Lasso, OutlineFill, and QuickSelect so the preview stays glued to the cursor.
  - Use adaptive segment count in `ellipse_preview_poly_uv`.
- **DoD:** Unit tests for zoom-aware lasso sampling and immediate dialog preview + `cargo xtask ci`.

## Phase 2 — Move Adjustments to `Filter > Adjust` & Add Similar Color Selection Tool
- **Menu reorganization:**
  - Move `image.adjustments` submenu from `Image` to `Filter > Adjust` (`painter.menu.filter.adjust` EN: `"Adjust"`, VI: `"Điều chỉnh"`).
- **Similar Color Selection Tool (`WandToolMode::SimilarColor`):**
  - Add `WandToolMode::SimilarColor` in `crates/engine-painter/src/tools.rs`, `painter.select.similarColor` command in `commands/selection.rs` + `selection_handlers.rs` (non-contiguous global color match from clicked pixel with `tolerance`, `anti_alias`, `sample_all_layers`, `op`), EN+VI i18n keys.
  - Wire into ToolRail flyout, Options bar, canvas click dispatch (`input/selection.rs`), and `Select` menu.
- **DoD:** Headless & UI tests for `Filter > Adjust` and `SimilarColor` tool + `cargo xtask ci`.

## Phase 3 — Color Range & Select and Mask (Refine Edge) Dialog Fixes
- **Shared `dialog_model_panel` (`crates/ui-iced-kit/src/kit.rs`):**
  - Support dragging via `dialog_pos` (anchored cleanly near right edge without overlapping sidebar when first opened), wider width (`384 px` clamped to window) so EN+VI labels & footer (`Live Preview` + `Cancel` + `OK`) never clip.
  - Pin preview thumbnail above the scrollable body so it never scrolls out of view.
  - Fix slider threshold in `typed_field` (`max - min <= 1000.0`) so `range_px` (`1..500`) and `brush_size` (`1..500`) render sliders.
- **Color Range fixes:**
  - Sync `color_range_overlay` / `color_range_thumbnail` on hot-path & synchronous small-image previews (`<= 128×128`).
  - Allow canvas Pan/Zoom (scroll, middle-drag, Space+drag) while Color Range is open.
  - Add Eyedropper mode selector (`sample` / `add` / `subtract`) in the dialog and use hot-path picking.
- **Refine Edge fixes:**
  - Pin `tool` & `brush_size` cleanly and verify EN+VI layout.
- **DoD:** Unit tests for Color Range sync/pan-zoom/pick-mode and Refine Edge sliders + `cargo xtask ci`.

## Phase 4 — Add Layer Split-Button & Full Dropdown Menu
- Upgrade Layers Panel `+` button (`crates/ui-iced-kit/src/layers_panel.rs` & `crates/ui-iced-painter`) into a split button:
  - Click `+`: quick-create Raster Layer (`painter.layer.add`).
  - Click `▾` or right-click `+`: open dropdown menu with Raster, Vector, Group, Gradient Fill, Clone, File, and Adjustment Layer submenu (all 15 adjustment kinds).
- **DoD:** Unit tests for Add Layer menu items & EN+VI i18n + `cargo xtask ci`.

## Phase 5 — Pen & Shape on Raster Layer -> Floating Selection -> Auto-Merge
- In `crates/engine-painter/src/vector_handlers.rs` & `float_selection.rs`:
  - When active layer is `Vector` (or `Vector Group`): preserve existing vector creation.
  - When active layer is `Raster`: rasterize the new Shape / committed Pen path into a `TiledSurface` piece and enter `FloatingSelection` on the active Raster layer (marquee outline + GPU movable quad).
  - Auto-drop/merge into the Raster layer on `Ctrl+D` / deselect / click outside / `Enter` / tool switch; `Esc` cancels and restores original pixels.
- **DoD:** Headless & UI tests for Vector vs Raster behavior + `cargo xtask ci`.

## Phase 6 — Final CI & Plan Archival
- Run full `cargo xtask ci`, archive this plan to `docs/plans/archive/`, keep `docs/plans/curve-tools-analysis.md` in `docs/plans/`.
