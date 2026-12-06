# Photon Painter — UI Component & Layout Guidelines

Tài liệu này quy định bộ **tiêu chuẩn thiết kế, phân tầng component và mẫu layout** cho toàn bộ giao diện `photon-painter` với triết lý **gọn gàng, tinh tế, đồng nhất** (không cần ép cứng quá sắc cạnh, ưu tiên cảm giác hiện đại, nhẹ mắt và thống nhất trên mọi công cụ và hộp thoại).

---

## 1. Nguyên tắc thị giác cốt lõi (Visual Tokens)

| Quy tắc | Chuẩn ưu tiên | Tránh |
|---|---|---|
| **Bo góc** | Gọn gàng, đồng nhất theo token của Tier 2 (góc sắc gọn hoặc bo nhẹ tinh tế đồng bộ theo từng nhóm control: button/input/card/popup) | Bo góc quá lớn hoặc mỗi nơi một bán kính rời rạc |
| **Đổ bóng & Viền** | Phân tách vùng tinh tế bằng viền `1px` mảnh (`p.border`, `p.border_strong`, `p.accent`) và độ tương phản nền nhẹ; giữ bóng đổ tối giản (`Shadow::NONE` hoặc rất nhẹ chỉ cho popup nổi) | Đổ bóng đậm/nặng nề gây rối mắt hoặc mất đồng nhất |
| **Màu sắc** | Luôn lấy từ `sharp_palette(ctx)` (`bg_base`, `bg_surface`, `bg_elevated`, `bg_hover`, `bg_selected`, `text_primary`, `text_secondary`, `accent`, `accent_hover`, `danger`) | Hard-code RGB/Hex cho nền, chữ, viền UI |
| **Biểu tượng (Icons)** | 100% SVG qua `PainterIcon` (`resvg`, sắc nét theo DPI) | Dùng ký tự Unicode/emoji (`✓`, `✕`, `🔒`, `★`, `▼`) |
| **Phông chữ** | Chỉ dùng embedded font đang active cho UI chrome (`Noto Sans`, `Noto Serif`, `Noto Sans Mono`); riêng Text Tool hỗ trợ lazy non-blocking OS font loader chạy nền | Quét font hệ thống đồng bộ cho UI chrome |
| **Live Preview Backdrop** | `SharpDialogSpec.dim_backdrop = false` cho mọi dialog có Live Preview trên canvas (Filter, Adjust, Size, Gradient Editor) | Làm tối canvas khi người dùng cần soi màu thật |

---

## 2. Quy tắc phân tầng Component (Tier 2 vs Tier 3)

Kiến trúc 3 tầng là **bắt buộc**:

- **Tier 2 (`crates/ui-components`)** — `0%` phụ thuộc `painter-core` / `fw-*`:
  - Chứa **toàn bộ** UI components tái sử dụng, thanh công cụ, dock panels, canvas overlays, và **toàn bộ modal dialog** (`show_color_picker_dialog`, `show_new_document_dialog`, `show_gradient_editor_dialog`, `show_gradient_manager_dialog`, `size_ui`, `filter_ui`, ...) được thiết kế như các **Pure Component nối với nhau**.
  - Giao tiếp một chiều bằng **`Props` / `ViewModel` đầu vào + `UiIntent` / `Outcome` đầu ra** thuần dữ liệu.
- **Tier 3 (`crates/gui`)** — **Thin Render & Event-Forwarding Shell**:
  - **Không** viết tay layout dialog phức tạp, không vẽ lại widget chuẩn, và **tuyệt đối không tự xử lý logic ảnh/vector/undo tại đây**.
  - Chỉ đọc `AppState` + `RenderSnapshot` từ Core, cập nhật bộ đệm texture GPU (`TextureHandle`), truyền `Props` vào cây Component của Tier 2, đọc `UiIntent` / `Outcome`, rồi chuyển tiếp `1:1` thành `AppCommand` gửi về Core (cùng luồng với CLI `photon-painter-ctl`).

### Bảng ánh xạ Component chuẩn (Cấm dùng widget mặc định của `egui`)

| Nhu cầu UI | Component chuẩn ở Tier 2 (`painter-ui-components`) | Không được dùng |
|---|---|---|
| Nút chữ / icon+chữ | `sharp_button` (`Primary` / `Secondary` / `Ghost` / `Danger`) | `ui.button(...)` |
| Nút chỉ có icon | `sharp_icon_button` (bắt buộc có `tooltip`) | `ui.small_button(...)` |
| Chọn nhiều chế độ | `sharp_segmented_control` | Nhóm `ui.selectable_label` tự chế |
| Dropdown chọn giá trị | `sharp_dropdown` / `sharp_dropdown_tipped` | `egui::ComboBox` trần |
| Checkbox | `sharp_checkbox` | `ui.checkbox(...)` |
| Ô số kéo-thả & click nhập | `sharp_scrubber` | `egui::DragValue` / `egui::Slider` trần |
| Thanh trượt có nhãn | `sharp_inline_slider_row` | `ui.add(Slider::new(...))` |
| Dòng nhãn + control | `setting_row` | Tự `ui.horizontal` với width ước lượng |
| Chọn màu | `color_cube_picker` + `color_channel_slider` hoặc `show_color_picker_dialog` | `ui.color_edit_button_srgb` / `color_edit_button_rgba` |
| Ô nhập chữ 1 dòng | `sharp_text_input` (`22px`/`24px`, padding ngang `8px`, viền `1px`) | `egui::TextEdit::singleline` trần |
| Khung nhóm (Section Card) | `sharp_section_frame` (`bg_elevated`, viền `1px` `border`, padding `10×8px`) | `ui.group(...)` hoặc `Frame` tự chế không đồng nhất |
| Khung nhóm có tiêu đề / bật-tắt | `sharp_titled_section`, `sharp_toggle_section` (Header Bar `24px` + divider `1px` + Body `10×8px`) | Tự vẽ header + divider thủ công hoặc lồng section |
| Khung Popup / Dropdown | `sharp_popup_frame(ctx)` (`bg_surface`, viền `1px` `border_strong`, padding `6px`) | `egui::Popup::menu` trần bị dính `menu_margin = 0` |
| Chọn / vẽ Gradient | `gradient_preset_dropdown`, `gradient_ramp_editor`, `paint_gradient_swatch`, `show_gradient_editor_dialog`, `show_gradient_manager_dialog` | Tự vẽ bằng `ComboBox` + mini-ramp ép chiều cao |
| Hộp thoại modal | `sharp_modal_dialog` / `sharp_modal_dialog_with_left_footer` | `egui::Window::new(...)` trần |

---

## 3. Kích thước & Nhịp khoảng cách chuẩn (Sizing & Spacing)

### Thanh công cụ (Options Toolbar — `toolbar_strip`)
- **Chiều cao control chuẩn**: **`22px`** cho mọi control trên toolbar.
  - `sharp_icon_button`: **`24 × 22px`** (riêng icon liên kết nhỏ như `LinkChain`: `22 × 22px`).
  - `sharp_button`: **`w × 22px`** (ví dụ `Apply` / `Cancel`: `68 × 22px`).
  - `sharp_scrubber`, `sharp_dropdown_tipped`, `gradient_preset_dropdown`: cao **`22px`**.
- **Phân tách nhóm**: dùng `toolbar_divider(ui)` giữa các nhóm logic; dùng `ui.add_space(4.0)` giữa các control cùng nhóm.
- **Apply / Cancel trên canvas**: Khi công cụ có phiên tương tác trên canvas (`Free Transform`, `Crop`, `Text`, `Gradient`), cặp nút `Apply` (`Primary`, `PainterIcon::Check`) và `Cancel` (`Danger`, `PainterIcon::CancelCircle`) **chỉ đặt ở cuối toolbar**, không vẽ nút nổi che canvas.

### Hộp thoại Modal (`sharp_modal_dialog`)
- **Chrome cố định** (tự động xử lý bởi `sharp_modal_dialog`): Title bar `32px`, Footer `40px`, Content padding `14px` ngang × `12px` dọc.
- **Nút trong thân dialog**: cao **`24px`** (nút footer `26px`).
- **Khoảng cách nội bộ**: `item_spacing = Vec2::new(6.0, 6.0)` hoặc `(8.0, 6.0)`; giữa các section cách `8px` + `ui.separator()`.
- **Chiều rộng control**: ưu tiên **`ui.available_width()`** hoặc chia tỷ lệ cột cố định rõ ràng — **tránh** hard-code hàng loạt width lẻ tẻ (`184`, `104`, `78`, `138`, `36`...) làm lệch trục dọc.

### Khung nhóm có tiêu đề (`sharp_titled_section` & `sharp_toggle_section`)
- Dùng `sharp_titled_section(ui, title, icon, add_body)` khi nhóm cần tiêu đề tách bạch (hoặc `sharp_toggle_section(ui, title, enabled, add_body)` khi nhóm có thể bật/tắt).
- **Cấu trúc chuẩn**:
  - Khung ngoài đồng nhất theo token bo góc của Tier 2, viền `1px` `p.border`, nền Body `p.bg_elevated`.
  - **Header Bar** cao `24px`, nền `p.bg_surface`, padding `10×4px`: chứa tùy chọn SVG icon `13px` + tiêu đề `11.5px` đậm (`p.text_primary`), hoặc `sharp_checkbox(ui, enabled, title)` ở `sharp_toggle_section`.
  - Ngăn cách giữa Header Bar và Body bằng đường **divider ngang `1px` `p.border`** chạy sát hai mép khung.
  - **Body** có padding `10×8px`, `item_spacing.y = 6px`, full `ui.available_width()`; ở `sharp_toggle_section`, toàn bộ Body nằm trong `ui.add_enabled_ui(*enabled, ...)` để khóa/làm mờ đồng bộ mà giữ nguyên chiều cao layout.
- **Khoảng cách & Chống lồng**: giữa hai section kế tiếp giữ khoảng cách **`8–10px`**; **cấm lồng** `sharp_titled_section`, `sharp_toggle_section` hoặc `sharp_section_frame` bên trong nhau.

---

## 3.1. Box Model: Padding, Margin, Border & Chống tràn viền (Bắt buộc)

Các lỗi **text dính sát border**, **layout lệch trục**, hoặc **dialog co giãn kỳ lạ** đều xuất phát từ việc vi phạm 5 quy tắc Box Model sau:

1. **Popup / Menu bắt buộc phải có `inner_margin` tường minh**:
   - Vì `theme.rs` đặt `window_margin = Margin::same(0)` và `menu_margin = Margin::same(0)` để dock/panel khít 100%, nên **mọi `egui::Popup` và khung chứa nội dung PHẢI tự bọc `Frame`** có padding tường minh:
     - **Dropdown list / Context menu**: `inner_margin = Margin::same(4)` (hàng bên trong có padding trái/phải `8px`).
     - **Rich Popup / Card / Section box**: `inner_margin = Margin::symmetric(10, 8)`, viền `Stroke::new(1.0, p.border)`, nền `p.bg_panel`.
     - **Dialog content**: đã có sẵn `CONTENT_PAD_X = 14px`, `CONTENT_PAD_Y = 12px` từ `sharp_modal_dialog` — **không** cộng thừa margin ngoài, và **không** set `min_width` vượt quá `ui.available_width()`.
2. **Ngân sách chiều rộng (Width Budget — Cấm tràn viền phải)**:
   - Không bao giờ hard-code `Vec2::new(420.0, ...)` hay `ui.set_min_width(...)` lớn hơn `ui.available_width()`.
   - Mọi thanh ngang / preview / ramp / input phải tính từ `let avail_w = ui.available_width();` (đã trừ sẵn padding và thanh cuộn nếu có).
   - Khi chia 2 cột: `right_w = (avail_w - left_w - gutter_w).max(120.0)` — tổng chiều rộng các cột + gutter + border `1px` **luôn bằng đúng `avail_w`**.
   - **Cấm gọi `ui.allocate_ui(...)` trực tiếp trong `ui.horizontal_top(...)`**: trong `egui`, `allocate_ui` kế thừa hướng ngang (`left_to_right`) làm mọi control bên trong bị xếp thành 1 hàng ngang tràn ra ngoài dialog. Luôn dùng **`ui.allocate_ui_with_layout(Vec2::new(col_w, 0.0), egui::Layout::top_down(egui::Align::LEFT), |ui| ...)`** cho mỗi cột.
3. **Không lồng 2 `ScrollArea` dọc bên trong `sharp_modal_dialog`**:
   - `sharp_modal_dialog` đã có sẵn `ScrollArea::vertical` và tự đo `measured_content_height` để auto-fit chiều cao.
   - Chỉ đặt `ScrollArea` con bên trong 1 cột cố định (như cột Master của Pattern D) với chiều cao cố định rõ ràng; không để 2 thanh cuộn chồng nhau.
4. **Input & Text padding chuẩn**:
   - Mọi ô nhập chữ phải đi qua component chuẩn L2 (cao đồng bộ `22px` trên toolbar / `24px` trong dialog, padding ngang `8px`, border `1px` `p.border_strong`, focus border `p.accent`) — không dùng `TextEdit` trần lệch chiều cao.
   - Mọi văn bản nằm trong khung có border (label, badge, list item, header) bắt buộc có **tối thiểu `6–8px` padding ngang** và **căn giữa theo trục dọc** (`rect.center().y - galley.size().y * 0.5`).
5. **Đồng bộ chiều cao, Hướng Layout & Cắt xén viền (Direction, Clip & Semantics Invariants)**:
   - **Khóa hướng Layout tường minh**:
     - Trong `ui.horizontal_top(...)`: mỗi cột PHẢI dùng `ui.allocate_ui_with_layout(Vec2::new(col_w, 0.0), egui::Layout::top_down(egui::Align::LEFT), ...)` (và `sharp_section_frame` tự ép `ui.vertical` bên trong).
     - Trong `setting_row(...)`: vùng control mặc định dùng `Layout::right_to_left(Align::Center)`; nếu đặt từ 2 control trở lên trong 1 `setting_row`, PHẢI bọc rõ `ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), ...)` để tránh đảo thứ tự trái/phải.
   - **Chống cắt viền `1px` trên Input / Control**: mọi input tự vẽ viền (`sharp_text_input`, `sharp_scrubber`) phải `set_clip_rect(inner)` cho phần nội dung bên trong và vẽ viền `1px` `StrokeKind::Inside` sau cùng trên `rect` gốc để 4 cạnh viền không bao giờ bị đè hoặc cụt.
   - **Ngữ nghĩa trực quan (Visual Semantics)**: icon `PainterIcon::Lock` **chỉ gắn trực tiếp lên đối tượng bị khóa** (hàng preset Built-in trong danh sách, hoặc nút `Update` đang bị disable) — **cấm** đặt `Lock` sát cạnh một ô nhập liệu đang cho phép gõ (gây hiểu nhầm ô nhập liệu bị khóa).
   - **Khớp độ rộng nhãn nút**: không truyền chuỗi localized dài (`"Foreground"`) vào nút cố định chiều rộng nhỏ (`30px`) — dùng ký hiệu ngắn (`"FG"`, `"BG"`) hoặc `sharp_icon_button` kèm tooltip đầy đủ.
   - **Phân cấp border nhất quán**:
     - **Viền ngoài Window / Dialog / Popup**: `1px` `p.border_strong`.
     - **Viền phân tách Section / Cột / Divider**: `1px` `p.border`.
     - **Viền Hover / Focus / Active**: `1px` (hoặc `1.5px` cho swatch đang chọn) `p.accent`.

---

## 4. Bốn mẫu Layout chuẩn (Standard Layout Patterns)

Mọi giao diện mới phải rơi vào đúng 1 trong 4 mẫu sau:

### Pattern A — Options Toolbar (Một dòng, thao tác nhanh)
```text
[Tool Icon + Name] | [Read-only Picker / Mode] [Edit] [Manage] | [Core Scrubbers] | [Toggles] | [Apply / Cancel]
```
- Chỉ chứa **chọn nhanh** và **thông số vẽ tức thì**.
- **Không** dồn chức năng quản lý (rename, delete, reorder) hay editor nhiều bước vào toolbar hoặc dropdown. Nếu cần chỉnh sửa sâu hoặc quản lý danh sách → đặt nút icon mở **Dialog riêng**.

### Pattern B — Form / Settings Dialog (1 cột hoặc 2 cột thẳng trục)
- Áp dụng cho: `Image Size`, `Canvas Size`, `Selection Modify`, `Filters`.
- Mọi trường dùng `setting_row(ui, label, |ui| ...)` để toàn bộ nhãn thẳng cột trái và toàn bộ control thẳng cột phải.

### Pattern C — Studio 2-Column Editor Dialog
- Áp dụng cho: `Color Picker`, `Gradient Editor`, `Curves / Levels`.
- **Vùng trên (tùy chọn, full width)**: Thanh preview / ramp / biểu đồ tương tác chính + thanh công cụ nhỏ căn 2 đầu (trái: thao tác chính; phải: checkbox tùy chọn).
- **Vùng dưới (chia 2 cột rõ ràng, ngăn bởi `1px` border)**:
  - **Cột trái (cố định `210–230px`)**: Bộ chọn trực quan (ví dụ `color_cube_picker` + `Hue` slider + `#RRGGBB` + nút nhanh `FG`/`BG`).
  - **Cột phải (linh hoạt — fill phần còn lại)**: Các nhóm thông số bằng `setting_row` (`Position`, `Alpha`, `Name`, ...) + hàng nút lưu đồng đều (`Save As` / `Update`).
- Đặt `dim_backdrop: false` để xem kết quả live trên canvas.

### Pattern D — Master–Detail Manager Dialog
- Áp dụng cho: `New Document`, `Manage Gradient Presets`, `Brush Preset Manager`.
- **Cột trái (Master — linh hoạt, có `ScrollArea`)**:
  - Thanh `Search` ở trên cùng.
  - Danh sách phân nhóm rõ ràng (`Built-in`, `Custom`).
  - Mỗi hàng chỉ hiển thị **`[Thumbnail] Tên`** (+ icon `Lock` nhỏ bên phải nếu Read-only). **Cấm nhét 4–7 nút thao tác lên từng hàng danh sách.**
- **Cột phải (Detail — cố định `190–220px`, ngăn bởi `1px` border)**:
  - Khung **Preview lớn** của mục đang chọn + tên (hoặc ô rename inline) + metadata ngắn (`4 stops`, `Read-only`).
  - Cụm nút hành động xếp dọc **full-width đồng nhất (`w × 24px`)**: `Use` (`Primary`), `Edit...`, `Duplicate`, `Rename`, hàng `[↑] [↓]`, và `Delete` (`Danger`).

---

## 5. Quy tắc Microcopy, Tooltip & Bảo vệ Read-Only

1. **Tối giản chữ & Ưu tiên Icon (Icon-First, Zero Prose Clutter)**:
   - **Không** đặt câu chú thích / hướng dẫn dài dòng trực tiếp trên giao diện (ví dụ *"Click bar to add, drag marker to move..."*, *"Built-in presets are read-only — use Save As"*).
   - **Ưu tiên nút icon gọn gàng** (`sharp_icon_button` với `PainterIcon`) cho các thao tác phụ trợ (Add `+`, Delete `Trash`, Distribute, Move Up/Down, Edit `Sliders`, Manage `Settings`, Lock `Lock`) thay vì nút chữ dài gây chật layout.
   - Chỉ giữ **tiêu đề ngắn** (`Built-in`, `Custom`, `Position`, `Alpha`, `Preset`) và đẩy **toàn bộ giải thích tính năng + phím tắt vào `.on_hover_text(...)`**.
2. **Tooltip đầy đủ**:
   - Mọi nút icon, nút hành động, dropdown, checkbox đều phải có tooltip mô tả rõ chức năng (kèm phím tắt trong ngoặc nếu có, ví dụ `"Apply (Enter)"`, `"Cancel (Esc)"`).
   - `sharp_scrubber` tự động gắn tooltip chuẩn (`"<Label> — Drag to adjust, click to type"`).
3. **Không viết tắt thô trên nút**:
   - Luôn dùng từ đầy đủ rõ nghĩa: `Rename`, `Delete`, `Duplicate`, `Save As`, `Update`, `Distribute`. Không dùng `"Ren"`, `"Del"`, `"Dup"`.
4. **Quy tắc Read-Only cho tài nguyên mặc định (Built-in)**:
   - Luôn giữ nhóm tài nguyên cơ bản ở trạng thái **Read-only** (có icon `PainterIcon::Lock`).
   - Khóa cứng (`disabled` hoặc ẩn) các thao tác sửa đè / đổi tên / xóa / đổi thứ tự trên Built-in.
   - Chỉ cho phép **`Use`** (chọn dùng) và **`Duplicate` / `Save As`** sang tài nguyên `Custom` của người dùng.

---

## 6. Checklist kiểm tra trước khi hoàn thành UI mới

- [ ] Toàn bộ UI mới đã đặt ở **Tier 2 (`crates/ui-components`)** hay chưa?
- [ ] Có sử dụng nhầm widget mặc định của `egui` (`color_edit_button_*`, `ui.button`, `ui.checkbox`, `ComboBox`, `egui::Window`) không?
- [ ] Giao diện gọn gàng, tinh tế, đồng nhất theo token của Tier 2 (`sharp_palette(ctx)`, viền `1px`, icon 100% `PainterIcon` SVG)?
- [ ] Layout đã theo đúng 1 trong 4 Pattern (A/B/C/D), thẳng trục, không hard-code width lệch nhau?
- [ ] Đã xóa hết câu chú thích thừa trong thân dialog và chuyển sang tooltip?
- [ ] Dialog có Live Preview trên canvas đã đặt `dim_backdrop: false` chưa?
- [ ] Tài nguyên Built-in đã được bảo vệ Read-only (`Lock`, khóa `Update`/`Delete`, chỉ cho `Duplicate`/`Save As`) chưa?
