# Photon Painter — CLI, Protocol, Headless & MCP API Reference

Tài liệu tham chiếu API điều khiển tự động cho `photon-painter-ctl` (CLI), `painter-protocol` (`AppCommand` / `AppQuery` / `AppEvent`), `photon-painter-headless`, và `photon-painter-mcp`.

> **Runtime target**: Cả `photon-painter` (GUI) và `photon-painter-headless` đều mở cùng một Unix IPC Socket theo `--profile <name>` (hoặc `--sandbox-dir <dir>`), tiếp nhận `Envelope<AppCommand>` / `AppQuery`, thực thi qua `PainterCore`, và ghi toàn bộ lịch sử vào `commands.jsonl` (`Journal`).

---

## 1. Kiến trúc Truyền thông & Chế độ Chạy

- **Chạy không màn hình (Headless daemon)**:
  ```bash
  cargo run -p painter-headless -- --profile dev
  ```
- **Chạy GUI chế độ dev (CLI gắn live vào cửa sổ GUI đang mở)**:
  ```bash
  just install-dev   # Hoặc `just dev`
  photon-painter-dev --profile dev
  ```
- **Gửi lệnh từ CLI (`photon-painter-ctl`)**:
  ```bash
  photon-painter-ctl --profile dev <command> ...
  # Hoặc gửi NDJSON batch từ stdin / file:
  photon-painter-ctl --profile dev batch --file scenarios/agent_paint_vector_export.jsonl
  ```
- **Trình đọc trạng thái / Schema JSON / Debug**:
  - `status`, `state`, `schema` (trả `protocol_schema_json()` gồm toàn bộ JSON Schema của `AppCommand`, `AppQuery`, `AppState`)
  - `inspect`, `ui-tree`, `screenshot`, `logs --last 50`, `journal --limit 50`
  - `dispatch '<raw_json>'` và `batch --file <path | ->`
  - `probe pixel --x <px> --y <py> [--merged true|false]` và `probe histogram`

---

## 2. Nhóm lệnh CLI Phân cấp (`photon-painter-ctl`)

### 2.1. `doc` — Tài liệu & Hình học Canvas
- `doc new [--title <name>] [--width 1920] [--height 1080] [--dpi 72] [--bg-hex <#RRGGBBAA>]`
- `doc open <path>` / `doc save [--id <doc_id>] [--path <out>]` / `doc export <path>` / `doc close <doc_id>` / `doc select <doc_id>`
- `doc duplicate` / `doc resize-image ...` / `doc resize-canvas ...` / `doc crop ...`
- **Crop Session (live non-destructive)**:
  - `doc crop-session begin [--x .. --y .. --width .. --height ..]`
  - `doc crop-session update --x .. --y .. --width .. --height .. [--angle-deg ..] [--delete-cropped-pixels]`
  - `doc crop-session commit` / `doc crop-session cancel`

### 2.2. `layer` — Layer, Mask, Style (`fx`), Align/Distribute & TransformEach
- `layer add [--name ..] [--kind paint|vector|group|transparency_mask|filter_mask|transform_mask] [--parent-id <id>]`
- `layer duplicate <id>` / `layer remove <id>` / `layer select <id>` / `layer rename <id> <name>`
- `layer opacity <id> <pct>` / `layer blend-mode <id> <mode>` / `layer toggle-visibility <id>` / `layer toggle-lock <id>`
- `layer move <id> [--up]` / `layer merge-down <id>` / `layer rasterize <id>` / `layer clear <id>` / `layer fill <id> ...`
- **Layer Style Live Preview**: `layer style-preview {begin, update [--drop-shadow ... | --style-json <json> | --clear], commit, cancel}`
- **Transform Each & Align/Distribute**:
  - `layer transform-each --scale-x-pct .. --scale-y-pct .. --rotate-deg .. --move-x .. --move-y .. [--reflect-h] [--reflect-v] [--copy]`
  - `layer align --edge left|center-h|right|top|center-v|bottom [--align-to-canvas]`
  - `layer distribute --mode left|center-h|right|top|center-v|bottom|spacing-h|spacing-v [--align-to-canvas]`

### 2.3. `tool`, `paint` & `transform` — Công cụ Vẽ, Tô, Retouch, Liquify & Transform
- `tool select <tool_id>` / `tool brush ...` / `tool fg <#RRGGBB>` / `tool bg <#RRGGBB>`
- `paint stroke "<x1,y1 x2,y2 ...>" [--layer-id <id>] [--eraser]`
- `paint fill --x .. --y .. [--tolerance ..] [--grow-px ..] [--sample-all-layers] [--use-bg-color]`
- `paint gradient ...` & **Gradient Live Session**: `paint gradient-session {begin, update, commit, cancel}`
- `paint edit-fill --kind foreground|background|color|pattern|clear ...`
- `paint retouch {clone, heal, spot-heal, blur, dodge} ...`
- `paint liquify ...` (`push`, `bloat`, `pucker`, `twirl_cw`, `twirl_ccw`, `smooth`, `reconstruct`, `freeze`, `thaw`)
- **Floating Transform Session**: `transform {begin, update [--dx .. --dy .. --scale-x .. --scale-y .. --angle-deg .. --mode ..], commit, cancel}`

### 2.4. `vector` — Hình khối, Đường Bézier, Path Boolean & Live Text Objects
- `vector rect|ellipse|line|polygon|star ...`
- `vector list [--layer-id <id>]`
- `vector boolean --op union|subtract|intersect|exclude [--layer-id <id>] --item-ids <id1,id2,...>`
- `vector expand-stroke --item-id <id>` / `vector offset-path --item-id <id> --offset-px <px>`
- `vector join --item-ids <id1,id2>` / `vector cut --item-id <id> --node-idx <idx>`
- **Text Objects**:
  - `vector add-text --content "..." --x .. --y .. [--font-key noto_sans] [--font-size 48] [--bold] [--italic] [--align left|center|right] [--rotation-deg ..] [--fill <#RRGGBBAA>] [--stroke <#RRGGBBAA>] [--stroke-width ..]`
  - `vector update-text --item-id <id> ... [--clear-stroke]`
  - `vector rasterize-text --layer-id <id>`

### 2.5. `select`, `filter`, `history`, `input` & `ui`
- `select all|clear|reselect|invert|rect|ellipse|wand|info`
- `select modify --kind feather|expand|contract|border|smooth --radius-px <px>`
- `select stroke --width-px <px> --color <#RRGGBBAA> [--position inside|center|outside]`
- `filter apply` & **Filter Live Preview Session**: `filter preview {begin, update, commit, cancel}` (hỗ trợ đủ `invert`, `desaturate`, `auto-contrast`, `auto-levels`, `auto-color`, `brightness-contrast`, `hsl`, `gaussian-blur`, `box-blur`, `motion-blur`, `surface-blur`, `sharpen`, `unsharp-mask`, `high-pass`, `add-noise`, `threshold`, `posterize`, `color-balance`, hoặc `--spec-json`)
- `history undo|redo|list`
- `input down|move|up|click|drag ...` (mô phỏng con trỏ/modifier ở tọa độ tài liệu)
- `ui open-dialog|close-dialog|zoom|pan|rotate-view|mirror|canvas-only`

---

## 3. MCP (`photon-painter-mcp`)
Chạy qua `just mcp` (hoặc `cargo run -p painter-mcp`), cung cấp 3 tool cho LLM/Agent:
- `painter_search`: Tra cứu trực tiếp JSON Schema của `AppCommand`, `AppQuery`, `AppState` từ `painter-protocol`.
- `painter_execute`: Chạy script Rhai gọi `dispatch(cmd, args_map)`, `query(...)`, `sample_pixel(x, y)`, `histogram()` qua Unix IPC socket.
- `painter_screenshot`: Chụp và trả ảnh vùng hiển thị hiện tại từ `DebugRouter` khi chạy cùng GUI.
