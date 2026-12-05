# Plan: Vector Shape/Path as Independent Sub-Layers + Full Layer Copy/Paste Data

## Mục tiêu kiến trúc
1. **Mỗi Shape / Path / Text hoạt động tương đương 1 layer độc lập** (có tên, ẩn/hiện, khóa, opacity, blend mode, thứ tự z-order, chọn trực tiếp từ panel Layers hoặc canvas, copy/paste/duplicate/xóa độc lập).
2. **Mỗi Vector Layer đóng vai trò như một Group chứa nhiều Shape/Path/Text** (có thể thu gọn/mở rộng trong bảng Layers, kéo cả cụm khi chọn Vector Layer gốc, hoặc chọn & thao tác từng con bên trong).
3. **Bổ sung dữ liệu Copy / Paste Layer đầy đủ** cho cả Paint Layer, Vector Layer (kèm toàn bộ danh sách `VectorShapeItem`), và Group Layer (kèm cây con), dùng được từ bảng Layers và luồng clipboard nội bộ.

---

## Phần 1 — Tier 1 Data Model & Rendering Engine (`crates/protocol` + `crates/core`)

### 1.1. Mở rộng thuộc tính kiểu layer cho `VectorShapeItem`
**File:** [crates/core/src/engine/vector.rs](../../crates/core/src/engine/vector.rs)
- Thêm các trường vào `VectorShapeItem` với `#[serde(default = ...)]` để tương thích ngược hoàn toàn với file `.ora` cũ:
  - `name: String` (tự sinh theo loại hình: `"Rectangle 1"`, `"Ellipse 2"`, `"Path 3"`, `"Text 4"`, fallback sạch nếu mở `.ora` cũ)
  - `visible: bool` (mặc định `true`)
  - `locked: bool` (mặc định `false`)
  - `opacity_pct: u8` (mặc định `100`, phạm vi `0..=100`)
  - `blend_mode: BlendMode` (mặc định `BlendMode::Normal`)
- Cập nhật các constructor (`from_line`, `from_rect`, `from_ellipse`, `from_polygon`, `from_star`, text constructor) để khởi tạo sẵn các giá trị mặc định.

### 1.2. Composite từng Shape theo `visible`, `opacity_pct` & `blend_mode`
**File:** [crates/core/src/engine/vector.rs](../../crates/core/src/engine/vector.rs)
- Trong `render_vector_layer_rgba_with_text(...)`:
  - Bỏ qua item có `visible == false`.
  - Item có `opacity_pct == 100 && blend_mode == BlendMode::Normal`: giữ fast-path vẽ thẳng.
  - Item có `opacity_pct < 100 || blend_mode != BlendMode::Normal`: rasterize item ra scratch buffer rồi composite lên buffer của Vector Group bằng `blend_mode` và `opacity_pct / 100.0` (tái sử dụng `crates/core/src/engine/blend.rs`).
- Cập nhật `combined_vector_bounds`, `rasterize_vector_items_to_selection_mask`, và hit-testing để tự động bỏ qua item `visible == false` (và skip edit/move khi `locked == true`).

### 1.3. Chuẩn hóa dữ liệu Copy / Paste Layer (Tier 1 struct thuần)
**File:** [crates/core/src/engine/clipboard.rs](../../crates/core/src/engine/clipboard.rs)
- Định nghĩa cấu trúc dữ liệu `LayerClipboardEntry` / `LayerClipboardBundle`:
  - Chứa `Vec<CopiedLayerNode>` theo đúng thứ tự cây (hỗ trợ 1 Layer đơn hoặc 1 Group kèm toàn bộ con bên trong):
    - `meta: LayerItem` (tên, `kind`, `opacity_pct`, `fill_pct`, `blend_mode`, `visible`, `locked`, `alpha_locked`, `inherit_alpha`, `color_label`, `fill_rgba`, quan hệ cha-con tương đối trong bundle)
    - `pixels: Option<(u32, u32, Vec<u8>)>` (cho `Paint` / mask raster)
    - `vector_items: Option<Vec<VectorShapeItem>>` (cho `Vector` group)
    - `selection_mask: Option<Vec<u8>>` (nếu là mask layer)
- Helper tạo ID mới khi Paste Layer để chèn nguyên cấu trúc layer/group lên trên layer đang active và tạo **1 Undo transaction** hoàn chỉnh.

---

## Phần 2 — Tier 2 UI Components (`crates/ui-components`)

### 2.1. Hiển thị cây `Vector Group -> Shape Sub-rows` trong bảng Layers
**File:** [crates/ui-components/src/chrome.rs](../../crates/ui-components/src/chrome.rs) & [crates/ui-components/src/icons.rs](../../crates/ui-components/src/icons.rs)
- Mở rộng `KritaLayerRowSpec`:
  - Cho phép `Vector` Layer hiển thị mũi tên **Expand / Collapse chevron** giống `Group` (`can_expand: bool` = `is_group || is_vector`).
  - Thêm sub-row `VectorShapeSubRowSpec` (tái sử dụng geometry `krita_layer_row`, thụt lề `depth + 1`):
    - **Indicator bar** nối với Vector Group cha để phân biệt trực quan với Paint/Group thông thường.
    - **Eye toggle** (ẩn/hiện từng shape độc lập).
    - **Icon SVG theo loại** (`Shape`, `PenTool`, `Text`) + tên shape (double-click / `F2` đổi tên trực tiếp).
    - **Lock toggle** (khóa chọn/di chuyển/sửa node cho riêng shape đó).
    - Trạng thái `selected` highlight đồng bộ với canvas.
- Giữ chuẩn Tier 2: `CornerRadius::ZERO`, `Shadow::NONE`, `1px` borders, 100% SVG `PainterIcon`.

### 2.2. Cập nhật nhãn i18n
**File:** [crates/ui-components/src/i18n.rs](../../crates/ui-components/src/i18n.rs)
- Thêm chuỗi menu ngữ cảnh: `Copy Layer`, `Paste Layer`, `Duplicate Shape`, `Move Shape Up`, `Move Shape Down`, `Bring to Front`, `Send to Back`, `Extract to New Vector Layer`.

---

## Phần 3 — Tier 3 Tích hợp Shell, Layers Panel, Tool & Clipboard (`crates/gui`)

### 3.1. State chọn Sub-Item đồng bộ 2 chiều giữa Layers Panel ↔ Move / Path Tool
**File:** [crates/gui/src/app.rs](../../crates/gui/src/app.rs) & [crates/gui/src/move_tool.rs](../../crates/gui/src/move_tool.rs)
- Đồng bộ chọn con `(layer_id, item_id)` hai chiều:
  - **Layers Panel**:
    - Click vào hàng **Vector Layer** (Group): đặt `active_layer_id = lid`, chọn toàn bộ vector layer (`MoveTarget::Layer(lid)`), thanh Opacity/Blend chỉnh cho cả Vector Group.
    - Click vào hàng **Shape/Path con** (`item_id` bên trong `lid`): đặt `active_layer_id = lid`, chọn `MoveTarget::VectorObject { layer_id: lid, item_id }` + `select_shape_tool.selected_ids` (`Ctrl+Click` chọn nhiều, `Shift+Click` chọn dải); thanh Opacity/Blend chỉnh trực tiếp `opacity_pct` + `blend_mode` của riêng Shape đó.
  - **Canvas (`Move Tool` / `Path Selection` / `Direct Selection`)**:
    - Click chọn shape trên canvas tự động highlight hàng con tương ứng trong bảng Layers.
    - Tôn trọng `shape.locked` và `!shape.visible` khi hit-test xuyên layer trên canvas.

### 3.2. Context Menu & Reorder trên hàng Shape con
**File:** [crates/gui/src/app.rs](../../crates/gui/src/app.rs)
- Right-click lên hàng Shape con trong bảng Layers:
  - `Copy` (`Ctrl+C`), `Duplicate`, `Rename` (`F2`), `Delete` (`Del`)
  - `Bring to Front` / `Move Up` / `Move Down` / `Send to Back` (cập nhật thứ tự trong `Vec<VectorShapeItem>` kèm `VectorLayerPatch` Undo)
  - `Extract to New Vector Layer` (tách riêng shape thành 1 Vector Layer mới)
  - `Convert to Paint Layer` (rasterize riêng shape thành Paint Layer mới)

### 3.3. Hoàn thiện dữ liệu Copy / Paste Layer & sửa Duplicate Vector Layer
**File:** [crates/gui/src/app.rs](../../crates/gui/src/app.rs)
1. **Sửa `duplicate_layer_with_pixels`**: bổ sung clone cả `vector_layers` (cấp `id` mới cho từng `VectorShapeItem` bản sao) khi nhân đôi Vector Layer (`Ctrl+J`, Alt-drag, hoặc menu Duplicate Layer).
2. **Bổ sung `layer_clipboard: Option<LayerClipboardBundle>`**:
   - Menu `Layer` & Right-click row Layer: thêm **`Copy Layer`** và **`Paste Layer`**:
     - `Copy Layer`: chụp đầy đủ metadata `LayerItem` + `layer_pixels` (Paint/mask) + `vector_layers` (Vector) + toàn bộ cây con (Group).
     - `Paste Layer`: tạo layer / group mới ngay trên layer hiện tại, khôi phục đủ pixels, vector shapes, opacity, blend mode, lock, color label, và chọn layer vừa paste + chuyển `Move Tool` focus vào nó.
   - Phân biệt rạch ròi với Copy/Paste nội dung (`Ctrl+C` / `Ctrl+V`):
     - Chọn Shape/Path → `Ctrl+C` copy `VectorShapeItem`, `Ctrl+V` tạo Vector Layer mới ở giữa ảnh & chuyển sang `Move Tool`.
     - Chọn Paint Layer / Selection → `Ctrl+C` cắt sát phần pixel vẽ, `Ctrl+V` mở khung Floating Paste ở giữa ảnh & chuyển sang `Move Tool`.

---

## Phần 4 — Lưu trữ `.ora` & Undo/Redo
- **`.ora` ([crates/gui/src/io.rs](../../crates/gui/src/io.rs))**: `vector_json` đã serialize trực tiếp `Vec<VectorShapeItem>`, nhờ `#[serde(default)]` trên các field mới (`name`, `visible`, `locked`, `opacity_pct`, `blend_mode`), mọi file `.ora` cũ mở lại an toàn và file mới lưu giữ trọn vẹn thông số từng shape.
- **Undo/Redo**: Toàn bộ thao tác sửa thuộc tính shape con đi qua `UndoDelta::VectorLayerPatch` để Undo/Redo nhất quán từng bước.

---

## Thứ tự triển khai
1. **Đợt 1 (Tier 1 Core):** Mở rộng `VectorShapeItem` + renderer theo `visible`/`opacity_pct`/`blend_mode` + skip locked/hidden khi hit-test + `LayerClipboardBundle` + unit tests trong `crates/core`.
2. **Đợt 2 (Tier 2 + Layers Panel):** Thêm `Vector Group -> Shape Sub-rows` trong `crates/ui-components/src/chrome.rs` + đồng bộ chọn 2 chiều với `Move Tool` / `SelectShape` + sửa `duplicate_layer_with_pixels` + gắn Opacity/Blend/Visibility/Lock/Reorder cho từng Shape con.
3. **Đợt 3 (Copy/Paste Layer đầy đủ & Verification):** Nối `Copy Layer` / `Paste Layer` trong context menu + Layer menu + Group subtree, kiểm tra `.ora`, và chạy `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
