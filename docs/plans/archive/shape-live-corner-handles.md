# Plan: Nâng cấp Shape Tool — Điểm kéo bo góc trực tiếp (chỉ ở Path Select)

## Mục tiêu

Nâng cấp hệ thống Live Shape (`L2` `engine-painter`) và canvas overlay (`L5` `ui-iced-kit` / `L6` `ui-iced-painter`) để hỗ trợ **điểm kéo bo góc trực tiếp trên canvas** (Live Corner Widgets):

- **Phạm vi hiển thị & tương tác nghiêm ngặt**: Các điểm kéo bo góc **chỉ hiển thị và chỉ cho phép kéo bo góc khi đang ở công cụ `Path Select` (`PainterTool::PathSelect`)**. Không hiển thị và không bắt hit-test ở `Shape`, `Direct Select`, `Pen`, `Move` hay bất kỳ công cụ nào khác.
- Hỗ trợ bo góc mượt, không tự cắt cho cả `Rectangle` / `RoundedRect` (4 góc độc lập hoặc đồng bộ) và mở rộng cho `Triangle`, `Polygon`, `Star` (bo góc đều theo bán kính cực đại hình học).
- Đảm bảo hiệu năng hot-path (GPU proxy preview khi kéo, chỉ rasterize full-res và ghi 1 bước Undo khi thả chuột) và parity đầy đủ cho CLI/MCP, En/Vi, và cả 3 `CanvasControlScheme`.

---

## Kiến trúc hiện có liên quan

- `L2` [shapes.rs](file:///home/huynhat/Projects/photon-painter/crates/engine-painter/src/shapes.rs): `LiveShapeSpec`, `ShapeKind`, `build_shape_subpath`, `build_rounded_rect_corners`, `VectorLayerData::rasterize_proxy_rgba`.
- `L2` [vector_handlers.rs](file:///home/huynhat/Projects/photon-painter/crates/engine-painter/src/vector_handlers.rs): `handle_shape_create`, `handle_shape_set`, `handle_shape_update_live`.
- `L2` [path_multi_ops.rs](file:///home/huynhat/Projects/photon-painter/crates/engine-painter/src/path_multi_ops.rs): `handle_path_hit_test` và di chuyển whole-subpath (`move_nodes.rs`).
- `L5` [image_stage.rs](file:///home/huynhat/Projects/photon-painter/crates/ui-iced-kit/src/image_stage.rs): `StageOverlay`, `draw_vector_marker`.
- `L6` [snapshot.rs](file:///home/huynhat/Projects/photon-painter/crates/ui-iced-painter/src/snapshot.rs), [gpu_cache.rs](file:///home/huynhat/Projects/photon-painter/crates/ui-iced-painter/src/gpu_cache.rs), [input.rs](file:///home/huynhat/Projects/photon-painter/crates/ui-iced-painter/src/input.rs): `project_vector_overlay`, `sync_path_edit_preview`, `begin_whole_path_select_gesture`.

---

## Phase 1 — Hình học bo góc & LiveShapeSpec (`L2` `engine-painter`)

1. **Chuẩn hóa dữ liệu bo góc trên `LiveShapeSpec`**:
   - Bỏ giới hạn cứng `200.0 px`; tính `max_corner_radius()` động theo hình học của từng `ShapeKind` (nửa cạnh nhỏ hơn cho `Rectangle`/`RoundedRect`, và $\min(L_a, L_b)/2 \cdot \tan(\theta/2)$ cho đa giác/sao/tam giác) để hoạt động tốt trên canvas lớn (4K+).
   - Chuẩn hóa `ShapeKind::Rectangle` khi tạo mới với `corner_radius = 0.0` (không nhảy bán kính khi bắt đầu kéo bo góc).
2. **Mở rộng bo góc cho `Triangle`, `Polygon`, `Star`**:
   - Viết hàm pure geometry `build_rounded_polygon(pts, radius, op)` (fillet cung tròn cubic Bézier theo `tan(theta/2)` và `kappa` cho góc bất kỳ, clamp an toàn chống tự cắt).
   - Nối vào `build_shape_subpath` và `handle_shape_update_live`.
3. **Tính toán vị trí & hình học điểm kéo (`LiveCornerHandle`)**:
   - Tạo helper pure math `live_shape_corner_handles(spec: &LiveShapeSpec, zoom: f64) -> Vec<LiveCornerHandle>`:
     - `Rectangle` / `RoundedRect`: 4 điểm kéo (`TL`, `TR`, `BR`, `BL`) đặt dọc phân giác trong của từng góc, khoảng cách từ đỉnh góc bằng `max(min_inset_px / zoom, effective_radius)`.
     - `Triangle` / `Polygon` / `Star`: 1 hoặc các điểm kéo ở đỉnh ngoài (mặc định hiển thị 1 điểm đại diện ở đỉnh trên cùng để gọn canvas, hoặc các đỉnh lồi), kéo dọc phân giác trong.
     - Tự động ẩn handle khi kích thước hiển thị màn hình của shape quá nhỏ (`< 28 px`).
   - Viết hàm chuyển đổi ngược `corner_radius_from_drag(handle, doc_pos)` chiếu tọa độ chuột lên tia phân giác trong để ra bán kính chính xác, kèm clamp `[0.0, max_r]`.
4. **Giữ `live_shape` khi di chuyển nguyên hình trong `PathSelect`**:
   - Kiểm tra & cập nhật `path_multi_ops/move_nodes.rs`: khi `PathSelect` di chuyển toàn bộ subpath duy nhất của layer có `live_shape`, tịnh tiến `live_shape.bounds` thay vì xóa `live_shape = None`.

**DoD**

- Unit tests headless kiểm tra:
  - `build_rounded_polygon` cho `Triangle`, `Polygon`, `Star` ở `r = 0`, `r` trung bình, và `r > max` (clamp an toàn, không NaN/tự cắt).
  - `live_shape_corner_handles` + `corner_radius_from_drag` round-trip chính xác trên các tỷ lệ zoom khác nhau.
  - Di chuyển hình trong `PathSelect` giữ nguyên `live_shape.is_some()` và vị trí handle tịnh tiến đúng.

---

## Phase 2 — Session kéo bo góc & Commands (`L2` `engine-painter`, CLI/MCP)

1. **Thêm `ActiveLiveCornerSession` vào `PainterState`**:
   - Lưu `doc_id`, `layer_id`, `corner_idx`, `single_corner`, `pre_live_shape: LiveShapeSpec`, `pre_path: VectorPath`, `pre_dirty: Option<PixelRect>`, `last_radius: f64`.
   - Tự động dọn session khi đổi document, đổi tool, hoặc hủy thao tác.
2. **Đăng ký Commands với JSON schema chặt chẽ trong `commands/vector.rs`**:
   - Mở rộng `painter.path.hitTest` thêm tham số tùy chọn `"include_live_corners": { "type": "boolean" }` (mặc định `false`). Khi `true` và layer active có `live_shape` hỗ trợ bo góc, trả về `{ "kind": "live_corner", "layer_id", "corner_idx", "radius", "max_radius" }` ở **Priority 0** (trên `interior`/`segment`/`node`).
   - `painter.shape.cornerDragBegin` (`corner_idx`, `x`, `y`, `single_corner`, `snap`): khởi tạo `ActiveLiveCornerSession`.
   - `painter.shape.cornerDragStep` (`x`, `y`, `single_corner`, `snap`, `preview`): cập nhật `live_shape` + regenerate `path.subpaths[0]`. Khi `preview == true`, **không** gọi `rebuild_cache` toàn phần.
   - `painter.shape.cornerDragEnd` (`x`, `y`, `single_corner`, `snap`): gọi `rebuild_cache(bounds)` 1 lần, ghi `dirty_rect = old_dirty.union(new_dirty)`, đồng bộ `ws.shape_corner_radius` / `shape_corner_radii` / `shape_corners_linked`, commit **1 undo step** duy nhất (`undoable: true`).
   - `painter.shape.cornerDragCancel`: khôi phục `pre_live_shape` & `pre_path`, không để lại undo step rác.
   - Cập nhật schema `painter.shape.updateLive` bỏ giới hạn `200.0` cứng, bổ sung validation chặt chẽ.

**DoD**

- Headless tests trên `Session`:
  - `cornerDragBegin -> Step (preview) -> End` cập nhật hình + cache + dirty rect, Undo/Redo khôi phục đúng trong 1 bước.
  - `cornerDragBegin -> Step -> Cancel` khôi phục nguyên trạng, không tăng undo stack.
  - Kéo 1 góc (`single_corner: true`) chỉ thay đổi góc đó trên `Rectangle`/`RoundedRect` và tự động unlink; kéo mặc định cập nhật đều 4 góc.
  - CLI (`photon-painter-cli`) và MCP `search`/`execute` tìm và gọi được đầy đủ các command mới.

---

## Phase 3 — Shared Overlay Widget (`L5` `ui-iced-kit`) & Kết nối `PathSelect` (`L6` `ui-iced-painter`)

1. **Shared Overlay trong `L5` `ui-iced-kit` (`image_stage.rs`)**:
   - Thêm struct `StageCornerHandle { pos_uv: [f32; 2], active: bool, hovered: bool, corner_idx: u8 }` và danh sách `corner_handles_uv: Vec<StageCornerHandle>` + `corner_drag_label: Option<String>` (ví dụ `"24 px"`) vào `StageOverlay`.
   - Vẽ widget dạng "bullseye" (vòng tròn trắng viền accent + chấm tâm accent + halo tối bên ngoài để nổi rõ trên cả nền sáng/tối; tô đầy accent khi hover/drag), dùng màu từ `DesignTokens`.
   - Vẽ pill hiển thị bán kính hiện tại cạnh điểm kéo khi đang drag.
2. **Projection nghiêm ngặt chỉ cho `PathSelect` (`L6` `snapshot.rs` & `gpu_cache.rs`)**:
   - Trong `project_vector_overlay` (hoặc hàm tách riêng `project_live_corner_handles`): **chỉ project khi `ws.active_tool == PainterTool::PathSelect`** và active layer là `Vector` unlocked có `live_shape.is_some()`. Mọi tool khác trả về `Vec::new()`.
   - Mở rộng `sync_path_edit_preview` trong `gpu_cache.rs` để hỗ trợ `ws.active_live_corner`: render live GPU proxy quad (`rasterize_proxy_rgba(..., 384)`) + cập nhật wireframe/handles mà **không** gọi `refresh_snapshot()`.
3. **Tương tác chuột & bàn phím trong `L6` `input.rs` & `shortcuts.rs`**:
   - Trong `begin_whole_path_select_gesture` (`PainterTool::PathSelect` ONLY):
     - Gọi `painter.path.hitTest` với `include_live_corners: true`.
     - Nếu trúng `kind == "live_corner"`:
       - **Single drag**: gọi `painter.shape.cornerDragBegin` (`single_corner: self.modifiers.alt()`, `snap: self.modifiers.shift()`).
       - **Double-click** trên handle: reset bán kính góc đó (hoặc tất cả nếu linked) về `0 px` qua `painter.shape.updateLive` (1 undo step).
     - Trong `step_path_gesture`: throttle ~16ms, gọi `painter.shape.cornerDragStep` với `preview: true` + `sync_path_edit_preview`.
     - Trong `finish_path_gestures`: gọi `painter.shape.cornerDragEnd`.
     - Trong `shortcuts.rs`: nhấn `Esc` khi đang kéo gọi `painter.shape.cornerDragCancel`.
   - Hover feedback: cập nhật trạng thái `hovered` của corner handle khi rê chuột trong `PathSelect` (không gọi full snapshot refresh).
   - **Không** chạm vào `begin_path_select_gesture` (`DirectSelect`), `Shape`, `Pen`, hay `Move`.

**DoD**

- Unit/integration tests trong `ui-iced-painter`:
  - `snapshot.live_corner_handles` chỉ có phần tử khi `active_tool == PainterTool::PathSelect` và active layer là live shape; chuyển sang `Shape` / `DirectSelect` / `Move` / `Pen` lập tức rỗng (`is_empty()`).
  - Kéo corner handle trong `PathSelect` đi qua hot-path proxy, không rebuild full snapshot khi step, và commit chuẩn khi release.
  - Kiểm tra không xung đột cử chỉ với cả 3 `CanvasControlScheme` (`Photoshop`, `Krita`, `Hybrid`).

---

## Phase 4 — Đồng bộ Options Toolbar, i18n & Kiểm thử toàn diện

1. **Options Toolbar (`options_snapshot.rs`)**:
   - Ở `PainterTool::Shape`: hiện `Corner Radius` scrubber cho cả `Triangle`, `Polygon`, `Star` (ngoài `Rectangle` / `RoundedRect`).
   - Ở `PainterTool::PathSelect`: khi active layer là live shape hỗ trợ bo góc, hiển thị gọn cụm `Corner Radius` (và nút Link/Unlink cho `Rectangle`/`RoundedRect`) đồng bộ real-time với thao tác kéo trên canvas.
2. **100% i18n (`i18n.rs`)**:
   - Bổ sung key `En` + `Vi` cho tooltip corner handle / radius badge / controls mới (không hardcode string ở `L5`/`L6`).
3. **Kiểm thử & CI Gate**:
   - Kiểm tra visual/layout ở cả `En` + `Vi`, `Dark` + `Light`, và cửa sổ nhỏ `640×420`.
   - Chạy `cargo xtask ci` sau từng phase và commit gọn 1 commit mỗi phase.

---

## Quyết định mặc định & Phạm vi ngoài luồng

- **Chỉ hiển thị & bo góc ở `Path Select`**: `Direct Select` giữ nguyên vai trò chỉnh từng anchor & Bézier handle tự do; `Shape` giữ nguyên vai trò vẽ hình mới.
- **Phím bổ trợ khi kéo handle**:
  - Kéo thường: bo đều tất cả các góc (linked).
  - `Alt + kéo`: bo độc lập 1 góc (với `Rectangle` / `RoundedRect`).
  - `Shift + kéo`: snap bán kính theo bước `5 px`.
  - `Esc` khi đang kéo: hủy thao tác.
  - Double-click handle: reset bán kính về `0 px`.
- **Không** tự động convert shape sang free path khi bo góc (vẫn giữ `live_shape` để chỉnh sửa không phá hủy).
- **Không** hỗ trợ bo góc tùy ý trên free Bézier path (đã convert to path hoặc vẽ bằng Pen) trong phạm vi kế hoạch này; chỉ áp dụng cho Live Shapes.
