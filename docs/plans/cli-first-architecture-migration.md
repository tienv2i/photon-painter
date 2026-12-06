# Kế hoạch Chuyển đổi Kiến trúc: Automation-Agent-First & CLI-First Pure-View (`photon-framework`)

- **Trạng thái**: Active Architecture Migration Plan (Còn lại **Giai đoạn 5 & Giai đoạn 6** — các phần đã hoàn thành của Waves #1–#7 đã được lưu trữ tại [archive/cli-first-waves-1-to-7-completed.md](archive/cli-first-waves-1-to-7-completed.md)).
- **Kế hoạch liên quan mới**: [ui-dialog-semantic-automation.md](ui-dialog-semantic-automation.md) (Điều khiển UI, Menu & Dialog không cần chuột).
- **Mục tiêu cốt lõi**: Chuyển đổi `photon-painter` về đúng triết lý **Automation-Agent-First** trên nền `photon-framework` (`fw-*` + `comp-*`), tách bạch tuyệt đối **Tầng Xử lý (CLI/Core Plane)** và **Tầng Giao diện (Pure Component View Plane)**. Mọi thao tác nghiệp vụ, điều khiển hộp thoại, công cụ, vùng nhìn và cử chỉ chuột đều đi qua `AppCommand` / `photon-painter-ctl` (`CLI` / `IPC` / `MCP`), cho phép AI Agent điều khiển 100% phần mềm mà **không cần chạm màn hình hay phụ thuộc cửa sổ GUI**.

---

## 1. Chẩn đoán Sai lệch Kiến trúc Hiện tại (Root-Cause Audit)

Qua rà soát mã nguồn toàn workspace (`~106,500` dòng code), kiến trúc hiện tại đang mắc **4 sai lệch nghiêm trọng** so với mục tiêu thiết kế:

### 1.1. Mô hình "Split-Brain" — `PainterCore` rỗng, `PainterGuiApp` ôm toàn bộ dữ liệu thật
- Trong `crates/core/src/lib.rs`, `PainterCore` hiện chỉ giữ metadata mỏng (`DocumentTab`, `LayerItem` không có pixel hay vector item).
- Ngược lại, `PainterGuiApp` (`crates/gui/src/app/mod.rs`, riêng `crates/gui` chiếm >35,000 dòng) đang nắm giữ **toàn bộ nguồn sự thật (Source of Truth)**:
  - Dữ liệu ảnh & bề mặt: `layer_pixels`, `layer_surfaces: HashMap<u64, TiledSurface>`.
  - Dữ liệu Vector & Text: `vector_layers: HashMap<u64, Vec<VectorShapeItem>>`.
  - Vùng chọn & Kênh: `selections_by_doc: HashMap<u64, SelectionMask>`, `saved_channels_by_doc`.
  - Lịch sử hoàn tác: `undo_stack: Vec<HistoryTransaction>`, `redo_stack: Vec<HistoryTransaction>`.
  - Tài nguyên & I/O: `patterns`, `custom_brush_presets`, `brush_style`, `clipboard`, `io.rs` (`.ora`, PNG/JPEG/WebP, SVG), `PluginBridge`.
  - Trạng thái công cụ, hộp thoại & vùng nhìn: `views_by_doc`, `active_brush_session`, `free_transform`, `crop_tool`, `pen_tool`, `shape_tool`, `select_shape_tool`, `active_filter_dialog`, `liquify_dialog`, `canvas_context_menu`, ...

### 1.2. Anti-pattern `pending_gui_commands` làm liệt `photon-painter-headless`
- Trong `crates/core/src/lib.rs` (dòng 1183–1228) và `crates/host/src/lib.rs` (dòng 200–219), các lệnh như `StrokeBrushPath`, `AddVectorPath`, `FloodFillAt`, `ExportImage`, `OpenExternalFile` chỉ kiểm tra điều kiện sơ bộ trong `PainterCore` rồi đẩy vào hàng đợi `pending_gui_commands` chờ `crates/gui` lấy ra xử lý.
- **Hệ quả**: Khi chạy `photon-painter-headless` cho AI Agent (không bật GUI), các lệnh này tăng `revision` giả tạo nhưng **không vẽ một pixel nào, không tạo vector nào, không xuất được file ảnh**. Agent bắt buộc phải bật màn hình GUI mới làm việc được.

### 1.3. Chuột, phím tắt và hộp thoại trên GUI gọi thẳng `engine/*`, đi vòng qua CLI/Protocol
- Mọi thao tác click chuột trên canvas, kéo cọ, kéo handle Transform/Crop/Bézier, áp dụng Filter, Merge/Flatten/Rasterize Layer, hay bấm `Ctrl+Z` trong `crates/gui/src/app/*.rs` hiện đang gọi trực tiếp các hàm Rust trong `painter_core::engine::*` trên bộ nhớ riêng của `PainterGuiApp`.
- Không có `AppCommand` tương ứng đi qua `CoreRuntime` / `Journal`, khiến:
  1. `commands.jsonl` (`Journal`) không thể replay trung thực phiên làm việc (`fw-automation` mất tính bất biến `0-divergence`).
  2. CLI (`photon-painter-ctl`) và MCP (`photon-painter-mcp`) chỉ điều khiển được ~15–20% bề mặt tính năng của ứng dụng.

### 1.4. Logic điều khiển trộn lẫn trong tầng hiển thị вместо Đồ thị Component thuần túy
- Mặc dù `crates/ui-components` đã chuẩn hóa tốt các widget cơ sở và một số modal dialog (`State + Outcome`), phần lớn giao diện chính (`menubar.rs`, `toolbar.rs`, `right_sidebar.rs`, `canvas_view.rs`, `drawing_tools.rs`, `move_tool.rs`, `selection_ui.rs`, `size_dialogs.rs`, `filters.rs`, `liquify_dialog.rs`) vẫn nằm ở `crates/gui` và vừa dựng layout `egui`, vừa giữ state cục bộ, vừa sửa trực tiếp dữ liệu ảnh.
- Tái sử dụng các crate L2 của `photon-framework` (`comp-egui-kit`, `comp-egui-viewport`, `comp-image`, `comp-open`) chưa triệt để (một số logic giải mã ảnh, quản lý cửa sổ/viewport và layout còn viết lặp tại `crates/gui`).

---

## 2. Kiến trúc Đích: Hai Mặt Phẳng Độc Lập trên Nền `photon-framework`

```mermaid
flowchart LR
    subgraph Agents["Điều khiển (Agents / Scripts / User)"]
        CLI["photon-painter-ctl (CLI)"]
        MCP["photon-painter-mcp (Rhai/MCP)"]
        GUI_IN["Sự kiện UI / Click / Kéo chuột"]
    end

    subgraph Plane1["TẦNG 1: XỬ LÝ & TRẠNG THÁI (0% GUI — Headless 100%)"]
        PROTO["painter-protocol (AppCommand / AppQuery / AppState / UiState)"]
        HOST["painter-host + fw-ipc + fw-runtime + Journal"]
        CORE["painter-core (PainterCore: TiledSurface + Vector + Selection + History + Sessions + I/O + Plugins)"]
    end

    subgraph Plane2["TẦNG 2: GIAO DIỆN COMPONENT THUẦN HIỂN THỊ"]
        COMP["comp-egui-kit + comp-egui-viewport + painter-ui-components (Pure ViewProps -> UiIntent)"]
        SHELL["painter-gui (Thin Render Shell: GPU Tile Upload + Component Wiring)"]
    end

    CLI -- "NDJSON IPC" --> HOST
    MCP -- "NDJSON IPC" --> HOST
    GUI_IN -- "UiIntent -> AppCommand" --> HOST
    HOST --> PROTO --> CORE
    CORE -- "Immutable Snapshot + Dirty Tile Revisions" --> SHELL
    SHELL -- "ViewProps" --> COMP
    COMP -- "UiIntent" --> GUI_IN
```

### Nguyên lý cốt lõi bắt buộc:
1. **Single Authoritative Core (`painter-core`)**:
   - `PainterCore` sở hữu **100%** trạng thái tài liệu (`TiledSurface` CoW `Arc` tiles, `VectorShapeItem`, `SelectionMask`, `SavedChannel`, `HistoryTransaction` Undo/Redo), phiên tương tác công cụ (`ActiveSession`: Brush stroke, Transform, Crop, Pen, Lasso, Filter preview, Liquify), và **trạng thái giao diện điều khiển được (`WorkspaceUiState`)** (công cụ & sub-mode, viewport pan/zoom/rotate, panel/tab đóng mở, hộp thoại đang mở + `draft` thông số, context menu).
   - Xóa sổ hoàn toàn `pending_gui_commands`. Mọi lệnh chạy giống hệt nhau 100% trên cả `photon-painter-headless` và `photon-painter` (GUI).
2. **Hai Mức Lệnh Đồng Nhất qua CLI (`Semantic Commands` + `Interactive Input Commands`)**:
   - **Mức 1 — Lệnh Ngữ nghĩa Cấp cao (Dành cho AI Agent & Nút bấm UI)**: Thực thi trọn gói tác vụ xác định mà không cần mô phỏng từng pixel chuột: `doc open/save/export/resize/crop`, `layer add/merge/flatten/rasterize/style`, `paint stroke/fill/gradient`, `vector add-shape/add-path/boolean/offset/expand-stroke/transform-each`, `select rect/ellipse/lasso/wand/color-range/modify`, `filter preview/apply/cancel`, `history undo/redo`, `dialog open/patch/confirm/cancel`, `view set-zoom/pan/rotate/fit`.
   - **Mức 2 — Lệnh Sự kiện Đầu vào / Chuột / Phím (`Canvas & UI Input Stream`)**: Mọi thao tác chuột trên canvas (`pointer_down`, `pointer_move`, `pointer_up`, `wheel_zoom`, `key_shortcut`) đều là các biến thể của `AppCommand::Input(...)`. Khi người dùng rê chuột vẽ trên GUI, GUI chỉ thu thập mẫu tọa độ theo frame rồi gửi `AppCommand::PointerMove { samples }` vào `PainterCore`; và trên CLI, agent cũng có thể chạy `photon-painter-ctl input pointer-down ...` với kết quả pixel chính xác từng bit.
3. **Zero-Copy Render Bridge (Giữ nguyên tốc độ 60–120 FPS)**:
   - Không tuần tự hóa mảng byte RGBA hàng chục MB qua JSON `AppState`.
   - `AppState` (trả về qua `photon-painter-ctl state`) chỉ chứa cây cấu trúc ngữ nghĩa, thông số, bounds, hash/revision và `WorkspaceUiState`.
   - Trong cùng tiến trình GUI, `PainterCore` xuất bản `RenderSnapshot` bất biến dựa trên `Arc` CoW tiles (`TiledSurface`) + danh sách `DirtyRect` theo `pixel_revision`. `crates/gui` chỉ đọc `RenderSnapshot` để gọi `TextureHandle::set_partial` lên OpenGL.
   - Với AI Agent chạy headless, `photon-painter-ctl` cung cấp các truy vấn/lệnh chuyên biệt: `render-preview --out <png>`, `sample-pixel --x --y`, `histogram`, `selection-bounds`, `layer-bounds` đọc trực tiếp từ `PainterCore` không cần GPU.
4. **Giao diện Lắp ghép từ các Component Thuần (`Connected Pure Components`)**:
   - Mọi khối UI (`MenuBar`, `ToolRail`, `OptionsToolbar`, `CanvasViewport`, `LayersPanel`, `ChannelsPanel`, `PathsPanel`, `ColorPanel`, `HistoryPanel`, `ContextMenu`, và toàn bộ `ModalDialog`) nằm tại `crates/ui-components` (kết hợp `comp-egui-kit` & `comp-egui-viewport`).
   - Mỗi component là một hàm thuần hiển thị: nhận `&ViewProps` (chiếu từ `AppState`) và trả về `Vec<UiIntent>` (ánh xạ `1:1` sang `AppCommand`).
   - `crates/gui` không chứa bất kỳ phép toán biến đổi ảnh, vùng chọn, vector hay undo nào.

---

## 3. Lộ trình Chuyển đổi 6 Giai đoạn (Incremental Migration Phases)

Để không làm gãy workspace đang hoạt động (`194` tests pass), quá trình chuyển đổi được thực hiện cuốn chiếu theo **6 giai đoạn kiểm chứng độc lập**:

### Giai đoạn 1 — Chuẩn hóa `DocumentStore` & Đưa Toàn bộ State Gốc về `painter-core` *(Đã hoàn thành — [archived](archive/cli-first-waves-1-to-7-completed.md))*
- **Mục tiêu**: Chuyển quyền sở hữu dữ liệu từ `PainterGuiApp` về `PainterCore` mà chưa đổi giao diện ngoài.
- **Hạng mục**:
  1. Thiết kế `DocumentRuntime` trong `crates/core` chứa: `TiledSurface` (CoW `Arc<[u8; TILE_BYTES]>`), `Vec<VectorShapeItem>`, `SelectionMask`, `Vec<SavedChannel>`, `HistoryTimeline` (`undo_stack` / `redo_stack`), và bộ tạo ảnh ghép `composite_doc_region`.
  2. Chuyển I/O tài liệu (`.ora`, PNG/JPEG/WebP, SVG import/export qua `comp-image`, `comp-open`, `usvg`/`resvg`) và `PluginRuntime` về tầng không phụ thuộc GUI (`crates/core` hoặc `crates/host`).
  3. Xóa hoàn toàn hàng đợi `pending_gui_commands` trong `crates/host`; thực thi trực tiếp `OpenDocument`, `SaveDocument`, `ExportImage`, `StrokeBrushPath`, `AddVectorPath`, `FloodFillAt`, `Undo`, `Redo` ngay trong `PainterCore` / `painter-host`.
  4. Cung cấp `RenderSnapshot` (dùng chung `Arc` tile) từ `CoreHandle` sang `crates/gui` để cập nhật GPU texture.
- **Cổng kiểm chứng**: Khởi chạy `photon-painter-headless`, dùng `photon-painter-ctl` tạo tài liệu -> vẽ cọ -> thêm vector -> tô màu -> xuất ra PNG/ORA -> kiểm tra pixel ảnh xuất ra khớp 100% không cần mở GUI.

### Giai đoạn 2 — Mở rộng `painter-protocol` & Chuẩn hóa CLI phân cấp (`photon-painter-ctl`) *(Đã hoàn thành — [archived](archive/cli-first-waves-1-to-7-completed.md))*
- **Mục tiêu**: Phủ kín 100% thao tác nghiệp vụ và trạng thái UI trong `AppCommand` / `AppQuery` và CLI thân thiện cho Agent.
- **Hạng mục**:
  1. Tổ chức lại `AppCommand` theo nhóm module rõ ràng (vẫn giữ tương thích JSON phẳng hoặc theo namespace):
     - `DocCmd` (new, open, save, export, close, select, resize-image, resize-canvas, crop, rotate/flip).
     - `LayerCmd` (add, duplicate, remove, merge-down, merge-selected, merge-visible, flatten, rasterize, crop-to-canvas, align, distribute, style, mask-effect, order, reparent).
     - `PaintCmd` & `RetouchCmd` (stroke, art-ribbon, fill, edit-fill, gradient, clone-stamp, spot-heal, pattern-stamp, blur/sharpen/smudge, dodge/burn/sponge, liquify).
     - `VectorCmd` & `PathCmd` (add-shape, add-path, add-text, edit-text, move/scale/rotate-obb, set-corner-radius, edit-node, slice/cut/join, boolean, expand-stroke, offset-path, stroke-path, fill-path, transform-each).
     - `SelectCmd` & `ChannelCmd` (marquee, lasso, polygon, bezier, magic-wand, quick-select, color-range, all/none/invert/reselect, modify feather/expand/contract/border/smooth, stroke-selection, save/load/solo channel).
     - `FilterCmd` (auto-contrast/levels/color, brightness-contrast, hsl, levels, curves, color-balance, threshold, posterize, gradient-map, invert, desaturate, gaussian/box/motion/surface-blur, sharpen/unsharp-mask/high-pass, add-noise).
     - `HistoryCmd` & `ClipboardCmd` (undo, redo, step-to, cut, copy, copy-merged, paste, paste-in-place, paste-into-selection).
     - `UiCmd` & `ViewCmd` (select-tool, set-submode, open-dialog, patch-dialog, confirm-dialog, cancel-dialog, toggle-live-preview, set-panel-tab, toggle-panel, set-zoom, set-pan, set-rotation, mirror-view, context-menu).
     - `InputCmd` (`PointerDown`, `PointerMove`, `PointerUp`, `KeyShortcut`).
  2. Nâng cấp `crates/cli` (`photon-painter-ctl`) từ việc chỉ có `dispatch <raw_json>` thành **hệ thống subcommand có kiểu đầy đủ (`clap`)** (`photon-painter-ctl doc new ...`, `photon-painter-ctl layer style ...`, `photon-painter-ctl paint stroke ...`, `photon-painter-ctl filter apply ...`, `photon-painter-ctl ui dialog ...`, `photon-painter-ctl render ...`) song song với `dispatch` JSON và `batch` chạy chuỗi lệnh NDJSON.
  3. Cập nhật `crates/mcp` (`photon-painter-mcp`) tự động phơi bày danh mục lệnh phân nhóm và helper đọc ảnh/vùng ảnh cho AI Agent.

### Giai đoạn 3 — Máy Trạng thái Phiên Tương tác (`Interactive Session State Machine`) trong `painter-core` *(Đã hoàn thành tại Core; đồng bộ GUI tiếp nối ở Giai đoạn 5)*
- **Mục tiêu**: Mọi thao tác kéo chuột nhiều bước (Live Preview / Modal Canvas Session) đều chạy trong `PainterCore`.
- **Hạng mục**:
  1. Đưa các phiên tương tác từ `crates/gui` xuống `crates/core::sessions`:
     - `BrushSession` / `MaskBrushSession` / `RetouchSession` (`PointerDown` -> `PointerMove` -> `PointerUp` tạo `TileDiffUndo`).
     - `TransformSession` (Free, Skew, Distort, Perspective, Warp 4×4, Selection Transform, Floating Paste).
     - `CropSession`, `GradientLiveSession`, `PenDraftSession`, `VectorDragSession` (OBB, Node, Handle, BendSegment, LiveCorner), `GuideDragSession`.
     - `DialogLivePreviewSession` (Filter, Adjustments, Layer Style `fx`, Image/Canvas Size, Stroke Selection, Transform Each, Color Range, Liquify).
  2. Mọi thay đổi `draft` trong hộp thoại (`UiCmd::PatchDialog`) cập nhật trực tiếp buffer preview không phá hủy trong `PainterCore`; `ConfirmDialog` ghi đúng 1 `HistoryTransaction`, `CancelDialog` khôi phục tức thì `0` rác Undo.

### Giai đoạn 4 — Component hóa Toàn diện Tầng 2 (`crates/ui-components` + `comp-egui-*`) *(Đã hoàn thành — [archived](archive/cli-first-waves-1-to-7-completed.md))*
- **Mục tiêu**: Xây dựng toàn bộ giao diện từ các Component độc lập nối với nhau theo luồng dữ liệu một chiều.
- **Hạng mục**:
  1. Tận dụng tối đa `comp-egui-kit` và `comp-egui-viewport` của `photon-framework` (DPI, cửa sổ đa frame Wayland/X11, tiled viewport pool, sidebar dock).
  2. Di chuyển nốt các vùng giao diện còn nằm rải rác ở `crates/gui` sang `crates/ui-components` dưới dạng **Pure Component** (`fn show(ui, props: &Props) -> Vec<UiIntent>`):
     - `StudioMenuBar` (`File`, `Edit`, `Image`, `Layer`, `Path`, `Select`, `Filter`, `View`, `Plugins`, `Window`, `Help`).
     - `StudioToolRail` & `StudioOptionsToolbar` (cho cả 20 công cụ + sub-modes).
     - `CanvasStageComponent` (chỉ vẽ texture tiles, vector/selection/transform/guide overlays từ `CanvasOverlayProps` và thu thập sự kiện con trỏ thành `CanvasInputIntent`).
     - `RightDockComponent` (`ColorPanel`, `LayersPanel`, `ChannelsPanel`, `PathsPanel`, `HistoryPanel`).
     - `LiquifyDialog`, `FilterDialog`, `ImageSizeDialog`, `CanvasSizeDialog`, `SelectionModifyDialog`, `CanvasContextMenu`.
  3. Bảo toàn 100% tiêu chuẩn thẩm mỹ tại `docs/UI_GUIDELINES.md` (`sharp_palette`, viền `1px`, `PainterIcon` SVG, `dim_backdrop: false` cho Live Preview, bảo vệ Read-only cho Built-in).

### Giai đoạn 5 — Thu gọn `crates/gui` thành Thin Render & Event-Forwarding Shell
- **Mục tiêu**: Xóa toàn bộ state nghiệp vụ và lời gọi `painter_core::engine::*` trực tiếp khỏi `crates/gui`.
- **Hạng mục**:
  1. `PainterGuiApp` chỉ còn giữ:
     - `host: StartedHost` (kết nối `CoreHandle` + `Journal` + `DebugRouter`).
     - `gpu_cache: GpuCanvasCache` (ánh xạ `(doc_id, layer_id, tile_coord, rev)` -> OpenGL `TextureHandle`).
     - Bộ điều khiển khung cửa sổ nền tảng (`DpiController`, `EmbeddedFontManager`, `SharpThemeController`, `GuiDebugBridge`, OS File Dialog bridges chuyển đường dẫn chọn được thành `AppCommand`).
  2. Vòng lặp `eframe::App::update` rút gọn đúng 4 bước:
     - **Bước 1**: Đọc `AppState` + `RenderSnapshot` mới nhất từ `host.core`.
     - **Bước 2**: Đồng bộ các tile/overlay có `revision` mới lên GPU (`TextureHandle::set_partial`).
     - **Bước 3**: Dựng cây Component Tier 2 từ `&AppState`, thu về `Vec<UiIntent>`.
     - **Bước 4**: Ánh xạ mọi `UiIntent` sang `AppCommand` và gửi qua `host.dispatch_from_gui(cmd)` (cùng đường ống xử lý và ghi `Journal` như `photon-painter-ctl`).
  3. Thêm kiểm tra tự động `scripts/check_architecture.py` chặn `crates/gui` phụ thuộc trực tiếp vào các hàm biến đổi trong `painter_core::engine` (chỉ cho phép đọc kiểu dữ liệu render snapshot bất biến và gửi `AppCommand`).

### Giai đoạn 6 — Kiểm chứng E2E Agent-First & Đồng bộ Replay 100%
- **Mục tiêu**: Chứng minh mọi kịch bản phức tạp chạy hoàn toàn bằng Agent qua CLI/Headless và Replay khớp tuyệt đối với GUI.
- **Hạng mục**:
  1. Bộ kịch bản kiểm thử tự động `scenarios/*.jsonl` chạy qua `fw-automation` trên `photon-painter-headless`:
     - Kịch bản vẽ minh họa nhiều layer (Paint + Vector + Text + Mask + Layer Style `fx` + Blend Modes + Filter + Crop/Transform + Export `.ora`/`.png`).
     - Kịch bản mô phỏng chuỗi click/kéo chuột (`PointerDown -> PointerMove -> PointerUp`) và điều khiển hộp thoại (`OpenDialog -> PatchDialog -> ConfirmDialog`).
  2. Kiểm thử bất biến **Journal Replay (`0-divergence`)**: thao tác trên GUI -> xuất `commands.jsonl` -> chạy lại trên `photon-painter-headless` -> hash RGBA đầu ra khớp 100% từng byte.
  3. **Observability & Signal Stream Chế độ `--profile dev`**:
     - Hiện `host.record_dispatch` / `on_dispatch_done` ghi cấu trúc JSONL vào `commands.jsonl` + `recent_errors`, và `CoreRuntime` phát signal tổng quát `AppEvent::Updated { revision }`.
     - **Kế hoạch hoàn thiện cho chặng tới**:
       1. Bắn structured `tracing::debug!` log theo từng command (`cmd`, `req_id`, `client`, `ok`, `elapsed_ms`) trong `--profile dev` tại `crates/host/src/lib.rs`.
       2. Mở rộng `AppEvent` từ chỉ `Updated { revision }` thành các signal ngữ nghĩa chi tiết (`CommandExecuted { cmd, revision }`, `DocumentDirty { doc_id }`, `SessionUpdated { kind }`, v.v.) phát qua `fw-ipc` / `DebugRouter` cho DevTools và AI Agent.
       3. Kết hợp hoàn tất **Giai đoạn 5 (Cutover GUI $\rightarrow$ Core)** để 100% thao tác chuột/phím/UI đều đi qua `dispatch_with_result`, đảm bảo mọi thao tác ở chế độ `dev` đều đồng thời xuất log, journal và signal.

---

## 4. Tiến độ Thực tế đã Hoàn thành (Waves #1 – #7) & Quy tắc Bắt buộc

### Đã hoàn thành tính tới hiện tại:
- **Giai đoạn 1 & 2 (Core + CLI Parity)**: Xóa bỏ hoàn toàn `pending_gui_commands` (`0` còn sót); triển khai trọn vẹn trong `CoreDocumentRuntime` + `AppCommand` + `photon-painter-ctl`: `Doc`, `Layer` (kèm `StylePreview`, `TransformEach`, `Align`, `Distribute`, `MergeVisible`, `Flatten`), `Paint` (`Stroke`, `Fill`, `GradientSession`, `EditFill`, `RetouchStroke`, `ApplyLiquify`), `Vector` (`AddVectorPath/Shape/Text`, `UpdateVectorText`, `RasterizeTextLayer`, `Boolean`, `ExpandStroke`, `OffsetPath`, `Join`, `Cut`), `Select` (`Rect/Ellipse/Wand/Modify/Stroke`), `Filter` (`ApplyFilter` + `FilterPreview`), `Transform` (`Begin/Update/Commit/Cancel`), `CropSession` (`Begin/Update/Commit/Cancel`), `History`, `Input`, `Ui`, `Probe` và cầu đọc `CoreRenderSnapshot`.
- **Giai đoạn 4 (Tier 2 Pure Components)**: Tách sang `crates/ui-components` cho `MenuBar`, `ToolRail`, `OptionsToolbar` (toàn bộ các tool), `RightDock` (`ColorPanel` + 3 tab `Layers`/`Channels`/`Paths` với đầy đủ `Rasterize Layer`/`Rasterize Text`/`Merge Visible`/`Flatten Image` ở menu chuột phải), `CanvasContextMenu` (18 ngữ cảnh), `StudioHomeScreen`, `ShortcutsReference`, `LiquifyDialog`, `CanvasSize`/`ImageSize` & `FilterDialog` body, cùng toàn bộ Selection/Move/Vector/Gradient/Symmetry/Measure/Retouch/Text/Warp overlays (`0%` `painter-core`/`fw-*`).
- **Tự động hóa kiểm tra**: Có [scripts/check_architecture.py](../../scripts/check_architecture.py) và kịch bản [scenarios/agent_paint_vector_export.jsonl](../../scenarios/agent_paint_vector_export.jsonl) (`headless_scenario_jsonl_replays_with_zero_divergence`).
- **Chặng kế tiếp còn lại**: Hoàn tất cutover Giai đoạn 5 (xóa `layer_pixels`/`undo_stack` nội bộ & 58 tham chiếu `painter_core::engine` trong `crates/gui`, bật `--strict-gui`) + Giai đoạn 6 (Replay GUI $\leftrightarrow$ Headless & Dev-mode tracing/signals).

### Quy tắc Bắt buộc Ngay Lập Tức (No New Tech Debt Rule)

Kể từ thời điểm kích hoạt kế hoạch này:
1. **Cấm tuyệt đối** thêm bất kỳ trường trạng thái tài liệu, công cụ, hộp thoại hay bộ đệm pixel/vector mới nào vào `PainterGuiApp` (`crates/gui`).
2. **Cấm tuyệt đối** thêm biến thể `AppCommand` kiểu ủy quyền ngược cho GUI (`pending_gui_commands`).
3. Mọi tính năng mới hoặc bản sửa lỗi **bắt buộc** triển khai theo thứ tự:
   `painter-protocol` (`AppCommand`/`AppQuery`/`AppState`) $\rightarrow$ `painter-core` (xử lý 100% headless + unit test) $\rightarrow$ `painter-cli` (`photon-painter-ctl` subcommand) $\rightarrow$ `painter-ui-components` (Pure Component `Props -> Intent`) $\rightarrow$ `painter-gui` (nối `Intent -> AppCommand`).
