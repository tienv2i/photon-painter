# Plan: Chuẩn hoá toàn bộ Bộ Tool, Điều khiển & Hành vi theo Krita Paint

> **Status**: Active Plan (5 Waves)
> **Restore Point**: `restore/2026-12-26-0265038` (`0265038`)
> **Decision**:
> 1. Chuẩn hoá toàn bộ ứng dụng theo **1 chuẩn Krita Paint duy nhất** (bỏ phân nhánh Photoshop/Hybrid trong UI & runtime; giữ tương thích đọc ngược file settings cũ).
> 2. Chuyển bố cục **ToolRail** sang chuẩn **Krita Toolbox** (Vector/Text → Vẽ/Tô → Transform/Move/Crop → Điều hướng → Vùng chọn).
> 3. Thực hiện theo 5 Wave độc lập; mỗi Wave kết thúc bằng `cargo xtask ci` xanh + 1 atomic commit.

---

## Wave 1 — Hợp nhất Điều khiển Krita duy nhất, Phím tắt & Bố cục ToolRail Krita (`L1` + `L2` + `L6`)

### 1.1 Hợp nhất 1 chuẩn điều khiển Krita (`L1` `engine-ui`, `L6` `ui-iced-painter`)
- Gỡ bỏ lựa chọn `Photoshop` / `Hybrid` khỏi Settings Dialog (`crates/engine-ui/src/handlers.rs`) và chuẩn hoá mọi hành vi canvas về 1 chuẩn Krita Paint duy nhất (giữ `#[serde(default)]` / fallback về `Krita` khi đọc `settings.json` cũ để không lỗi upgrade).
- Hợp nhất các nhánh điều khiển trong `input.rs`, `shortcuts.rs`, `workspace.rs`, `lib.rs`:
  - **Scroll wheel**: Cuộn thường = Zoom; `Shift+Scroll` = Pan ngang; `Ctrl+Scroll` = Pan dọc.
  - **Canvas Navigation**: `Space+Drag` / `Middle-Drag` = Pan; `Ctrl+Space+Drag` / `Ctrl+Middle-Drag` = Smooth Zoom; `Shift+Space+Drag` / `Shift+Middle-Drag` = Xoay canvas; `1` = 100%, `2` = Fit, `4`/`6` = Xoay ±15°, `5` = Reset xoay, `M` = Mirror, `W` = Wrap-Around, `Tab` = Canvas-Only, Chuột phải = Pop-up Palette.
  - **Phím tắt công cụ chuẩn Krita**:
    - `T` = **Move Tool**, `Shift+T` = **Type Tool**, `Ctrl+T` = **Transform Tool** (Free Transform)
    - `B` = **Freehand Brush** (`Shift+B` = Vector Brush), `E` = **Toggle Eraser Mode**, `V` = **Line Geometry** (Brush Line)
    - `F` = **Fill Bucket** (`Shift+F` = Enclose & Fill / Outline Fill), `G` = **Gradient Tool**, `C` = **Crop Tool**
    - `I` = **Color Sampler (Eyedropper)**, `P` = **Bézier Pen** (`Shift+P` cycle), `A` = **Select Shapes (`PathSelect`)** (`Shift+A` cycle `DirectSelect` / `Blend`), `U` = **Shape** (`Shift+U` cycle)
    - `L` = **Lasso** (`Shift+L` cycle), `Shift+M` = **Marquee** cycle, `Shift+W` = **Contiguous/Quick Select** cycle
    - `Ctrl+Shift+A` và `Ctrl+D` = **Deselect**; `Ctrl+A` = Select All; `Ctrl+Shift+I` = Invert Selection
    - `X` = Swap FG/BG, `D` = Reset FG/BG, `Q` = Quick Mask, `[` / `]` = Brush Size, `Shift+[` / `Shift+]` = Hardness, `/` = Lock Alpha, `F5` = Brush Settings.

### 1.2 Bố cục ToolRail theo chuẩn Krita Toolbox (`L2` `tools.rs`, `L6` `sidebar_snapshot.rs`)
Sắp xếp lại `TOOL_SECTIONS` thành 5 nhóm chuẩn Krita (lưới 2 cột):
1. **Vector & Chữ**: `PathSelect` (Select Shapes) | `DirectSelect` (Edit Shapes), `Type` | `Pen`, `Shape` | `Blend`
2. **Vẽ & Tô**: `Brush` | `Eraser`, `FillBucket` | `Gradient`, `Eyedropper` | `CloneStamp`, `SpotHealing` | `Blur`, `Dodge`
3. **Biến đổi & Di chuyển**: `Transform` | `Move`, `Crop`
4. **Điều hướng**: `Zoom` | `Hand`, `RotateView`
5. **Vùng chọn**: `MarqueeRect` | `Lasso`, `QuickSelect` | `SelectionBrush`

### DoD Wave 1
- ToolRail đủ 22 nút chính, đúng 5 nhóm chuẩn Krita, tooltip + phím tắt đúng ở cả `En`/`Vi`, 1-cột & 2-cột, cuộn mượt ở `640×420`.
- Tests shortcuts + settings compat + `cargo xtask ci` xanh → **Commit Wave 1**.

---

## Wave 2 — Chuẩn hoá Move Tool & Transform Tool theo Krita (`L2` + `L6`)

### 2.1 3 Chế độ Move Tool chuẩn Krita (`L2` `tools.rs`, `move_ops.rs`, `commands/layer.rs`, `i18n.rs`)
- Thêm `MoveMode`:
  1. `CurrentLayer` *(mặc định chuẩn Krita — kéo trực tiếp layer hiện tại, không nhảy nhầm layer khi paint)*
  2. `ContentLayer` *(tự bắt layer có pixel/vector dưới con trỏ)*
  3. `WholeGroup` *(di chuyển toàn bộ group chứa layer được click)*
- Giữ tương thích ngược tham số `auto_select` và `target` trong `painter.move.options.set` song song với `mode: "current_layer" | "content_layer" | "whole_group"` cho CLI/MCP.
- Chuẩn hoá phím bổ trợ trên Move Tool (`input/move_input.rs`):
  - `Ctrl+Click/Drag`: tạm đảo `CurrentLayer` ↔ `ContentLayer`.
  - `Ctrl+Alt+Click`: xoay vòng chọn các layer chồng nhau tại vị trí con trỏ.
  - `Shift+Click`: thêm/bớt multi-select; `Shift+Drag`: khoá trục (8 hướng / 45°).
  - `Alt+Drag`: nhân bản và di chuyển trong 1 bước Undo.
  - Kéo từ vùng trống (khi không ở `CurrentLayer` hoặc giữ `Ctrl`): vẽ khung Layer Marquee (`painter.layer.selectRect`).

### 2.2 Gộp 1 bước Undo nguyên tử khi Move/Nudge vùng chọn Raster (`L2` + `L6`)
- Tích hợp `extract_selection: "cut" | "copy"` vào `painter.layer.moveBegin` và `painter.layer.move` để kéo hoặc bấm phím mũi tên trên vùng chọn raster chỉ tạo **1 bước Undo duy nhất**; `moveCancel` (hoặc kéo `0 px`) hoàn tác sạch cả phần tách vùng chọn, không để lại layer rác.

### 2.3 Toạ độ `X / Y` trực tiếp trên Move Options Bar (`L2` + `L6`)
- Thêm lệnh `painter.layer.moveTo` (`x`, `y` theo góc trên-trái bounding box của đối tượng đang chọn, đầy đủ `params_schema` + undoable).
- Hiển thị `X` và `Y` (`CompactScrubber`) trên Move Options Bar, cùng dropdown 3 chế độ `MoveMode`, nhóm Transform modes, Align/Distribute, Show Transform Controls, Snap.

### DoD Wave 2
- Headless tests: 3 `MoveMode`, 1-step Undo cho move/nudge/cancel trên raster selection, `painter.layer.moveTo`, tương thích ngược `painter.move.options.set`.
- UI tests: `Ctrl`/`Ctrl+Alt`/`Shift`/`Alt` trên Move Tool, EN/VI Options Bar width.
- `cargo xtask ci` xanh → **Commit Wave 2**.

---

## Wave 3 — Chuẩn hoá Selection Tools & Vector Select/Edit Shapes (`L1` + `L2` + `L4`–`L6`)

### 3.1 Chế độ Boolean thứ 5: `Symmetric Difference (XOR)` (`L1` + `L2` + `L5` + `L6`)
- Thêm `SelectOp::Xor` (`"xor"`) vào `SelectionMask::combine`, toàn bộ `painter.select.*` schemas (`rect`, `lasso`, `magic_wand`, `quick`, `similarColor`, `object`, `options.set`), `IconId::SelectXor`, EN/VI i18n và Selection Options Bar.

### 3.2 Kéo viền vùng chọn (`outlineMove`) thống nhất & `Space+Drag` Marquee (`L6`)
- Mở rộng kéo viền vùng chọn (`painter.select.outlineMove*`) từ `MarqueeRect` sang cả `Lasso` (khi không có draft đang vẽ) và `QuickSelect` (`MagicWand` / `SimilarColor`) khi bấm bên trong vùng chọn ở chế độ `Replace` không modifier; hỗ trợ giữ `Shift` khoá trục khi kéo viền.
- Hỗ trợ giữ `Space` trong lúc đang kéo `MarqueeRect` / `MarqueeEllipse` để dời khung chọn live theo con trỏ (0 `refresh_snapshot()`, thuần GPU overlay).

### 3.3 `PathSelect` (Select Shapes Tool) & gọn hoá Selection Options Toolbar (`L6`)
- Đảm bảo `PathSelect` luôn hiển thị tay cầm Transform bounding-box trực tiếp cho vector/multi-vector đang chọn, độc lập với toggle `Show Transform Controls` của Move Tool.
- Rà soát & thống nhất thứ tự control trên Selection Options Toolbar (`Marquee`, `Lasso`, `QuickSelect`), bỏ nút lặp và đảm bảo độ rộng không cắt chữ `En`/`Vi`.

### DoD Wave 3
- Headless tests: `SelectOp::Xor` trên mọi lệnh selection.
- UI tests: outline drag trên Lasso/Wand + `Shift` khoá trục, `Space+Drag` Marquee, `PathSelect` direct handles, EN/VI toolbar layout.
- `cargo xtask ci` xanh → **Commit Wave 3**.

---

## Wave 4 — Chuẩn hoá Vẽ, Tô, Gradient, Color Sampler & Điều hướng Krita (`L2` + `L6`)

- **Color Sampler nhanh (`Ctrl+Click`) thống nhất**: mở rộng `Ctrl+Left-Click` lấy mẫu màu từ `Brush`/`Eraser` sang cả `FillBucket`, `OutlineFill`, `Gradient`, `CloneStamp`, `SpotHealing`, `Blur`, `Dodge` (đúng hành vi Krita: giữ `Ctrl` trên mọi công cụ vẽ/tô đều lấy mẫu màu tức thời + hiển thị cursor Eyedropper).
- **Brush / Eraser / Line ergonomics**: đảm bảo `E` bật/tắt Eraser Mode đồng bộ icon/badge, `V` chuyển Brush Line mượt và `B` quay về Freehand Brush ngay, `Shift+Left-Drag` resize brush chính xác ở mọi mức zoom & xoay canvas.
- **Pop-up Palette & Right-Click Isolation**: kiểm tra chuột phải mở Pop-up Palette sạch trên mọi công cụ vẽ/chọn/di chuyển (không bao giờ vẽ/chọn/commit nhầm), và đóng mượt bằng `Esc` hoặc click ngoài.

### DoD Wave 4
- UI regression tests cho `Ctrl+Click` color sampling trên Fill/Gradient/Brush, `V`→`B` geometry switch, `E` eraser toggle, Pop-up Palette isolation.
- `cargo xtask ci` xanh → **Commit Wave 4**.

---

## Wave 5 — Kiểm thử tổng thể, Đồng bộ Tài liệu & Archive

- Cập nhật [AGENTS.md](file:///home/huynhat/Projects/photon-painter/AGENTS.md) (§5.8), [.agents/skills/photon-canvas-ux/SKILL.md](file:///home/huynhat/Projects/photon-painter/.agents/skills/photon-canvas-ux/SKILL.md), [docs/shortcuts.md](file:///home/huynhat/Projects/photon-painter/docs/shortcuts.md), và [docs/UI_GUIDELINES.md](file:///home/huynhat/Projects/photon-painter/docs/UI_GUIDELINES.md) phản ánh chuẩn Krita Paint thống nhất.
- Xác minh CLI/MCP schema parity cho mọi lệnh mới/cập nhật, EN/VI i18n 100%, `cargo xtask ci` xanh hoàn toàn.
- Chuyển kế hoạch sang `docs/plans/archive/krita-full-standardization.md` và commit Wave 5.
