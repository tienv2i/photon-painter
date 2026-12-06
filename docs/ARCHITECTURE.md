# Photon Painter — Architecture (`photon-framework` Automation-Agent-First)

Photon Painter được xây dựng trên nền tảng [`photon-framework`](https://github.com/tienv2i/photon-framework) (`fw-*` L1 + `comp-*` L2) theo kiến trúc **Automation-Agent-First, CLI-First** với sự **tách bạch tuyệt đối giữa 2 mặt phẳng (Two-Plane Separation)** trên cấu trúc workspace 3 tầng (3-Tier Crates):

1. **Mặt phẳng Xử lý & Trạng thái (Processing & Control Plane — 0% GUI)**: Toàn bộ dữ liệu tài liệu, bộ máy xử lý ảnh/vector, lịch sử Undo/Redo, phiên tương tác công cụ, I/O, plugin và trạng thái điều khiển giao diện (`WorkspaceUiState`) đều thuộc sở hữu duy nhất của Backend (`painter-core` + `painter-host`) và được điều khiển 100% qua giao thức lệnh CLI/IPC/MCP.
2. **Mặt phẳng Giao diện Component Thuần Hiển thị (Pure Component Presentation Plane)**: Giao diện được lắp ghép từ các UI component độc lập nối với nhau (`comp-egui-kit`, `comp-egui-viewport`, `painter-ui-components`). Giao diện **chỉ hiển thị trạng thái** từ Core và **chuyển mọi thao tác chuột, bàn phím, nút bấm thành lệnh CLI/Protocol (`AppCommand`)** gửi về Core — tuyệt đối không tự xử lý logic nghiệp vụ hay giữ dữ liệu gốc.

> [!IMPORTANT]
> **Lộ trình Chuyển đổi Kiến trúc Đang Thực thi**: Xem chi tiết chẩn đoán hiện trạng và kế hoạch chuyển đổi 6 giai đoạn tại [docs/plans/cli-first-architecture-migration.md](plans/cli-first-architecture-migration.md). Tuyệt đối không viết mới logic xử lý ảnh, trạng thái công cụ/dialog hay hàng đợi `pending_gui_commands` bên trong `crates/gui`.

```mermaid
flowchart TD
    subgraph Control["Điều khiển Độc lập Màn hình (Agents / CLI / Scripts)"]
        CLI["crates/cli (photon-painter-ctl)"]
        MCP["crates/mcp (photon-painter-mcp)"]
    end

    subgraph Tier1["Tier 1: Mặt phẳng Xử lý & Hạ tầng (0% GUI / egui)"]
        PROTO["crates/protocol (AppCommand, AppQuery, AppState, WorkspaceUiState)"]
        CORE["crates/core (PainterCore Authoritative State + Pure Engine + Sessions)"]
        HOST["crates/host (fw-runtime + fw-ipc + fw-observe + Journal + Plugin Host)"]
        HEADLESS["crates/headless (photon-painter-headless — 100% Feature Parity)"]
        PLUG["crates/plugin-api + crates/plugin-runtime"]
    end

    subgraph Tier2["Tier 2: Đồ thị Component Giao diện (0% painter-core / 0% fw-*)"]
        FW_L2["photon-framework L2 (comp-egui-kit, comp-egui-viewport)"]
        UICOMP["crates/ui-components (Pure Connected Components: ViewProps -> UiIntent)"]
    end

    subgraph Tier3["Tier 3: Thin Render & Event Shell"]
        GUI["crates/gui (photon-painter: GPU Tile Cache + Intent -> AppCommand Wiring)"]
    end

    CLI -- "NDJSON Unix Socket (fw-ipc)" --> HOST
    MCP -- "NDJSON Unix Socket (fw-ipc)" --> HOST
    PROTO --> CORE --> HOST --> HEADLESS
    PLUG --> HOST
    FW_L2 --> UICOMP
    HOST -- "Immutable State + Arc CoW Tile RenderSnapshot" --> GUI
    UICOMP -- "Render(ViewProps) -> UiIntent" --> GUI
    GUI -- "Dispatch Envelope<AppCommand>" --> HOST
```

---

## 1. Nguyên lý Bất biến: Automation-Agent-First & CLI-First

1. **100% Điều khiển qua CLI không cần Màn hình (`Headless Parity`)**:
   - Mọi tính năng của phần mềm (tạo/mở/lưu/xuất file, quản lý layer/mask/style `fx`, vẽ cọ/vector/text, chọn vùng, lọc màu, biến hình, hoàn tác, mở/chỉnh/xác nhận hộp thoại, điều khiển vùng nhìn) bắt buộc thực thi trọn vẹn bên trong `painter-core` / `painter-host`.
   - `photon-painter-headless` + `photon-painter-ctl` (hoặc `photon-painter-mcp`) thực hiện được **mọi tác vụ** với kết quả pixel chính xác tuyệt đối như trên GUI mà không cần X11/Wayland hay OpenGL.
2. **Mọi Click Chuột & Thao tác UI Đều Đi Qua Giao Thức Lệnh (`AppCommand`)**:
   - Giao thức `painter-protocol` hợp nhất hai lớp điều khiển:
     - **Lệnh Ngữ nghĩa Cấp cao (`Semantic Commands`)**: dành cho AI Agent, script tự động và các nút hành động/menu/dialog trên UI (`doc`, `layer`, `paint`, `vector`, `select`, `filter`, `history`, `ui`, `view`).
     - **Lệnh Đầu vào Tương tác (`Interactive Input Commands`)**: biểu diễn chính xác dòng sự kiện chuột/bàn phím (`PointerDown`, `PointerMove`, `PointerUp`, `WheelZoom`, `KeyShortcut`) đi vào máy trạng thái phiên tương tác (`ActiveSession`) trong `PainterCore`.
   - Khi người dùng thao tác trên GUI, các component chỉ phát ra `UiIntent` được ánh xạ `1:1` sang `Envelope<AppCommand>`, đi qua đúng `CoreHandle::dispatch` và được ghi vào `Journal` (`commands.jsonl`) giống hệt lệnh từ `photon-painter-ctl`.
3. **Cầu nối Hiển thị Zero-Copy (`RenderSnapshot` & Dirty Tiles)**:
   - `AppState` (JSON qua IPC/CLI) giữ toàn bộ cây trạng thái ngữ nghĩa, thông số công cụ, bounds, revision và `WorkspaceUiState` gọn nhẹ.
   - Dữ liệu pixel lớn nằm trong `TiledSurface` (`64×64` / CoW `Arc` tiles) tại `PainterCore`. Tiến trình GUI mượn `RenderSnapshot` bất biến qua `Arc` và chỉ upload các vùng `DirtyRect` thay đổi lên OpenGL (`TextureHandle::set_partial`) — đạt tốc độ 60–120 FPS mà không sao chép mảng RGBA qua JSON và không đặt logic sửa ảnh ở GUI.

---

## 2. Phân định Trách nhiệm theo Tầng Crate

### 2.1. Tier 1 — Hạ tầng `photon-framework` L1 & Bộ máy Xử lý (`0% GUI`)

- **Ràng buộc cứng**: `crates/protocol`, `crates/core`, `crates/host`, `crates/headless`, `crates/cli`, `crates/mcp`, `crates/plugin-api`, `crates/plugin-runtime` tuyệt đối **`0%` phụ thuộc `egui`, `eframe`, `glow`, `winit`, `rfd`, `comp-egui-kit`, `comp-egui-viewport`, `painter-ui-components`, `painter-gui`**. Riêng `crates/cli` (`photon-painter-ctl`) giữ khởi động tức thì (`0%` `painter-core`, `0%` `fw-runtime`, `0%` image decoder).
- **`crates/protocol` (`painter-protocol`)**: Định nghĩa hợp đồng dữ liệu thuần (`AppState`, `WorkspaceUiState`, `AppCommand`, `AppQuery`, `AppEvent`, JSON Schema cho CLI & MCP).
- **`crates/core` (`painter-core`)**: Nguồn sự thật duy nhất (`PainterCore` triển khai `fw_runtime::AppCore`) sở hữu `DocumentRuntime`, các phiên tương tác (`sessions`) và bộ máy xử lý thuần Rust trong `crates/core/src/engine/`:

| Module | Trách nhiệm |
|---|---|
| `surface.rs` & `tiled_surface.rs` | `PixelRect`, `PixelPatchUndo`, sparse `64×64` CoW `TiledSurface` giữ nguyên pixel ngoài biên khi dịch chuyển + `TileDiffUndo`. |
| `blend.rs` & `layer_effects.rs` | 18 chế độ hòa trộn W3C/Photoshop (`u8`/`u32` fast paths), Transparency/Filter/Transform Mask, Layer Style `fx` (Drop/Inner Shadow, Outer/Inner Glow, Stroke, Color/Gradient Overlay, Bevel & Emboss, Blend If), `SplitLayerCache` & dirty-rect compositor. |
| `brush.rs` & `symmetry.rs` | `BrushStrokeSession` (sparse tile snapshot + coverage compositor), 8 preset gốc, custom tip, 3-Slice `ArtRibbonImage`, Start/End Taper, Stabilizer, `BrushMaskStrokeSession` (Quick Mask) và đối xứng đa trục `SymmetryConfig`. |
| `selection.rs` & `smart_select.rs` | 8-bit `SelectionMask`, Marching Ants contours, Marquee/Ellipse/Polygon/Bézier, Magic Wand, Quick Selection, Magnetic Lasso (`SobelEdgeMap`), `Color Range`, `feather`/`expand`/`contract`/`border`/`smooth`, `transform_selection_mask`. |
| `apply.rs` & `history.rs` | Bộ phân giải mục tiêu 2 trục (`ApplyTarget` + `clip_to_selection`, bảo vệ Vector/Locked/Hidden/Group) và `HistoryTransaction` hợp nhất mọi `UndoDelta` (Pixel/Tile, Vector, Selection, LayerTree, LayerStyle, Geometry). |
| `adjust.rs`, `adjust_extra.rs`, `filter.rs`, `filter_extra.rs` | `Histogram256`, LUT & bộ lọc không gian đa luồng `rayon` (`AutoContrast/Levels/Color`, `Brightness/Contrast`, `HSL`, `Levels`, `Curves`, `ColorBalance`, `Threshold`, `Posterize`, `GradientMap`, `Gaussian/Box/Motion/Surface Blur`, `Sharpen/UnsharpMask/HighPass`, `AddNoise`, `FilterPreviewSession`). |
| `transform.rs` & `transform_each.rs` | 8 nhân nội suy an toàn premultiplied-alpha, Image/Canvas Resize, Crop không phá hủy, Rotate/Flip lossless, `FloatingTransformSession` (`Free`, `Skew`, `Distort`, `Perspective`, `Warp` 4×4, Floating Paste) và `Transform Each & Clone`. |
| `vector.rs` & `path_ops.rs` | `BezierNode`, `VectorShapeItem` (`Line`, `Rect`, `RoundedRect`, `Ellipse`, `Polygon`, `Star`, `Text` sống), Live Corner Widgets, OBB, Gradient Fill, Dash/Cap/Join/StrokeAlign (`Inside`/`Center`/`Outside`), Boolean (`Union`/`Subtract`/`Intersect`/`Exclude`), `Expand Stroke`, `Offset Path`, `Slice`/`Cut`/`Join`, `Selection ↔ Path`. |
| `fill.rs`, `pattern.rs`, `gradient.rs`, `stroke_selection.rs` | Flood-fill, `PatternTile` & `Edit > Fill` (gồm `ContentAware` inpainting), 6 hình học Gradient + Bayer dither, và `Stroke Selection` (2D EDT SDF / Brush / Fill+Stroke). |
| `retouch.rs`, `healing.rs`, `liquify.rs` | `Clone Stamp`, `Pattern Stamp`, `Spot Healing`, `Healing Brush`, `Blur/Sharpen/Smudge`, `Dodge/Burn/Sponge`, và lưới biến dạng `Liquify`. |
| `runtime_store.rs` & `lib.rs` | `CoreDocumentRuntime`, `CoreRenderSnapshot` + `composite_doc_region_rgba`, máy trạng thái phiên tương tác (`TransformSession`, `CropSession`, `FilterPreviewSession`, `GradientSession`, `LayerStyleSession`), và rasterizer Text `usvg`/`resvg` (`0%` GUI). |
| `align.rs`, `guides.rs`, `channel.rs`, `clipboard.rs`, `preview_worker.rs` | Align/Distribute đa đối tượng, Grid/Guides/Smart Guides snapping, kênh RGB/Alpha & kênh lưu, Clipboard nội bộ, và `LatestWinsWorker`. |

- **`crates/host` (`painter-host`)**: Khởi chạy `CoreRuntime<PainterCore>`, Unix socket IPC (`fw-ipc`), `DebugRouter` (`fw-observe`), `Journal` (`commands.jsonl`), cấu hình profile/instance (`fw-storage`, `fw-shell`), I/O tệp và điều phối `painter-plugin-runtime`.
- **`crates/headless` (`photon-painter-headless`)**: Dịch vụ chạy nền không giao diện có **100% năng lực xử lý** của `painter-core` + `painter-host` phục vụ AI Agent, batch automation và kiểm thử `fw-automation` replay.
- **`crates/cli` (`photon-painter-ctl`) & `crates/mcp` (`photon-painter-mcp`)**: Trình điều khiển dòng lệnh phân cấp và máy chủ MCP (`stdio`) cho phép thực thi mọi lệnh nghiệp vụ, điều khiển hộp thoại/công cụ, mô phỏng đầu vào, đọc trạng thái/schema và kết xuất ảnh kiểm tra. Chi tiết API & lệnh tại [CLI & Protocol API Reference](CLI_AND_PROTOCOL_API.md); kiểm chứng ranh giới tự động qua `python3 scripts/check_architecture.py`.

---

### 2.2. Tier 2 — Đồ thị UI Component Thuần (`crates/ui-components` + `comp-egui-*`)

Xem chi tiết quy chuẩn thẩm mỹ và bố cục tại [UI Component & Layout Guidelines](UI_GUIDELINES.md). Các bất biến kiến trúc:
- **`0%` phụ thuộc `painter-core` và `0%` phụ thuộc `fw-*`**: Tier 2 chỉ nhận dữ liệu hiển thị (`Props` / `ViewModel`) và trả về `UiIntent` / `Outcome` thuần dữ liệu.
- **Lắp ghép từ Component nối nhau**: Toàn bộ thanh menu, tool rail, options toolbar, các panel bên phải (Color, Layers, Channels, Paths, History), canvas overlay, context menu và toàn bộ modal dialog được định nghĩa là các component độc lập tại Tier 2 (tái sử dụng nền tảng `comp-egui-kit` và `comp-egui-viewport` của `photon-framework`).
- **Đồng nhất Visual Tokens**: `sharp_palette(ctx)`, viền `1px` sắc gọn, 100% SVG icon qua `PainterIcon` (`resvg`), font nhúng đơn nhiệm `Noto Sans/Serif/Mono` cho UI chrome (`0ms` quét OS lúc khởi động; `Text Tool` tải font hệ thống bất đồng bộ ở background thread khi kích hoạt), `dim_backdrop: false` cho mọi hộp thoại Live Preview, và khóa Read-only cho tài nguyên Built-in.

---

### 2.3. Tier 3 — Thin Render & Event-Forwarding Shell (`crates/gui`)

`crates/gui` (`photon-painter`) **chỉ đóng vai trò lớp vỏ hiển thị mỏng**:
1. Đọc `AppState` và `RenderSnapshot` bất biến từ `painter-host`.
2. Quản lý bộ nhớ đệm texture GPU (`TextureHandle`) theo `revision` / `DirtyRect`.
3. Nối dữ liệu `AppState` vào cây Component của Tier 2 để vẽ khung hình.
4. Thu nhận `UiIntent` và sự kiện con trỏ/phím từ người dùng, chuyển đổi thành `Envelope<AppCommand>` và gửi vào `host.core` (cùng luồng xử lý với `photon-painter-ctl`).

---

## 3. Quy tắc Layer, Selection & Plugin trong Core

- **Global Selection thuộc về Document**: Lưu trong `DocumentRuntime` của Core để chuyển đổi layer vẫn bảo toàn vùng chọn hiện hành.
- **Paint vs Vector Layers**: Được kiểm soát tập trung bởi `resolve_apply_targets` tại Tier 1 (chặn thao tác raster phá hủy trên layer `Vector`, `Locked`, `Hidden`, `Group`; tự động định tuyến `Shape`/`Pen` theo `VectorDrawTarget`; cập nhật đồng bộ hình học Raster + Vector + Selection trong 1 giao dịch `HistoryTransaction`).
- **External Plugin Boundary (`crates/plugin-api`, `crates/plugin-runtime`)**:
  - Giao thức manifest, schema cài đặt và tiến trình worker (`remove-background`, `gemini-dewatermark`, phiên tương tác `/dev/shm` dirty-rect) hoàn toàn độc lập GUI.
  - `painter-host` / `painter-core` điều phối snapshot đầu vào, kiểm tra tính toàn vẹn layer và áp dụng kết quả (`TransparencyMask` hoặc `PixelPatchUndo`) thông qua `AppCommand` để cả CLI/Headless lẫn GUI đều gọi được plugin như nhau.
  - Chi tiết giao thức plugin: [PLUGINS.md](PLUGINS.md).
