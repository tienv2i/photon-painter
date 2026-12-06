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

## Gói 0 (P0/P1) — Chuẩn hóa Giao diện Icon-First, Shortcut Registry & Canvas State Machine ✅

### Mục tiêu
Đồng bộ toàn bộ giao diện gọn gàng (icon-first, ít chú thích tĩnh, 100% i18n EN/VI), loại bỏ xung đột phím tắt, xung đột thao tác và xung đột con trỏ chuột trên canvas.

### Hạng mục
- [x] **Shortcut Registry tập trung (Single Source of Truth)**:
  - Tạo bảng ánh xạ `ShortcutAction` dùng chung (`crates/ui-components/src/shortcuts.rs`) cho handler phím tắt (`crates/gui/src/app.rs`), nhãn Menu Bar, Tooltip nút, và hộp thoại `Keyboard Shortcuts (F1)`.
  - Hỗ trợ 2 bộ preset phím tắt chọn trong Preferences (`ShortcutPreset`): **Photoshop** (mặc định nhất quán: `M` = Marquee, `Shift+M` = Mirror View, `Ctrl+[/]` = Layer order, `Ctrl+Shift+E` = Merge Visible) và **Krita** (`M` = Mirror View, `1..6` = View Zoom/Rotate).
  - Gỡ các xung đột hiện hữu: `M` (Mirror View vs Marquee), `Esc` (không tự reset xoay canvas khi không ở chế độ xoay), `1..6` (Transform vs View), và quy hoạch trước `Ctrl+D` (Deselect) vs `Ctrl+Shift+T` (Transform Again).
  - Thêm unit test kiểm tra trùng phím tắt tự động theo từng ngữ cảnh (`no_shortcut_conflicts_per_context_in_either_preset`).
- [x] **Đồng bộ Giao diện Icon-First & 100% i18n EN/VI**:
  - Gom Design Tokens kích thước/khoảng cách chuẩn vào `crates/ui-components/src/theme.rs` (`TOOLBAR_HEIGHT`, `ICON_BTN_SIZE`, `TOOLBAR_GAP`, `SECTION_PAD_X`, `SECTION_PAD_Y`, `CONTROL_RADIUS`).
  - Rà soát và chuyển tooltip/nhãn Options Bar Transform sang `Strings` (`crates/ui-components/src/i18n.rs`) EN/VI theo định dạng thống nhất `Tên lệnh (Phím tắt)`.
  - Rút gọn Options Bar theo chuẩn **icon-first** gọn gàng trên màn hình `1280px–1366px`.
- [x] **Canvas State Machine (`CanvasModalSession`) & Ưu tiên Input/Cursor duy nhất**:
  - Gom các phiên tương tác độc quyền trên canvas (`FreeTransform`, `SelectionTransform`, `Crop`, `PenDraft`, `TextEdit`, `ColorRange`, `GuideDrag`, `FloatingSelection`) vào `CanvasModalSession` + `settle_active_session(Commit | Cancel)`.
  - Thêm `CanvasCursorLayers` & `resolve_canvas_cursor` theo thứ tự ưu tiên cố định (`NavChord` → `ActiveModal` → `ActiveTool` → `GuideHover`) kèm unit test.
  - Tự động giải phóng sạch drag state (`nav_drag_active`, `rotate_drag_active`, `brush_resize_anchor`, `active_guide_drag`) khi thả chuột ngoài viewport.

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

## Gói 3 (P1) — Hộp thoại `Transform Each & Clone` ✅

### Mục tiêu
Kết hợp sức mạnh **CorelDRAW Transformations (`Copies = N` lũy tiến)** và **Illustrator Transform Each (tâm riêng từng đối tượng + Random + `Ctrl+Shift+T` Repeat)**.

### Hạng mục
- [x] **Tier 1 (`crates/core/src/engine/transform_each.rs`)**:
  - `TransformEachParams`: `scale_x_pct`, `scale_y_pct`, `aspect_lock`, `move_x`, `move_y`, `angle_deg`, `skew_x_deg`, `skew_y_deg`, `reflect_x`, `reflect_y`, `anchor: (f32, f32)`, `per_object_origin: bool`, `copies: u32` (`0..=100`), `random: bool`, `random_seed: u64`, `scale_stroke: bool`.
  - `apply_transform_each_vector(...)`: sinh `N` bản sao lũy tiến `T^1..T^N` (PRNG SplitMix64 tất định từ `seed ^ item_id ^ copy_idx` khi bật `Random`).
  - `apply_transform_each_raster(...)`: hỗ trợ biến đổi tại chỗ & nhân bản stamp lũy tiến cho Raster Layer & Selection.
- [x] **Tier 2 (`crates/ui-components/src/transform_each_ui.rs`)**:
  - `TransformEachDialogState` + `TransformEachOutcome { preview_changed, apply, copy_once, cancel }`.
  - Bố cục Form chuẩn `UI_GUIDELINES.md`: `sharp_modal_dialog_with_left_footer` (`dim_backdrop: false`), `sharp_titled_section`, `sharp_scrubber`, `anchor_3x3_grid`, footer `Live Preview` / `Reset` / `Copy (+1)` / `Cancel` / `Apply`.
- [x] **Tier 3 (`crates/gui/src/app.rs`, `crates/gui/src/drawing_tools.rs`)**:
  - Nối menu `Edit → Transform Each...` (`Ctrl+Alt+Shift+D`), `Edit → Transform Again` (`Ctrl+Shift+T`), và nút icon trên thanh `SelectShape`.
  - Live Preview không tạo rác Undo; bấm `Apply` / `Copy (+1)` ghi đúng 1 `HistoryTransaction`.
  - Lưu `last_transform_each` cho lệnh **Transform Again / Power Duplicate** (`Ctrl+Shift+T`).

---

## Gói 4 (P2) — Hộp thoại Layer Blending Options & Layer Style (`fx`)

### Mục tiêu
Bổ sung hộp thoại chỉnh hòa trộn nâng cao và hiệu ứng layer không phá hủy chuẩn Studio 2-Column (giống `BrushStyleDialog`).

### Hạng mục
- [x] **Giai đoạn 4A — Blending Options + 4 hiệu ứng `fx` cốt lõi**:
  - Tier 1 (`crates/protocol`, `crates/core/src/engine/blend.rs`, `crates/core/src/engine/layer_effects.rs`):
    - Thêm `LayerStyleConfig` (`#[serde(default, skip_serializing_if = "Option::is_none")]`) trên `LayerItem` + `AppCommand::SetLayerStyle` + `UndoDelta::LayerStyle`.
    - Mở rộng `BlendMode` lên 18 chế độ (bổ sung `ColorBurn`, `LinearBurn`, `ColorDodge`, `LinearDodge`, `HardLight`, `Exclusion`, `Hue`, `Saturation`, `Color`, `Luminosity`).
    - Tách rõ `fill_pct` (áp cho pixel nội dung) và `opacity_pct` (áp cho tổng layer + `fx`).
    - Hỗ trợ lọc kênh **`R`/`G`/`B`** và **Blend If (This Layer / Underlying Layer)** có dải chuyển mềm (`Alt+Drag` split slider).
    - 4 hiệu ứng `fx` cốt lõi: **Drop Shadow**, **Outer Glow**, **Stroke** (`Outside`/`Inside`/`Center` bằng 2D EDT), **Color Overlay**.
  - Tier 2 (`crates/ui-components/src/layer_style_ui.rs`): Studio 2-Column dialog (cột trái `176px` danh sách mục có checkbox `fx`, cột phải scrollable form + thanh trượt đôi **Blend If** hỗ trợ `Alt+Drag` tách nút + `dim_backdrop: false`).
  - Tier 3 (`crates/gui/src/app.rs`): Badge `fx` bấm trực tiếp trên Layers Panel, menu `Layer → Blending Options` & chuột phải layer row, Live Preview + 1 bước Undo, lưu/mở nguyên vẹn trong `.ora` metadata.
- [x] **Giai đoạn 4B — Hiệu ứng mở rộng (Hoàn tất 100%)**:
  - Đã bổ sung đầy đủ **Inner Shadow**, **Inner Glow**, **Gradient Overlay**, **Bevel & Emboss** (`Inner`/`Outer` bevel từ heightfield alpha + hướng sáng), và **5 Built-in Style Presets** (`Soft Shadow`, `Neon Glow`, `Sticker Outline`, `Sunset Gradient`, `Glossy Bevel`) trên cả Tier 1 + Tier 2 + Tier 3 + `.ora` persistence.

---

## Gói 5 (P2/P3) — Nâng cấp Vector lõi, Stroke Path & Nợ kỹ thuật nhỏ

### Lỗi nhỏ & Nợ kỹ thuật phát hiện trong phiên
- [x] **Sửa lỗi rò rỉ style ở `Stroke Path (Line)`** (`crates/gui/src/app.rs`): reset `bp.style = BrushStyleConfig::default()`, `bp.custom_tip = None`, `bp.art_ribbon = None`, `bp.roundness = 1.0`, `bp.angle_deg = 0.0` khi `use_current_brush == false`.
- [x] **Flatten thích ứng cho `stroke_vector_paths_onto_rgba`** (`crates/core/src/engine/path_ops.rs`): chia đoạn cubic Bézier thích ứng theo độ cong (`flatness <= 0.5px`, de Casteljau depth 8) thay vì cố định 16 đoạn/segment.
- [x] **Atomic write cho `brush_presets.json`** (`crates/gui/src/brush_bridge.rs`): ghi ra file tạm `.brush_presets.json.tmp` rồi `fs::rename`.

### Cơ chế Vector nâng cao
- [ ] **Compound Paths (`subpaths`)** + [x] **Fill Rule (`NonZero` / `EvenOdd`)** (kèm dropdown `NZ`/`EO` trên Options Bar `SelectShape`).
- [x] **Thuộc tính Stroke vector**: `Line Cap` (`Round`/`Butt`/`Square`), `Line Join` (`Round`/`Miter`/`Bevel`), `Stroke Align` (`Center`/`Inside`/`Outside` kèm dropdown `Ctr`/`In`/`Out`), `Dash Pattern` (`Solid`/`Dash`/`Dot` kèm dropdown). (Tùy chọn sau: `Arrowheads`).
- [ ] **Chế độ Handle Bézier (`NodeKind`: `Corner` / `Smooth` / `Symmetric`)** + [x] **kéo uốn cong trực tiếp đoạn (`Direct Curve Drag`)** trong `DirectSelection`.
- [ ] **Gradient Fill / Gradient Stroke** trực tiếp trên `VectorShapeItem`.
- [x] **Expand Stroke (Outline Stroke)**, **Offset Path (`+8 px` / `-8 px`)**, **Join Open Paths** & **Cut Path at Selected Node** (Tier 1 `expand_vector_stroke` / `offset_vector_path` / `join_vector_paths` / `cut_vector_path_at_node` + menu `Path` + 1 bước Undo).
- [x] **Import SVG thành Vector chỉnh sửa được** (`File → Import SVG as Vector...` qua `usvg`, giữ nguyên Fill/Stroke/Dash/Cap/Join/FillRule + đồng bộ SVG Export 1:1). (Tùy chọn sau: Vector Group & Isolation Mode, Text on Path).
- [ ] **Stroke Path Dialog** (`Simulate Pressure`, chọn công cụ `Brush`/`Eraser`/`Blur`/`Dodge`, Live Preview) & **Non-destructive Vector Brush** (`brush_stroke: Option<BrushPresetRef>`).

---

## Gói 6 (P1/P2) — Tối ưu Live Preview & Compositor Engine

### Mục tiêu
Giữ **60fps+ ổn định** trên ảnh 2K–4K khi kéo Vector, kéo slider Filter/Layer Style, vẽ trên file nhiều layer có Blend Mode/Group/Mask, và không để tác vụ nặng làm đơ UI thread.

### Hạng mục
- [x] **Vector Live Edit tăng tốc (Backdrop Cache + Partial Texture Upload)**:
  - Khi bắt đầu kéo `SelectShape` / `DirectSelection` / `CornerWidget`, render 1 lần các shape *bên dưới shape đang chọn* vào `below_backdrop` (`VectorLiveEditCache`); trong lúc kéo chỉ phục hồi `prev_dirty` ∪ `new_dirty`, rasterize lại phần trên cần thiết qua `render_vector_items_onto_rgba_with_text` và đẩy GPU bằng `update_layer_texture_partial` thay vì `reupload_layer_texture_full`.
- [x] **Đa luồng CPU với `rayon` ở Tier 1 (`crates/core`)**:
  - Song song hóa theo hàng/chunk (`par_chunks_mut`, giữ 100% deterministic) cho `composite_with_layer_effects`, các filter nặng (`Gaussian / Box / Motion / Surface Blur`, `Unsharp Mask`, `High Pass`, `Sharpen`), và `FloatingTransformSession` (Affine / Homography).
- [x] **Dirty-Rect Incremental Compositing & 3-Layer Split Cache**:
  - [x] Thêm `composite_with_layer_effects_in_rect(..., dirty_rect)` ở Tier 1 (`crates/core/src/engine/layer_effects.rs`) + nối `doc_display_composite_rgba` & `doc_dirty_rects` gọi `existing.set_partial(...)` trong `doc_display_composite_texture` (`crates/gui/src/app.rs`).
  - [x] Thêm `SplitLayerCache` (`below_rgba` + `active_layer` + `above_indices`) ở Tier 1 kèm unit test pixel-exact (`split_layer_cache_matches_full_composite_for_dirty_rect`).
- [x] **Async Background Preview Worker (Latest-Wins)**:
  - [x] Thêm `LatestWinsWorker<Req, Res>` dùng `AtomicU64` generation token (`crates/core/src/engine/preview_worker.rs`) tự hủy job cũ và loại kết quả cũ khi có yêu cầu mới, kèm unit test `latest_wins_worker_discards_stale_requests_and_returns_newest`.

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
