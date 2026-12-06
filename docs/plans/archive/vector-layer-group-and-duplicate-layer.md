# Wave 8 — Vector Sub-layers & Duplicate Layer

## Shape, Path và Text trong bảng Layers

Vector Layer có thể mở rộng để hiển thị các đối tượng con theo thứ tự trên canvas. Mỗi đối tượng có tên, visibility, lock, opacity và blend mode riêng. Nhấn Ctrl để thêm hoặc bỏ một đối tượng khỏi lựa chọn, hoặc Shift để chọn một dải. Move, Path Selection và Direct Selection phản ánh đối tượng đang chọn trên bảng Layers.

Menu ngữ cảnh hỗ trợ Copy Shape, Duplicate Shape, Rename, Delete Shape, thay đổi z-order, Extract to New Vector Layer và Convert to Paint Layer. F2 đổi tên đối tượng đang chọn. Copy/Paste nội dung vector và Floating Paste cho raster tiếp tục dùng clipboard hiện có.

Tier 1 lưu thuộc tính và composite từng đối tượng. Tier 2 hiển thị hàng Layers và menu. Tier 3 đồng bộ lựa chọn, dữ liệu và history. Thuộc tính shape mới dùng mặc định qua Serde khi mở tài liệu cũ.

## Duplicate Layer

`Ctrl+J`, mục Duplicate Layer trong menu và `Alt+Drag` với đích là layer dùng chung đường sao chép. Bản sao nằm ngay trên layer nguồn trong cùng Group cha. Duplicate Group sao chép cả cây con, bao gồm pixel, dữ liệu vector, mask và metadata. Các quan hệ cha/con và tham chiếu clone nằm trong cây được remap sang ID mới. Undo/Redo giữ cây và dữ liệu cùng nhau.

## Các mục backlog đi kèm

- Image Size áp dụng scale và offset Pad Fill cho hình học vector. Canvas Size áp dụng offset theo anchor. Crop đưa tọa độ về gốc vùng crop. Vector, raster và selection hoàn tác cùng giao dịch.
- Filter Mask dùng Gaussian Blur. Transform Mask có dịch X/Y, scale đồng nhất và xoay. Các tham số chỉnh trong bảng Layers và được đánh giá khi composite layer hoặc Group. Pixel nguồn được giữ trong `.ora`.
- Xuất SVG từ menu ngữ cảnh của Vector Layer. SVG dùng Bézier cho shape/path và chuyển chữ thành đường nét từ font nhúng. SVG xuất theo khung tài liệu và dùng CSS `mix-blend-mode` cho các đối tượng.
