# Plan: Rich Text theo vùng chọn (`Plain Text + Style Spans`) cho `photon-painter`

> Kiến trúc lõi: giữ `body: String` là văn bản thuần (tương thích 100% với gõ trực tiếp trên canvas, IME tiếng Việt Telex/VNI, caret/selection) kết hợp `spans: Vec<TextStyleSpan>` gắn style cục bộ theo khoảng ký tự `[start..end]`. XML/HTML/SVG `<tspan>` chỉ dùng ở biên Import/Export/Copy-Paste, không dùng làm định dạng lõi.

---

## 1. Mô hình dữ liệu (`L2` `engine-painter`)

```rust
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TextSpanStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size_pt: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<Rgba8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tracking: Option<f32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strikethrough: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextStyleSpan {
    /// Khoảng ký tự (char index, half-open `[start, end)`) trên `TextLayerData::body`.
    pub start: usize,
    pub end: usize,
    pub style: TextSpanStyle,
}
```

- Mở rộng `TextLayerData` (`crates/engine-painter/src/text.rs`):
  - Thêm `#[serde(default, skip_serializing_if = "Vec::is_empty")] pub spans: Vec<TextStyleSpan>`.
  - Khi `spans.is_empty()` → hành xử y hệt hiện tại (**tương thích ngược 100%** với file `.pcz` cũ).
- Bất biến của `spans`:
  1. Không giao nhau, sắp xếp tăng dần theo `start`, `start < end <= body.chars().count()`.
  2. Tự động gộp (coalesce) các span liền kề có `style` giống nhau và loại bỏ span rỗng / style hoàn toàn mặc định.
  3. Khi chèn/xóa text ở `[edit_start..edit_end)` với độ dài mới `inserted_len`: tự động dịch/co giãn `spans` chính xác (ký tự chèn mới kế thừa style ngay bên trái `edit_start` nếu có).

---

## 2. Kế hoạch triển khai theo từng Phase

### Phase 1 — Span Engine & Per-Run Layout/Rasterizer (`L2` `engine-painter`)
- **Files**: `crates/engine-painter/src/text_spans.rs` (mới), `text.rs`, `text_layout.rs`, `inline_text_handlers.rs`, `commands/vector.rs`, `inline_text_tests.rs`.
- **Công việc**:
  1. Tạo `text_spans.rs`: `TextSpanStyle`, `TextStyleSpan`, `apply_style_to_range(spans, range, patch)`, `adjust_spans_for_text_edit(spans, old_body, new_body)` (diff nhanh prefix/suffix để tự động giữ style khi gõ/xóa/IME), `resolve_runs_for_line(...)`.
  2. Nâng cấp `rasterize_text_surface` & `text_to_vector_path` (`text.rs`):
     - Render từng run theo font/weight/italic/size/color/tracking riêng biệt trên cùng một dòng; tính chiều cao dòng (`line_height`) theo `max(ascent + descent)` của các run trên dòng đó để chữ cỡ lớn không đè dòng trên.
     - Vẽ `underline` / `strikethrough` đúng theo từng run (đúng màu và độ dày từng đoạn).
  3. Nâng cấp `compute_text_layout_metrics` (`text_layout.rs`): đo `char_offsets`, `top_y`, `bottom_y` theo từng run để caret và selection trên canvas khớp tuyệt đối khi trộn cỡ chữ / font đậm-nghiêng.
  4. Mở rộng `painter.text.inline.update` & `painter.text.setStyle`:
     - Hỗ trợ tham số tùy chọn `range: [start_char, end_char]` (nếu có → chỉ áp style lên vùng bôi đen; nếu không → áp lên toàn bộ layer và dọn override trùng lặp).
     - Giữ nguyên `ws.record_dirty(doc_id, rev, dirty)` để chỉ patch tile `256×256` trên GPU.
- **DoD**:
  - Unit test headless: gõ/xóa/chèn tiếng Việt UTF-8 giữ nguyên span, tách/gộp span chồng chéo, trộn 2 màu + 2 cỡ chữ + B/I/U/S trên 1 dòng, kiểm tra `caret_segment`/`hit_test`, `text_to_vector_path`, và `.pcz` round-trip.
  - Pass `cargo xtask ci`.

### Phase 2 — Selection-Aware Formatting trên Canvas & Full Text Editor (`L5`/`L6`)
- **Files**: `crates/ui-iced-painter/src/inline_text_controller.rs`, `full_text_editor.rs`, `options_snapshot.rs`, `studio_handlers.rs`.
- **Công việc**:
  1. Đọc vùng chọn `(start_char, end_char)` từ `self.inline_text_content.cursor()` (quy đổi `(line, col)` → char index).
  2. Khi người dùng đang bôi đen một đoạn chữ (trực tiếp trên canvas hoặc trong Full Text Editor) và bấm **`B` / `I` / `U` / `S`**, đổi **Font**, **Size**, **Color**, **Tracking**:
     - Gửi `painter.text.inline.update` kèm `range: [start_char, end_char]` thay vì áp toàn layer.
     - Trạng thái nút trên Options Toolbar & Full Text Editor phản ánh đúng style tại vị trí caret / vùng đang chọn.
  3. Khi không có vùng chọn → áp dụng cho toàn layer (hoặc lưu thành typing style cho ký tự sắp gõ).
- **DoD**:
  - Unit test kiểm tra chuyển đổi `(line, col) <-> char_index` với UTF-8 tiếng Việt nhiều dòng và luồng gửi `range`.
  - Pass `cargo xtask ci`.

### Phase 3 — SVG `<tspan>` Import/Export & Visual QA
- **Files**: `crates/engine-painter/src/svg.rs`, `inline_text_tests.rs`.
- **Công việc**:
  1. Import SVG: đọc `<tspan>` với `font-weight`, `font-style`, `text-decoration`, `fill`, `font-size`, `font-family` thành `TextStyleSpan`.
  2. Export SVG: xuất mỗi run thành `<tspan>` tương ứng để giữ nguyên định dạng khi mở trên Inkscape / Figma / trình duyệt.
  3. Kiểm tra trực quan bằng `photon-painter-cli --attach screenshot` trên `En`/`Vi`, `Dark`/`Light`: gõ đoạn chữ tiếng Việt có trộn nhiều màu, cỡ chữ, in đậm/nghiêng/gạch chân/gạch ngang trên cùng một dòng.
- **DoD**:
  - Round-trip test SVG `<text>/<tspan>` pass 100%, `cargo xtask ci` xanh hoàn toàn, archive plan sau khi xong.
