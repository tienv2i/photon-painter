# Phân tích Tái sử dụng từ `photocraft` & Lộ trình Nâng cấp Sidebar Phải (`photon-painter`)

- **Ngày lập**: 2026-12-06
- **Mục tiêu**: Đánh giá khách quan các crate/module mã nguồn mở từ `storytold/photocraft` (`MIT OR Apache-2.0`) và các lỗi phát hiện qua rà soát issue Tracker để rút ngắn thời gian phát triển cho `photon-painter`, **tuyệt đối không phá vỡ** `photon-framework` (`fw-*`, `comp-*`), `egui` chuẩn, `.ora`, và kiến trúc 2 Mặt phẳng / CLI-First (`AGENTS.md`).

---

## 1. Nguyên tắc Ranh giới Kiến trúc ("Không phá Photon")

1. **Không kéo nguyên crate UI, Document hay GPU của PhotoCraft**:
   - **`photocraft-ui-egui` & `craft` (`craft::ui`)**: phụ thuộc fork `egui` riêng của `craft` và `craft-tracked`; kéo vào sẽ xung đột trực tiếp với `comp-egui-kit`, `comp-egui-viewport`, và bộ widget chuẩn tại [`crates/ui-components`](../crates/ui-components).
   - **`photocraft-doc`, `photocraft-ops`, `photocraft-compose`, `photocraft-format` (`.pcraft`)**: xung đột với `PainterCore` (`CoreDocumentRuntime`, `TiledSurface`, `HistoryTransaction`), `Journal` replay (`0-divergence`), và định dạng `.ora`.
   - **`photocraft-gpu` & `photocraft-io` nguyên khối**: gắn với pipeline `wgpu` và `craft-psd`.
2. **Chỉ kéo crate độc lập hoặc port từng thuật toán Pure-Rust (`0%` `egui`, `MIT OR Apache-2.0` kèm attribution)**:
   - Mọi tính năng mới giữ nguyên thứ tự triển khai: `protocol` $\rightarrow$ `core` $\rightarrow$ `cli`/`mcp` $\rightarrow$ `ui-components` $\rightarrow$ `gui`.

---

## 2. Phân loại Thành phần Có thể Kéo / Port An toàn

### 2.1. Kéo trực tiếp (Độc lập cao, ROI lớn)

| Thành phần nguồn | Khả năng kéo | Tác động & Vị trí đích trong `photon-painter` |
|---|---|---|
| **`photocraft-tablet`** (`../photocraft/crates/tablet`) | Kéo thẳng (`0` dep vào `photocraft-*` / `craft-*`; dùng `x11rb` XInput2, AppKit, WinTab) | Cắm vào Tier 3 (`crates/gui`) để đọc **áp lực bút Wacom/tablet, độ nghiêng (tilt), xoay bút & đầu tẩy**, đẩy thẳng vào `StrokePoint.pressure` của `PainterCore`. |
| **`photocraft-raw`** (`../photocraft/crates/raw`) + **`craft-develop::camera_raw`** (`../photocraft/crates/algo/src/camera_raw.rs`) | Rất cao (~70–85% lõi `photon-raw`, `#![forbid(unsafe_code)]`, `0%` `egui`) | Đưa vào Tier 1 (`crates/raw` hoặc `crates/core`): giải mã **DNG, CR2, NEF, ARW, RW2, ORF, RAF, 3FR/FFF** + demosaic & đầy đủ **Camera Raw Filter** (`Temp/Tint`, `Exposure`, `Highlights/Shadows`, `Whites/Blacks`, `Texture/Clarity/Dehaze`, `Vibrance`, `8-band HSL`, `Color Grading`, `Curves`, `Sharpen/Denoise`, `Grain`, `Vignette`). |

### 2.2. Port thuật toán Pure-Rust vào `crates/core/src/engine/`

| Nhóm tính năng | Module tham khảo (`photocraft`) | Hướng tích hợp vào `photon-painter` |
|---|---|---|
| **Vanishing Point** | `algo/src/vanishing.rs` + `Homography` (`transform.rs`) | ~80% lõi hình học gọn nhẹ (`f² = -(v1-c)·(v2-c)`, gập cạnh vuông góc, metric UV paste & perspective clone) port sang `PixelRect` / `TiledSurface`. |
| **Refine Edge (Select & Mask)** | `algo/src/matting.rs` + `matting/{brush.rs, morphology.rs}` | Port Guided Filter (`α ≈ aᵀI + b`), Smart Radius, Color-Line Refine Brush, morphology bát giác, Shift Edge (`49^(shift/100)`), và Decontaminate Colors sang `SelectionMask` / RGBA8. |
| **Inpaint & Content-Aware nâng cao** | `algo/src/content_aware/` + `inpaint.rs` | Nâng cấp `SpotHealing` / Content-Aware Fill đa thang. |
| **Line-Art & Bộ lọc ảnh** | `algo/src/{color_to_alpha.rs, lens.rs, lcp.rs, distort*, stylize*, hdr.rs, gallery.rs}` | Bổ sung `Color to Alpha` tách nền Line Art và các bộ lọc mới cài qua trait `PixelFilter` + `FilterPreviewSession`. |
| **Cọ vẽ chuyên sâu** | `paint/src/{bg_erase.rs, replace.rs, mixer.rs, mixer/}` | Thêm `Background Eraser`, `Color Replacement Brush`, và `Mixer Brush` (sơn ẩm Wet/Load/Mix/Flow). |
| **Typography & Vector Trace** | `text/src/{warp.rs, area.rs, optical.rs}`, `vector/src/trace.rs` | Mở rộng `VectorTextData` thêm Text Warp (Arc/Wave/Bulge), Area Text tự ngắt dòng, Optical Kerning, và Image Trace sang Bézier path. |

> Chi tiết lộ trình 3 tính năng lớn (`photon-raw` Camera Raw, Refine Edge, Vanishing Point) xem tại [vanishing-point-refine-edge-camera-raw.md](plans/vanishing-point-refine-edge-camera-raw.md).

---

## 3. Đề xuất Port Cơ chế Quản lý Sidebar Bên phải (Pure Tier 2 — `0%` `craft`)

Mặc dù **không kéo code `craft::behavior::dock` / `panel_docking.rs`**, có thể port toàn bộ các cơ chế UX hiệu quả sang [`crates/ui-components/src/panel.rs`](../crates/ui-components/src/panel.rs), [`sidebar.rs`](../crates/ui-components/src/sidebar.rs) và `WorkspaceUiState` bằng Rust thuần (~300–500 dòng theo chuẩn [UI_GUIDELINES.md](UI_GUIDELINES.md)):

1. **Thu gọn Cột phải thành Thanh Icon dọc + Flyout (`Collapsed Column -> Icon Strip`)**:
   - Nút gập `>>` thu toàn bộ dock phải thành thanh icon ~32px (`Color`, `Layers`, `Channels`, `Properties`, `History`...); bấm icon bật bảng **Flyout** nổi ngay bên cạnh và tự thu lại khi bấm ra ngoài để tối đa hóa không gian vẽ.
2. **Docking Linh hoạt & Workspace Presets (`Window -> Workspace`)**:
   - Chuyển cấu trúc 3 section tĩnh ở [`right_sidebar.rs`](../crates/gui/src/app/right_sidebar.rs) sang `PanelRegistry` + cây layout: hỗ trợ 2 cột dock phải (cột chính + cột icon phụ), kéo đổi tab, đóng/mở từng panel riêng lẻ, **Undock thành cửa sổ nổi (`SharpDialogState`)**, và lưu/reset **Workspace Preset** (`Painting`, `Photography`, `Vector`, `Reset`).
3. **Tương tác Mask Thumbnail Kép trên dòng Layer (`mask_thumbs_ui` pattern)**:
   - Tận dụng hệ thống Layer Thumbnail vừa hoàn thiện để hiển thị ô thumbnail grayscale thứ 2 khi Layer có Mask, kèm thao tác nhanh: `Shift+Click` bật/tắt mask, `Alt+Click` / `Shift+Alt+Click` xem mask trắng-đen / phủ đỏ Rubylith, `Ctrl+Click` nạp vùng chọn từ mask, và `Double-Click` mở Refine Edge.
4. **Thanh Lọc Layer Đa tiêu chí (`layer_filter_ui` pattern)**:
   - Mở rộng ô lọc tên ở bảng `Layers` thêm nút lọc theo loại (`Paint`, `Vector`, `Text`, `Group`, `Fill`), `FX`, khóa, và `Color Label`.
5. **Nâng cấp Panel Con Bên phải**:
   - **`Histogram` panel**: tái sử dụng `compute_histogram_rgba` ở `painter-core` hiển thị RGB/Luma live + thông số vùng đang rà.
   - **`Navigator` panel**: tái sử dụng `doc_display_proxy` làm minimap + khung đỏ kéo pan trực tiếp.
   - **`History` panel dạng Timeline**: click nhảy tới bất kỳ trạng thái nào trong `undo_by_doc`.
   - **`Properties` theo ngữ cảnh**: tự hiển thị thông số Document / Mask / Vector shape / Text đang chọn.

---

## 4. Ghi chú Đối chiếu Issue `storytold/photocraft` (Non-PSD)

- **Đã kiểm tra an toàn (không bị dính)**: Gradient Map live preview (`#21388`), kéo thả layer vào Group đang đóng (`#21376`), Brush preset trùng tên chọn theo ID (`#21365`), Unsharp Mask radius số thực `f32` (`#21341`), Layer Style cố định kích thước khi chuyển tab (`#21339`), giữ `[`/`]` auto-repeat (`#21330`), Edit menu alignment (`#21378`), Brush outline cursor sau resize (`#21345`), Pixel Grid trên vùng trong suốt (`#21110`), và Space-pan trong Polygonal Lasso (`#21310`).
- **Đã phát hiện & vá ngay trong Wave 15**: Chống lặp `Event::Cut`/`Copy`/`Paste` và phím tắt one-shot khi giữ phím (`#21320`), đồng bộ phím `Backspace` xóa vùng chọn/layer với `Delete` (`#21361`) tại [`crates/gui/src/app/shortcuts.rs`](../crates/gui/src/app/shortcuts.rs).
- **Cần theo dõi thêm**: Crop uncrop xem trước pixel ngoài biên trước khi Apply trên layer `TiledSurface` (`#21281`) — sẽ xử lý khi cắt tiếp Giai đoạn 5 GPU/compositor.
