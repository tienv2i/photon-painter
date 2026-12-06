# Kế hoạch Tự động hóa UI, Menu & Dialog Không cần Chuột (Semantic UI Automation)

- **Ngày lập**: 2026-12-06
- **Trạng thái**: Kế hoạch hoạt động (Active — Sẵn sàng triển khai Đợt 1)
- **Kiến trúc liên quan**: [ARCHITECTURE.md](../ARCHITECTURE.md), [CLI_AND_PROTOCOL_API.md](../CLI_AND_PROTOCOL_API.md), [cli-first-architecture-migration.md](cli-first-architecture-migration.md)

---

## 1. Mục tiêu

Cho phép AI Agent và người dùng điều khiển **MenuBar, Toolbar, các hộp thoại Modal Dialog (ô giá trị, slider, checkbox, dropdown, preset, nút nhấn mở/đóng/áp dụng/hủy) và điều hướng bàn phím** từ `photon-painter-ctl` / `photon-painter-mcp` **mà không cần dò tọa độ màn hình hay click chuột**.

Tận dụng cấu trúc sẵn có:
- Tier 2 (`crates/ui-components/src/intent.rs`) đã chuẩn hóa menu/panel actions dưới dạng enum `UiIntent`.
- Hầu hết modal dialog đã tách state + outcome (`NewDocumentDialogState`, `ActiveFilterDialog`, `EditFillDialogState`, `StrokeSelectionDialogState`, `ImageSizeDialog`, `CanvasSizeDialog`, `SelectionModifyDialogState`, `ColorPickerDialogState`, `PreferencesDialogDraft`, `LayerStyleDialogState`, `BrushStyleDialogState`, `LiquifyDialog`, ...).
- `fw-observe::GuiActionRequest` đã hỗ trợ `target_id` và `action` chuỗi tự do qua IPC tới `GuiDebugBridge`.

---

## 2. Thiết kế Lệnh CLI & Giao thức Đích

### 2.1. Kích hoạt Menu & Intent Ngữ nghĩa (`ui menu` / `ui intent`)
- `photon-painter-ctl ui menu <path>`: ánh xạ đường dẫn menu ngữ nghĩa (ví dụ `file.new`, `edit.fill`, `image.image_size`, `image.canvas_size`, `layer.layer_style`, `layer.flatten`, `select.color_range`, `filter.gaussian_blur`, `view.fit`) sang `UiIntent` tương ứng và xử lý trực tiếp qua luồng `handle_ui_intent` của `PainterGuiApp` (hoặc ánh xạ xuống `AppCommand` khi chạy headless).
- Cho phép kích hoạt cả submenu/panel action mà không cần bấm chuột lên MenuBar.

### 2.2. Kiểm tra Cấu trúc Dialog đang mở (`ui-tree` / `ui dialog inspect`)
- Mở rộng `build_ui_tree` trong `crates/gui/src/debug_hooks.rs` (hoặc thêm `ui dialog inspect`) trả về metadata cấu trúc của dialog đang mở:
  - `dialog_id` (`new_document`, `filter.gaussian_blur`, `edit_fill`, `image_size`, `canvas_size`, ...)
  - `fields`: danh sách từng control gồm `name`, `kind` (`int`, `float`, `bool`, `string`, `enum`, `color`), `value`, `min`/`max`/`options`
  - `buttons`: danh sách nút bấm hiện hữu (`ok`, `create`, `apply`, `cancel`, `reset`, `preset:*`, `tab:*`).

### 2.3. Điều khiển Ô Giá trị & Nút Nhấn trong Dialog (`ui dialog set` / `ui dialog press`)
- `photon-painter-ctl ui dialog set <field>=<value> ...`:
  - Cập nhật trực tiếp state/draft của dialog đang mở trên GUI, kích hoạt cập nhật Live Preview (nếu có) và `ctx.request_repaint()`.
- `photon-painter-ctl ui dialog press <button>`:
  - Mô phỏng nhấn nút tương ứng theo đúng `Outcome` của component Tier 2 (`Confirm`/`Apply`/`Create`/`Cancel`/`Reset`/chuyển tab), thực hiện commit hoặc đóng dialog.

### 2.4. Giả lập Bàn phím & Nhập chữ (`ui key` / `ui text`)
- Tiêm sự kiện `egui::Event::Key` (bao gồm `Modifiers`: `Ctrl`/`Shift`/`Alt`) và `egui::Event::Text` vào danh sách event đầu frame trong `PainterGuiApp` (`RawInput` hook tại `GuiDebugBridge`), phục vụ:
  - Điều hướng focus giữa các ô trong dialog (`Tab` / `Shift+Tab`), xác nhận (`Enter`), hủy (`Esc`).
  - Đổi tên layer (`F2` $\rightarrow$ `text` $\rightarrow$ `Enter`), nhập văn bản trực tiếp vào Text Tool (`T`).

---

## 3. Lộ trình Triển khai 2 Đợt

### Đợt 1 — Core Semantic UI, Top Dialogs & Key/Text Injection (MVP Nhanh)
- [ ] Chuẩn hóa bảng ánh xạ menu ID (`file.*`, `edit.*`, `image.*`, `layer.*`, `select.*`, `filter.*`, `view.*`, `window.*`) $\leftrightarrow$ `UiIntent` trong `crates/ui-components` / `crates/gui`.
- [ ] Thêm `Keyboard` / `Text` queue trong `GuiDebugBridge` (`crates/gui/src/debug_hooks.rs`) tiêm vào `egui::Context` đầu frame.
- [ ] Hỗ trợ `inspect` / `set` / `press` cho 9 dialog cốt lõi hay dùng nhất:
  1. `new_document` (`NewDocumentDialogState`)
  2. `filter` (`ActiveFilterDialog` / `FilterDialogParams` — các filter phổ biến như Gaussian Blur, Brightness/Contrast, HSL, Levels, Threshold, Posterize, Unsharp Mask, Add Noise)
  3. `edit_fill` (`EditFillDialogState`)
  4. `stroke_selection` (`StrokeSelectionDialogState`)
  5. `image_size` (`ImageSizeDialog`)
  6. `canvas_size` (`CanvasSizeDialog`)
  7. `selection_modify` (`SelectionModifyDialogState`)
  8. `color_picker` (`ColorPickerDialogState`)
  9. `preferences` (`PreferencesDialogDraft`)
- [ ] Thêm subcommand `ui menu`, `ui dialog inspect|set|press`, `ui key`, `ui text` trong `crates/cli/src/main.rs`.
- [ ] Kiểm thử end-to-end không cần chuột: mở GUI $\rightarrow$ `ui menu file.new` $\rightarrow$ `ui dialog set` kích thước $\rightarrow$ `ui dialog press create` $\rightarrow$ vẽ + `ui menu filter.gaussian_blur` $\rightarrow$ đổi `radius` $\rightarrow$ `Apply` $\rightarrow$ xác nhận `screenshot` & `check_architecture.py`.

### Đợt 2 — Studio Dialogs Đầy đủ, Headless Parity & MCP Integration
- [ ] Mở rộng `set`/`press`/`inspect` cho các studio dialog phức tạp còn lại:
  - `layer_style` (`LayerStyleDialogState` — nhiều tab `DropShadow`, `InnerShadow`, `OuterGlow`, `InnerGlow`, `BevelEmboss`, `Stroke`)
  - `brush_style` & `brush_manager` (`BrushStyleDialogState`, `BrushManagerDialogState`)
  - `liquify` (`LiquifyDialog`), `gradient_editor` (`GradientEditorDialogState`), `color_range` (`ColorRangeDialogState`), `transform_each` (`TransformEachDialogState`), `grid_snap`, `new_guide`, `define_pattern`.
- [ ] Đồng bộ trạng thái mở/tham số dialog qua `WorkspaceUiState` của `painter-core` để `photon-painter-headless` và replay `Journal` tái hiện chính xác thao tác dialog mà không phụ thuộc GUI.
- [ ] Phơi bày helper `ui.menu`, `ui.dialog_inspect`, `ui.dialog_set`, `ui.dialog_press`, `ui.key`, `ui.text` trong `crates/mcp` (`photon-painter-mcp`).
