# Photon Painter — AI Agent & Contributor Instructions

> **Entry point bắt buộc cho mọi coding agent** (Antigravity, OpenCode, Codex, Claude, v.v.).
> `photon-painter` là ứng dụng vẽ và chỉnh sửa ảnh chuyên nghiệp xây dựng trên hệ sinh thái **`photon-framework`** (`fw-*` L1 + `comp-*` L2) theo triết lý **Automation-Agent-First & CLI-First**: tách bạch tuyệt đối **Tầng Xử lý (CLI/Core Plane)** và **Tầng Giao diện Component Thuần Hiển thị (Pure Component View Plane)** để mọi chương trình AI Agent có thể điều khiển 100% phần mềm qua CLI/IPC/MCP mà **không cần thao tác trực tiếp qua màn hình**.

---

## 0. Tài liệu Bắt buộc Đọc theo Phạm vi Công việc (Progressive Disclosure)

1. **Đọc đầu tiên trong mọi phiên**: `AGENTS.md` (tệp này) + [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).
2. **Khi chạm vào chuyển đổi kiến trúc, protocol, core, host, headless, cli, mcp**: đọc [docs/plans/cli-first-architecture-migration.md](docs/plans/cli-first-architecture-migration.md), [docs/CLI_AND_PROTOCOL_API.md](docs/CLI_AND_PROTOCOL_API.md), và tham chiếu quy tắc nền tảng tại `../photon-framework/AGENTS.md` (nếu có repo local).
3. **Khi chạm vào UI component, dialog, toolbar, panel, icon, i18n**: bắt buộc đọc [docs/UI_GUIDELINES.md](docs/UI_GUIDELINES.md).
4. **Khi chạm vào hệ thống plugin**: đọc [docs/PLUGINS.md](docs/PLUGINS.md) và [docs/PLUGIN_API_QUICKREF.md](docs/PLUGIN_API_QUICKREF.md).
5. **Tra cứu lịch sử tiến độ**: [docs/HANDOFF.md](docs/HANDOFF.md).

---

## 1. Kiến trúc Automation-Agent-First & Tách bạch 2 Mặt phẳng (Non-Negotiable)

Mọi tính năng, công cụ, bộ lọc, hộp thoại và tương tác trong kho mã nguồn này **bắt buộc** tuân thủ ranh giới 2 mặt phẳng trên cấu trúc 3 tầng crate:

### 1.1. Tầng Xử lý & Điều khiển qua CLI — Tier 1 (`protocol`, `core`, `host`, `headless`, `cli`, `mcp`, `plugin-*`)
- **`0%` phụ thuộc GUI**: Tuyệt đối không kéo `egui`, `eframe`, `glow`, `winit`, `rfd`, `comp-egui-kit`, `comp-egui-viewport`, `painter-ui-components` hay `painter-gui` vào bất kỳ crate Tier 1 nào. Riêng `crates/cli` (`photon-painter-ctl`) giữ `0%` `painter-core`, `0%` `fw-runtime`, `0%` image decoder để khởi chạy tức thì.
- **Single Source of Truth tại `painter-core` (`PainterCore`)**:
  - Toàn bộ trạng thái tài liệu (`TiledSurface`, `VectorShapeItem`, `SelectionMask`, `SavedChannel`, `HistoryTransaction` Undo/Redo), phiên tương tác công cụ (`ActiveSession`), I/O tài liệu (`.ora`, PNG/JPEG/WebP, SVG), tài nguyên preset/pattern và **trạng thái điều khiển giao diện (`WorkspaceUiState`: active tool/submode, open dialog & draft params, panel tabs, viewport zoom/pan/rotation)** phải thuộc sở hữu của `PainterCore` / `painter-host`.
- **100% CLI & Headless Parity (Không cần màn hình)**:
  - Mọi thao tác trên phần mềm — từ lệnh nghiệp vụ cấp cao (`doc`, `layer`, `paint`, `vector`, `select`, `filter`, `history`, `plugin`, `ui`, `view`) cho tới chuỗi sự kiện con trỏ/phím tương tác (`PointerDown`, `PointerMove`, `PointerUp`, `KeyShortcut`) — **phải được định nghĩa trong `painter-protocol` (`AppCommand` / `AppQuery`), xử lý trọn vẹn tại `PainterCore`, và điều khiển được từ `photon-painter-ctl` (`crates/cli`) + `photon-painter-mcp` (`crates/mcp`)**.
  - `photon-painter-headless` phải có **100% năng lực thực thi** tương đương `photon-painter` (GUI) và giữ bất biến `0-divergence` khi phát lại `Journal` (`commands.jsonl`).
  - **Cấm tuyệt đối** tạo thêm biến thể lệnh ủy quyền ngược từ Host sang GUI (`pending_gui_commands` / no-op trong `PainterCore`).

### 1.2. Tầng Giao diện Lắp ghép từ Component — Tier 2 (`crates/ui-components` + `comp-egui-*`) & Tier 3 (`crates/gui`)
- **Tier 2 (`crates/ui-components` + `comp-egui-kit` / `comp-egui-viewport`)**:
  - `0%` phụ thuộc `painter-core` và `0%` phụ thuộc `fw-*`.
  - Toàn bộ giao diện (MenuBar, ToolRail, OptionsToolbar, Canvas Overlay, Right Dock Panels, Context Menu và mọi Modal Dialog) được xây dựng dưới dạng **các Pure Component nối với nhau**: nhận dữ liệu hiển thị bất biến (`Props` / `ViewModel`) và phát ra ý định thuần dữ liệu (`UiIntent` / `Outcome`).
  - Ưu tiên tái sử dụng tối đa các thành phần dùng chung của `photon-framework` (`comp-egui-kit`, `comp-egui-viewport`, `comp-image`, `comp-open`) thay vì viết lặp hạ tầng DPI, quản lý cửa sổ hay bộ giải mã ảnh.
- **Tier 3 (`crates/gui` — Thin Render & Event-Forwarding Shell)**:
  - Giao diện **chỉ là nơi hiển thị kết quả xử lý và chuyển tiếp thao tác thành lệnh CLI/Protocol**.
  - **Cấm tuyệt đối** lưu trữ dữ liệu tài liệu mới, trạng thái nghiệp vụ, ngăn xếp Undo/Redo hay gọi trực tiếp các hàm biến đổi dữ liệu của `painter_core::engine::*` bên trong `crates/gui`.
  - Mọi click chuột, kéo thả trên canvas, đổi giá trị slider/scrubber, chọn menu hay bấm phím tắt trên GUI chỉ được thu thập thành `UiIntent` $\rightarrow$ ánh xạ `1:1` sang `Envelope<AppCommand>` $\rightarrow$ gửi qua `host.core` (đi chung đúng một đường ống xử lý và ghi `Journal` như khi gọi từ `photon-painter-ctl`), sau đó cập nhật GPU texture từ `RenderSnapshot` / `DirtyRect` của Core.

### 1.3. Quy trình Triển khai Bắt buộc cho Mọi Tính năng / Sửa lỗi Mới
Khi thêm hoặc sửa bất kỳ tính năng, công cụ hay hộp thoại nào, agent **phải** thực hiện đúng thứ tự từ trong ra ngoài:
1. **`crates/protocol`**: Khai báo/cập nhật `AppCommand`, `AppQuery`, `AppState` / `WorkspaceUiState` và JSON Schema.
2. **`crates/core` (& `crates/host`)**: Triển khai toàn bộ logic xử lý, kiểm tra ràng buộc, cập nhật `TiledSurface`/Vector/Selection/History và viết unit test chứng minh chạy độc lập GUI 100%.
3. **`crates/cli` (& `crates/mcp`)**: Nối subcommand rõ ràng trên `photon-painter-ctl` để AI Agent và người dùng gọi trực tiếp qua CLI mà không cần mở màn hình.
4. **`crates/ui-components`**: Xây dựng/cập nhật Pure Component (`Props -> UiIntent`) tuân thủ chuẩn thiết kế Tier 2.
5. **`crates/gui`**: Nối `AppState -> Props` và `UiIntent -> AppCommand` mỏng nhẹ tại shell.

---

## 2. Tiêu chuẩn Thiết kế Giao diện & Box Model: [docs/UI_GUIDELINES.md](docs/UI_GUIDELINES.md)

- **Gọn gàng, tinh tế & đồng nhất**: Sử dụng hệ thống visual token chuẩn (`sharp_palette(ctx)`, viền mảnh `1px`, bo góc/độ nổi nhất quán theo token của Tier 2 — tránh bo góc tùy tiện hoặc đổ bóng nặng nề) và 100% `PainterIcon` SVG (`resvg`, cấm ký tự Unicode/emoji trong UI).
- **Luôn dùng Component chuẩn Tier 2**: `sharp_button`, `sharp_icon_button`, `sharp_dropdown_tipped`, `sharp_scrubber`, `sharp_checkbox`, `sharp_text_input`, `sharp_section_frame`, `sharp_titled_section`, `sharp_toggle_section`, `sharp_popup_frame`, `sharp_modal_dialog`, `setting_row`, `color_cube_picker`, `gradient_preset_dropdown`. Không bao giờ dùng trần `egui::color_edit_button_*`, `ui.button`, `ui.checkbox`, `egui::Window` hay `egui::Popup` thiếu margin.
- **Tuân thủ 4 mẫu Layout chuẩn & Box Model**: Options Toolbar (`22px`), Form Dialog (`setting_row`), Studio 2-Column Editor (`dim_backdrop: false` cho Live Preview), và Master–Detail Manager; tính toán chặt theo `ui.available_width()`, khóa hướng `Layout::top_down` trong cột `horizontal_top`, bọc `Layout::left_to_right` khi đặt nhiều control trong `setting_row`, và `set_clip_rect(inner)` trước khi vẽ viền `1px` `StrokeKind::Inside`.
- **Icon-first, Ngữ nghĩa Trực quan & Không Chú thích Thừa**: Đẩy toàn bộ giải thích cách dùng và phím tắt vào `.on_hover_text(...)` (EN/VI); chỉ gắn `PainterIcon::Lock` lên đối tượng/nút bị khóa (cấm đặt cạnh ô đang cho nhập liệu); bảo vệ tài nguyên **Built-in** ở chế độ **Read-only** (khóa `Update`/`Rename`/`Delete`, chỉ mở `Use` & `Duplicate`/`Save As`).

---

## 3. Quy tắc Tự động hóa Kiểm chứng & Human-in-the-Loop

1. **Ưu tiên kiểm chứng qua CLI & Headless trước tiên**:
   - Mọi luồng nghiệp vụ và trạng thái UI phải kiểm chứng tự động qua unit/integration test trên `painter-core`, `photon-painter-headless` và `photon-painter-ctl` (kèm `ui-tree`, `screenshot`, `resize`, `journal` khi kiểm tra tích hợp GUI).
2. **Dừng và Nhờ Người dùng (Human-in-the-Loop)** khi gặp thao tác ngoài phạm vi tự động an toàn:
   - Không tự dựng workaround (Xvfb, script DBus/WM, sửa `kwinrulesrc`, vá `config.json` của người dùng, cài gói hệ thống cần `sudo`) khi cần thao tác tay trên Window Manager, đổi độ phân giải/theme hệ thống hoặc kiểm tra cảm giác vẽ thực tế. Nêu rõ *"cần gì – vì sao – cách làm – tiêu chí kiểm chứng"* và ghi rõ mục `[manual]` nếu chưa kiểm chứng tay.
3. **Cổng Kiểm tra Bắt buộc trước khi Hoàn tất Thay đổi Code**:
   - `python3 scripts/check_architecture.py` (tự động chặn phụ thuộc GUI ở Tier 1, chặn `painter-core`/`fw-*` ở Tier 2, kiểm tra `0 pending_gui_commands` & theo dõi metric Giai đoạn 5)
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace`
