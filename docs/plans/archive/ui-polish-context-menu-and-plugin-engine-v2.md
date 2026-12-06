# Kế hoạch Wave 11 — UI Dialog Polish, Unified Canvas Context Menu & Plugin Engine v2

- **Ngày lập**: 2026-12-06
- **Trạng thái**: Hoàn tất 100% (Gói A, B, C, D & E — 184/184 tests PASS, đã lưu trữ)
- **Tiền đề**: Hoàn tất Wave 10 ([archive/vector-transform-and-layer-blend-roadmap.md](archive/vector-transform-and-layer-blend-roadmap.md)) với **179/179 tests PASS**, 0 cảnh báo `clippy -D warnings`.
- **Ràng buộc bắt buộc**: Tuân thủ nghiêm [AGENTS.md](../../AGENTS.md), [ARCHITECTURE.md](../ARCHITECTURE.md) (ranh giới 3 tầng tuyệt đối), và [UI_GUIDELINES.md](../UI_GUIDELINES.md) (gọn gàng, tinh tế, đồng nhất, 100% `PainterIcon` SVG, 100% EN/VI).

---

## Tổng quan 5 gói công việc

| Gói | Ưu tiên | Trọng tâm |
|---|---|---|
| **Gói A** | **P0** | Đồng bộ bề mặt Dialog liền mạch, diệt triệt để Scrollbar ảo (`Liquify`, `CanvasStudio`...) & tinh chỉnh `Liquify` |
| **Gói B** | **P0** | Chuẩn hóa `CanvasStudio` (Brush Bar phía trên, `Reset`/`Preview` ở Footer trái, sửa bug `MaskTool::Rect`, Before/After) + Cơ chế `left_sidebar` & `toolbar_actions` cho Plugin |
| **Gói C** | **P1** | Hệ thống **Canvas Context Menu (Chuột phải)** thống nhất theo 5 tầng ưu tiên (Modal → Guide & Ruler → Paint/Retouch → Selection → Move/Vector/View) |
| **Gói D** | **P2** | **Plugin Engine v2 — Level 2 (Interactive Session)**: `BeginSession`/`CommitSession`, `CanvasEvent`, `mmap` dirty-rect, `OverlayPrimitive`, `SessionUndo` (kiểu Liquify / Puppet Warp / SAM) |
| **Gói E** | **P3** | **Plugin Engine v2 — Level 3 (Camera Raw / HDR Studio)**: `RgbaF32` / `RawFile`, `SettingsPatch` 2 chiều, Live `Histogram`, `Float`/`Accordion`/`Curve`/`ColorWheel`, Preset & Smart Filter `.ora` |

---

## Gói A (P0) — Đồng bộ bề mặt Dialog liền mạch & Diệt Scrollbar ảo

### Vấn đề đã phân tích
1. **Đảo ngược phân tầng bề mặt (Inverted Elevation)** trong `dialog.rs` & `studio_dialogs.rs`: Title Bar + Footer tô `p.bg_elevated` (xám) kẹp giữa Body tô `p.bg_surface` (đen kịt), rồi các hộp thoại đơn giản như `Unsaved Changes` lại bọc 1 câu chữ bằng `sharp_section_frame` (`p.bg_elevated`) nổi lơ lửng giữa nền đen.
2. **Scrollbar dọc trắng ảo trên mọi Workspace Dialog** (`Liquify...`, `Gemini Dewatermark — Advanced`): `sharp_modal_dialog` vô điều kiện bọc `ScrollArea::vertical()` quanh `content_inner` kể cả khi `state.auto_fit_height == false` (`with_viewport_height()`), khiến mọi dialog cấp phát theo `ui.available_height()` bị tràn `2–4px` và hiện thanh cuộn dày chói mắt.
3. **Bố cục `Liquify...`**: chưa bật `.with_viewport_height()`, nút `"Twirl (Alt: CCW) (C)"` rộng hơn `118px` làm lệch cột trái, và `canvas_w` trừ thiếu `item_spacing.x`.

### Hạng mục triển khai
- [x] **`crates/ui-components/src/dialog.rs`**:
  - Đổi nền thân Dialog (`rect`) từ `p.bg_surface` → **`p.bg_elevated`** để Title Bar, Body và Footer liền mạch thành một khối thống nhất (phân tách nhẹ bằng đường `1px p.border`).
  - Khi `!state.auto_fit_height` (`with_viewport_height()`): render `add_content(ui)` trực tiếp trong `content_inner` (không bọc `ScrollArea::vertical()` bên ngoài), giữ `ScrollArea` chỉ cho form dialog tự co giãn chiều cao.
- [x] **`crates/ui-components/src/theme.rs`**:
  - Chuyển kiểu scrollbar mặc định sang thanh mảnh tinh tế (`ScrollStyle::thin()` + màu dịu theo palette) thay vì thanh trắng dày.
- [x] **`crates/ui-components/src/chrome.rs` & `studio_dialogs.rs`**:
  - Đảo `sharp_section_frame` / `sharp_titled_section` dùng nền chìm nhẹ (`p.bg_surface` + viền mảnh `p.border`) đặt hài hòa trên nền dialog `p.bg_elevated`.
  - Bỏ `sharp_section_frame` thừa quanh thông điệp ngắn trong `show_unsaved_close_dialog` và `show_about_dialog`.
- [x] **`crates/gui/src/liquify_dialog.rs`**:
  - Bật `.with_viewport_height()` trên `SharpDialogState`.
  - Rút gọn nhãn nút Twirl thành `"Twirl (C)"` + `.on_hover_text("Twirl (C) — Hold Alt for Counter-Clockwise")` để 8 nút cột trái thẳng hàng 100%.
  - Tính chính xác `canvas_w` theo `ui.available_width() - right_w - spacing` để không tràn ngang.

---

## Gói B (P0) — Chuẩn hóa `CanvasStudio` & Cơ chế Mở rộng UI cho Plugin

### Vấn đề đã phân tích
1. `MaskTool::Rect` bị **bug chết cứng** ở `plugin_canvas.rs:664`: `if response.dragged() || response.clicked()` trả về `false` ở đúng frame `response.drag_stopped()`, nên kéo thả hình chữ nhật không bao giờ commit vào mask; tooltip chỉ ghi `"R"`.
2. Điều khiển Brush (`Brush size`, `Soft brush`) & `Show Preview` / `Preview` bị nhét lẫn vào cột phải của plugin; nút `Clear mask` bị lặp cả trên thanh Canvas lẫn góc dưới bên trái Footer.
3. Plugin chưa có cơ chế khai báo **Left Sidebar** hoặc **nút hành động bổ sung phía trên Canvas** qua `manifest.json`.

### Hạng mục triển khai
- [x] **Sửa bug `MaskTool::Rect` & nâng cấp tooltip** (`crates/ui-components/src/plugin_canvas.rs`):
  - Sửa điều kiện nhận điểm đầu (`press_origin()`) và điểm kết thúc thành `response.dragged() || response.drag_stopped() || response.clicked()`, kèm unit test `rect_tool_drag_and_release_commits_mask` kiểm chứng kéo thả `Rect` tô mask thành công.
  - Đổi tooltip rõ nghĩa (EN/VI): `Mask Brush (B)`, `Mask Eraser (E)`, `Rectangle Mask Fill (R)`.
- [x] **Chuẩn hóa bố cục `CanvasStudio`** (`crates/ui-components/src/plugin_canvas.rs`):
  - **Thanh trên Canvas (Unified `22px` Toolbar)**:
    - Trái: `[Brush]` `[Eraser]` `[Rect]` `|` `Size scrubber (1..200px)` + nút toggle `Soft` `|` `[Undo]` `[Redo]` `[Clear Mask]` `|` *(nút plugin đăng ký nếu có)*.
    - Phải: `[Before/After]` `|` `Zoom %` `[Zoom Out]` `[Zoom In]` `[Fit]`.
  - **Cột phải (Right Sidebar)**: 100% chỉ chứa trạng thái (`Ready`/progress) và các `fields` nghiệp vụ của plugin, bọc trong `ScrollArea::vertical()` độc lập.
  - **Footer trái**: chuẩn hóa theo toàn bộ app gồm **`Reset`** (khôi phục settings mặc định), **`☑ Show Preview`**, và nút **`Preview`** (bỏ `Clear mask` trùng lặp).
- [x] **Chế độ so sánh Before / After (Host-owned)** trên `CanvasStudio`:
  - Giữ phím `\` để xem ảnh gốc tức thì; nút chuyển nhanh `Split-View` (kéo thanh chia dọc trực tiếp trên canvas preview).
- [x] **Cơ chế mở rộng khai báo trong `crates/plugin-api/src/lib.rs`** (100% tương thích ngược):
  - `Dialog::left_sidebar: Option<DialogSidebar>` (`title`, `width` kẹp `140..=260`, `fields: Vec<String>`): khi `Some`, `CanvasStudio` dựng layout **3 cột** (`Left Sidebar` | `Canvas + Top Bar` | `Right Sidebar`) và tự loại các field bên trái khỏi cột phải.
  - `Dialog::toolbar_actions: Vec<DialogToolbarAction>` (`id`, `label`, `icon: Option<String>`, `toggle_field: Option<String>`): cho phép plugin đăng ký thêm nút toggle boolean setting hoặc nút kích hoạt action riêng ngay trên thanh Canvas.
  - Trả `PluginCanvasOutcome::toolbar_action: Option<String>` & `reset: bool` về `plugin_bridge.rs` (kèm sửa lỗi đồng bộ `canvas.content.values` về `session.ui.values`).

---

## Gói C (P1) — Hệ thống Chuột phải trên Canvas (Unified Canvas Context Menu)

### Kiến trúc thống nhất
- Gom `move_tool.context_menu` và `pen_tool.node_menu` về **1 state duy nhất** `canvas_context_menu: Option<CanvasContextMenu>` (`anchor_screen`, `doc_pt`, `kind`).
- Dùng Tier 2 `sharp_popup_frame` + `egui::Area::constrain(true)` (tự lật trái/lên khi sát mép màn hình), tự đóng khi: bấm `Esc`, click ngoài, đổi tool, đổi tab, cuộn zoom/pan, hoặc mở modal mới.
- Chỉ kích hoạt khi `resp.secondary_clicked()` (nhấn-nhả `< 4px`, không đụng `Space` navigation hay right-drag).

### 5 tầng ưu tiên đánh giá (từ cao xuống thấp)
- [x] **Tầng 1 — Phiên Modal đang hoạt động (`CanvasModalSession`)**:
  - `Free Transform (Ctrl+T)`: chuyển chế độ `Free`/`Skew`/`Distort`/`Perspective`/`Warp`, `Rotate 90° CW/CCW`, `180°`, `Flip H/V`, `Reset Pivot`, `Apply`, `Cancel`.
  - `Transform Selection`: `Rotate 90°`, `Flip H/V`, `Apply`, `Cancel`.
  - `Crop Tool`: `Apply Crop`, `Cancel Crop`, `Reset Crop`, `Swap W ↔ H`.
  - `Gradient Preview`: `Reverse`, `Swap Start/End`, `Apply`, `Cancel`.
  - `Text Edit`: `Commit`, `Cancel`.
  - `Pen / Polygonal Lasso Draft`: `Close & Finish`, `Finish Open`, `Undo Last Point`, `Cancel Draft`.
- [x] **Tầng 2 — Guide & Ruler**:
  - **Chuột phải lên Guide** (`hit_test_guide`, hoạt động **kể cả khi `guides_locked == true`**): header tọa độ (`Vertical/Horizontal — X px`), `Center Guide (50%)`, `Flip Orientation (H ↔ V)`, `Lock/Unlock Guides`, `Hide Guides`, `Delete This Guide`, `Clear All Guides`.
  - **Chuột phải lên Ruler (ngang/dọc)**: `New Guide...`, `Show/Hide Guides`, `Lock/Unlock Guides`, `Clear All Guides`, `Hide Rulers`.
- [x] **Tầng 3 — Nhóm Công cụ Vẽ & Retouch (`Brush`, `Eraser`, `Clone`, `Blur/Smudge`, `Dodge/Burn`)**:
  - Mở **Quick Brush Popover** gọn tại con trỏ (Tier 2 widget `show_quick_brush_popover_contents`): thanh trượt `Size`, `Hardness`, `Opacity`, `Flow` + lưới chọn nhanh Brush Presets.
- [x] **Tầng 4 — Nhóm Công cụ Vùng chọn (`Marquee`, `Lasso`, `Magic Wand`)**:
  - Có Selection: `Deselect`, `Select Inverse`, `Feather...`, `Expand/Contract`, `Transform Selection`, `Selection → Path`, `Fill...`, `Stroke Selection...`, `Layer via Copy`, `Clear`.
  - Chưa có Selection: `Select All`, `Reselect`, `Color Range...`, `Select from Layer Alpha`.
- [x] **Tầng 5 — Nhóm Bố cục, Vector & View**:
  - `Move (V)`: giữ danh sách Layers/Objects dưới con trỏ ở trên + bổ sung nhóm thao tác nhanh (`Free Transform`, `Transform Each...`, `Duplicate`, `Blending Options (fx)...`, `Copy/Paste Layer Style`, `Delete`).
  - `SelectShape (A)`: bảo toàn multi-selection nếu click vào item đã chọn; cung cấp `Transform Each...`, `Transform Again`, `Boolean` (khi ≥ 2 hình kín), `Expand Stroke`, `Offset Path`, `Join Paths`, `To Selection`, `Duplicate`, `Delete` (và `Convert Text to Path` / `Rasterize Text` với Text Object).
  - `DirectSelection (Shift+A)` & `Pen`: theo đúng đích hit-test — **Node** (`Smooth/Corner`, `Split Segment`, `Cut Path at Node`, `Delete Node`), **Segment** (`Split Segment`, `Close/Open`), **Corner Widget** (`Reset to 0`, `Apply to All Corners`).
  - `Eyedropper (I)`: `Copy Color as Hex`, chọn `Sample Size (1×1/3×3/5×5)`, `Sample All Layers`.
  - `Zoom (Z)` / `Hand (H)` / `RotateView`: `Fit on Screen`, `Actual Pixels 100%`, `200%`, `Reset Rotation`, `Mirror View`.

---

## Gói D (P2) — Plugin Engine v2: Level 2 (Interactive Real-Time Canvas Session)

Mở rộng `painter-plugin-api` & `painter-plugin-runtime` để plugin chạy tương tác 60fps trên canvas như **Liquify, Puppet Warp, Mesh Deform, SAM Click Segmentation** mà vẫn cách ly tiến trình an toàn:

- [x] **Stateful Session Lifecycle**: `BeginSession { session_id, width, height, input, proxy_w, proxy_h, shm_path }` → `CommitSession { session_id, output }` / `CancelSession { session_id }` + `DialogLayout::InteractiveSession` & `SessionTool`.
- [x] **Zero-Copy Shared-Memory Framebuffer + Dirty-Rect**: Host cấp phát vùng RAM-backed `/dev/shm` (`proxy_w × proxy_h × 4`), Worker ghi trực tiếp pixel và phản hồi `FrameReady { dirty: [x0, y0, x1, y1], overlays }` → Host chỉ đọc đúng hàng dirty rect (`read_dirty_patch`) và đẩy GPU bằng `apply_dirty_result_patch` (`TextureHandle::set_partial`).
- [x] **Luồng sự kiện `CanvasEvent` + Backpressure**: `PointerDown`, `PointerMove` (`coalesce_canvas_events` tự gom batch & latest-wins `SettingChanged`), `PointerUp`, `ToolChanged`, `SettingChanged`, `ToolbarAction`.
- [x] **Declarative `OverlayPrimitive`**: `Circle`, `Polyline`, `Handle`, `Badge` — Host chiếu qua `CanvasViewTransform` trong `paint_plugin_overlays`.
- [x] **Plugin-owned `SessionUndo` / `SessionRedo`**: ủy quyền `Ctrl+Z`/`Ctrl+Shift+Z` xuống Worker, kiểm chứng bằng integration test tiến trình thật `interactive_session_shm_dirty_rect_and_undo_round_trip`.

---

## Gói E (P3) — Plugin Engine v2: Level 3 (Camera Raw / HDR Photo Studio)

Xây chồng trực tiếp lên Gói B + Gói D để hỗ trợ plugin phát triển ảnh RAW / Color Grading chuẩn studio:

- [x] **Pipeline bit-depth cao & RAW Input**: thêm `PixelFormat` (`Rgba8`, `Rgba16`, `RgbaF32` linear), `InputKind::RawFile { extensions }`, `ImageMetadata` EXIF/ICC, và `Registry::raw_file_handlers()`.
- [x] **Phản hồi 2 chiều `SettingsPatch` (Worker → Host)**: thêm `SessionStarted`/`FrameReady::settings_patch`, `CanvasEvent::SamplePoint { x, y }`, và `apply_settings_patch` (kiểm chứng trong `interactive_session_shm_dirty_rect_and_undo_round_trip`).
- [x] **Live Histogram & Clipping Overlay**: `HistogramData` (`r/g/b/luma`), `paint_plugin_histogram` cố định trên đỉnh cột phải + `paint_clipping_overlay` cảnh báo cháy sáng / bết tối (phím `J` + nút toolbar).
- [x] **Mở rộng `SettingKind`**: `Float` (hỗ trợ dải màu nền bipolar cho Temp/Tint), `Setting::section` (`Accordion` thu gọn nhóm), `Curve` (dùng lại `curves_editor_widget`), và `ColorWheel` 2D Hue/Sat + Luminance.
- [x] **Plugin Presets & Non-Destructive Smart Filter**: `Action::supports_presets`, `PluginPreset` lưu/xóa atomic JSON trong `Registry` (`plugin_presets_persist_atomically_and_delete`), và `PluginSmartFilterRecord`.

---

## Tiêu chí nghiệm thu cho từng gói
1. Tuân thủ nghiêm ranh giới 3 tầng (`painter-core` & `painter-protocol` & `painter-plugin-api` = 0% GUI; `painter-ui-components` = 0% `painter-core`/`fw-*`).
2. `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` **100% PASS** sau mỗi gói.
3. Cập nhật [HANDOFF.md](../HANDOFF.md), [README.md](../../README.md), đánh dấu tiến độ trong file kế hoạch này, commit & push sau mỗi gói hoàn thành.
