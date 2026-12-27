# Photon Painter — Lịch sử chỉnh sửa, vùng chọn, Transform và cây lớp

Kế hoạch đã hoàn tất (W1–W8) · Mốc khảo sát `82e1bf7` · Lưu trữ vào `docs/plans/archive/`.

Mục tiêu là bảo toàn các chỉnh sửa, cho người dùng biết chính xác đối tượng nào sẽ thay đổi, hiển thị đủ nét viền trong lúc kéo và chỉ tạo nhóm khi có yêu cầu. Kế hoạch này thay phần tự tạo nhóm của [thiết kế cũ](vector-layer-container.md). Giữ khả năng đọc và chỉnh sửa nhóm vector đã có.

## Tiến độ hoàn tất ngày 27/12/2026

| Wave | Mốc mã nguồn | Đã kiểm tra |
|---|---|---|
| W1 | `f6ac1f3` | CI 799 test. So từng pixel Undo/Redo bằng CLI trên 5 công cụ sau mở PNG, Invert và quay lại tab. Cả 15 ca đều khớp. Deselect khi không có mask trả Disabled và giữ Redo. |
| W2 | `c5b0835` | CI 801 test. So mask của 8 cách chọn, thử Replace/Add rỗng, toggle lớp cuối và Selection Undo. Layer ID để vẽ có thể còn khi tập chọn rỗng. |
| W3 | `56c96e0` | CI chuẩn 802 test. Khung `paint_bounds` bao nét viền, `src_bounds` giữ hình học. Đã chụp X11 trong lúc kéo ở Fit, 100%, 200% và đa chọn Fit. Kích thước vùng đỏ chênh tối đa 1 px. |
| W4 | `03b0982` | CI 803 test. Lớp độc lập, nhóm chỉ định, khóa cha, Ungroup rồi vẽ thêm, Undo/Redo. |
| W5 | `1493069` | CI 804 test. Kiểm tra cây trước khi di chuyển và tạo nhóm. GUI gửi `include_below: false` với Boolean/Combine. CLI/MCP mặc định `true` để giữ script cũ. |
| W6 | `0a5a0c6` | CI xanh (809 test). Mở rộng `LayerRowSpec` (`LayerRowKind`, `parent_id`, `is_last_sibling`, `ancestor_continues`, `selected`, `is_primary`, `selected_descendants`, `effective_visible`, `effective_locked`, `is_default_blend`, `path_label`) với serde default tương thích ngược; duyệt cây $O(N)$ một lượt; cột mắt cố định, ô chevron `16 px` đồng nhất, đường nối `1 px` dừng ở con cuối, thumbnail `26 px` + icon loại `13 px` cùng hiện, vạch nhấn `2 px` cho lớp chính, badge đếm riêng cho nhóm thu gọn chứa con đang chọn, kéo thả phân biệt vào nhóm (`parent_id`) với vạch chèn (`drop_at`/`drop_above`). |
| W7 | `24fb450` | CI xanh (810 test). Từ chối `InvalidParams` trước khi ghi dữ liệu cho 8 trường enum (`brush.set.stabilizer_mode`, `doc.new.{bg_mode,bg_preset,color_mode}`, `select.fromLayer.{op,target}`, `select.save_to_channel.{indicates,op}`), chặn `width=0`/`height=0`/`dpi=0`, đồng bộ schema `painter.doc.new` và khai báo schema tường minh cho `painter.layer.select`. Bảo toàn revision và nhánh Redo khi từ chối. Ghi nhận giới hạn môi trường `ui.pointer.inspect`: trên compositor bị che/không có khung hình mới, `frame_id` phụ thuộc vòng vẽ nền tảng (không đổi backend mặc định). |
| W8 | Commit lưu trữ này | Nghiệm thu tích hợp CLI đầu cuối (22 bước: mở PNG → Brush → Undo/Redo khớp từng byte → Shape/Text độc lập → Group → Transform Commit → Ungroup → xuất/mở lại `.pcz` trong `28.9 ms`), kiểm tra tài liệu thưa `8192×8192` với 103 lớp + 2 đối tượng xa nhau + Transform trong `8.0 ms`. CI toàn workspace xanh. Lưu trữ kế hoạch vào `docs/plans/archive/`. |

## Bằng chứng và giới hạn

Các bộ dữ liệu ở `/mnt/data/AI-Workspace/Outputs/photon-qa/` dùng cho đối chứng cục bộ. Mỗi Wave chuyển ca liên quan thành fixture tự sinh trong test để CI chạy độc lập. Dùng thư mục tạm riêng khi chạy script vì có đầu ra trùng tên.

| Ca | Đã quan sát | Phân biệt khi đánh giá |
|---|---|---|
| H1 · verify/repro.json, more | PNG 520×320, Brush từ (150,160) tới (360,160). Sau Undo còn 5.492 pixel khác ảnh gốc. Cả Brush, Eraser, Dodge, Blur, Spot Healing đều sai khi mở hoặc quay lại tab. | Sau Invert rồi vẽ, Undo nét vẽ đúng. stroke.apply và Cancel là đối chứng. Không lấy kết quả retouch không đổi pixel trên nền trắng làm bằng chứng. |
| H2 · selection/elog | New → Rect → Undo → Deselect → Redo trả nothing to redo. Bỏ Deselect thì Redo được. | Lỗi xảy ra khi mask đã rỗng. Deselect có mask vẫn cần Undo. |
| S1 · selection/log, blog | Bảy công cụ và 15 tổ hợp hình chữ nhật cho trạng thái và bounds hợp lý. Quét khoảng trống bằng Move giữ cả hai ID cũ. | Chưa so toàn bộ mask. Bỏ chọn pixel, node và layer là ba nghiệp vụ riêng. |
| T1 · selection/transform.jpg, multi.jpg | Viền 40 px mất nửa ngoài khi kéo Transform ở Fit và 100%. Với hai hình viền 32 px chỉ phần ngoài khung chung bị cắt. | Move trực tiếp giữ đủ viền trong ca thử. Ở Fit viền trở lại ngay khi thả. Cần bắt khung hình lúc vẫn giữ chuột. |
| G1 · layers/tree.png, closed.png | Thu nhóm làm hàng cha sáng như được chọn. Thumbnail thay icon loại lớp. Sau Ungroup, vẽ tiếp có thể nhóm lại. | PNG trùng trên mẫu hai hình đơn giản sau Ungroup. Chưa suy rộng cho nhóm có opacity, mask, blend hoặc clipping. |
| Q1 · verify/enum2, inspect | 8/57 trường enum nhận INVALID. Trạng thái modal qua inspect có lúc trễ, frame_id có lúc đứng. | Chưa xác định lỗi backend. Không dùng riêng phản hồi dispatch để kết luận đã vẽ. |

## Quy ước đề xuất và phạm vi tương thích

- **Lớp độc lập mặc định.** Shape, Pen, Curvature Pen, Vector Brush và Text mới tạo một đối tượng cùng cấp ngay trên lớp đang hoạt động. Không có lớp đích thì thêm ở đỉnh tài liệu. Khi chọn trực tiếp một nhóm có thể chỉnh sửa, thêm vào đầu hiển thị của nhóm. Nếu chọn con, giữ đúng cha trực tiếp. Từ chối đích bị khóa hoặc sai loại trước khi sửa cây.
- **Giữ thao tác tường minh.** Group, Ungroup, Duplicate cùng cấp, nhóm vector do người dùng tạo qua `painter.layer.addVector`, Add to Active, Break Apart, Boolean, Live Blend và sửa Text vẫn có ý nghĩa riêng. Append thêm subpath vào đối tượng tương thích. Không tự bật append, không tự bung nhóm tài liệu cũ, không thêm tùy chọn Auto Group.
- **Ba vùng chọn độc lập.** Ctrl+D và Ctrl+Shift+A xóa mask pixel. Path Select và Direct Select xử lý node theo công cụ. Move quản lý tập lớp. Nhấp khoảng trống ở chế độ chọn theo nội dung hoặc quét Replace không trúng sẽ xóa tập đối tượng và ẩn handles. Giữ đích vẽ hợp lệ nếu có. Không thay đổi hành vi kéo Current Layer, Ctrl đảo chế độ, Ctrl+Alt chọn xuyên lớp, Shift thêm/bớt, chuột phải hoặc thao tác cảm ứng.
- **Hai loại giới hạn.** Khung hiển thị Move và Transform phải bao trọn phần vẽ nhìn thấy. Giữ tọa độ path, pivot, mốc biến đổi, thông số số học và kết quả Commit ổn định. Không sửa tọa độ hình học chỉ để che lỗi preview.
- **Tương thích tự động hóa.** Không đổi ngầm ý nghĩa ID, tham số hoặc đường dẫn file. ID sinh tự động có thể đổi khi bỏ lớp cha. Dùng ID trả về thay cho số cố định. Ghi rõ thay đổi hành vi trong tài liệu CLI/MCP. Các đề xuất bên dưới là tiêu chí triển khai, chưa phải tính năng đã phát hành.

## Thứ tự và phụ thuộc

Triển khai tuần tự W1 → W2 → W3 → W4 → W5 → W6 → W7 → W8. W3 sửa preview trên cả cấu trúc hiện tại và lớp độc lập trước khi W4 đổi cách tạo lớp. W5 kiểm tra lại lựa chọn sau thay đổi cây. W6 dùng dữ liệu W2 và W5. Mỗi Wave gồm test tái hiện, thay đổi tối thiểu, kiểm chứng và một commit sau CI xanh. Nếu cần hoàn tác, đảo commit phụ thuộc theo thứ tự ngược và giữ nguyên dữ liệu người dùng.

### W1 · P0 — Undo và Redo an toàn

- [ ] Trong `engine-core/src/session.rs` kiểm tra mốc lịch sử bị đánh dấu sau open/select/close/recover. Hiện snapshot chỉ được lấy ngay trước lệnh undoable. Khi end chạy, begin và move đã ghi pixel. Bổ sung khả năng chuẩn bị mốc trước lần ghi đầu của phiên bằng API chung, giữ L0 độc lập với Painter. Chỉ chụp khi cần, dùng snapshot chia sẻ tile, không sao chép toàn canvas.
- [ ] Gọi từ L2 cho stroke và retouch sau xác thực, trước dab đầu. Rà Quick Mask, Layer Mask, Selection Brush, Transform và di chuyển vùng chọn với cùng vòng đời. End chỉ ghi một bước khi có thay đổi. Cancel, lỗi, đổi tab giữa phiên và phiên không có dab phải phục hồi hoặc hủy an toàn, không tiêu thụ Redo. Không lưu phiên tương tác đang mở vào mốc khôi phục.
- [ ] Tại `commands/selection.rs` và `selection_handlers.rs`, chặn Deselect rỗng trước khi ghi history. Đồng bộ enabled, shortcut, menu, click canvas và hành vi CLI khi disabled. Giữ lại mask Reselect hợp lệ gần nhất. Kiểm tra cả Undo chọn lớp riêng qua `painter.layer.selectionUndo`.
- **Đạt khi** H1 trên 5 công cụ × mở file/quay lại tab/đã Invert cho ảnh Undo trùng từng pixel với trước thao tác và Redo trùng sau thao tác. Lặp trong một tile và qua biên 256, có/không export. H2 giữ nguyên độ sâu Undo, nhánh Redo và journal theo hợp đồng. Tài liệu khác không đổi.

### W2 · P1 — Chọn, bỏ chọn và mục tiêu chỉnh sửa

- [ ] Trong `doc.rs`, phân biệt chọn rỗng tường minh với mặc định chọn lớp active. Hiện `move_layer_ids()` rơi về active khi vector ID rỗng. Rà mọi nơi đọc tập này, nhất là Transform, xóa, nhóm, căn chỉnh, đổi tab và sidebar. Khi rỗng, không âm thầm biến đổi lớp vẽ dự phòng. Khi có nhiều lớp, lớp chính phải nằm đầu và không trùng ID.
- [ ] Trong `move_ops.rs`, `input.rs` và `shortcuts.rs`, phân biệt click, kéo qua ngưỡng, điểm nằm trong khoảng trống giữa nhiều hình, click handle, quét rỗng và Shift-quét rỗng. Replace rỗng bỏ chọn, Add rỗng giữ nguyên. Shift bỏ lớp cuối phải ẩn khung. Chỉ lưu lịch sử chọn lớp khi tập hoặc lớp chính đổi. Loại ID đã xóa và tránh tính con hai lần khi chọn cả cha lẫn con.
- [ ] Test Rect, Ellipse, Lasso, Selection Brush, Magic Wand, Quick Select, Similar Color, Select All. So mask trước/sau Deselect → Reselect, Undo/Redo, outline move → Cancel. So Replace/Add/Subtract/Intersect/Xor trên vùng trùng, giao một phần và rời nhau, gồm lỗ rỗng, feather, mép canvas. Kiểm tra node khi click trống, Escape và mục tiêu mask đang chỉnh sửa.
- **Đạt khi** GUI, CLI và MCP trả cùng tập ID, lớp chính và mask cho cùng chuỗi lệnh. Xóa mask không làm mất chọn node/lớp. Bỏ chọn lớp không phá mask. Alt+Z khôi phục đúng tập chọn lớp theo shortcut hiện có. Không có handles còn sót.

### W3 · P1 — Viền dày và khung Transform

- [ ] Ở `engine-painter/src/transform.rs` và `transform/batch.rs`, tách giới hạn hình học, giới hạn pixel đã vẽ và vùng cần cập nhật. Dùng dữ liệu stroke/cache có sẵn, xét cap, join, miter, độ rộng biến thiên, AA, mask và hiệu ứng được hỗ trợ. Không dùng một padding cố định. Hợp nhất vùng nhìn thấy theo từng đối tượng sau biến đổi, loại trùng cha–con.
- [ ] Trong `ui-iced-painter/src/gpu_cache.rs`, sửa đồng bộ rect lấy mẫu, gốc texture, UV, bốn đỉnh quad, warp grid, khóa cache và invalidation. Hiện nhiều bước dùng cùng `sess.src_bounds`. Nếu chỉ nới texture, UV hoặc quad vẫn có thể cắt hoặc co hình. Kiểm tra hit-test, handles, snap, xoay và mirror tại cùng mốc. Giữ nguyên phần raster nằm ngoài vùng chọn.
- [ ] Dùng tile bị chạm và vùng cũ hợp vùng mới. Không cấp một texture khổng lồ cho hai hình nhỏ ở xa nhau. Khi kéo dùng GPU, không gọi refresh_snapshot đầy đủ. Nếu một mode không hỗ trợ preview chính xác, xác định rõ đường xử lý trước khi bật mode đó.
- **Đạt khi** T1 một hình [110,90,255,200] có vùng vẽ [90,70,275,220]. Hai hình có khung hình học [45,50,451,270] và vùng vẽ [29,34,467,286]. So trước kéo, giữ chuột, thả, Commit, Cancel, Undo ở Fit, 100%, 200%. Test stroke 0/1/8/32/40/80 px, zoom lẻ, nét chạm mép tile, scale không đều, xoay, lật, perspective và warp. Dịch nguyên pixel phải giữ bề dày, không mất góc hoặc để vệt. Tách sai số AA khỏi lỗi cắt.

### W4 · P1 — Dừng tự tạo nhóm vector

- [ ] Thay nhánh `CreateNew` và `UpgradeStandalone` tự bọc lớp trong `resolve_vector_insert_target` và `insert_into_vector_layer` bằng cơ chế tìm cha và vị trí chèn dùng chung. Giữ nhánh nhóm tường minh và quy tắc khóa tổ tiên. Cập nhật active, edit target, channel, selection, revision và dirty region cùng một lần.
- [ ] Rà mọi nơi tạo mới ở `vector_handlers.rs`, `vector_brush.rs`, `inline_text_handlers.rs` và đường GUI/CLI. Phân biệt tạo mới, sửa đối tượng hiện có, thêm subpath, nhân bản và hủy nhập chữ. Không sử dụng `new_layer` như bằng chứng nếu schema hoặc handler bỏ qua trường này.
- [ ] Cập nhật test cũ đang đòi tự tạo container. Giữ test chặn Raster trên vector, cho phép tô mask và bảo toàn nhóm vector cũ. Kiểm tra không có group rỗng hoặc ID ma khi hủy.
- **Đạt khi** vẽ hai Shape và một Text trên raster tạo ba lớp cùng cấp, không tạo cha phụ. Ungroup → vẽ tiếp không tái nhóm. Kiểm chứng ở root, nhóm thường lồng nhau, nhóm vector cũ, lớp khóa và tài liệu trống. Undo/Redo trả đúng thứ tự, ID và lớp chính.

### W5 · P1 — Group thủ công và thao tác nhiều đối tượng

- [ ] Trong `layer_ops.rs::group_layers`, ghi nhận cha, thứ tự, khóa và loại đích **trước** khi lấy node ra khỏi cây. Hiện kiểm tra `all_in_vector` sau khi remove nên có nguy cơ nhận sai loại. Viết test xác minh trước khi sửa. Từ chối chu trình, đích cấm và di chuyển vào hậu duệ. Thất bại phải giữ nguyên cây.
- [ ] Kiểm tra Group/Ungroup, Duplicate, kéo đổi cấp, Undo/Redo, khóa, mask, clip, blend, visibility. Với lớp không liền kề hoặc khác cha, xác định thứ tự kết quả theo quy tắc hiện hành và cảnh báo trong tài liệu nếu composite có thể đổi. Không tự làm phẳng file cũ.
- [ ] Rà `vector_ops.rs::collect_target_vector_ids`. Hiện chọn một hình có thể tự lấy thêm hình ngay dưới. Đề xuất GUI yêu cầu đủ đối tượng cho Combine/Boolean phá hủy. Giữ phép toán trong một path nhiều subpath. Tách trường hợp Blend, Break Apart và tương thích script cũ. Nếu thêm tham số chọn đích, công bố schema và mặc định tương thích trước khi đổi GUI.
- **Đạt khi** không tác động nhầm hình ngoài tập người dùng yêu cầu. Group lồng nhau, nhóm cũ, nhiều nhóm và lớp độc lập qua lại được. Chạy lại S1, T1 trên cả hai kiểu cây. Xác minh cùng ID chỉ biến đổi một lần.

### W6 · P1 — Bảng Layers rõ cấp và loại lớp

- [ ] L1 cung cấp IconId, token và nhãn En/Vi. L4 `ui-kit/src/studio.rs` mở rộng `LayerRowSpec` với loại lớp ổn định, cha, nhánh cuối, đường nối tổ tiên, chọn trực tiếp, lớp chính, số hậu duệ được chọn và trạng thái ẩn/khóa kế thừa. Giữ mặc định serde tương thích. L6 `sidebar_snapshot.rs` ánh xạ dữ liệu, tránh quét lại từng cây con cho mỗi hàng. Không sao chép thumbnail vào snapshot.
- [ ] L5 `ui-iced-kit/src/layers_panel.rs` giữ cột mắt cố định và dành cùng ô chevron 16 px cho mọi hàng. Thụt 12–16 px/cấp, đường nối 1 px dừng ở con cuối, folder và số con trực tiếp cho nhóm. Thumbnail 26 px và icon loại 14–16 px cùng hiện. Không dùng màu làm tín hiệu duy nhất. Phân biệt Vector, Raster, Text, Blend, Fill, Adjustment, Clone, File và nhóm vector cũ.
- [ ] Hàng chọn trực tiếp có nền chọn, lớp chính có vạch nhấn, nhóm thu chứa lớp chọn có chỉ báo đếm riêng. Thu/mở không đổi tập chọn. Tên một dòng, dòng phụ gồm loại, opacity và blend khi khác mặc định. Ưu tiên icon, tên và mask khi hẹp. Giới hạn thụt sâu, dùng tooltip cho đường dẫn đầy đủ, giữ cột ổn định khi tải thumbnail.
- [ ] Kiểm tra click chevron, tên, mắt, mask, Ctrl+thumbnail, Shift-click, đổi tên, kéo vào nhóm và chèn giữa hàng, menu chuột phải. Phân biệt hover đích nhóm với vạch chèn. Giữ UI theo bộ điều khiển dùng chung. Mẫu HTML trong `layers/` chỉ dùng đối chiếu hành vi.
- **Đạt khi** nhìn ra loại layer dù đã đổi tên và có thumbnail. Thu nhóm chứa lớp con đang chọn không làm người dùng hiểu là đã chọn cả nhóm. Kiểm tra 0/1/3/6 cấp, nhóm rỗng, tên Việt dài, mask và FX, panel 256/300/380 px, En/Vi × Dark/Light, cửa sổ thường và 640×420. Kiểm mọi ứng dụng dùng thành phần thay đổi.

### W7 · P2 — Hợp đồng lệnh và kiểm chứng GUI

- [ ] Sửa enum sai ở brush.set (stabilizer_mode), doc.new (bg_mode, bg_preset, color_mode), select.fromLayer (op, target), select.save_to_channel (indicates, op). Kiểm tra thêm width=0 và schema layer.select. Dùng InvalidParams trước khi ghi dữ liệu. Kiểm input hợp lệ và trường hợp thiếu điều kiện độc lập. Đồng bộ label, summary, enabled, journal, undoable và schema với CLI commands, batch, MCP search/execute.
- [ ] Tách kiểm tra `ui.pointer.inspect` khỏi kiểm tra logic. Trên X11 và phiên mặc định, ghi backend thực, viewport, scale, request/seq, frame_id, revision, overlay và ảnh sau thao tác. Chờ điều kiện có giới hạn thời gian. Thử khi cửa sổ hiện và bị che. Nếu chỉ có bằng chứng môi trường thì ghi giới hạn, không thay backend mặc định.
- **Đạt khi** 8 trường từ chối INVALID mà không đổi tài liệu hoặc Redo. Có đối chứng hợp lệ. Ghi rõ trạng thái tái hiện của inspect và đường kiểm thử GUI đáng tin cậy.

### W8 · Nghiệm thu tích hợp và lưu hồ sơ

- [ ] Chạy luồng mở PNG → vẽ → Undo/Redo → tạo vector/Text → Shift chọn → Group → thu/mở → kéo Transform → Commit/Cancel → Ungroup → bỏ chọn → chuyển tab → lưu bản sao và mở lại. So cây, mask, ID trong cùng phiên và pixel. Với ORA, PSD, SVG kiểm tra theo tính năng codec thực sự hỗ trợ, phân biệt raster hóa khi xuất với mất dữ liệu do sửa cây.
- [ ] So thời gian bắt đầu kéo, p95 frame, số lần full refresh, số tile tải và bộ nhớ cực đại trên cùng máy trước/sau. Dùng ảnh 520×320 và tài liệu thưa 8192×8192 với 1/100/1000 lớp, hai đối tượng xa nhau. Giữ lock ngắn, gộp sự kiện, không quét canvas mỗi frame. Lưu ảnh đối chiếu, lệnh chạy, số đo và giới hạn chưa thử.
- **Đạt khi** H1/H2/S1/T1/G1 qua kiểm thử tự động và các luồng giao diện tương ứng. Không bỏ qua thất bại vì tổng số test xanh. Cập nhật tài liệu hành vi, ghi thay đổi tương thích, chuyển kế hoạch và walkthrough hoàn thành vào `docs/plans/archive/` trong commit cuối.

## Cổng bắt buộc cho từng Wave

1. Chạy test nhắm trúng lỗi trên bản cũ, ghi hiện tượng và tiêu chí mong đợi. Đối với tính năng mới, viết test hợp đồng trước. Ưu tiên Session headless ở L0–L3 và widget dùng chung ở L4–L5.
2. Kiểm tra CLI và MCP cho lệnh thay đổi. Kiểm tra trực tiếp GUI nếu có tương tác hoặc preview. Lưu dữ liệu QA ngoài repo, không sửa ảnh gốc. Ghi rõ phần chưa kiểm chứng.
3. Chạy `cargo xtask ci` gồm fmt, layers, Clippy và workspace tests. Khi đạt DoD và CI, commit riêng Wave đó. Không gộp thay đổi ngoài phạm vi. Giữ kế hoạch này trong thư mục đang hoạt động tới khi hoàn tất W8.
