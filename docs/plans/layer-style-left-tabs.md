# Layer Style với tab dọc bên trái

Đang triển khai trên nền v1.5.5 (d756c0e). Độc lập với rich-text-style-spans.md.

## Tiến độ

- Phase 1 đã tích hợp cấu hình tab trong Session và view model ở 98b638b.
- Phase 2 đã tích hợp điều hướng trái và hàng số ở b4cfdff. Cột tab rộng
  176–200 px, chuyển sang bộ chọn khi thẻ hẹp hơn 516 px. Chiều rộng nhãn
  ước lượng theo chữ đã dịch. Kiểm tra lại khi đổi font hoặc tỉ lệ giao diện.
- Phase 3 phát hiện khi thu cửa sổ từ lớn xuống 640×420, dialog giữ tọa độ
  cũ, chỉ còn chỗ cho bốn tab. Giới hạn lại góc trên trái theo chiều cao
  cần dùng và giảm hàng tab từ 32 xuống 28 px khi thiếu chỗ.
- Đã chụp 72 ảnh (9 tab × En/Vi × Light/Dark × 1280×900/640×420), kiểm tra kích thước và xem mẫu. Thử lỗi khóa lớp lúc Apply ở En/Dark 640×420. Còn kiểm tra màu sai, kéo resize bằng chuột và biên từng thanh số.
- B1–B4 còn mở. Bắt đầu B1 bằng kiểm thử 1% và preview tắt rồi bật lại.
  Hiện ui.dialog.setLivePreview gọi cancel khi tắt và handle_effects_cancel
  lấy mất bản gốc. Tách phục hồi tạm thời khỏi việc kết thúc phiên chỉnh sửa.

## Hiện trạng và cách tái hiện

Mở tài liệu 800×600, gọi `painter.effectsDialog.open`, chụp bằng CLI
`--attach … screenshot` sau khi cửa sổ vẽ xong. Chuyển sang Blending bằng
`ui.dialog.setField` với `{"field":"__active_tab","value":"blending","skip_preview":true}`.

Ảnh En/Dark 1920×1163 cho thấy thẻ rộng 608 px, thanh tab khoảng 572 px.
Trong `ui-iced-kit/src/kit.rs`, `dialog_tab_strip` chia đều 9 nút bằng
`FillPortion(1)`. Trừ đường phân cách và đệm ngang 12 px, mỗi nhãn còn
khoảng 50 px. Chữ không xuống dòng và chỉ khung ngoài cắt phần tràn.
Blending Options đè lên Drop Shadow, Bevel & Emboss mất đuôi ở cả hai ảnh.
Drop Shadow đang được chọn dù Enabled tắt. Blending có 5 thanh trượt
và 3 công tắc kênh nên cần kiểm tra chuyển giữa các trang khác chiều cao.

## Bố cục thanh trượt trong cả 9 tab

Mỗi thông số kéo chiếm đúng một hàng, kể cả ở 640×420.

```text
Opacity:       [------------o---] [ 75.0]
Angle (°):     [----------o-----] [120.0]
Distance (px): [--o-------------] [  6.0]
Blur (px):     [---o------------] [  8.0]
```

## Phase 1 — Mô hình và kích thước dùng chung

- L1 `engine-ui` thêm lựa chọn vị trí tab cho dialog, mặc định ngang khi thiếu.
  Truyền qua schema, trạng thái, model L4 và snapshot L6. L2 chỉ định bên trái
  khi mở Layer Style trong `engine-painter/src/effects_handlers.rs`.
- L4 `ui-kit/src/dialog.rs` phân biệt không tab, ngang và dọc trong
  `DialogMetrics::body_max_height`. Tab dọc trả lại 40 px đang dành cho hàng ngang.
  Tính chiều cao thân theo phần lớn hơn giữa danh sách và nội dung, giới hạn theo
  viewport. Giữ góc trên trái khi đổi trang và kéo giãn.
- Thử cột trái 176–200 px logic, hàng 32 px theo token. Đo nhãn En/Vi với Noto Sans,
  tính cả đệm và rãnh cuộn. L4 tính chiều rộng tối thiểu của hàng từ nhãn dài
  nhất trong tab (kể cả đơn vị và dấu hai chấm), khoảng cách, thanh trượt
  còn đủ chỗ kéo và ô số đủ hiển thị cả giá trị biên.
- Giữ tab dọc ở 640×420 nếu đủ chỗ. Khi thu hẹp, thanh trượt co trước.
  Nếu hai cột không còn vừa, chuyển danh sách tab sang bộ chọn gọn có cuộn.
  Luôn giữ nhãn, thanh trượt và ô số trên cùng một hàng.

**DoD** — Test headless cho mặc định cũ, round-trip cấu hình, kích thước thường,
640×420 và sát ngưỡng chuyển bố cục. Các dialog ngang giữ nguyên.

## Phase 2 — Điều hướng và tương tác

- L5 tách widget điều hướng dùng chung khỏi `kit.rs`. Header và footer toàn chiều rộng.
  Thân gồm danh sách trái, vạch 1 px và trường bên phải. Hai vùng cuộn độc lập
  khi tràn. Giữ hàng chọn trong tầm nhìn, đưa nội dung trang mới về đầu.
- L5 dùng nhánh hàng ngang trong `ui-iced-kit/src/kit.rs` và `dialog_field_row`
  cho các thanh trượt Layer Style. Nhãn dịch một dòng (`Wrapping::None`),
  thanh trượt `Length::Fill`, ô số cố định bên phải. Căn giữa theo chiều dọc,
  thẳng cột trong từng tab. Kéo cập nhật số, nhập số cập nhật vị trí nút kéo.
- Giữ thứ tự 9 mục và mặc định Drop Shadow. Dùng `surface_selected` cho trang
  đang xem, `surface_hover` khi rê. Bấm nhãn chỉ đổi `DIALOG_TAB_FIELD_KEY`.
  Giữ Enabled ở bên phải. Blending không có Enabled. Không tự bật hiệu ứng,
  không tạo Undo khi đổi tab, không mất giá trị đã nhập.
- Giữ Live Preview, Cancel, Apply và tay kéo ở chân. Lỗi nằm trong vùng nội dung
  cuộn. Khóa nền modal. Không thêm lệnh riêng cho GUI hay làm mới toàn bộ khi kéo.

**DoD** — Test đổi tab qua CLI/MCP và widget, kiểm tra cả hiệu ứng tắt và bật,
Cancel khôi phục trạng thái ban đầu, Apply gộp chỉnh sửa vào một bước Undo.

## Phase 3 — Kiểm chứng theo UI_GUIDELINES §2.5

- Chụp En/Vi × Dark/Light × thường/640×420. Duyệt đủ 9 mục, kiểm tra riêng
  Blending, Drop Shadow, Color Overlay và Bevel & Emboss, lỗi nhập màu và resize.
- Kiểm tra từng hàng kéo ở giá trị nhỏ nhất và lớn nhất trong toàn bộ ma trận.
  Nhãn không xuống dòng, ô số không nhảy, hai đầu thanh trượt thẳng cột.
- Đối chiếu tọa độ góc trên trái, footer luôn thao tác được, không chồng/cắt chữ,
  không khóa dịch thô, không cuộn thừa. Kiểm tra dialog ngang khác làm đối chứng.

**DoD** — Lưu bằng chứng trước/sau và kết quả kiểm thử. Mỗi phase chạy
`cargo xtask ci` rồi commit riêng khi đạt. Chuyển kế hoạch vào archive khi hoàn tất.

## Mở rộng tab Blending Options từ PhotoCraft

Đối chiếu tĩnh Photon Painter 1.5.5 (d756c0e) với `../photocraft` 0.24.6
(de3ef4ca12). Các mục dưới đây là đề xuất. Có thể làm B1 song song về mặt
thiết kế với Phase 1, tích hợp vào Phase 2 rồi chạy lại Phase 3 sau mỗi đợt.

### Phạm vi cập nhật core

Giữ nguyên L0 `engine-core`. Session, registry và history hiện có đủ để
gọi một lệnh Apply. PhotoCraft đặt xử lý layer trong
`crates/engine-core/src/cmd/layer_menu_cmds.rs`, còn Photon đặt nghiệp vụ
ở L2 `engine-painter`. Đưa hành vi và ca kiểm thử tương ứng vào L2.
Không thêm dependency PhotoCraft hay egui. L1/L4/L5 phụ trách mô tả trường,
tính kích thước và widget. L6 chuyển sự kiện và cập nhật phần preview thay đổi.

| Nhóm trong tab | Photon hiện tại | Đề xuất |
|---|---|---|
| General Blending | LayerNode có blend và opacity, sidebar có lệnh riêng | Dùng chung danh sách mode hợp lệ theo loại lớp và thêm Opacity vào dialog |
| Advanced Blending | Fill Opacity, bật/tắt đầu ra R/G/B | Giữ ba công tắc độc lập với lựa chọn kênh Blend If |
| Blend If | Một bộ ngưỡng độ sáng, bốn số đơn trên UI | Gray/R/G/B độc lập, mỗi kênh có This Layer và Underlying Layer |
| Mask và hiệu ứng | Mask raster, nhiều lượt vẽ FX | Thêm Layer Mask Hides Effects, Blend Interior Effects as Group và Transparency Shapes Layer theo từng bước |
| Nhóm và clipping | Có group, clip_to_below và inherit_alpha | Thêm Blend Clipped Layers as Group và Knockout None/Shallow/Deep sau kiểm thử nhóm |
| Vector Mask Hides Effects | LayerNode chưa có vector mask riêng | Hoãn đến khi có mô hình và renderer vector mask. Không dùng filter/transform mask thay thế |

Tham chiếu PhotoCraft dưới `crates/` gồm `ui-egui/src/dialogs/layer_style.rs`
(set_blending_fields, blending_json), `doc/src/{blend_if,advanced}.rs`,
`compose/src/{composite,advanced}.rs` và `compose/src/blend_if_split_fade_tests.rs`.
Chỉ xét RGB 8-bit trong đợt đầu. Các chế độ màu khác cần quy tắc riêng.

### B1 — General Blending và giao dịch chỉnh sửa

- Trên cùng là Blend Mode, Opacity, tiếp theo Fill Opacity và Channels.
  Mọi giá trị đơn dùng hàng nhãn, slider, số như Phase 2. Giữ đồng bộ sidebar.
- Thay tuple trong `tools.rs` bằng snapshot nhỏ gồm doc/layer ID, blend,
  opacity, fill và effects. Trong `effects_handlers.rs` kiểm tra đích, khóa
  và tham số trước khi lấy snapshot. Mỗi preview xuất phát từ bản gốc và
  toàn bộ giá trị đang sửa. Tắt preview hoặc Cancel khôi phục bản gốc.
  Apply ghi một giao dịch kể cả khi preview đang bật. Không gọi nối tiếp
  setBlend, setOpacity và setEffects thành ba bước Undo.
- `arg_opacity` coi 1 là 100% trong khi UI nhập 0–100. Dùng đơn vị rõ ràng
  tại biên dialog, giữ quy ước API cũ cho client cũ. Không làm tròn giá trị
  chưa chỉnh khi chỉ đổi tab. Bổ sung schema chung cho `painter.layer.setEffects`
  (hiện chỉ khai báo id) và `painter.effects.preview` (hiện object trống),
  label/summary, enum và bounds. Từ chối giá trị sai trước khi sửa tài liệu.

**DoD** — Kiểm tra 0/1/50/100%, mode sai, lớp khóa, preview on/off, Cancel,
Apply, Undo/Redo, CLI batch và MCP search/execute trên cùng một tài liệu.

### B2 — Blend If từng kênh và ngưỡng tách đôi

- `effects.rs` có cặp ngưỡng. `effects_handlers.rs` mở bằng phần tử [0]
  và patch bằng [u,u]. Bảo toàn cả hai đầu khi mở, đổi kênh và Apply.
  Đọc PCZ cũ vào Gray, mặc định RGB toàn dải. Giữ tham số đơn cũ cho
  ngưỡng trùng nhau. Định nghĩa rõ ưu tiên hoặc báo lỗi nếu gửi cả hai dạng.
- Thêm bộ chọn kênh và hai hàng gradient. Mỗi hàng có cặp đen và cặp trắng
  0–255. Kéo cả cặp hoặc tách tay nắm, cho nhập chính xác đầu đang chọn qua
  ô số bên phải và chọn đầu bằng bàn phím. Giữ mỗi cặp theo thứ tự, cho phép
  vùng đen và trắng giao nhau. Đổi kênh chỉ đổi bộ giá trị hiển thị.
- PhotoCraft nhân trọng số hai phía và các kênh. Đối chiếu quy tắc bỏ qua
  phía không có pixel, Gray 30/59/11 làm tròn và `weight_8bit`. Photon dùng
  0.299/0.587/0.114 và nội suy khác ở biên. Giữ cách tính cũ cho PCZ cũ
  bằng phiên bản dữ liệu nếu ảnh chuẩn cho thấy khác biệt. Xác định rõ
  nguồn trước overlay và nền trước shadow khi đối chiếu thứ tự ghép.
- Kiểm tra `compose.rs` cả đường ghép vùng lẫn `sample_document_pixel`,
  vì đường lấy mẫu riêng chưa gọi cùng phép Blend If. Kiểm tra adjustment
  đang bị loại khỏi nhánh FX. Chỉ mở tùy chọn cho loại lớp đã hỗ trợ.
  Chốt hành vi Clear Effects vì hiện gán lại LayerEffects và xóa cả Blend If.

**DoD** — Fixture RGB với cùng độ sáng khác kênh, nền trong suốt, ngưỡng
trùng và tách, biên 0/255, hai phía cùng hoạt động. Đối chiếu mẫu PhotoCraft
đen [68,136] tại 67/68/136 cho 0, 1/69, 1. So pixel preview, lấy mẫu,
PNG xuất và PCZ mở lại. Xác minh giới hạn ORA riêng.

### B3 — Mask và hiệu ứng nội bộ

- Tách tạo hình alpha và áp mask lên kết quả FX. Thử bóng đổ vượt mép mask,
  Fill 0% với overlay, stroke và inner glow. Hiện overlay nằm trong nhánh
  fill > 0 trong khi các hiệu ứng bên trong được vẽ sau đó.
- Lần lượt thêm Layer Mask Hides Effects, Blend Interior Effects as Group
  và Transparency Shapes Layer. Mặc định PhotoCraft lần lượt tắt, tắt, bật.
  Kiểm tra ảnh cũ trước khi chọn mặc định di trú. Kiểm tra kênh bị loại
  trên cả FX vì hiện channel_mask chỉ được áp trong lượt nội dung.

**DoD** — Mỗi cờ có ảnh kiểm chứng bật/tắt, kiểm tra kết hợp mask, opacity,
Fill và Blend If. Các tùy chọn mặc định giữ kết quả tài liệu cũ.

### B4 — Clipping và Knockout

- Mô hình hóa nền tại đầu nhóm và nền sâu theo `compose/src/advanced.rs`.
  Phân biệt nhóm cô lập, pass-through, có/không có Background, và lớp kẹp.
  So sánh ghép cả chuỗi với ghép từng lớp. Giữ riêng hành vi inherit_alpha.
  PhotoCraft mặc định blend_clipped bật và knockout None. Kiểm tra tương thích
  với cách Photon ghép từng lớp trước khi áp cho file cũ.
- Tái sử dụng nền theo vùng/tile 256×256, tính thêm biên FX, tránh sao chép
  canvas theo độ sâu nhóm. Preview giới hạn viewport hoặc proxy, gộp sự kiện
  kéo và bỏ qua xử lý nâng cao khi toàn bộ tùy chọn mặc định.

**DoD** — Test nhóm lồng nhau với ba mức Knockout, hai chế độ clipping,
mép tile và tài liệu lớn. Chỉ đưa cờ ra UI khi renderer, CLI/MCP, lưu/mở
và Undo đã qua kiểm thử. Chạy lại ma trận Phase 3 và cargo xtask ci từng đợt.

Mọi commit tham chiếu hoặc port PhotoCraft dùng trailer sau.

```text
Based-on: photocraft v0.24.6 (de3ef4ca12)
```
