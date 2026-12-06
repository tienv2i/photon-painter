# Kế hoạch Tính năng Lớn: Vanishing Point, Refine Edge & Camera Raw

- **Ngày lập**: 2026-12-06
- **Trạng thái**: Kế hoạch đề xuất (Proposed — Tuân thủ nghiêm kiến trúc 2 Mặt phẳng / CLI-First tại [AGENTS.md](../../AGENTS.md))
- **Thứ tự triển khai bắt buộc cho mọi hạng mục**:
  `crates/protocol` $\rightarrow$ `crates/core` (100% headless + unit tests) $\rightarrow$ `crates/cli` (& `crates/mcp`) $\rightarrow$ `crates/ui-components` (Pure Components `0%` core/`fw-*`) $\rightarrow$ `crates/gui`.

---

## Tổng quan & Thứ tự Ưu tiên Đề xuất

| Thứ tự | Tính năng | Trọng tâm Kiến trúc | Hạ tầng Sẵn có Tái sử dụng |
|---|---|---|---|
| **Phase A** | **Camera Raw Filter** | Pipeline xử lý màu/ánh sáng `f32` tuyến tính + Studio Inspector đa section | `FilterPreviewSession`, Histogram UI (`plugin_canvas.rs`), `Curves`/`HSL`/`UnsharpMask`/`AddNoise`, `rayon` |
| **Phase B** | **Refine Edge (Select & Mask)** | Alpha Matting băng chuyển tiếp + Cọ Refine Edge theo ROI + Multi-View Matte | `SelectionMask`, Sobel edge map (`smart_select.rs`), `TiledSurface`, `channel.rs`, `PixelPatchUndo` |
| **Phase C** | **Vanishing Point** | Bộ giải Homography 3×3 + Lưới mặt phẳng vuông góc gập cạnh + Brush/Clone/Marquee theo phối cảnh | `map_unit_uv_to_quad` & `Transform2D::inverse_map` (`transform.rs`), `CloneStampSession`/`SpotHealingSession` (`healing.rs`), mẫu Studio modal (`liquify_ui.rs`) |

> **Liên kết chéo**: Nếu kết hợp với [ui-dialog-semantic-automation.md](ui-dialog-semantic-automation.md), cả 3 Studio dialog mới cần chuẩn hóa sẵn `DialogInspect` / `Set` / `Press` để AI Agent điều khiển đầy đủ mà không phụ thuộc chuột.

---

## Chiến lược Tận dụng Mã nguồn `../photocraft` (`MIT OR Apache-2.0`)

Qua rà soát kho local `../photocraft` (dual license `MIT OR Apache-2.0`, `0%` `unsafe`), cả 3 tính năng đều có thể rút ngắn đáng kể thời gian triển khai phần lõi CPU ở **Tier 1 (`0%` `egui` / không kéo `craft::ui` fork)**:

1. **Phase A — `photon-raw` & Camera Raw Filter (`../photocraft/crates/raw` + `../photocraft/crates/algo/src/camera_raw.rs`)**:
   - **Khả năng kéo về trực tiếp**: **Rất cao (~70–85% công sức lõi)**.
   - **`photocraft-raw` (`../photocraft/crates/raw`)**: là crate standalone (`#![forbid(unsafe_code)]`, 0 GUI), chỉ phụ thuộc `craft-raw`, `craft-develop`, `rayon` (tùy chọn `flate2`, `jxl-oxide`). Đã hỗ trợ giải mã + demosaic **DNG, CR2, NEF, ARW, RW2, ORF, RAF, 3FR/FFF**, cân bằng trắng Bradford, ma trận màu camera, và `tone.rs` (công thức Shadows/Highlights/Clarity/Texture/Dehaze hiệu chuẩn theo ảnh thực).
   - **Camera Raw Filter trên ảnh RGB**: `../photocraft/crates/algo/src/camera_raw.rs` ủy quyền toàn bộ xử lý (`Temperature`, `Tint`, `Exposure`, `Contrast`, `Highlights/Shadows/Whites/Blacks`, `Texture/Clarity/Dehaze`, `Vibrance/Saturation`, Parametric + 4 Point Curves, 8 dải `HSL`, 4 vòng `Color Grading`, `Sharpen/Denoise`, `Grain`, `Vignette`, `Calibration`) sang `craft_develop::camera_raw`.
   - **Cách tích hợp sạch**: Dùng trực tiếp `craft-develop`/`craft-raw` (nếu không kéo `craft` UI) hoặc tách thành crate nội bộ `crates/raw` (`photon-raw`) ở Tier 1 (kèm attribution `MIT/Apache-2.0`), rồi bọc UI Studio bằng pure component của `crates/ui-components`.

2. **Phase B — Refine Edge (`../photocraft/crates/algo/src/matting.rs` & `matting/{brush.rs, morphology.rs}`)**:
   - **Khả năng kéo về**: **Không kéo cả crate `photocraft-algo`** (vì kéo theo `photocraft-raster`, `photocraft-color`, `craft`), **nhưng port trực tiếp lõi thuật toán cực nhanh (~60–70% công sức thuật toán)**:
   - Port **Guided Filter** (`α ≈ aᵀI + b`), **Smart Radius**, thứ tự tinh chỉnh (`Smooth` $\rightarrow$ `Feather` $\sigma = \text{feather}/2$ $\rightarrow$ `Contrast` $\rightarrow$ `Shift Edge` theo công thức log-odds `49^(shift/100)` + `morph` bát giác), **Decontaminate Colors** (normalized convolution từ lân cận chắc chắn), và **Color-Line Refine Edge Brush (`matting/brush.rs`)** sang bộ đệm RGBA8 / `SelectionMask` / `TiledSurface` của `painter-core`.

3. **Phase C — Vanishing Point (`../photocraft/crates/algo/src/vanishing.rs` & `Homography` trong `transform.rs`)**:
   - **Khả năng kéo về trực tiếp**: **Rất cao (~80% lõi hình học & biến đổi)**.
   - `vanishing.rs` cực gọn (~550 dòng), chỉ phụ thuộc tối thiểu vào `Rect` (`PixelRect`), `Surface` (thay bằng buffer RGBA8/`TiledSurface`), `Homography` (80 dòng toán học ma trận 3×3) và `serde`.
   - Có sẵn solver nâng tứ giác 2D lên không gian 3D (`f² = −(v₁ − c)·(v₂ − c)` theo Hartley & Zisserman), tách mặt phẳng vuông góc gập cạnh (`Tear-off Plane` theo `Edge`), ánh xạ metric UV để `Paste` ảnh giữ đúng tỷ lệ, và `Clone Stamp` co kích thước vân theo độ sâu phối cảnh.

---

## Phase A — Camera Raw Filter (`Filter -> Camera Raw Filter...`)

### 1. Mục tiêu
Xây dựng phòng tối hậu kỳ ảnh toàn diện dạng Studio (Live Preview, Histogram RGB + cảnh báo cháy sáng/bết tối, Before/After split view, Presets) chạy giống hệt nhau trên cả `photon-painter-ctl`, `photon-painter-headless`, và `photon-painter` (GUI).

### 2. Thiết kế từng Tầng

#### Tier 1 (`crates/protocol`, `crates/core/src/engine/camera_raw.rs`, `crates/cli`)
- **`CameraRawParams` (`crates/protocol`)**:
  - **Basic**: `temperature` (`-100..=100`), `tint` (`-100..=100`), `exposure` (`-5.0..=5.0 EV`), `contrast` (`-100..=100`), `highlights` (`-100..=100`), `shadows` (`-100..=100`), `whites` (`-100..=100`), `blacks` (`-100..=100`), `texture` (`-100..=100`), `clarity` (`-100..=100`), `dehaze` (`-100..=100`), `vibrance` (`-100..=100`), `saturation` (`-100..=100`).
  - **Tone Curve**: Parametric (`highlights`, `lights`, `darks`, `shadows`) + Point Curves (`RGB`, `R`, `G`, `B`).
  - **Detail**: Sharpening (`amount`, `radius`, `detail`, `masking`) + Noise Reduction (`luminance`, `color`).
  - **Color Mixer (HSL)**: 8 kênh màu (`Red`, `Orange`, `Yellow`, `Green`, `Aqua`, `Blue`, `Purple`, `Magenta`) cho cả Hue, Saturation, Luminance.
  - **Color Grading**: Shadows / Midtones / Highlights (`hue`, `saturation`, `luminance`) + `blending`, `balance`.
  - **Effects**: Vignette (`amount`, `midpoint`, `roundness`, `feather`) + Film Grain (`amount`, `size`, `roughness`).
- **Commands**: `BeginCameraRaw`, `UpdateCameraRaw`, `CommitCameraRaw`, `CancelCameraRaw`, `ApplyCameraRaw` (áp trực tiếp 1-shot cho CLI/batch).
- **Engine `f32` Linear Pipeline (`crates/core/src/engine/camera_raw.rs`)**:
  - Chuyển sRGB8 $\rightarrow$ Linear RGB `f32` trước khi tính White Balance, Exposure, Tone Recovery (giảm banding màu), sau đó chuyển lại sRGB8 kèm dither nhẹ ở bước cuối.
  - **Highlights / Shadows**: Tách base luminance mịn (tránh quầng sáng/halo) để nén highlights hoặc kéo chi tiết vùng tối độc lập.
  - **Texture / Clarity / Dehaze**:
    - `Texture`: tăng/giảm dải chi tiết tần số trung-cao bằng difference-of-Gaussians đa bán kính không làm gắt cạnh thô.
    - `Clarity`: local midtone contrast.
    - `Dehaze`: ước lượng bản đồ truyền dẫn theo Dark Channel Prior tối ưu theo tile/box-min.
  - **Vibrance**: Bão hòa thích nghi ưu tiên vùng có độ bão hòa thấp và kìm hệ số cho dải tông da cam/đỏ.
  - **Detail & Effects**: Unsharp Mask có edge-masking, khử nhiễu Luma/Chroma trên hệ YCbCr, Vignette elip và Film Grain nhiễu hạt tất định theo tọa độ pixel.
  - **Diagnostics trả về Core**: Histogram 256-bin (`R`, `G`, `B`, `Luma`) + cờ clipping Highlight/Shadow phục vụ trực tiếp cho UI.
  - *(Mở rộng sau — RAW File Import)*: Đánh giá thêm crate `rawler` (pure Rust DNG/CR2/NEF/ARW demosaic) tại `crates/core/src/io.rs` để mở file RAW 12/14/16-bit vào thẳng Camera Raw session.
- **CLI**: `photon-painter-ctl filter camera-raw --doc <id> [--exposure ...] [--temp ...] [--clarity ...] [--preset ...]`.

#### Tier 2 & 3 (`crates/ui-components/src/camera_raw_ui.rs`, `crates/gui`)
- Studio Modal Layout (`SharpDialogSpec`, `dim_backdrop: false` hoặc full-frame studio tương tự `Liquify`):
  - **Panel phải (300–320px)**: Histogram RGB ở đầu (kèm nút bật cảnh báo Shadow/Highlight clipping ở 2 góc trên), các `sharp_toggle_section` gấp gọn (`Basic`, `Curve`, `Detail`, `Color Mixer`, `Color Grading`, `Effects`) với thanh trượt `sharp_scrubber` có dải màu trực quan (Temp xanh–vàng, Tint lục–tím).
  - **Thanh công cụ dưới/trái**: Toggle Before/After (`\` hoặc split view), Reset all, Save/Load Preset (Built-in Read-only + User Custom), Zoom/Pan đồng bộ `ViewportPool`, nút `OK` / `Cancel`.

### 3. Tiêu chí Kiểm chứng Phase A
- Unit tests `painter-core`: kiểm tra tính bảo toàn tông trung tính, tính đồng biến `Exposure`/`Temp`/`Vibrance`/`Vignette`, tính tất định khi chạy song song tile `rayon`, và 1 `HistoryTransaction` Undo/Redo sạch (`Cancel` = `0` rác Undo).
- Headless CLI: chạy `ApplyCameraRaw` trên ảnh mẫu qua `photon-painter-ctl`, kiểm tra pixel + histogram đổi đúng mong đợi.

---

## Phase B — Refine Edge / Select and Mask (`Select -> Select and Mask...`)

### 1. Mục tiêu
Cung cấp phòng tinh chỉnh biên vùng chọn chuyên nghiệp để tách **tóc bay, lông thú, lá cây, vải voan** mượt mà từ vùng chọn thô (hoặc từ kết quả `Remove Background`), xem trước trên nhiều nền khác nhau và xuất linh hoạt thành `Selection`, `Layer Mask` hoặc `New Layer with Mask`.

### 2. Thiết kế từng Tầng

#### Tier 1 (`crates/protocol`, `crates/core/src/engine/refine_edge.rs`, `crates/cli`)
- **`RefineEdgeParams` (`crates/protocol`)**:
  - `view_mode`: `MarchingAnts`, `Overlay` (đỏ mờ), `OnBlack`, `OnWhite`, `BlackAndWhite` (matte alpha), `OnLayers`.
  - `overlay_opacity_pct`: `0..=100`, `show_edge: bool`, `show_original: bool`.
  - **Edge Detection**: `radius_px: f32` (`0.0..=250.0`), `smart_radius: bool`.
  - **Global Refinements**: `smooth_px: u32`, `feather_px: f32`, `contrast_pct: u8`, `shift_edge_pct: i8` (`-100..=100`).
  - **Output Settings**: `decontaminate_colors: bool`, `decontaminate_amount_pct: u8`, `output_to`: `Selection` | `LayerMask` | `NewLayer` | `NewLayerWithMask`.
- **Commands**: `BeginRefineEdge`, `UpdateRefineEdgeParams`, `RefineEdgeStroke { kind, points, brush_size }`, `CommitRefineEdge`, `CancelRefineEdge`.
- **Engine (`crates/core/src/engine/refine_edge.rs`)**:
  - **Trimap & Unknown Band**:
    - Từ vùng chọn gốc (`SelectionMask`) tạo băng không xác định (`unknown`) quanh biên rộng `radius_px`.
    - Khi bật `smart_radius`, dùng bản đồ độ dốc biên Sobel (`smart_select.rs`) để co hẹp bán kính ở cạnh cứng (tay áo, đồ vật) và giữ rộng ở vùng chi tiết mảnh (tóc, lông).
  - **Local Color-Line Alpha Matting**:
    - Trên mỗi pixel trong dải `unknown` (và vùng mới quét bởi `RefineEdgeStroke`), lấy mẫu màu Foreground (`alpha == 255`) và Background (`alpha == 0`) lân cận gần nhất theo hướng pháp tuyến/màu gần nhất để giải `alpha = dot(I - B, F - B) / ||F - B||^2` + làm mịn có hướng dẫn theo ảnh gốc (**Guided Filter**).
  - **Cọ Refine Edge (`RefineEdgeBrush`) & Brush (`+`/`-`)**:
    - Vẽ bổ sung vào bản đồ `manual_unknown_mask` / `manual_fg_mask` / `manual_bg_mask`, chỉ tính lại alpha matting trong **ROI bounding box của nét cọ** (tốc độ phản hồi thời gian thực ngay cả trên ảnh 4K).
  - **Global Refinements Pipeline**: `Smooth` $\rightarrow$ `Feather` $\rightarrow$ `Contrast` (đường cong S giữ độ nét cạnh tóc nhưng loại nhiễu mờ) $\rightarrow$ `Shift Edge` (co/giãn biên bằng distance transform / morphological step).
  - **Decontaminate Colors**: Cho mọi pixel biên bán trong suốt (`0 < alpha < 255`), thay thế RGB gốc bị ám nền bằng màu Foreground thuần nội suy từ lân cận chắc chắn (`alpha >= 230`), áp dụng không phá hủy khi `output_to` là layer/mask mới.
  - **Preview Composite Generator**: Kết xuất trực tiếp buffer xem trước theo `view_mode` được chọn.
- **CLI**: `photon-painter-ctl select refine-edge ...` (`radius`, `smart-radius`, `feather`, `contrast`, `shift-edge`, `decontaminate`, `output-to`, `stroke-json`).

#### Tier 2 & 3 (`crates/ui-components/src/refine_edge_ui.rs`, `crates/gui`)
- Studio Workspace Modal (`SharpDialogSpec`):
  - **Tool rail trái**: `Quick Selection`, `Refine Edge Brush (R)`, `Brush +/- (B)`, `Lasso (L)`, `Hand (H)`, `Zoom (Z)` + Options bar gọn trên đỉnh (cỡ cọ, độ cứng, `+`/`-`).
  - **Inspector phải**: `View Mode` + `Show Edge` (`J`) / `Show Original` (`P`), `Edge Detection` (`Radius`, `Smart Radius`), `Global Refinements` (`Smooth`, `Feather`, `Contrast`, `Shift Edge`), `Output Settings` (`Decontaminate Colors`, `Amount`, `Output To`), nút `Clear Selection` / `Reset` / `OK` / `Cancel`.

### 3. Tiêu chí Kiểm chứng Phase B
- Unit tests `painter-core`: tạo ảnh tổng hợp có nền xanh + dải tóc/viền chuyển tiếp bán trong suốt $\rightarrow$ chạy `RefineEdge` với `radius_px` & `RefineEdgeStroke` $\rightarrow$ chứng minh vùng biên khôi phục alpha trung gian mượt, `Decontaminate Colors` loại bỏ màu nền khỏi viền bán trong suốt, và `CommitRefineEdge` cho cả 4 chế độ `output_to` (`Selection`, `LayerMask`, `NewLayer`, `NewLayerWithMask`) có Undo/Redo chuẩn xác.

---

## Phase C — Vanishing Point (`Filter -> Vanishing Point...`)

### 1. Mục tiêu
Cho phép định nghĩa **hệ thống lưới mặt phẳng phối cảnh 3D** trực tiếp trên ảnh/layer 2D (từ mặt phẳng 4 góc ban đầu cho đến các mặt phẳng gập góc `90°` hoặc góc tùy chỉnh gắn theo cạnh), sau đó **Clone Stamp, Heal, Brush, tô/dán vật thể từ clipboard (Marquee / Paste)** bám đúng phối cảnh và tỷ lệ xa-gần của mặt phẳng đó.

### 2. Thiết kế từng Tầng

#### Tier 1 (`crates/protocol`, `crates/core/src/engine/vanishing_point.rs`, `crates/cli`)
- **Cấu trúc Dữ liệu (`crates/protocol`)**:
  - `PerspectivePlaneSpec`:
    - `id: u64`, `parent_id: Option<u64>`, `attached_edge: Option<u8>` (`0..=3`: Top/Right/Bottom/Left của plane cha)
    - `corners: [[f32; 2]; 4]` (4 đỉnh trên tài liệu)
    - `fold_angle_deg: f32` (mặc định `90.0` khi tách mặt vuông góc mới)
    - `grid_spacing_px: u32` (khoảng chia lưới hiển thị & snap)
  - `VanishingToolMode`: `CreatePlane`, `EditPlane`, `Stamp`, `Brush`, `Marquee`, `Transform`, `Eyedropper`.
  - Commands: `BeginVanishingPoint`, `AddPerspectivePlane`, `FoldPerspectivePlane`, `UpdatePerspectivePlane`, `VanishingStampStroke`, `VanishingBrushStroke`, `VanishingPasteTransform`, `VanishingFillMarquee`, `CommitVanishingPoint`, `CancelVanishingPoint`.
- **Engine Hình học & Chuyển đổi (`crates/core/src/engine/vanishing_point.rs`)**:
  - **Solver Homography 3×3 (`H: plane_local (u, v) -> canvas (x, y)`) & Nghịch đảo `H^-1`**:
    - Giải hệ tuyến tính 8 phương trình từ 4 cặp điểm tương ứng (Gaussian elimination với partial pivoting trên `f64` để đảm bảo chính xác số học).
    - Kiểm tra tính hợp lệ hình học (`PlaneValidation`: `Valid` [xanh cyan], `SteepPerspective` [vàng] khi định thức/góc tụ quá gắt, `InvalidSelfIntersecting` [đỏ] khi tứ giác lõm hoặc 3 điểm thẳng hàng — từ chối dựng mặt phẳng con trên plane đỏ).
  - **Dựng Mặt phẳng Gập Góc (`Fold / Tear-off Plane`)**:
    - Ước lượng tiêu cự tương đối & pháp tuyến 3D của plane cha từ ma trận Homography `H` (giả định tâm quang học tại tâm tài liệu); xoay vector cơ sở theo cạnh gắn `attached_edge` một góc `fold_angle_deg` (`90°` mặc định) rồi chiếu lại thành 4 đỉnh `corners` 2D tự nhiên.
  - **Không gian UV Thống nhất & Clone / Brush / Marquee trong Phối cảnh**:
    - Mỗi điểm chuột `(x, y)` trên canvas được tìm mặt phẳng chứa nó rồi chuyển qua `H^-1` sang tọa độ phẳng chuẩn hóa `(u_mm, v_mm)` của mặt phẳng đó (tính theo mét/pixel chuẩn từ mặt phẳng gốc để kích thước vật thể không bị lệch khi bắc cầu qua 2 mặt phẳng vuông góc!).
    - **Perspective Clone Stamp & Heal**: Offset nguồn–đích được tính trong **không gian phẳng `(u, v)`** thay vì `(x, y)` 2D $\rightarrow$ càng kéo ra xa điểm tụ, bước nhảy & bán kính stamp tự động co theo Jacobian cục bộ của `H`, vẫn giữ tùy chọn `Heal` hòa trộn độ sáng biên như `SpotHealing`.
    - **Perspective Marquee / Paste / Transform**: Vùng chữ nhật hay ảnh dán từ clipboard được rasterize qua lưới phẳng trước rồi ánh xạ ngược từng pixel trong bounding quad bằng `H^-1` kèm nội suy Bilinear/Bicubic chuẩn xác.
  - **Commit**: Ghi đè các tile đã thay đổi lên layer Paint đích dưới dạng `1` `HistoryTransaction` (`PixelPatchUndo`).
- **CLI**: `photon-painter-ctl filter vanishing-point ...` (nhận chuỗi plane JSON, lệnh clone/brush/paste theo UV hoặc canvas, và `commit`).

#### Tier 2 & 3 (`crates/ui-components/src/vanishing_point_ui.rs`, `crates/gui`)
- Studio Workspace Modal (`SharpDialogSpec`):
  - **Tool rail trái**: `Edit Plane (V)`, `Create Plane (C)`, `Marquee (M)`, `Stamp (S)`, `Brush (B)`, `Transform (T)`, `Eyedropper (I)`, `Hand (H)`, `Zoom (Z)`.
  - **Options Bar trên đỉnh**: Tool-specific controls (`Grid Size`, `Angle` khi chọn edge gập, `Diameter`, `Hardness`, `Opacity`, `Heal: Off / Luminance / On`, `Flip/Flop` cho vật thể dán).
  - **Canvas Overlay**: Vẽ lưới phối cảnh trên các plane với màu trạng thái **Cyan / Yellow / Red**, handle 4 góc, handle kéo tách cạnh (khi giữ `Ctrl + Drag` trên midpoint cạnh của plane hợp lệ), cursor vòng elip biến dạng theo góc phối cảnh cục bộ tại con trỏ.

### 3. Tiêu chí Kiểm chứng Phase C
- Unit tests `painter-core`:
  - Kiểm tra homography khứ hồi `H(H^-1(p)) ≈ p` trong sai số `< 1e-4`.
  - Kiểm tra `PlaneValidation` phân biệt đúng tứ giác lồi hợp lệ vs tứ giác lõm/chéo hình nơ (`InvalidSelfIntersecting`).
  - Kiểm tra **Perspective Clone Stamp**: nhân bản một ô vuông/họa tiết dọc theo hành lang phối cảnh hút sâu $\rightarrow$ kích thước họa tiết được nhân bản thu nhỏ đúng theo tỷ lệ phối cảnh, và Undo/Redo khôi phục bit-exact pixel gốc.
- Headless CLI: kịch bản tạo plane 4 góc $\rightarrow$ dán/clone trên mặt phẳng phối cảnh $\rightarrow$ commit $\rightarrow$ xuất PNG kiểm chứng trực quan.
