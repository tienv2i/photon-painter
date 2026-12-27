# Hướng dẫn kết nối MCP & Điều khiển CLI (`photon-painter-cli`)

Lần đầu sử dụng? Hãy thử [vẽ và xuất ảnh PNG bằng CLI hoặc MCP](cli-mcp-quickstart.md).

**Photon Painter** cung cấp công cụ dòng lệnh không giao diện (**headless CLI**) `photon-painter-cli` và máy chủ **MCP (Model Context Protocol)** theo mô hình **Code Mode**, cho phép bạn và các AI Agent (Claude, Cursor, VS Code, Antigravity, v.v.) tự động hóa toàn bộ hơn 570 lệnh của engine — cả ở chế độ **chạy nền độc lập (headless)** lẫn **điều khiển trực tiếp cửa sổ GUI đang mở (`--attach`)**.

---

## 1. Chuẩn bị & Kiểm tra cài đặt

Khi cài đặt Photon Painter bằng `install.sh` hoặc `cargo xtask install all --desktop`, cả hai binary `photon-painter` (GUI) và `photon-painter-cli` (CLI/MCP) đều được cài vào `PATH` (thường tại `~/.local/bin/`).

Nếu build từ mã nguồn:

```sh
cargo build --release -p photon-painter-cli
# Binary nằm tại: target/release/photon-painter-cli
```

Kiểm tra nhanh:

```sh
photon-painter-cli --version
photon-painter-cli --help
```

---

## 2. Hai chế độ hoạt động: Headless vs. Live Attach

| Chế độ | Cách gọi | Mô tả & Trường hợp sử dụng |
| :--- | :--- | :--- |
| **Headless (mặc định)** | `photon-painter-cli <subcommand>` | Chạy một `Session` độc lập trong bộ nhớ (0% GUI). Phù hợp cho xử lý ảnh hàng loạt, chuyển đổi định dạng, CI/CD, hoặc để AI tạo/sửa ảnh rồi xuất file bằng `painter.doc.export`. |
| **Live Attach** | `photon-painter-cli --attach <addr\|auto> <subcommand>` | Kết nối qua TCP loopback vào ứng dụng GUI `photon-painter` đang chạy. Mọi thay đổi được đồng bộ trực tiếp lên cửa sổ GUI và hỗ trợ chụp ảnh màn hình (`screenshot`) cũng như điều khiển con trỏ ảo (`ui.pointer.*`). |

### Khởi chạy GUI để nhận kết nối `--attach`

Khi bạn mở ứng dụng `photon-painter`, một `LiveControlServer` (TCP loopback JSON-lines) tự động chạy trên `127.0.0.1:7879` và ghi metadata kết nối vào file `instance.json` (tại `$XDG_RUNTIME_DIR/photon-painter/instance.json`, hoặc `$TMPDIR/photon-painter/instance.json`; có thể ghi đè bằng biến môi trường `PHOTON_PAINTER_INSTANCE_FILE`).

```sh
# Chạy mặc định (mở cổng điều khiển 127.0.0.1:7879)
photon-painter

# Chạy với cổng điều khiển tùy chỉnh
photon-painter --control-port 7880

# Mở cửa sổ độc lập thứ hai (tự chọn cổng trống nếu không truyền --control-port)
photon-painter --new-window --control-port 7881
```

Khi dùng `--attach auto`, CLI đọc `instance.json` và tìm phiên GUI đang chạy. Riêng `--attach auto mcp` có thể chạy độc lập khi chưa tìm thấy GUI và tự kết nối khi GUI xuất hiện. Hai phiên có tài liệu riêng. Để cố định đích kết nối, hãy truyền địa chỉ và cổng cụ thể.

---

## 3. Hướng dẫn kết nối MCP (Model Context Protocol)

`photon-painter-cli mcp` triển khai chuẩn **MCP JSON-RPC 2.0 qua stdio** (phiên bản giao thức `2024-11-05`) theo kiến trúc **Code Mode**: thay vì đăng ký hàng trăm tool rời rạc làm tốn context window của AI, server chỉ cung cấp **3 công cụ gọn nhẹ**:

1. **`search`** — Tìm kiếm lệnh trong `CommandRegistry` và trả về JSON `params_schema` chính xác theo nhu cầu.
   - Tham số:
     - `query` *(string)*: Các từ khóa cách nhau bởi dấu cách (phải khớp tất cả trên `id`, `label`, `summary`; khớp `id` được xếp hạng cao nhất).
     - `prefix` *(string)*: Lọc theo tiền tố ID lệnh (ví dụ `"painter.layer."`).
     - `enabled_only` *(boolean, mặc định `false`)*: Chỉ trả về các lệnh đang khả dụng với trạng thái session hiện tại.
     - `limit` *(integer, `1..=200`, mặc định `25`)*: Số lượng kết quả tối đa.
     - `include_schema` *(boolean, mặc định `true`)*: Kèm theo `params_schema` và cờ `undoable`.
2. **`execute`** — Chạy một đoạn script **Rhai** trong sandbox an toàn, cho phép gọi nhiều lệnh liên tiếp, dùng vòng lặp/điều kiện trong **một round-trip duy nhất**.
   - Tham số bắt buộc: `code` *(string)* — mã nguồn Rhai.
   - Các hàm host có sẵn bên trong script Rhai:
     - `cmd(id, #{ ... })` hoặc `cmd(id)`: Gọi lệnh engine và nhận kết quả JSON dưới dạng Rhai map.
     - `commands(query)` hoặc `commands()`: Liệt kê danh sách lệnh khớp từ khóa.
     - `log(msg)` / `print(msg)`: Ghi log chẩn đoán (trả về trong mảng `logs`).
   - Kết quả trả về: `{ "result": <giá trị biểu thức cuối>, "logs": [...], "commands_run": <số lệnh đã chạy> }`.
3. **`screenshot`** — Chụp ảnh màn hình PNG của cửa sổ GUI đang mở (`source: "window"`, mặc định, cần `--attach`) **hoặc** xuất trực tiếp canvas tài liệu hiện tại (`source: "canvas"`, chạy được cả chế độ headless lẫn `--attach`).
   - Tham số tùy chọn:
     - `source` *(string, `"window"` | `"canvas"`, mặc định `"window"`)*: `"window"` chụp cửa sổ GUI; `"canvas"` render trực tiếp document theo hệ tọa độ 1:1.
     - `region` *(object, chỉ dùng với `source: "canvas"`)*: Crop vùng ảnh theo tọa độ pixel tài liệu (`{ x0, y0, x1, y1 }` hoặc `{ x, y, width, height }`).
     - `max_dim` *(integer, `64..=4096`, chỉ dùng với `source: "canvas"`)*: Tự thu nhỏ ảnh trả về không vượt quá cạnh tối đa.
     - `path` *(string)*: Đường dẫn lưu file PNG (nếu bỏ qua sẽ dùng file tạm và tự xóa sau khi đọc).
     - `timeout_ms` *(integer, `200..=30000`, mặc định `5000`)*: Thời gian chờ chụp framebuffer từ GUI (`source: "window"`).
   - Trả về khối `image/png` (base64) để AI quan sát trực tiếp, kèm metadata `{ source, width, height, doc_width, doc_height, bytes, saved_path }`.

> **Wrapper `photon-painter-mcp`**: Bạn có thể dùng trực tiếp lệnh `photon-painter-mcp` (tương đương `photon-painter-cli --attach auto mcp`) để các client hỗ trợ auto-discovery (như `photon-chat`) tự nhận diện đúng MCP server.

### Tùy chọn giới hạn Sandbox cho `mcp`

```sh
photon-painter-cli mcp [--max-commands 256] [--max-operations 50000]
```

- `--max-commands <N>`: Số lệnh `cmd(...)` tối đa trong mỗi lần gọi `execute` (mặc định: `256`).
- `--max-operations <N>`: Số phép toán Rhai tối đa trong mỗi lần gọi `execute` (mặc định: `50000`, tự động ngắt vòng lặp vô hạn).
- Các giới hạn an toàn mặc định khác: độ sâu gọi hàm `32`, độ sâu biểu thức `32`, kích thước chuỗi `256 KB`, mảng `4096` phần tử, map `1024` khóa.

### Cấu hình trên các MCP Client phổ biến

> **Lưu ý về đường dẫn:** Nếu ứng dụng client (như Claude Desktop) không kế thừa `$PATH` của shell (ví dụ `~/.local/bin`), hãy thay `"photon-painter-cli"` bằng đường dẫn tuyệt đối (ví dụ `"/home/<user>/.local/bin/photon-painter-cli"`). Kiểm tra đường dẫn bằng lệnh `which photon-painter-cli`.

#### Cách 1: Chế độ Headless (chạy độc lập, không cần mở GUI)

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

#### Cách 2: Chế độ Live Attach (điều khiển cửa sổ GUI đang mở + bật `screenshot`)

Đảm bảo bạn đã mở `photon-painter` trước, sau đó cấu hình:

```json
{
  "mcpServers": {
    "photon-painter-live": {
      "command": "photon-painter-cli",
      "args": ["--attach", "auto", "mcp"]
    }
  }
}
```

Nếu muốn gắn vào một cổng cố định và nới giới hạn sandbox:

```json
{
  "mcpServers": {
    "photon-painter-live": {
      "command": "photon-painter-cli",
      "args": [
        "--attach", "127.0.0.1:7879",
        "mcp",
        "--max-commands", "512",
        "--max-operations", "100000"
      ]
    }
  }
}
```

#### Vị trí cấu hình theo từng công cụ

- **Claude Desktop**:
  - Linux: `~/.config/Claude/claude_desktop_config.json`
  - macOS: `~/Library/Application Support/Claude/claude_desktop_config.json`
  - Windows: `%APPDATA%\Claude\claude_desktop_config.json`
- **Claude Code (CLI)**:
  ```sh
  # Headless
  claude mcp add photon-painter -- photon-painter-cli mcp

  # Live GUI
  claude mcp add photon-painter-live -- photon-painter-cli --attach auto mcp
  ```
- **Cursor**: `.cursor/mcp.json` (theo dự án) hoặc `~/.cursor/mcp.json` (toàn cục).
- **VS Code (GitHub Copilot MCP)**: `.vscode/mcp.json` (khóa gốc `"servers"` thay vì `"mcpServers"`, kèm `"type": "stdio"`).
- **Antigravity / các MCP Client khác**: thêm entry tương tự với transport `stdio`, `command: "photon-painter-cli"`, và `args: ["mcp"]` hoặc `["--attach", "auto", "mcp"]`.

### Ví dụ script Rhai khi gọi tool `execute`

```rhai
// Tạo tài liệu mới, thêm 3 layer, chỉnh opacity và xuất ra PNG
let doc = cmd("painter.doc.new", #{ width: 1024, height: 1024, bg_preset: "white", title: "Poster" });
let layers = ["Sketch", "Ink", "Color"];
let ids = [];
for name in layers {
    let res = cmd("painter.layer.add", #{ name: name });
    ids.push(res.layer_id);
    log("Đã tạo layer: " + name);
}
cmd("painter.layer.setOpacity", #{ id: ids[1], opacity: 0.75 });
cmd("painter.doc.export", #{ path: "/tmp/poster.png" });
#{ doc_id: doc.doc_id, layer_ids: ids }
```

Ví dụ điều khiển con trỏ ảo trên cửa sổ GUI đang mở (`--attach auto`):

```rhai
let p = cmd("ui.pointer.create", #{ id: "agent_1", owner: "mcp" });
cmd("ui.pointer.dispatch", #{
    id: "agent_1",
    owner: "mcp",
    seq: 1,
    actions: [
        #{ kind: "move", x: 320.0, y: 240.0 },
        #{ kind: "click", button: "left" }
    ]
});
cmd("ui.pointer.remove", #{ id: "agent_1", owner: "mcp" });
#{ pointer: p.id, done: true }
```

---

## 4. Các lệnh điều khiển CLI (`photon-painter-cli`)

### Cú pháp chung & Tùy chọn toàn cục

```sh
photon-painter-cli [--profile painter] [--attach <127.0.0.1:7879|auto>] <COMMAND> [ARGS...]
```

- `--profile <PROFILE>`: Hồ sơ engine khi chạy độc lập (mặc định: `painter`).
- `--attach <ADDR|auto>`: Gắn vào máy chủ điều khiển của GUI đang chạy thay vì chạy session độc lập.
- `-h, --help`: Xem trợ giúp chung hoặc của từng lệnh con (`photon-painter-cli <subcommand> --help`).
- `-V, --version`: Xem phiên bản CLI.

---

### 4.1. `commands` — Tra cứu danh sách lệnh & JSON Schema

Liệt kê toàn bộ lệnh đã đăng ký cùng `label`, `summary`, trạng thái `enabled` và `params_schema`.

```sh
# In toàn bộ lệnh kèm JSON schema
photon-painter-cli commands

# Chỉ in ID lệnh (mỗi lệnh một dòng)
photon-painter-cli commands --names-only

# Tìm kiếm lệnh liên quan đến layer
photon-painter-cli commands --query "painter.layer." --names-only

# Tìm lệnh theo nhiều từ khóa (tất cả từ khóa phải khớp) và xem schema chi tiết
photon-painter-cli commands --query "new doc"

# Liệt kê mã lệnh khớp từ khóa trên GUI, kể cả lệnh đang bị vô hiệu hóa
photon-painter-cli --attach auto commands --query "filter" --names-only
```

---

### 4.2. `run` — Thực thi một lệnh đơn lẻ

```sh
photon-painter-cli run <COMMAND_ID> [--params '<JSON_OBJECT>']
```

Ví dụ:

```sh
# Tạo tài liệu mới trong phiên headless
photon-painter-cli run painter.doc.new --params '{"width": 800, "height": 600, "bg_preset": "white"}'

# Đổi giao diện GUI đang mở sang chế độ sáng và Tiếng Việt
photon-painter-cli --attach auto run ui.theme.set --params '{"mode": "light"}'
photon-painter-cli --attach auto run ui.locale.set --params '{"locale": "vi"}'

# Mở một file ảnh trong cửa sổ GUI đang mở
photon-painter-cli --attach auto run painter.doc.open --params '{"path": "/path/to/photo.png"}'

# Thêm một Adjustment Layer (Curves) vào tài liệu đang mở trên GUI
photon-painter-cli --attach auto run painter.layer.addAdjustment --params '{"kind": "curves", "name": "Tone"}'
```

> **Lưu ý:** Ở chế độ headless, mỗi lần gọi `run` tạo một `Session` mới và kết thúc ngay sau lệnh đó. Nếu cần thực hiện chuỗi nhiều bước liên tiếp trong cùng một session headless (ví dụ: tạo document → thêm layer → xuất file), hãy dùng **`batch`**, **`serve`**, hoặc **`mcp`**.

---

### 4.3. `batch` — Chạy chuỗi lệnh từ file JSON hoặc `stdin`

Nhận một mảng JSON các `CommandInvocation` có dạng `{"id": "...", "params": { ... }}` và thực thi tuần tự trong cùng một `Session`.

```sh
# Chạy từ file JSON
photon-painter-cli batch script.json

# Đọc từ stdin (dùng `-`)
photon-painter-cli batch - <<'EOF'
[
  { "id": "painter.doc.new", "params": { "width": 1280, "height": 720, "bg_preset": "transparent" } },
  { "id": "painter.layer.add", "params": { "name": "Background" } },
  { "id": "painter.layer.addVector", "params": { "name": "Artwork" } },
  { "id": "painter.doc.export", "params": { "path": "/tmp/output.png" } }
]
EOF

# Chạy hàng loạt trực tiếp lên GUI đang mở
photon-painter-cli --attach auto batch script.json
```

---

### 4.4. `convert` — Chuyển đổi định dạng ảnh / dự án nhanh

Lệnh viết tắt cho chuỗi `painter.doc.open` + `painter.doc.export`. Định dạng đầu ra được suy ra tự động từ phần mở rộng file (`.png`, `.jpg`/`.jpeg`, `.webp`, `.avif`, `.tiff`, `.bmp`, `.gif`, `.ora`, `.psd`, `.svg`, `.pdf`, ...).

```sh
photon-painter-cli convert <INPUT> <OUTPUT> [--quality <1..100>]
```

Ví dụ:

```sh
# Chuyển PNG sang WebP với chất lượng 90
photon-painter-cli convert artwork.png artwork.webp --quality 90

# Xuất file dự án .pcz hoặc .psd sang PNG
photon-painter-cli convert project.pcz preview.png
```

---

### 4.5. `screenshot` — Chụp ảnh màn hình cửa sổ GUI đang mở

Chụp trực tiếp framebuffer của cửa sổ GUI (không phụ thuộc vào việc cửa sổ có đang focus hay không). **Bắt buộc** đi kèm `--attach <addr|auto>`.

```sh
photon-painter-cli --attach auto screenshot <OUTPUT_PNG> [--timeout-ms 5000]
```

Ví dụ:

```sh
photon-painter-cli --attach auto screenshot /tmp/gui-preview.png --timeout-ms 8000
```

Kết quả trả về JSON chứa thông tin `{ "id": ..., "ok": true, "path": "...", "width": ..., "height": ... }`.

*(Ở chế độ headless không có cửa sổ GUI, hãy dùng lệnh `painter.doc.export` để xuất ảnh raster từ canvas.)*

---

### 4.6. `serve` — Máy chủ JSON-lines RPC qua `stdin`/`stdout`

Khởi chạy một tiến trình dài hạn giữ nguyên trạng thái `Session` giữa nhiều lời gọi RPC (mỗi dòng trên `stdin` là một request JSON, trả về một dòng response JSON trên `stdout`). Không dùng chung với `--attach`.

```sh
photon-painter-cli serve
```

#### Định dạng Request & Response

```json
// Request
{"id": 1, "method": "command.run", "params": {"command": "painter.doc.new", "params": {"width": 512, "height": 512}}}

// Response
{"id": 1, "ok": true, "result": { ... }}
```

#### Các RPC method được hỗ trợ

| Method | Tham số (`params`) | Mô tả |
| :--- | :--- | :--- |
| `command.list` | `{}` | Trả về danh sách đầy đủ lệnh & schema. |
| `command.run` | `{"command": "<id>", "params": {...}}` | Thực thi một lệnh engine. |
| `command.batch` | `{"commands": [{"id": "...", "params": {...}}, ...]}` | Thực thi một mảng lệnh liên tiếp. |
| `ui.snapshot` | `{}` | Lấy trạng thái `UiState` hiện tại (bao gồm trạng thái dialog, `last_screenshot`, v.v.). |
| `journal.export` | `{}` | Xuất lịch sử journal các lệnh đã thực thi. |
| `debug.logs` | `{}` | Lấy các dòng log chẩn đoán của engine. |
| `window.openFiles` | `{"paths": ["..."]}` | *(Chỉ có trên `LiveControlServer` của GUI)* Mở danh sách file thành các tab mới trên GUI. |

---

### 4.7. `mcp` — Chạy máy chủ MCP Code Mode qua `stdio`

```sh
# Headless MCP server
photon-painter-cli mcp

# Live GUI MCP server (tự động gắn vào cửa sổ đang mở)
photon-painter-cli --attach auto mcp

# Tùy chỉnh giới hạn sandbox
photon-painter-cli mcp --max-commands 512 --max-operations 100000
```

---

## 5. Tra cứu nhanh các nhóm lệnh Engine chính

Bạn luôn có thể tra cứu danh sách đầy đủ và schema chính xác nhất bằng `photon-painter-cli commands --query "<prefix>"`. Dưới đây là các nhóm lệnh thường dùng:

| Tiền tố nhóm lệnh | Số lệnh tiêu biểu | Chức năng |
| :--- | :--- | :--- |
| `painter.doc.*` | `new`, `open`, `save`, `export`, `close`, `resize`, ... | Tạo, mở, lưu, xuất và quản lý tài liệu. |
| `painter.layer.*` | `add`, `addVector`, `addGroup`, `addAdjustment`, `addClone`, `addFile`, `setOpacity`, ... | Quản lý layer, group, adjustment layer, blend mode, opacity. |
| `painter.brush.*` / `painter.brushes.*` / `painter.stroke.*` | Chọn preset cọ, kích thước, vẽ nét (`stroke`). | Vẽ raster & quản lý cọ. |
| `painter.path.*` / `painter.pen.*` / `painter.shape.*` / `painter.text.*` | Vẽ vector, hình học, bút Pen, boolean path, layer chữ. | Đồ họa vector & typography. |
| `painter.select.*` / `painter.mask.*` | Vùng chọn Marquee/Lasso/Wand, Quick Mask, Layer Mask. | Vùng chọn & mặt nạ. |
| `painter.filter.*` / `painter.adjust.*` / `painter.ai.*` | Blur, Sharpen, Curves, Levels, AI Remove Background / Dewatermark. | Bộ lọc, chỉnh màu & công cụ AI cục bộ. |
| `painter.view.*` / `painter.transform.*` / `painter.crop.*` | Zoom, pan, xoay, lật canvas, transform, crop. | Điều hướng khung nhìn & biến đổi. |
| `ui.theme.set`, `ui.locale.set`, `ui.dialog.*`, `ui.panel.*` | Đổi theme (`dark`/`light`/`high_contrast`), ngôn ngữ (`en`/`vi`), điều khiển dialog/panel. | Điều khiển giao diện người dùng. |
| `ui.pointer.*` | `capabilities`, `create`, `dispatch`, `cancel`, `remove`, ... | Mô phỏng con trỏ ảo trên GUI sống. |
| `engine.history.*`, `config.*` | Undo/Redo, đọc/ghi cấu hình. | Lịch sử & cấu hình engine. |

---

## 6. Xử lý sự cố thường gặp

- **`error: no live photon-painter instance found for --attach auto`**
  - Ứng dụng GUI `photon-painter` chưa được mở, hoặc file `instance.json` đã bị xóa/không cùng `XDG_RUNTIME_DIR`. Hãy mở `photon-painter` trước hoặc truyền trực tiếp địa chỉ `--attach 127.0.0.1:7879`.
- **`screenshot requires --attach <control_addr>`**
  - CLI `screenshot` và MCP `screenshot` với `source: "window"` cần cửa sổ GUI đang chạy. Khi chạy độc lập, hãy gọi MCP `screenshot` với `{"source":"canvas"}` hoặc dùng `painter.doc.export` trong cùng phiên với lệnh vẽ.
- **MCP Client không khởi động được server (`ENOENT` / command not found)**
  - Nhiều ứng dụng GUI không nạp `~/.local/bin` vào `PATH`. Hãy chạy `which photon-painter-cli` và điền đường dẫn tuyệt đối vào trường `"command"` trong file cấu hình MCP.
- **Lỗi `too many operations` hoặc `command budget exceeded` khi chạy MCP `execute`**
  - Script Rhai vượt quá giới hạn mặc định (`50000` phép toán hoặc `256` lệnh). Hãy chia nhỏ script hoặc thêm `--max-operations` / `--max-commands` vào `args` trong cấu hình MCP.
