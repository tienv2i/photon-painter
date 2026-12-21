# Tool Rail theo thứ tự PhotoCraft

Đối chiếu `../photocraft/crates/ui-egui/src/panels/toolbar.rs` (TOOL_SECTIONS,
v0.24.6 de3ef4ca12) với Photon Painter v1.5.5. Phạm vi là thứ tự các nút chính.
Giữ các công cụ con, phím tắt và chế độ điều khiển hiện có.

## Phase 1 — Dùng chung thứ tự cho Krita, Photoshop và Hybrid

Krita mặc định hiện bắt đầu bằng Brush. Hai chế độ còn lại bắt đầu bằng Move
nhưng đặt Clone Stamp sau Gradient. Dùng một thứ tự ở L2
`engine-painter/src/tools.rs`. L6 `sidebar_snapshot.rs` vẫn chèn Transform
sau Move đúng một lần và dùng scheme cho tooltip/phím tắt. Đồng bộ
`docs/UI_GUIDELINES.md` §3. Giữ tên public TOOL_SECTIONS_KRITA làm bí danh
nếu cần tương thích.

| Nhóm | Cột trái | Cột phải |
|---|---|---|
| Di chuyển | Move | Transform |
| Chọn và cắt | Marquee | Lasso |
| | Quick Select | Crop |
| | Eyedropper | |
| Chỉnh sửa và vẽ | Spot Healing | Brush |
| | Clone Stamp | Eraser |
| | Gradient | Fill Bucket |
| | Blur | Dodge |
| Vector và chữ | Pen | Type |
| | Path Selection | Shape |
| Điều hướng | Hand | Rotate View |
| | Zoom | |

Đọc trái sang phải rồi xuống hàng trong từng nhóm. L5 đã chia theo
`section.slots.chunks(2)`, chế độ một cột dùng cùng chuỗi. Giữ Transform
của Photon, Gradient và Fill Bucket tách riêng, Hand và Rotate View tách
riêng để truy cập trực tiếp. Không thêm nút trống cho công cụ PhotoCraft
chưa hỗ trợ. Giữ footer FG/BG, Quick Mask và Screen Mode.

**DoD** — Kiểm tra snapshot đủ 22 nút chính kể cả Transform, đúng 5 nhóm,
không lặp hoặc mất nút trong cả ba scheme. Kiểm tra trạng thái chọn của
công cụ con, chuột phải, En/Vi, một/hai cột, cuộn ở 640×420 và footer.
Chạy cargo xtask ci, chuyển plan vào archive khi hoàn tất và commit với trailer
`Based-on: photocraft v0.24.6 (de3ef4ca12)`.
