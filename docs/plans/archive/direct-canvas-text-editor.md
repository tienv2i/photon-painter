# Plan: Hoàn thiện tính năng Text — Đánh trực tiếp trên Canvas, Preview, Move & Full Text Editor

> Tuân thủ nghiêm ngặt `AGENTS.md` (kiến trúc tầng `L0`–`L6`, `0%` GUI ở `L0`–`L4`, 5 Performance Invariants, 3-mode `CanvasControlScheme`, CLI/MCP parity, `En`+`Vi` i18n) và `docs/UI_GUIDELINES.md` (Pattern A/B/C, Button Taxonomy, Dialog Checklist §2.5).

---

## 1. Hiện trạng & Các vấn đề cần giải quyết

Qua kiểm tra mã nguồn (`engine-painter`, `ui-kit`, `ui-iced-kit`, `ui-iced-painter`), tính năng `Type` / `inline_text` hiện mới dừng ở mức prototype và còn **7 hạn chế chính**:

1. **Popup che khuất vùng chữ trên canvas**: `crates/ui-iced-kit/src/inline_text.rs` (`inline_text_editor_card`) hiện vẽ một thẻ nổi `300 px` nền đục ngay tại `origin_doc` trên canvas (`workspace.rs`), che mất chữ đang render thật trên layer; người dùng phải click thêm lần nữa vào hộp thoại mới gõ được.
2. **Chưa có overlay đánh chữ trực tiếp trên canvas**: `StageOverlay` (`crates/ui-iced-kit/src/image_stage.rs`) chưa vẽ bounding box, con trỏ nhấp nháy (caret), vùng bôi đen (selection highlight), hay đường gióng baseline/alignment theo đúng hệ tọa độ document (zoom/pan/rotate/mirror).
3. **Chưa có chế độ Move trực tiếp trong phiên sửa chữ**: Click ra ngoài chữ hiện tại sẽ commit ngay và tạo layer chữ mới (`input.rs` ~L763); người dùng không thể kéo thả di chuyển chữ đang gõ hay tinh chỉnh vị trí bằng phím mũi tên.
4. **Chưa có chế độ Preview sạch**: Chưa có nút chuyển chế độ Preview để ẩn tạm khung chọn/caret/chrome khi kiểm tra trực quan kết quả trên canvas, và chưa có Live Preview đồng bộ khi chỉnh trong khung soạn thảo đầy đủ.
5. **Chưa có Khung soạn thảo đầy đủ (Full Text Editor) thực sự**: Nút `type.create` hiện mở `painter.dialog.type` — chỉ là form 1 dòng (`DialogFieldKind::Text`), luôn tạo layer mới thay vì sửa phiên hiện tại, không hỗ trợ soạn thảo đa dòng và không có Live Preview.
6. **Options Toolbar của công cụ `Type` chưa hoàn thiện**: Font Family mới là `OptionControlSpec::Label` tĩnh (không chọn được font trực tiếp trên toolbar); còn dùng nút `Action` chữ thô (`type.create`, `type.rasterize`) thay vì tuân thủ Button Taxonomy (`Ghost` icon + tooltip).
7. **Vi phạm Hot-Path Performance (`AGENTS.md` §5)**:
   - `PainterMsg::InlineTextAction` (`lib.rs` ~L975) hiện gọi `self.exec(...)` → full `refresh_snapshot()` (rebuild MenuBar, Sidebar, thumbnail, histogram) trên **mỗi lần gõ phím**.
   - `LazyFontCatalog::ensure_system_fonts_loaded()` (`doc.rs` ~L1713) đang quét `fontdb::Database::load_system_fonts()` **đồng bộ ngay trên UI thread** trong khi giữ `Mutex<Session>` khi chọn `Type` / `inline.begin` — hơn nữa `text.rs` (`SYSTEM_FONT_CACHE`) còn tạo `fontdb::Database` thứ hai nên quét hệ thống **2 lần**!

---

## 2. Kiến trúc mục tiêu & Thiết kế UX

### 2.1. Bố cục Options Toolbar (`Pattern A`, `24 px` controls, cuộn ngang)

```text
[T Type] | [Font Family ▾] [■ Color] | [Size] [Leading] [Tracking] | [⫷ ⫸ ⫹ Align] | [Edit | Move] [👁 Preview] [✎ Full Editor] | [To Path] [Rasterize] ... | [✓ Commit] [✕ Cancel]
```

- **Font Family `pick_list` (Async / Background Thread)**:
  - Giữ nguyên `0 ms` startup (chỉ có `Noto Sans` nhúng sẵn).
  - Ngay khi kích hoạt công cụ `Type`, bắt đầu `inline.begin` hoặc mở Full Text Editor: khởi chạy **1 background thread duy nhất** (`photon-font-scan`) quét `fontdb::Database::load_system_fonts()` hoàn toàn bất đồng bộ (không khóa UI thread, không giữ `Mutex<Session>`), dùng chung 1 `SYSTEM_FONT_CACHE` cho cả danh sách tên font lẫn nạp glyph (loại bỏ lỗi quét trùng 2 lần).
  - Người dùng gõ ngay được bằng `Noto Sans` không bị khựng; ngay khi luồng nền xong, `iced::Task` gửi `PainterMsg::SystemFontsLoaded` cập nhật danh sách font vào `pick_list` và re-rasterize nếu layer hiện tại dùng font hệ thống.
- **Chế độ tương tác `[Edit | Move]`**:
  - `Edit` (mặc định): Gõ trực tiếp lên canvas (hỗ trợ đầy đủ IME tiếng Việt Telex/VNI qua IBus/Fcitx5/Wayland `text-input-v3`), click trong khung để đặt caret đúng vị trí ký tự, kéo bôi đen, `Ctrl+C/V/X/A`. Kéo ở viền khung hoặc `Ctrl+Drag` vẫn di chuyển nhanh chữ mà không cần đổi chế độ.
  - `Move`: Kéo ở bất kỳ đâu trên canvas để di chuyển chữ mượt 60+ FPS (GPU quad offset), dùng phím mũi tên dịch `1 px` (`Shift+Arrow` dịch `10 px`). Double-click vào chữ hoặc bấm `Enter` quay lại `Edit`.
- **Nút `[👁 Preview]`**: Bật/tắt chế độ Preview sạch — ẩn khung viền, caret, vùng chọn và các chỉ báo phụ trên canvas để soi kết quả cuối cùng mà không cần Commit.
- **Nút `[✎ Full Editor]`**: Mở **Khung soạn thảo đầy đủ (Full Text Editor Dialog)** đồng bộ 2 chiều với phiên `inline_text` hiện tại (hoặc sửa layer Text đang chọn / tạo mới nếu chưa có phiên).
- **Session Commit / Cancel (Tier 6)**: `✓` (`Primary`) và `✕` (`Danger`/`Secondary`) ghim sát mép phải, chỉ hiện khi có phiên chỉnh sửa text đang mở.

### 2.2. Cơ chế gõ trực tiếp trên Canvas + IME bản địa (`iced 0.14`)

- **Canvas thật + Overlay vector (`StageOverlay`)**: Toàn bộ chữ hiển thị là raster thật từ `TextLayerData` (đúng font, màu, blend mode, opacity, layer effects, zoom, rotation, mirror). `StageOverlay` vẽ thêm khung nét đứt tương phản kép (sáng + tối), vùng bôi đen bán trong suốt và caret nhấp nháy theo tọa độ đo trực tiếp từ `ttf_parser`.
- **Hidden/Transparent IME Input Sink (`L5` `ui-iced-kit`)**: Một `text_editor` trong suốt (`alpha = 0`, kích thước tối thiểu) được ghim đúng tại tọa độ màn hình của caret và tự động `focus` khi bắt đầu phiên `Edit`. Cách này tận dụng toàn bộ hỗ trợ IME bản địa của `iced` (cửa sổ gợi ý IME hiện sát đúng vị trí caret trên canvas!), clipboard, word-jump, và `content.cursor()` / `content.selection()` mà **không che bất kỳ pixel nào trên canvas**.

### 2.3. Khung soạn thảo đầy đủ (Full Text Editor Dialog)

- Thiết kế theo **Pattern C / B** (`dim_backdrop = false` khi `Live Preview` bật để nhìn rõ canvas phía sau):
  - **Vùng soạn thảo chính**: `text_editor` đa dòng rộng rãi, có cuộn dọc, hỗ trợ IME đầy đủ, hiển thị thống kê ngắn gọn (số dòng / số ký tự).
  - **Cột thuộc tính typography**: Font Family (dropdown), Size (`pt`), Leading (`x`), Tracking (`px`), Alignment (`Left` / `Center` / `Right`), Color swatch (mở Color Picker live), tọa độ `X` / `Y`.
  - **Footer**: `[Live Preview toggle] ... [Reset] [Cancel] [Apply / OK]`.
  - Đảm bảo 7 tiêu chí kiểm tra của `docs/UI_GUIDELINES.md` §2.5 (đặt optical center, neo top-left khi resize, hoạt động gọn ở `640×420`, đủ `En`+`Vi` và `Dark`+`Light`).

---

## 3. Kế hoạch triển khai theo từng Phase

### Phase 1 — Engine Core (`L2` `engine-painter`): Async System Font Loader, Glyph Metrics, Session Modes & CLI/MCP Parity
- **Files**: `crates/engine-painter/src/text.rs`, `doc.rs`, `handlers.rs`, `inline_text.rs`, `inline_text_handlers.rs`, `commands/vector.rs`, `vector_handlers.rs`, `i18n.rs`, `inline_text_tests.rs`.
- **Công việc**:
  1. **Async / Background-Thread System Font Loader (`text.rs` + `doc.rs`)**:
     - Hợp nhất `LazyFontCatalog` và `SYSTEM_FONT_CACHE` về **1 nguồn cache chung duy nhất** (loại bỏ việc quét `fontdb::load_system_fonts()` 2 lần).
     - Thiết kế trạng thái `SystemFontLoadState { Idle, Loading, Ready }` kèm `Condvar` + background thread `photon-font-scan`:
       - `start_system_fonts_scan_async()` / `LazyFontCatalog::begin_system_fonts_load_async()`: idempotent, trả về ngay (`0 ms`), không khóa UI thread, không giữ `Mutex<Session>`.
       - `LazyFontCatalog::sync_if_system_fonts_ready() -> bool`: đồng bộ non-blocking khi luồng nền hoàn tất.
       - `wait_system_fonts_loaded()`: chỉ dùng cho lệnh headless/CLI/MCP đồng bộ (`painter.fonts.loadSystem`, `painter.text.create` với font hệ thống); nếu luồng nền đang chạy thì chờ chung `Condvar` thay vì quét lại.
     - Cập nhật `handlers.rs` (chuyển công cụ sang `PainterTool::Type`) và `inline_text_handlers.rs` (`handle_inline_text_begin`) gọi bản **async non-blocking** thay vì block UI thread.
  2. Bổ sung API đo layout chính xác từ `ttf_parser` trong `text.rs`:
     - `compute_text_layout_metrics(data, dpi, system_loaded)` trả về bounding box chính xác, metrics từng dòng (`baseline_y`, `top_y`, `bottom_y`, `start_x`, `glyph_x_offsets`).
     - `caret_segment_for_cursor(metrics, line, col) -> [f64; 4]` (đoạn thẳng `[x, y0, x, y1]` trong hệ tọa độ doc).
     - `selection_rects_for_range(metrics, start, end) -> Vec<[f64; 4]>`.
     - `hit_test_caret_at_doc_pos(metrics, doc_x, doc_y) -> (usize, usize)` (map click trên canvas về `(line, col)`).
  3. Mở rộng `ActiveInlineTextSession` (`inline_text.rs`):
     - Thêm `InlineTextMode { Edit, Move }` (mặc định `Edit`) và `preview_clean: bool` (mặc định `false`).
  4. Cập nhật `painter.text.inline.begin`, `painter.text.inline.update`, `painter.text.inline.commit`, `painter.text.inline.cancel` và `painter.text.setStyle`:
     - Hỗ trợ tham số `mode` (`"edit" | "move"`), `preview_clean` (`bool`), `dx`/`dy` (tịnh tiến tương đối) trong `painter.text.inline.update` với `params_schema` đầy đủ và validate chặt (`EngineError::InvalidParams`).
     - Hỗ trợ đổi `family` trực tiếp trong `painter.text.setStyle` (tự động kích hoạt quét font async nếu chưa load và đồng bộ ngay vào phiên inline đang mở).
  5. Bổ sung đầy đủ khóa i18n `En` + `Vi` trong `i18n.rs` cho các nhãn/tooltip mới (`Edit`, `Move`, `Preview`, `Full Text Editor`, `Live Preview`, `Position X/Y`, trạng thái đang tải font `Loading fonts…`, v.v.).
- **DoD**:
  - Unit test headless trên `Session` cho: async font loader (khởi chạy không block, chờ xong dùng chung 1 lần quét, đồng bộ `LazyFontCatalog`), caret/selection/hit-test trên text nhiều dòng + alignment `Left`/`Center`/`Right` + tracking + leading, chuyển đổi `Edit`/`Move`/`preview_clean`, dịch chuyển `dx`/`dy`, validate lỗi `InvalidParams`, và i18n `En`+`Vi` không thiếu khóa.
  - Pass `cargo xtask ci` và commit riêng Phase 1.

---

### Phase 2 — Shared View-Models & Widgets (`L1` `engine-ui`, `L4` `ui-kit`, `L5` `ui-iced-kit`)
- **Files**: `crates/engine-ui/src/lib.rs` (nếu cần `IconId`), `crates/ui-kit/src/icons.rs`, `crates/ui-kit/src/inline_text_overlay.rs`, `crates/ui-iced-kit/src/image_stage.rs`, `crates/ui-iced-kit/src/inline_text.rs`, `crates/ui-iced-kit/src/lib.rs`.
- **Công việc**:
  1. Mở rộng `InlineTextOverlaySpec` (`L4` `ui-kit`):
     - Bổ sung `bounds_doc: [f64; 4]`, `caret_doc: [f64; 4]`, `selection_rects_doc: Vec<[f64; 4]>`, `mode: InlineTextMode`, `preview_clean: bool`, `caret_visible: bool`, `drag_offset_doc: [f64; 2]`.
  2. Nâng cấp `StageOverlay` (`L5` `ui-iced-kit/src/image_stage.rs`):
     - Thêm hàm `draw_inline_text_overlay()`: vẽ bounding box nét đứt tương phản kép, handle/viền kéo di chuyển, selection highlight, và caret sắc nét — tôn trọng đầy đủ zoom, pan, view rotation và horizontal mirror.
     - Khi `preview_clean == true`, bỏ qua toàn bộ nét vẽ chrome để hiển thị canvas hoàn toàn sạch.
  3. Thay thế `inline_text_editor_card` bằng 2 thành phần chuyên biệt trong `crates/ui-iced-kit/src/inline_text.rs`:
     - `inline_text_ime_sink(...)`: widget `text_editor` trong suốt (`alpha = 0`), nhận `widget::Id` cố định để auto-focus, ghim tại vị trí caret trên màn hình để IME bản địa hoạt động mượt mà mà không che canvas.
     - `full_text_editor_dialog(...)`: modal/floating dialog soạn thảo văn bản đầy đủ (Pattern C/B, `dim_backdrop = !live_preview`, multi-line `text_editor` + typography controls + `Live Preview` toggle + `Cancel`/`Apply`), dùng 100% component chuẩn từ `ui-iced-kit` (`kit`, `scrubber`, `pick_list`, `Toggle`).
- **DoD**:
  - Unit test trong `ui-kit` & `ui-iced-kit` cho projection/bounds/overlay state và layout dialog ở kích thước chuẩn + `640×420`.
  - Pass `cargo xtask ci` và commit riêng Phase 2.

---

### Phase 3 — Direct Canvas Interaction, Move Mode & Hot-Path (`L6` `ui-iced-painter`)
- **Files**: `crates/ui-iced-painter/src/lib.rs`, `input.rs`, `shortcuts.rs`, `snapshot.rs`, `dialog_handlers.rs`, `components/workspace.rs`, `gpu_cache.rs`.
- **Công việc**:
  1. **Auto-focus & Blinking Caret**:
     - Tự động gọi `widget::operation::focus(INLINE_TEXT_SINK_ID)` ngay khi `painter.text.inline.begin` chạy hoặc khi chuyển `Move -> Edit` / đóng Full Editor quay lại canvas.
     - Cập nhật blink timer nhẹ cho caret (tắt blink khi đang gõ hoặc khi ở chế độ `Move` / `Preview`).
  2. **Hot-Path gõ phím (`AGENTS.md` §5)**:
     - Tách đường dẫn `exec_inline_text_hot()` khỏi `refresh_snapshot()`: khi gõ phím (`InlineTextAction`), chỉ cập nhật `TextLayerData` + dirty tiles + GPU tile cache + `InlineTextOverlaySpec` (caret/bounds/selection), **không** rebuild `MenuBar`, `Sidebar`, layer thumbnails hay histogram.
  3. **Tương tác chuột & Move Mode trên Canvas (`input.rs`)**:
     - `Edit` mode:
       - Click bên trong khung chữ → hit-test `(line, col)` và di chuyển caret tương ứng; kéo bên trong → bôi đen text.
       - Kéo ở viền khung chữ hoặc `Ctrl+Drag` (hoặc kéo khi ở `Move` mode) → **GPU-first interactive drag** (dịch chuyển bằng GPU quad offset / `move_quads` ở 60+ FPS, không raster lại glyph mỗi frame; chỉ cập nhật `origin` + rebuild cache 1 lần khi thả chuột).
       - Click đơn ra ngoài khung chữ (không kéo) → commit phiên hiện tại sạch sẽ.
     - `Move` mode:
       - Con trỏ đổi sang `Grab`/`Grabbing`; kéo bất kỳ đâu để di chuyển text; phím mũi tên dịch `1 px`, `Shift+Arrow` dịch `10 px`; `Enter` hoặc double-click vào chữ quay lại `Edit`.
     - Đảm bảo tương thích cả 3 chế độ `CanvasControlScheme` (`Photoshop` | `Krita` | `Hybrid`) cho thao tác `Space+Drag` pan, scroll zoom/pan, và `Esc`/`Ctrl+Enter`.
- **DoD**:
  - Unit test trong `ui-iced-painter` cho input state machine (`Edit` vs `Move`, drag threshold, arrow nudge, `Esc`/`Ctrl+Enter`, 3-mode `CanvasControlScheme`).
  - Pass `cargo xtask ci` và commit riêng Phase 3.

---

### Phase 4 — Options Toolbar & Full Text Editor Wiring (`L6` `ui-iced-painter`)
- **Files**: `crates/ui-iced-painter/src/options_snapshot.rs`, `studio_handlers.rs`, `dialog_handlers.rs`, `menus.rs`, `components/workspace.rs`.
- **Công việc**:
  1. Nâng cấp `build_type_options()` (`options_snapshot.rs`) & Async Font Task (`lib.rs`):
     - Thay `OptionControlSpec::Label` font tĩnh bằng `pick_list` chọn Font Family.
     - Khi chuyển sang công cụ `Type`, gọi `inline.begin`, hoặc mở Full Text Editor mà `system_loaded == false`: kích hoạt `iced::Task::perform` chờ background thread `photon-font-scan` và bắn `PainterMsg::SystemFontsLoaded` → cập nhật `LazyFontCatalog` + refresh `pick_list` (và re-rasterize text layer hiện tại nếu cần) mà **không block UI 1 ms nào**.
     - Thêm cụm chế độ `[Edit | Move]` (`Segmented` hoặc icon toggle), nút `[👁 Preview]` (`Ghost` icon toggle), nút `[✎ Full Editor]` (`Ghost` icon button).
     - Chuyển `To Path` và `Rasterize` sang dạng icon gọn theo đúng Button Taxonomy (không để nút `Action` chữ to trên Options Toolbar).
     - Giữ `Commit` / `Cancel` ở góc phải ngoài cùng (Tier 6).
  2. Kết nối **Full Text Editor Dialog**:
     - Bấm nút `[✎ Full Editor]` (hoặc menu `Layer / Type`) mở `full_text_editor_dialog`:
       - Nếu đang có phiên `inline_text`: sửa chung draft hiện tại; bật `Live Preview` cập nhật canvas theo thời gian thực; bấm `OK`/`Apply` giữ thay đổi (hoặc commit gọn), bấm `Cancel` khôi phục trạng thái trước khi mở dialog.
       - Nếu chưa có phiên `inline_text`: tự mở phiên trên layer Text đang chọn (hoặc tạo layer Text mới tại tâm viewport nếu chưa chọn Text layer).
     - Đảm bảo khóa phím tắt canvas khi dialog đang mở và `opaque` backdrop khi `Live Preview` tắt.
- **DoD**:
  - Unit test kiểm tra Options Toolbar của `Type` (Button Taxonomy, không có `Action` thô, đầy đủ i18n `En`+`Vi`).
  - Pass `cargo xtask ci` và commit riêng Phase 4.

---

### Phase 5 — Kiểm thử toàn diện & Visual QA (`En`/`Vi`, `Dark`/`Light`, `640×420`)
- **Công việc**:
  1. Chạy kiểm thử tự động toàn workspace (`cargo xtask ci`).
  2. Kiểm tra trực quan bằng `photon-painter-cli --attach` + `screenshot` trên cả `En` và `Vi`, `Dark` và `Light`, cửa sổ thường và `640×420`:
     - Gõ trực tiếp lên canvas (không có popup che chữ, thấy rõ caret + khung nét đứt + gõ tiếng Việt/đa dòng).
     - Bật/tắt chế độ `Preview` (canvas sạch hoàn toàn không còn chrome).
     - Chuyển chế độ `Move` (kéo di chuyển mượt, không giật, phím mũi tên hoạt động, không mất nội dung đang gõ).
     - Mở **Full Text Editor** bằng nút trên toolbar (kiểm tra `Live Preview`, chọn font/size/align/color/X/Y, `Cancel` rollback, `OK` commit 1 bước Undo duy nhất, không tràn/cắt nhãn ở `640×420` tiếng Việt).
  3. Cập nhật ngắn gọn `docs/features.md` / `docs/shortcuts.md` nếu có phím tắt mới, và chuyển kế hoạch vào `docs/plans/archive/` sau khi hoàn tất toàn bộ.
- **DoD**:
  - 100% ảnh chụp QA đạt chuẩn §2.5 `UI_GUIDELINES.md`.
  - `cargo xtask ci` xanh hoàn toàn, commit sạch và archive plan.
