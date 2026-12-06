# Kế hoạch Wave 12 — Unbounded Krita Layers (`TiledSurface`) & Pure Move Tool

- **Ngày lập**: 2026-12-06
- **Trạng thái**: Hoàn thành (Archived — 2026-12-06)
- **Mục tiêu**: Chuyển Paint layers sang cơ chế **Unbounded Layer chuẩn Krita** (dựa trên `TiledSurface` 64×64 đã có ở Tier 1) để pixel nằm ngoài biên canvas **không bao giờ bị cắt bỏ** khi di chuyển, chỉnh sửa hay lưu `.ora`, đồng thời hoàn thiện **Pure Move Tool (`V`)**.

---

## Giai đoạn 1 (P0) — Dual-Store `TiledSurface`, O(1) Lossless Move & Pure Move Polish
- [x] **Tier 1 ([tiled_surface.rs](../../crates/core/src/engine/tiled_surface.rs), [history.rs](../../crates/core/src/engine/history.rs))**:
  - Thêm `TiledSurface::from_flat_rgba_at`, `write_canvas_rect`, `to_tight_flat_rgba` + unit tests (`move_out_of_bounds_and_back_preserves_all_pixels_without_cropping`, `write_canvas_rect_preserves_out_of_bounds_tiles`).
  - Thêm `UndoDelta::LayerOffset { doc_id, layer_id, before_offset, after_offset }` cho phép Undo/Redo dịch chuyển layer tức thì O(1).
- [x] **Tier 3 ([app.rs](../../crates/gui/src/app.rs), [move_tool.rs](../../crates/gui/src/move_tool.rs))**:
  - Thêm `layer_surfaces: HashMap<u64, TiledSurface>` trên `PainterGuiApp` làm nguồn dữ liệu không giới hạn cho Paint layers; `layer_pixels` đóng vai trò Viewport Projection Cache.
  - Nâng cấp `begin_multi_target_move_drag` / `update_multi_layer_move_drag` / `commit_multi_layer_move_drag` và `offset_root_layers_with_undo` (Arrow Nudge / Align / Distribute): kéo Paint layer chỉ dịch `surface.set_offset` + re-project vùng canvas + ghi `UndoDelta::LayerOffset` → **0% crop khi kéo ra ngoài rồi kéo ngược vào**.
  - Đồng bộ `PixelPatch` / Undo / Redo với `layer_surfaces` để pixel ngoài canvas luôn được bảo toàn.
  - Hoàn thiện **Pure Move Tool (`V`)**: tắt select xuyên layer trên canvas, giữ nguyên multi-layer selection từ Layers Panel.
  - Sửa lỗi kéo tạo Guide từ thước (`active_guide_drag` bị xóa sớm) và lỗi layout `New Guide / Layout` (`sharp_segmented_control` truyền nhầm chiều rộng làm chiều cao).

## Giai đoạn 2 (P1) — `.ora` Unbounded `x/y`, Non-Destructive Crop & Free Transform
- [x] Lưu/đọc thuộc tính `x`, `y` & bounding box thật của từng Paint layer trong OpenRaster `.ora` (`io.rs`).
- [ ] `Free Transform (Ctrl+T)` đọc từ `TiledSurface` (kể cả pixel ngoài canvas) và ghi kết quả ngược vào `TiledSurface`.
- [x] `Crop Tool (C)` thêm tùy chọn `Delete Cropped Pixels` (mặc định tắt).

## Giai đoạn 3 (P2) — Direct Sparse Brush & `Layer → Crop Layer to Canvas`
- [ ] Cho Brush/Eraser vẽ trực tiếp ra ngoài biên canvas trên `TiledSurface`.
- [x] Thêm lệnh `Layer → Crop Layer to Canvas` (Menu `Layer` + Layers Panel context menu + Undo/Redo `UndoDelta::LayerSurfaceSnapshot`) khi người dùng chủ động muốn dọn pixel ngoài khung.
