# Roadmap Plan: UI Sync, Vector, Live Transform, Layer Blend (`fx`) & Preview Engine

- **Ngày lập**: 2026-12-06
- **Trạng thái**: Kế hoạch hoạt động (Active)
- **Kiến trúc bắt buộc**: [ARCHITECTURE.md](../ARCHITECTURE.md) (3-Tier: `protocol`/`core` → `ui-components` → `gui`) & [UI_GUIDELINES.md](../UI_GUIDELINES.md)
- **Các plan đã hoàn thành & lưu trữ**: xem tại [docs/plans/archive/](archive/)
  - [master-roadmap-and-tech-debt.md](archive/master-roadmap-and-tech-debt.md) (Đợt 0–4 ✅)
  - [canvas-large-image-performance.md](archive/canvas-large-image-performance.md) (Phase 1–3 ✅)
  - [layer-multi-select-merge-flatten-rasterize.md](archive/layer-multi-select-merge-flatten-rasterize.md) (✅)
  - [vector-layer-group-and-duplicate-layer.md](archive/vector-layer-group-and-duplicate-layer.md) (Wave 8 ✅)

---

## Đã hoàn thành trong phiên hiện tại (2026-12-06)

- [x] **Sửa lỗi Transform (Free Transform / Skew / Distort / Perspective / Warp)**:
  - Hit-test theo `pointer.press_origin()` thay vì vị trí con trỏ sau drag-threshold, tăng bán kính hit lên `12px`, áp dụng ngay trên khung hình đầu của drag, chặn guide cướp thao tác khi đang Transform (`crates/gui/src/app.rs`, `crates/gui/src/size_dialogs.rs`).
  - Hỗ trợ `Rotate` (kèm snap 15° khi giữ `Shift`) và chiếu vector kéo theo hướng cạnh thực tế cho Skew / Perspective ở mọi góc xoay; con trỏ resize tự xoay theo hướng handle.
  - Sửa `Transform2D::corners` không đảo thứ tự góc khi `Flip H/V` (tránh kéo ngược hướng & double-flip khi chuyển sang Skew/Warp) (`crates/core/src/engine/transform.rs`).
  - Bổ sung nút **Free Transform (1)** trên thanh công cụ Transform; `X`/`Y`/`Angle`/`Alt+R`/phím mũi tên cập nhật trực tiếp `custom_quad` & `warp_grid`.
- [x] **Sửa lỗi tràn width tab Swatches**:
  - Thay `egui::Grid::new("swatch_grid")` (mặc định ép `min_col_width = 40px`) bằng các hàng `ui.horizontal` theo `chunks(cols)` khớp `ui.available_width()` (`crates/gui/src/app.rs`).

---

## Gói 0 (P0/P1) — Chuẩn hóa Giao diện Icon-First, Shortcut Registry & Canvas State Machine

### Mục tiêu
Đồng bộ toàn bộ giao diện gọn gàng (icon-first, ít chú thích tĩnh, 100% i18n EN/VI), loại bỏ xung đột phím tắt, xung đột thao tác và xung đột con trỏ chuột trên canvas.

### Hạng mục
- [ ] **Shortcut Registry tập trung (Single Source of Truth)**:
  - Tạo bảng ánh xạ `ShortcutAction` dùng chung cho 4 nơi: handler phím tắt (`crates/gui/src/app.rs`), nhãn Menu Bar, Tooltip nút, và hộp thoại `Keyboard Shortcuts (F1)`.
  - Hỗ trợ 2 bộ preset phím tắt chọn trong Preferences: **Photoshop** (mặc định nhất quán: `M` = Marquee, `Ctrl+[/]` = Layer order, `Ctrl+Shift+E` = Merge Visible) và **Krita** (`M` = Mirror View, `1..6` = View Zoom/Rotate).
  - Gỡ các xung đột hiện hữu: `M` (Mirror View vs Marquee), `Esc` (không tự reset xoay canvas khi không ở chế độ xoay), `1..6` (Transform vs View), `Ctrl+[/]`, `Ctrl+Shift+E` vs `Ctrl+Alt+E`, và quy hoạch trước `Ctrl+D` (Deselect) vs `Ctrl+Shift+T` / `Ctrl+Alt+D` (Transform Again).
  - Thêm unit test kiểm tra trùng phím tắt tự động theo từng ngữ cảnh.
- [ ] **Đồng bộ Giao diện Icon-First & 100% i18n EN/VI**:
  - Gom Design Tokens kích thước/khoảng cách chuẩn vào `crates/ui-components/src/theme.rs` (`ICON_BTN_SIZE`, `TOOLBAR_GAP`, `SECTION_PAD`).
  - Rà soát và chuyển toàn bộ 40+ tooltip/nhãn hard-code tiếng Anh trên Options Bar (`crates/gui/src/app.rs`) sang `Strings` (`crates/ui-components/src/i18n.rs`) theo định dạng thống nhất `Tên lệnh (Phím tắt)`.
  - Rút gọn Options Bar (Transform, Crop, Selection, Gradient, Zoom/Hand) theo chuẩn **icon-first** để không tràn ngang ở màn hình `1280px–1366px`; đưa toàn bộ hướng dẫn phím modifier vào `.on_hover_text(...)`.
- [ ] **Canvas State Machine (`CanvasModalSession`) & Ưu tiên Input/Cursor duy nhất**:
  - Gom các phiên tương tác độc quyền trên canvas (`FreeTransform`, `SelectionTransform`, `Crop`, `PenDraft`, `TextEdit`, `ColorRange`, `GuideDrag`, `FloatingSelection`) vào state machine thống nhất kèm 1 hàm `settle_active_session(Commit | Cancel)` khi đổi tool, đổi layer, đổi tab, Save, Undo/Redo hoặc mở dialog.
  - Tính ra 1 `Option<CursorIcon>` duy nhất mỗi frame theo thứ tự ưu tiên cố định (`NavChord` → `ActiveModal` → `ActiveTool` → `GuideHover`) để chấm dứt tình trạng nhấp nháy/đè con trỏ.
  - Kiểm soát chặt `ctx.egui_wants_keyboard_input()` cho `Space` và phím đơn, đảm bảo thả chuột/phím ngoài viewport luôn giải phóng sạch drag state.

---

## Gói 1 (P1) — Live Rotate & Pivot tự do trong Transform ✅

### Mục tiêu
Nâng cấp trải nghiệm xoay trực tiếp (Live Rotate) cho cả **Free Transform** (`FloatingTransformSession`) và **Vector SelectShape**.

### Hạng mục
- [x] **Vẽ tay cầm xoay trực quan (Rotation Handle)** trong `paint_transform_overlay_ex` (`crates/ui-components/src/size_ui.rs`) khớp với `rot_knob` (22px phía trên trung điểm cạnh trên).
- [x] **Live Angle HUD & Tia dẫn hướng**: khi đang xoay, hiển thị góc hiện tại (`±deg°`) cạnh con trỏ và tia dẫn hướng từ tâm xoay ra vị trí chuột (kèm vạch snap `15° / 45° / 90°` khi giữ `Shift`).
- [x] **Kéo Tâm Xoay (Pivot / Reference Point) tự do**:
  - Cho phép kéo biểu tượng chữ thập tâm xoay sang góc, cạnh hoặc vị trí bất kỳ (double-click hoặc `Alt+Click` để đưa về giữa; giữ `Shift` để hít vào 9 điểm neo).
  - Thêm bộ chọn nhanh **9 điểm neo 3×3** (`compact_anchor_3x3`) trên thanh công cụ Transform.
- [x] **Oriented Bounding Box (OBB) cho Vector**: lưu `angle_rad` trên `VectorShapeItem` (`oriented_bounds`, `combined_vector_obb`, `scale_vector_item_oriented`) để khung chọn của `SelectShape` giữ nguyên góc xoay sau khi thả chuột thay vì reset về AABB.

---

## Gói 2 (P1) — Parametric Live Shapes & Nút Bo Góc (chỉ hiện ở Direct Selection) ✅

### Mục tiêu
Cho phép chỉnh bo góc trực tiếp và giữ thông số parametric không phá hủy cho Shape Tool; nút bo góc **chỉ hiển thị khi đang ở `PathSelectMode::DirectSelection`**.

### Hạng mục
- [x] **Tier 1 (`crates/core/src/engine/vector.rs`)**:
  - Thêm `#[serde(default, skip_serializing_if = "Option::is_none")] pub live_shape: Option<LiveShapeParams>` vào `VectorShapeItem`:
    - `Rect { center, half_size, angle_rad, radii: [f32; 4] }` (bo 4 góc độc lập `[TL, TR, BR, BL]`).
    - `Polygon { center, rx, ry, angle_rad, sides, corner_radius }`.
    - `Star { center, rx, ry, angle_rad, points, inner_ratio, corner_radius }`.
    - `Ellipse { center, rx, ry, angle_rad }`.
  - Viết `rebuild_nodes_from_live_shape()` sinh lại `Vec<BezierNode>` theo chuẩn `KAPPA`.
  - Tự động hạ `live_shape = None` khi người dùng chỉnh trực tiếp Anchor/Handle Bézier tự do.
- [x] **Shape Tool**: hỗ trợ phím `↑`/`↓` chỉnh bán kính bo góc (hoặc số cạnh Polygon/Star) ngay khi đang kéo vẽ.
- [x] **Tier 3 (`crates/gui/src/drawing_tools.rs`, `crates/gui/src/app.rs`) — Live Corner Widgets trong `DirectSelection`**:
  - Chỉ vẽ & hit-test khi `select_shape_tool.mode == PathSelectMode::DirectSelection`.
  - Đặt nút bên trong góc theo đường phân giác ở khoảng cách `max(14px_screen, current_radius)`.
  - Thêm `DirectSelectHoverTarget::CornerWidget(item_id, corner_idx)` và `DirectSelectDragMode::CornerRadius` (ưu tiên hit: `Handle` → `Anchor` → `CornerWidget` → `Segment`).
  - Kéo thường = bo đều tất cả các góc; giữ `Alt` + kéo = bo riêng 1 góc; double-click = reset `0` / toggle bán kính gần nhất; hiển thị nhãn `R: …px`; gom thành 1 bước Undo khi nhả chuột.

---

## Gói 3 (P1) — Hộp thoại `Transform Each & Clone`

### Mục tiêu
Kết hợp sức mạnh **CorelDRAW Transformations (`Copies = N` lũy tiến)** và **Illustrator Transform Each (tâm riêng từng đối tượng + Random + `Ctrl+D` Repeat)**.

### Hạng mục
- [ ] **Tier 1 (`crates/core/src/engine/transform_each.rs`)**:
  - `TransformEachParams`: `scale_x_pct`, `scale_y_pct`, `aspect_lock`, `move_x`, `move_y`, `angle_deg`, `skew_x_deg`, `skew_y_deg`, `reflect_x`, `reflect_y`, `anchor: (f32, f32)`, `per_object_origin: bool`, `copies: u32` (`0..=100`), `random: bool`, `random_seed: u64`, `scale_stroke: bool`.
  - `apply_transform_each_vector(...)`: sinh `N` bản sao lũy tiến `T^1..T^N` (PRNG tất định từ `seed ^ item_id ^ copy_idx` khi bật `Random`).
  - Mở rộng hỗ trợ nhân bản / stamp cho Raster Layer & Selection.
- [ ] **Tier 2 (`crates/ui-components/src/transform_each_ui.rs`)**:
  - `TransformEachDialogState` + `TransformEachOutcome { PreviewChanged, Apply, CopyOnce, Cancel }`.
  - Bố cục Form chuẩn `UI_GUIDELINES.md`: `sharp_modal_dialog`, `sharp_titled_section`, `sharp_scrubber`, tái sử dụng lưới chọn neo 3×3 (`AnchorGrid3x3`), footer `Live Preview` / `Reset` / `Copy (+1)` / `Cancel` / `Apply`.
- [ ] **Tier 3 (`crates/gui/src/app.rs`)**:
  - Nối menu `Edit / Object → Transform Each…` (`Alt+Shift+Ctrl+D`) + nút trên thanh `SelectShape` / `Move`.
  - Live Preview không tạo rác Undo; bấm `Apply` ghi đúng 1 `HistoryTransaction`.
  - Lưu `last_transform_each` cho lệnh **Transform Again / Power Duplicate**.

---

## Gói 4 (P2) — Hộp thoại Layer Blending Options & Layer Style (`fx`)

### Mục tiêu
Bổ sung hộp thoại chỉnh hòa trộn nâng cao và hiệu ứng layer không phá hủy chuẩn Studio 2-Column (giống `BrushStyleDialog`).

### Hạng mục
- [ ] **Giai đoạn 4A — Blending Options + 4 hiệu ứng `fx` cốt lõi**:
  - Tier 1 (`crates/protocol`, `crates/core/src/engine/layer_effects.rs`):
    - Thêm `LayerStyleConfig` (`#[serde(default, skip_serializing_if = "Option::is_none")]`) trên `LayerItem`.
    - Mở rộng `BlendMode` (`ColorBurn`, `LinearBurn`, `ColorDodge`, `LinearDodge`, `HardLight`, `Exclusion`, `Hue`, `Saturation`, `Color`, `Luminosity`).
    - Tách rõ `fill_pct` (áp cho pixel nội dung) và `opacity_pct` (áp cho tổng layer + `fx`).
    - Hỗ trợ lọc kênh **`R`/`G`/`B`** và **Blend If (This Layer / Underlying Layer)** có dải chuyển mềm (split slider).
    - 4 hiệu ứng `fx` đầu tiên: **Drop Shadow**, **Outer Glow**, **Stroke** (`Outside`/`Inside`/`Center`), **Color Overlay**.
    - Cache bitmap `fx` theo `(layer_id, pixel_revision, style_hash)`.
  - Tier 2 (`crates/ui-components`): Studio 2-Column dialog (cột trái `176px` danh sách mục có `sharp_checkbox`, cột phải scrollable form + thanh trượt đôi **Blend If** hỗ trợ `Alt+Drag` tách nút).
  - Tier 3 (`crates/gui`): Badge `fx` trên Layers Panel, menu chuột phải *Blending Options…*, Live Preview + 1 bước Undo, lưu/mở nguyên vẹn trong `.ora`.
- [ ] **Giai đoạn 4B — Hiệu ứng mở rộng**:
  - **Inner Shadow**, **Inner Glow**, **Gradient Overlay**, **Bevel & Emboss**, và lưu/tải preset Layer Style.

---

## Gói 5 (P2/P3) — Nâng cấp Vector lõi, Stroke Path & Nợ kỹ thuật nhỏ

### Lỗi nhỏ & Nợ kỹ thuật phát hiện trong phiên
- [ ] **Sửa lỗi rò rỉ style ở `Stroke Path (Line)`** (`crates/gui/src/app.rs`): reset `bp.style = BrushStyleConfig::default()`, `bp.custom_tip = None`, `bp.art_ribbon = None` khi `use_current_brush == false`.
- [ ] **Flatten thích ứng cho `stroke_vector_paths_onto_rgba`** (`crates/core/src/engine/path_ops.rs`): chia đoạn theo độ cong (`flatness <= 0.5px`) thay vì cố định 16 đoạn/segment.
- [ ] **Lưu trạng thái `brush_style` hiện tại giữa các phiên mở app** + dùng atomic write cho `brush_presets.json` (`crates/gui/src/brush_bridge.rs`, `crates/gui/src/app.rs`).

### Cơ chế Vector nâng cao
- [ ] **Compound Paths (`subpaths`) + Fill Rule (`NonZero` / `EvenOdd`)** để hỗ trợ hình/chữ có lỗ rỗng thật sự.
- [ ] **Thuộc tính Stroke vector đầy đủ**: `Line Cap` (`Butt`/`Round`/`Square`), `Line Join` (`Miter`/`Round`/`Bevel`), `Stroke Align` (`Center`/`Inside`/`Outside`), `Dash Pattern`, `Arrowheads`.
- [ ] **Chế độ Handle Bézier (`NodeKind`: `Corner` / `Smooth` / `Symmetric`)** + kéo uốn cong trực tiếp đoạn (`Direct Curve Drag`) trong `DirectSelection`.
- [ ] **Gradient Fill / Gradient Stroke** trực tiếp trên `VectorShapeItem`.
- [ ] **Expand Stroke (Outline Stroke)**, **Offset Path**, **Join / Cut Path (Scissors)**.
- [ ] **Vector Group & Isolation Mode**, **Smart Snapping cho Vector**, **Import SVG thành Vector chỉnh sửa được**, và **Text on Path**.
- [ ] **Stroke Path Dialog** (`Simulate Pressure`, chọn công cụ `Brush`/`Eraser`/`Blur`/`Dodge`, Live Preview) & **Non-destructive Vector Brush** (`brush_stroke: Option<BrushPresetRef>`).

---

## Gói 6 (P1/P2) — Tối ưu Live Preview & Compositor Engine

### Mục tiêu
Giữ **60fps+ ổn định** trên ảnh 2K–4K khi kéo Vector, kéo slider Filter/Layer Style, vẽ trên file nhiều layer có Blend Mode/Group/Mask, và không để tác vụ nặng làm đơ UI thread.

### Hạng mục
- [ ] **Vector Live Edit tăng tốc (Backdrop Cache + Partial Texture Upload)**:
  - Khi bắt đầu kéo `SelectShape` / `DirectSelection` / `CornerWidget`, render 1 lần các shape *không bị chọn* vào `backdrop`; trong lúc kéo chỉ phục hồi `prev_dirty_rect`, rasterize lại **đúng** shape đang sửa (có thể hạ AA `4×4` → `1×1`/`2×2` lúc kéo rồi render `4×4` khi nhả chuột) và đẩy GPU bằng `update_layer_texture_partial` thay vì `reupload_layer_texture_full`.
  - Cache bitmap từng `VectorShapeItem` theo `(item.id, geometry_hash)` để tránh rasterize lại các shape không đổi.
- [ ] **Đa luồng CPU với `rayon` ở Tier 1 (`crates/core`)**:
  - Song song hóa theo hàng/tile (`par_chunks_mut`, giữ 100% deterministic) cho `composite_with_layer_effects`, các filter nặng (`Gaussian / Box / Motion / Surface Blur`, `Unsharp Mask`, `High Pass`, `Color Balance`, `Levels`, `Curves`, `HSL`), và `FloatingTransformSession` (Affine / Homography / 4×4 Warp).
- [ ] **Dirty-Rect Incremental Compositing & 3-Layer Split Cache**:
  - Thêm `composite_with_layer_effects_in_rect(..., dirty_rect)` + `tex.set_partial(...)` cho `doc_display_composite_texture` khi tài liệu có Blend Mode / Group / Mask / `fx`.
  - Cache tách 3 lớp (`below_cache` + `active_layer` + `above_cache`) khi vẽ hoặc live-edit 1 layer trên tài liệu nhiều layer (30–50+ layer).
- [ ] **Filter & Layer Style (`fx`) Live Preview không đơ UI**:
  - **Viewport-ROI / Proxy Preview** khi đang kéo slider filter nặng hoặc `fx`, tự render full-res khi thả chuột.
  - **Async Background Preview Worker (Latest-Wins)** dùng `AtomicU64` generation token: hủy kết quả job cũ nếu người dùng tiếp tục kéo slider, giữ UI thread luôn phản hồi mượt.

---

## Thứ tự triển khai khuyến nghị

| Thứ tự | Gói | Trọng tâm |
|---|---|---|
| **1** | **Gói 0** | Shortcut Registry (Photoshop/Krita preset), Icon-First + 100% i18n, `CanvasModalSession` & Cursor thống nhất |
| **2** | **Gói 1 + Gói 2** | Live Rotate + kéo Pivot + OBB Vector, `LiveShapeParams` & Live Corner Widgets (chỉ hiện trong `DirectSelection`) |
| **3** | **Gói 6 (Đợt A)** | Vector Backdrop/Partial Preview + `rayon` song song cho Compositor/Filter/Transform |
| **4** | **Gói 3** | Hộp thoại `Transform Each & Clone` (`Copies = N` + `Per-Object` + `Random` + `Live Preview`) |
| **5** | **Gói 4 + Gói 6 (Đợt B)** | Hộp thoại Layer Blending Options & Layer Style (`fx`, `Blend If`) + Dirty-Rect Compositing & Async Preview Worker |
| **6** | **Gói 5** | Nâng cấp Vector lõi (Compound Path, Stroke Cap/Join/Align/Dash, Direct Curve Drag, Vector Gradient, Import SVG) & nợ kỹ thuật nhỏ |

---

## Kiểm tra bắt buộc trước khi hoàn thành mỗi gói

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```
