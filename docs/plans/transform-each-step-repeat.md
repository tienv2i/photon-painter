# Plan: Transform Each và Step and Repeat

## Mục tiêu

Hoàn thiện các primitive transform hiện có để hỗ trợ hai workflow quen thuộc trong Illustrator/CorelDRAW, không tạo tool vẽ mới:

- `Transform Each` áp dụng cùng một affine operation lên từng object/layer với pivot riêng.
- `Repeat Last Transform` và `Step and Repeat` tạo chuỗi bản sao theo transform lặp.

Phạm vi ưu tiên raster layer, vector layer, group selection, floating selection và layer mask đi cùng object.

## Phase 1 — Transform history

- Tạo `TransformOperation` serializable trong workspace state.
- Ghi operation sau `transform.commit`, duplicate move và các transform hiện có.
- Reset history khi thao tác mới không phải transform.
- Bảo đảm operation deterministic cho CLI/MCP và undo/redo.

**DoD**

- Test lặp operation cho cùng input tạo cùng kết quả.
- Undo/redo khôi phục đúng selection, layer và revision.
- Không giữ buffer pixel lớn trong `UiSnapshot`.

## Phase 2 — Repeat Last Transform

- Thêm command `painter.transform.repeat` dùng lại `layer.duplicate` và affine transform hiện có.
- Mỗi lần gọi tạo một duplicate, áp dụng operation cuối, chọn duplicate mới và cập nhật transform history.
- Thêm menu/shortcut vào nhóm Object/Transform sau khi kiểm tra shortcut map.
- Bảo đảm parity CLI/MCP với schema, label và summary đầy đủ.

**DoD**

- Test raster, vector, multi-layer, mask, locked layer và floating selection.
- Một lần gọi tạo đúng một undo step.
- Cancel hoặc lỗi không để lại duplicate dở dang.

## Phase 3 — Transform Each

- Thêm command/dialog `painter.transform.each` trên hạ tầng transform hiện có.
- Tham số gồm move X/Y, scale X/Y, rotate, skew nếu backend hỗ trợ, flip và anchor 3×3.
- Tính bounds và pivot riêng cho từng selected object.
- Raster dùng GPU preview và commit rasterize khi Apply.
- Vector giữ dữ liệu vector khi affine transform biểu diễn được.

**DoD**

- Test object có bounds, kích thước và rotation khác nhau.
- Group, mask và multi-selection giữ đúng cấu trúc.
- Một transaction undo cho toàn bộ operation.
- Kiểm tra cả ba `CanvasControlScheme` nếu có canvas gesture liên quan.

## Phase 4 — Step and Repeat

- Thêm dialog/command `painter.transform.stepRepeat`.
- Tham số gồm số bản sao, offset X/Y, rotation mỗi bước, scale mỗi bước và anchor.
- Công thức bản sao thứ `i` dùng transform lũy tiến, với giới hạn copies `1..=1000`.
- Từ chối số không hữu hạn hoặc vượt bounds an toàn.
- Preview dùng GPU và chỉ commit khi Apply.

**DoD**

- Tạo được hàng, cột, vòng tròn và spiral bằng transform lặp.
- CLI/MCP chạy deterministic.
- Undo/redo xóa hoặc khôi phục toàn bộ chuỗi trong một bước.
- Không rebuild full snapshot trong lúc scrub preview.

## UI và kiểm thử chung

- Dùng shared dialog framework ở `ui-iced-kit`, không tạo raw widgets trong app shell.
- Tất cả text, tooltip, menu và tab có En/Vi.
- Kiểm tra Dark/Light và cửa sổ `640×420`.
- Kiểm tra dialog resize, error banner, cancel, reopen và persisted state.
- Chạy `cargo xtask ci` sau mỗi phase và commit riêng từng phase.
- Khi port logic từ PhotoCraft, thêm trailer `Based-on: photocraft v<version> (<short-sha>)`.

## Quyết định mặc định

- Triển khai theo thứ tự `Repeat Last Transform` → `Step and Repeat` → `Transform Each`.
- Không thêm randomization trong phiên đầu.
- Không tạo symbol/pattern system mới.
- Không biến transform này thành live filter mới.
