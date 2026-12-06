# Master Plan: Bug Fixes, Feature Roadmap & Technical Debt

- **Ngày lập**: 2026-12-06
- **Trạng thái**: Kế hoạch tổng hợp (gom toàn bộ lỗi phát hiện, tính năng mới đã phân tích và nợ kỹ thuật còn mở từ các plan trước).
- **Tham chiếu liên quan**:
  - [ARCHITECTURE.md](../ARCHITECTURE.md)
  - [UI_GUIDELINES.md](../UI_GUIDELINES.md)
  - [HANDOFF.md](../HANDOFF.md)
  - [canvas-large-image-performance.md](canvas-large-image-performance.md)
  - [layer-multi-select-merge-flatten-rasterize.md](layer-multi-select-merge-flatten-rasterize.md)

---

## Đã hoàn thành trong phiên này

- [x] **Move Tool + Selection (3 lỗi lớn)**:
  - `move_passive_transform_bounds` bám đúng vùng selection thay vì vẽ khung cả layer; ẩn `hover_outline` cả layer khi đang có selection trên Paint layer.
  - Tăng tốc kéo Move Tool: fast-path tịnh tiến nguyên pixel (`pure_integer_translation`), `render_preview_incremental`, `SelectionMask::set_from_shifted_patch` dịch contour trong $O(\text{edges})$, `update_layer_texture_partial`, và cache `cached_sibling_rects` một lần khi bắt đầu kéo.
  - Giữ phiên nổi `MoveToolState::floating_selection` xuyên suốt nhiều lần kéo / dịch phím mũi tên, chỉ commit thành 1 Undo step khi hủy chọn (`Ctrl+D`), đổi tool/layer/tab, bấm `Enter`, click ra ngoài hoặc chạy lệnh sửa selection/layer (`Ctrl+Z` hoàn tác trực tiếp phiên nổi).

---

## Đợt 0 (P0 — Sửa lỗi nghiêm trọng ngay lập tức) — ✅ Đã hoàn thành

### 0.1. Sửa lỗi `composite_doc_buffer` đè trắng toàn bộ layer phía dưới
- [x] Đổi lại công thức chuẩn Porter–Duff **`layers (fg) OVER background (bg)`** trong `composite_doc_buffer` (`crates/gui/src/app.rs`) kèm fast-path cho pixel `alpha == 255` / `alpha == 0`.
- [x] Thêm unit test `composite_doc_buffer_draws_layers_over_opaque_background_with_vector_layer` xác nhận nền trắng + Raster + Vector hiển thị đúng từng pixel.

---

## Đợt 1 (P1 — UX cốt lõi: Move/Transform 2 chế độ, Chuẩn Dialog Section & Stroke Selection) — ✅ Đã hoàn thành

### 1.1. Move Tool 2 chế độ rõ ràng (Move thuần ↔ Transform) & Tối ưu mượt Transform
- [x] Bỏ checkbox `Transform Controls` và passive transform box trên Move Tool (`crates/gui/src/move_tool.rs`, `crates/gui/src/app.rs`); Move Tool mặc định ở chế độ Move thuần và chỉ vào Transform khi bấm 1 trong 5 nút Transform hoặc `Ctrl+T`.
- [x] Thêm `FloatingTransformSession::interactive_preview` (`crates/core/src/engine/transform.rs`): dùng `Bilinear` (4-tap) trong lúc kéo chuột và tự render lại bằng filter đích (Bicubic/Lanczos) khi nhả chuột hoặc Commit.

### 1.2. Chuẩn hóa bố cục nhiều mục trong Dialog (`sharp_titled_section` / `sharp_toggle_section`)
- [x] Chuẩn hóa quy tắc **Titled Section** trong `docs/UI_GUIDELINES.md`.
- [x] Triển khai `sharp_titled_section`, `sharp_toggle_section` (`crates/ui-components/src/chrome.rs`) và `sharp_modal_dialog_with_left_footer_enabled` (`crates/ui-components/src/dialog.rs`).

### 1.3. Tính năng `Edit → Stroke Selection...` (chuẩn Krita, có Live Preview đầy đủ)
- [x] Tier 1 (`crates/core/src/engine/stroke_selection.rs`): `StrokeSelectionParams`, `StrokeSelectionPreviewSession`, 2D Euclidean SDF (Felzenszwalb–Huttenlocher 2-pass) cho chế độ `Line` (`Inside`/`Center`/`Outside`, Anti-alias), `extract_contour_loops` + Brush Engine cho chế độ `CurrentBrush`, `Fill` trước → `Stroke` đè sau trong 1 `HistoryTransaction`, đầy đủ unit test.
- [x] Tier 2 (`crates/ui-components/src/stroke_selection_ui.rs`): `StrokeSelectionDialogState` + `show_stroke_selection_dialog` dùng 2 `sharp_toggle_section` (**Stroke** & **Fill**) + footer `Preview` / `Reset` / `Cancel` / `Apply`.
- [x] Tier 3 (`crates/gui/src/app.rs`): Nối `Edit → Stroke Selection...` + Live Preview + partial texture upload.

---

## Đợt 2 (P1 — Menu `Path` & Dọn nợ Menu Bar) — ✅ Đã hoàn thành 100%

### 2.1. Xây dựng Menu `Path` (đặt sau `Select`)
- **Phase 2A (✅ đã hoàn thành)**:
  - [x] Tier 1 (`crates/core/src/engine/path_ops.rs` + 8 unit test): `selection_to_vector_paths` (RDP + Catmull–Rom), `simplify_vector_path`, `reverse_vector_path`, `set_vector_path_closed`, `subdivide_vector_path`, `set_vector_path_nodes_smooth`, `reorder_vector_items` (`PathOrderOp`), `fill_vector_paths_onto_rgba`, `stroke_vector_paths_onto_rgba`.
  - [x] Tier 3 (`crates/gui/src/app.rs`): Menu `Path` đầy đủ sau `Select` (`Path to Selection`, `Selection to Path`, `Fill Path`, `Stroke Path (Line)`, `Stroke Path with Brush`, `Close/Open`, `Reverse`, `Simplify`, `Subdivide`, `Smooth/Corner Nodes`, `Order`, `Duplicate`, `Delete`).
- **Phase 2B (✅ đã hoàn thành)**:
  - [x] **Boolean Path** (khi chọn ≥ 2 Path khép kín): `Union`, `Subtract`, `Intersect`, `Exclude` (`BooleanPathOp`, `boolean_vector_paths` trong `crates/core/src/engine/path_ops.rs` + menu `Path → Boolean`).
  - [x] **Convert Text to Path** (`rasterized_text_to_vector_paths` trong `crates/core/src/engine/path_ops.rs` + menu `Path → Convert Text to Path` chuyển glyph outlines sang `VectorShapeItem` chỉnh sửa node trong 1 bước Undo).

### 2.2. Dọn nợ Menu Bar (enable-state, i18n, mục còn thiếu)
- [x] Bổ sung `Edit → Paste in Place` (`Ctrl+Shift+Alt+V`) và lối vào `Layer` (`New Fill Layer`, `Add Transparency/Filter/Transform Mask`, `Move Layer Up/Down`).
- [x] Chuẩn hóa `add_enabled_ui` theo ngữ cảnh cho `Edit → Undo/Redo/Paste Into Selection/Stroke Selection`, `Image → Crop to Selection`, `Layer → Delete/Merge Down/Move Up-Down`, `Select → Deselect/Reselect/To New Layer/Save Selection`, và `Path`.
- [x] Hoàn thiện i18n EN/VI (`crates/ui-components/src/i18n.rs`): đầy đủ chuỗi song ngữ cho toàn bộ menu, dialog, công cụ mới.
- [x] `File → Place Image as Layer...` (chèn ảnh thành Paint layer mới căn giữa/tự fit vào canvas trong 1 bước Undo), `Select → Color Range...` (Tier 1 `build_color_range_mask` + Tier 2 `color_range_ui.rs` Live Preview + click lấy mẫu trên canvas), và `Select → Transform Selection` (`transform_selection_mask` + gizmo tương tác biến đổi vùng chọn không ảnh hưởng pixel layer).

---

## Đợt 3 (P2 — Mở rộng Tool Rail & Bộ Filter) — ✅ Đã hoàn thành

### 3.1. Flyout Selection & Retouch trên Tool Rail (không làm dài Tool Rail)
- **Nhanh (tận dụng code có sẵn)**:
  - [x] `MagicWand` flyout: thêm **Similar Color Selection** (`contiguous = false`).
  - [x] `Lasso` flyout: thêm **Bézier Selection** (tái sử dụng `BezierNode` + đường cong cubic + rasterize vào `SelectionMask`).
  - [x] `Clone` flyout: thêm **Pattern Stamp** (`PatternStampSession` trong `crates/core/src/engine/healing.rs` tái sử dụng `PatternTile`).
  - [x] Đồng bộ flyout trực quan trên Tool Rail cho `Blur` (`Blur / Sharpen / Smudge`) và `Dodge` (`Dodge / Burn / Sponge`).
- **Thuật toán mới (giá trị thực chiến cao)**:
  - [x] **Quick Selection Tool** (flyout `MagicWand`, `crates/core/src/engine/smart_select.rs`): region-growing theo màu + chặn biên tương phản theo nét cọ (`apply_quick_select_dab`).
  - [x] **Magnetic Lasso** (flyout `Lasso`, `crates/core/src/engine/smart_select.rs`): bản đồ cạnh `SobelEdgeMap` + `snap_point` + `trace_segment` (Dijkstra livewire cục bộ dọc biên vật thể).
  - [x] **Spot Healing Brush** (flyout `Clone`, `crates/core/src/engine/healing.rs`): `SpotHealingSession` vẽ mask trực quan rồi hòa trộn harmonic diffusion + texture transfer cục bộ khi nhả chuột.
- **Phụ trợ & UX Tool Rail (✅ đã hoàn thành)**:
  - [x] `Measure / Ruler Tool` (flyout `Eyedropper`, kéo đo khoảng cách `px/mm/in`, `Δx`, `Δy`, góc `∠°`, giữ `Shift` snap 15°), `Symmetry / Mirror Painting` (`Off / Vertical / Horizontal / Dual Axis / Radial` trong `crates/core/src/engine/symmetry.rs` + đường trục đứt nét trên canvas + vẽ đối xứng 1 bước Undo).
  - [x] **Tool Rail tự đổi & lưu icon flyout**: bổ sung 15 icon SVG riêng cho từng công cụ con trong `crates/ui-components/src/icons.rs`, tự cập nhật icon trên Tool Rail và lưu bền vững vào `tool_flyouts.json`.
  - [x] **Cơ chế Path/Shape (`VectorDrawTarget`) + Sửa lỗi Pen & Viền**: mặc định `Vector Layer` tự tạo Vector layer mới nếu đang không ở Vector layer (1 bước Undo) kèm dropdown chuyển sang `Flatten Layer`; tự commit bản nháp Pen khi đổi tool/mode/double-click/nút Finish; sửa màu viền tương phản và tự bật viền khi kéo Stroke Width.

### 3.2. Làm đầy các submenu `Filter` đang chỉ có 1 mục
- [x] `Filter → Blur`: thêm `Motion Blur`, `Box Blur`, `Surface Blur` (`crates/core/src/engine/filter_extra.rs` + Live Preview trong `crates/gui/src/filters.rs`).
- [x] `Filter → Enhance`: thêm `Unsharp Mask`, `High Pass`, `Add Noise`.
- [x] `Filter → Adjust`: thêm `Color Balance`, `Threshold`, `Posterize`, `Gradient Map` (`crates/core/src/engine/adjust_extra.rs`).

---

## Đợt 4 (P2/P3 — Nợ kỹ thuật từ các Plan cũ)

### 4.1. Hiệu năng ảnh lớn & Kiến trúc lưu trữ (từ `canvas-large-image-performance.md` Phase 2 & 3)
- [x] **Tile-based layer storage + `(offset_x, offset_y)`**: triển khai nền tảng Tier 1 `TiledSurface` (`64×64` sparse tiles, skip empty tiles, giữ nguyên pixel ngoài biên khi `translate`, + `TileDiffUndo`) tại `crates/core/src/engine/tiled_surface.rs` (+4 unit tests).
- [x] **Tile-diff Undo & Sparse Brush Snapshot**: tối ưu `BrushStrokeSession` (`crates/core/src/engine/brush.rs`) sang sparse `64×64` tile snapshot & coverage tiles (không còn cấp phát full-canvas 8 bytes/px khi `begin`), bổ sung `TileDiffUndo` cho kiến trúc tile.
- [x] **`update_layer_texture_partial`**: thêm `ensure_layer_texture` tự tạo GPU texture trước khi bắt đầu nét cọ để frame đầu tiên upload partial thay vì upload full layer.
- [x] **Downscaled display proxy / mipmap**: thêm `doc_display_proxy_texture` (`downsample_rgba_box2x` premultiplied-safe, cached theo revision & shift khi zoom < 50%) khử shimmer mà không kích hoạt regenerate mipmap mỗi `set_partial`.
- [x] **Non-Normal blend modes**: tối ưu toán học số nguyên `u8`/`u32` (`blend_channel_u8`, `composite_layer_pixel_u8` trong `crates/core/src/engine/blend.rs`, nối vào `crates/core/src/engine/layer_effects.rs` giữ khớp pixel-for-pixel với reference).
- [x] **Drag-and-drop mở file**: đã nối `comp_egui_kit::poll_file_drop` + `paint_drop_overlay` trong `crates/gui/src/app.rs`.

### 4.2. Thao tác Layer nâng cao (từ `layer-multi-select-merge-flatten-rasterize.md`)
- [x] **Multi-select layers** (`Ctrl/Shift+Click`) trong Layers panel (`DocumentTab.selected_layer_ids: BTreeSet<u64>`, `SetLayerSelection` / `ToggleLayerSelection` / `SelectLayerRange` trong `protocol` & `core`; phân biệt `Ctrl+Click` thumbnail = Select Alpha vs `Ctrl/Shift+Click` row body = Multi-select trong `chrome.rs` & `app.rs`).
- [x] **Merge Layers** cho nhiều layer đang chọn (`Ctrl+E` tự động gọi `merge_selected_layers` khi chọn ≥ 2 layer và fallback về `Merge Down` khi chọn 1 layer, 1 bước Undo duy nhất).
- [x] **Object-level Rasterize Text**: `Layer → Rasterize Text` rasterize riêng các Text object đang chọn trên Vector layer thành 1 Paint layer mới ngay phía trên và giữ nguyên các vector shape còn lại trong 1 bước Undo duy nhất.

---

## Thứ tự triển khai khuyến nghị & Kiểm thử

| Thứ tự | Hạng mục | Ước lượng rủi ro | Tiêu chí xong |
|---|---|---|---|
| **1** | **Đợt 0**: Fix `composite_doc_buffer` (background alpha ngược) | Thấp, tác động cực cao | Unit test pixel-exact + Raster + Vector + Blend Mode hiển thị đúng |
| **2** | **Đợt 1.1**: Move Tool 2 chế độ + Bilinear preview khi kéo Transform | Thấp | Move sạch không passive box, Transform mượt, không regress Move selection |
| **3** | **Đợt 1.2 + 1.3**: `sharp_titled_section` / `sharp_toggle_section` + `Edit → Stroke Selection...` (Live Preview + SDF Line + Current Brush + Fill) | Trung bình | Cập nhật `UI_GUIDELINES.md`, unit test SDF/Brush/Fill+Stroke 1 Undo |
| **4** | **Đợt 2**: Menu `Path` (Phase 2A) + Dọn nợ Menu Bar (enable-state, i18n, lối vào Layer/Edit/File) | Trung bình | Full EN/VI, đủ test `Selection ↔ Path` và `Fill/Stroke Path` |
| **5** | **Đợt 3**: Tool Rail flyouts (`Similar Color`, `Bézier Selection`, `Pattern Stamp`, `Quick Selection`, `Magnetic Lasso`, `Spot Healing`) + Filter bổ sung | Trung bình–Cao | Unit test Tier 1 cho từng thuật toán mới |
| **6** | **Đợt 4**: Tile storage/compositor Phase 2–3 + Layer multi-select | Cao (kiến trúc) | Benchmark ảnh 4096²+, giữ nguyên tương thích `.ora` |

**Kiểm tra bắt buộc trước khi kết thúc mỗi đợt**:
```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
