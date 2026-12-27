# Bắt đầu với CLI và MCP của Photon Painter

Bạn sẽ vẽ một dấu tích màu xanh ngọc trên nền trắng và xuất ảnh PNG **320 × 200 px**. Chọn **CLI** nếu bạn muốn chạy lệnh trong terminal, hoặc **MCP** nếu bạn muốn trợ lý AI thao tác trong Photon Painter. Cả hai ví dụ đều chạy được khi ứng dụng đồ họa đang đóng.

## Chuẩn bị

Các ví dụ đã được kiểm tra trên Photon Painter **1.6.6**. Trong terminal Bash hoặc Zsh, kiểm tra đường dẫn và phiên bản của hai chương trình đã cài.

```sh
command -v photon-painter-cli
photon-painter --version
photon-painter-cli --version
photon-painter-cli --help
```

Máy chủ MCP chạy bằng chính `photon-painter-cli`, nên bạn không cần cài thêm gói MCP riêng.

## Cách 1 · Chạy CLI trong terminal

Chọn thư mục có quyền ghi và tên tệp chưa sử dụng. Dán cả khối sau, kể cả dòng `JSON` cuối. Lệnh `batch -` đọc mảng JSON từ đầu vào chuẩn và chạy bốn bước trong cùng một phiên.

```sh
photon-painter-cli batch - <<'JSON'
[
  {"id":"painter.doc.new","params":{"width":320,"height":200,"bg_preset":"white"}},
  {"id":"painter.layer.add","params":{"name":"Nét vẽ"}},
  {"id":"painter.stroke.apply","params":{
    "points":[[70,100],[130,155],[250,45]],
    "size":20,"color":[0,150,125,255],"hardness":1.0
  }},
  {"id":"painter.doc.export","params":{"path":"cli.png"}}
]
JSON
```

Mở `cli.png` trong thư mục hiện tại để xem kết quả. Trong phần tử cuối của phản hồi, kiểm tra `data.path`, `data.width`, `data.height` và `data.bytes_written`.

- **Đổi nét vẽ** bằng cách sửa các điểm `[x,y]` tính từ góc trên trái, đường kính cọ `size` theo pixel hoặc màu `[đỏ,lục,lam,alpha]` từ 0 đến 255.
- **Chạy lại** bằng cách lưu riêng mảng JSON vào `net-ve.json`, rồi gọi `photon-painter-cli batch net-ve.json`.
- **Chuyển sang WebP** sau khi tạo `cli.png` bằng lệnh dưới đây.

```sh
photon-painter-cli convert cli.png cli.webp --quality 90
```

Mỗi lần gọi `run` độc lập sẽ tạo một phiên mới. Nếu tách bốn bước trên thành bốn lần gọi `run`, bước thêm lớp sẽ không tìm thấy tài liệu vừa tạo.

## Cách 2 · Dùng MCP với trợ lý AI

Trong ứng dụng hỗ trợ MCP qua stdio, thêm máy chủ có lệnh `photon-painter-cli` và đối số `mcp`. Nếu ứng dụng dùng cấu hình JSON với khóa `mcpServers`, hãy thêm mục `photon-painter` vào cấu hình hiện có.

```json
{
  "mcpServers": {
    "photon-painter": {
      "command": "photon-painter-cli",
      "args": ["mcp"]
    }
  }
}
```

Nếu ứng dụng báo `ENOENT`, thay giá trị `command` bằng đường dẫn tuyệt đối từ `command -v photon-painter-cli`. Kết nối lại máy chủ, rồi gửi yêu cầu sau cho trợ lý.

> Dùng Photon Painter MCP để tạo ảnh nền trắng 320 × 200 px. Trên một lớp raster mới, vẽ nét màu RGBA [0,150,125,255] rộng 20 px, độ cứng 1.0, qua các điểm (70,100), (130,155), (250,45). Xuất thành mcp.png trong thư mục làm việc và cho tôi xem canvas. Nếu tên tệp đã tồn tại, hãy chọn tên mới.

### Gọi từng công cụ MCP

Nếu muốn tự điều khiển, gọi ba công cụ dưới đây trong cùng một phiên MCP. Các khối JSON là đối số công cụ. Khối Rhai là nội dung trường `code` của `execute`.

**1. Tra cứu bằng `search`.** Xem `params_schema` để biết các tham số và đơn vị. Một lệnh vẽ có thể có `enabled: false` khi chưa mở tài liệu.

```json
{"query":"painter.stroke.apply","include_schema":true}
```

**2. Vẽ và xuất bằng `execute`.** Đổi `mcp.png` thành đường dẫn tuyệt đối nếu cần lưu vào thư mục cụ thể. Máy chủ MCP có thể chạy ở thư mục khác với terminal của bạn.

```rhai
cmd("painter.doc.new", #{ width: 320, height: 200, bg_preset: "white" });
cmd("painter.layer.add", #{ name: "Nét vẽ" });
cmd("painter.stroke.apply", #{
    points: [[70,100], [130,155], [250,45]],
    size: 20, color: [0,150,125,255], hardness: 1.0
});
cmd("painter.doc.export", #{ path: "mcp.png" })
```

Khi thành công, `commands_run` bằng 4 và `result` chứa thông tin ảnh vừa xuất. Bên trong Rhai, `cmd(...)` trả trực tiếp dữ liệu của lệnh. Ví dụ, để lấy mã lớp vừa thêm, dùng `let layer = cmd("painter.layer.add");` rồi đọc `layer.layer_id`.

**3. Xem ảnh bằng `screenshot`.** Chọn `canvas` để xem tài liệu ngay trong cuộc trò chuyện. Nếu bỏ qua `source`, công cụ mặc định chụp cửa sổ và cần kết nối GUI.

```json
{"source":"canvas","max_dim":320}
```

## Tìm lệnh khác và làm việc với cửa sổ đang mở

```sh
# Liệt kê mã lệnh liên quan đến lớp
photon-painter-cli commands --query painter.layer. --names-only

# Xem tham số của lệnh vẽ
photon-painter-cli commands --query painter.stroke.apply

# Thử một lệnh đơn lẻ trong phiên độc lập
photon-painter-cli run painter.doc.new --params '{"width":320,"height":200}'
```

Để thao tác trên tài liệu đang mở, khởi động `photon-painter` trước. **Lệnh chỉnh sửa có `--attach` tác động trực tiếp lên phiên đang dùng.** Có thể kiểm tra kết nối bằng cách liệt kê lệnh rồi chụp cửa sổ.

```sh
photon-painter-cli --attach auto commands --query painter.doc. --names-only
photon-painter-cli --attach auto screenshot window.png
```

Với MCP, đổi `args` thành `["--attach","auto","mcp"]` để tự tìm GUI. Khi không tìm thấy GUI, MCP dùng phiên độc lập. Nếu chỉ muốn điều khiển một cửa sổ cụ thể, dùng địa chỉ của cửa sổ đó, ví dụ `["--attach","127.0.0.1:7879","mcp"]`.

Xem [tài liệu CLI và MCP đầy đủ](mcp-and-cli.md) để cấu hình từng ứng dụng, dùng `serve` qua JSON-lines, tra nhóm lệnh và xử lý lỗi.
