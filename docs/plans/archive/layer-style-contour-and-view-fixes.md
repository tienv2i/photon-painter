# Kế hoạch: Contour cho các Layer Style options + sửa Show Grid / Smart Guides

> **Status:** Active — Wave 0 là điều tra, Wave 1–4 là triển khai.
> **Created:** 2026-12-24

## 0. Tóm tắt điều tra (đã xác minh trong mã)

### 0.1. Layer Style dialog bị ẩn khi đóng/mở Color Picker
- **Nguyên nhân kiến trúc, không phải bug:**
  - `crates/engine-painter/src/effects_handlers/picker.rs:72-78` mở Color Picker như một layer dialog **mới nằm trên** (`painter.colorPicker.open`), không phải inline popover.
  - `crates/ui-iced-painter/src/snapshot.rs:859-860`:
    ```rust
    let color_picker = crate::color_picker_snapshot::build(ui, ws, tr);
    let ui_dialog = if color_picker.is_some() { None } else { DialogViewModel::from_active(ui) };
    ```
    Khi picker là dialog cuối cùng, `ui_dialog` (Layer Style) bị đặt `None` ⇒ Layer Style card không được dựng trong `components/workspace.rs:495-540` và ảnh bị modal backdrop của picker (`ui-iced-kit/src/kit.rs:709` `modal_overlay`) che phủ.
  - Kết quả: Layer Style **không mất trạng thái** (vẫn nằm trong `ui.dialogs`; `dialog_pos`/`dialog_size`/`active_tab` được giữ; test `color_picker_preview_tests.rs:129` xác nhận trả về đúng tab/bounds). Nó chỉ bị **thay khỏi snapshot hiển thị**.
- **Hướng sửa (đề xuất):**
  - Thêm cờ `ColorPickerSpec::inline_overlay` (hoặc `parent_ui_dialog: Option<DialogViewModel>`) để khi mở từ Layer Style, `snapshot.ui_dialog` vẫn dựng dialog cha (disabled/interaction-locked) phía sau modal picker. Phải xử lý cả `input.rs`/`dialog_handlers.rs` (focus layer dialog đang ẩn) và đảm bảo Esc/Enter chỉ tác động picker.
  - Phương án thay thế: chuyển Layer Style color swatch sang **inline popover** trong `ui-iced-kit` (không mở dialog mới) — tránh vấn đề modal stacking hoàn toàn.
  - Đồng thời giảm phủ tối backdrop picker khi picker là con của Layer Style style dialog (như `Color Range`/`Refine Edge` đã làm) để thấy layer style phía sau.

### 0.2. Show Grid chưa hoạt động
- **Nguyên nhân 1 — Pixel Grid là "tự động":** `crates/ui-iced-kit/src/canvas_grid.rs:17,62` chỉ vẽ pixel grid khi `zoom >= 8.0`; mặc định `ws.pixel_grid == true` (Move/zoom trước đây tưởng "chưa hoạt động" vì zoom < 800%).
- **Nguyên nhân 2 — Toggle Isometric Grid không vẽ hoặc không repaint:** `painter.view.grid` (`canvas_options.rs:12-23`) đổi `ws.show_grid` nhưng lệnh là `undoable: false`; snapshot nhận `iso_grid` đúng. Cần kiểm tra `menus.rs:1847-1855` (checkbox toggle gửi `{"isometric":!flags.iso_grid}`) và việc `CachedGpuDocument`/`refresh_snapshot` có rebuild stage hay không. Test headless hiện chỉ kiểm tra state (`wave1_tests.rs:115`), không kiểm tra pixels/overlay.
- **Việc cần làm:** thêm test snapshot `iso_grid`/`pixel_grid` sau khi gọi `painter.view.grid`, kiểm tra `StageOverlay` nhận cờ, và xác nhận `pixel_grid` nên là toggle độc lập không phụ thuộc ngưỡng zoom (hoặc thêm "Pixel Grid" hiển thị rõ khi chưa tới 800%).

### 0.3. Smart Guides chưa hoạt động
- Trong toàn repo chỉ có `snap_enabled` + `show_guides`, **không có** loại guide thông minh nào (`snap_bbox_delta_to_guides`/`snap_coord_to_guides` chỉ bắt đường guides người dùng và mép canvas, `sidebar_ops.rs:139-189`; các call site: `move_layer.rs`, `float_selection.rs`, `selection_handlers.rs`, `vector_handlers.rs`).
- Không có UI "Smart Guides"; menu View chỉ có Guides/Snap. Cần triển khai mới: snap vào bounding box/tâm các layer khác khi Move/Transform, và hiển thị đường guide tạm.

### 0.4. Contour cho Layer Style — hiện trạng
- 9 tab style đã có: `blending`, `drop_shadow`, `inner_shadow`, `stroke`, `color_overlay`, `gradient_overlay`, `outer_glow`, `inner_glow`, `bevel_emboss` (`effects_handlers.rs:722-839`, `blending.rs:16-26`).
- Chưa có contour/gloss ở bất kỳ đâu:
  - Không có field contour trong `effects.rs` (`DropShadowEffect`, `StrokeEffect`, `GradientOverlayEffect`, `OuterGlowEffect`, `InnerGlowEffect`, `BevelEmbossEffect`).
  - Chưa có bộ ba `contour`/`anti_aliased`/`range` trên các effect (Photoshop: Drop Shadow, Inner Shadow, Outer Glow, Inner Glow, Bevel & Emboss, Gradient Overlay; Stroke có fill type gradient/pattern; Satin/Gloss đang thiếu).
  - Renderer `compose.rs` chưa áp contour curve.
- Đã có `curve_math.rs` + widget curves có thể tái dùng cho curve editor của contour.

---

## Wave 1 — Sửa Layer Style + Color Picker overlay
- [x] Thêm `parent_ui_dialog`/inline flag vào `ColorPickerSpec`; `snapshot.rs` không set `ui_dialog = None` khi picker có cha là `painter.layer_style`.
- [x] `components/workspace.rs`: vẽ dialog cha dưới picker, backdrop chỉ phủ vừa đủ (hoặc nhẹ hơn), picker là foreground.
- [x] `input.rs`/`shortcuts.rs`/`dialog_handlers.rs`: Esc/Enter/scroll chỉ gửi picker; layer dialog phía sau bị lock.
- [x] Test: `style_swatch_opens_picker_and_returns_to_same_tab_and_bounds` mở rộng xác nhận `snapshot.ui_dialog` vẫn là Layer Style khi picker đang mở.
- **DoD:** Mở Layer Style → bấm swatch màu → dialog Layer Style vẫn hiển thị phía sau picker; đóng picker trở về đúng tab/vị trí; không đổi foreground color.

## Wave 2 — Contour domain + renderer (L2)
- [x] Thêm `Contour { enabled, kind: ContourKind (Linear|Soft|Gaussian), anti_aliased, range: 0..100 }` vào `effects.rs` (serde default tương thích PCZ cũ; mặc định tắt) trên Drop Shadow, Inner Shadow, Outer Glow, Inner Glow, Bevel & Emboss.
- [x] `compose.rs`: `apply_contour_alpha` điều tiết alpha mềm theo contour trước khi ghép hiệu ứng; tile-bounded (chỉ sửa buffer cục bộ, không thêm pad).
- [x] `effects_handlers.rs` + `effects_handlers/contour.rs`: đọc/ghi nested `effect.contour` và flat `<pfx>_contour*`, `painter.effects.preview` live, validate enum (`InvalidParams`), schema `blending.rs`, dialog fields/tabs; `scale_effects`, `copy/paste style`, `global light` giữ contour.
- **DoD:** [x] Test pixel headless (`effects_contour_tests.rs`): Gauss/Soft làm giảm alpha ở mép, range=0 là no-op, Linear khớp từng bit với hiện trạng cũ; preview/cancel/confirm 1 undo; copy/paste/scale giữ contour.

## Wave 3 — UI Contour cho Layer Style (L5/L6)
- [x] Thêm nút "Contour" + nút preview/dropdown trong mỗi tab style có contour; mở popover (không mở dialog mới) với picker đường cong + checkbox Anti-aliased + slider Range.
- [x] Tái dùng `curve_math` / widget curves của `ui-iced-kit`; i18n En+Vi.
- [x] Refresh hot-path: slider Range gọi preview, không full refresh.
- **DoD:** [x] Chỉnh contour thấy thay đổi live trên canvas, Cancel khôi phục, OK commit 1 undo.

## Wave 4 — Show Grid + Smart Guides
- [x] Grid: tách `pixel_grid` (independent toggle, adaptive step hội tụ về 1px ở 800%, mặc định tắt, hiển thị ở 100%) và xác nhận `painter.view.grid` rebuild snapshot/stage; đã thêm test `canvas_grid` + `wave1_tests` + `grid_and_smart_guides_sync_snapshot_and_overlay_guides`.
- [x] Smart Guides: thêm `ws.smart_guides: bool` + `ws.active_smart_guides` + menu View (`painter.menu.view.smart_guides` En+Vi) + command `painter.view.toggleSmartGuides`; snap bbox/tâm layer khi Move/Float/Transform dựa trên các layer visible khác; vẽ guide tạm màu hồng trong `StageOverlay`; predicate `CanvasControlScheme::smart_guides_snapping`.
- **DoD:** [x] Bật Show Grid ở 100% thấy lưới; Smart Guides bật → kéo layer bắt vào mép/tâm layer khác và hiện đường dóng; tắt → không dính.
