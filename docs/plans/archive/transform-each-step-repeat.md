# Plan: Transform Each, Repeat Last Transform và Step and Repeat

## Mục tiêu

Hoàn thiện các primitive transform hiện có để hỗ trợ workflow quen thuộc trong Illustrator/CorelDRAW/Photoshop, không tạo tool vẽ mới:

- `Repeat Last Transform` (`Ctrl+Shift+T`) và `Duplicate & Repeat Transform` (`Ctrl+Alt+Shift+T`): lặp lại phép biến đổi cuối cùng tại chỗ hoặc kèm nhân đôi.
- `Transform Each` (`Ctrl+Alt+Shift+D`): áp dụng cùng một phép biến đổi affine lên từng object/layer đang chọn theo pivot 3×3 riêng.
- `Step and Repeat`: tạo chuỗi bản sao lũy tiến (hàng, cột, vòng tròn, spiral) resample trực tiếp từ nguồn gốc.

Phạm vi hỗ trợ: raster layer, vector layer (giữ dữ liệu vector), text layer, layer mask đi cùng layer, multi-selection và group layer.

## Phase 1 — Core Affine Helper & Transform History

- Tạo `TransformOperation` serializable trong `engine-painter` (`tx`, `ty`, `scale_x`, `scale_y`, `rotation_deg`, `skew_x_deg`, `skew_y_deg`, `flip_h`, `flip_v`, `anchor`, `resample`, `with_copy`).
- Lưu `last_transform_op: Option<TransformOperation>` trên `PainterState` (không reset khi đổi selection hoặc thao tác view; ghi đè khi có transform mới hoặc đổi/đóng document).
- Ghi `last_transform_op` sau `painter.transform.commit`, `painter.transform.flip`, move/duplicate-move (`painter.layer.move`), và các command transform mới.
- Xây dựng helper pure `apply_affine_to_layer_node(...)` hỗ trợ:
  - Raster layer (kèm `LayerMask` nếu linked/present),
  - Vector layer (giữ nguyên vector `VectorPath`; giữ `live_shape` khi chỉ tịnh tiến/scale đồng trục, chuyển `live_shape = None` khi xoay/skew),
  - Text layer,
  - Đệ quy cho `Group` layer và multi-selection (tránh biến đổi trùng con khi cha đã được chọn).

**DoD**

- Unit tests lặp operation cho cùng input tạo cùng kết quả, giữ `last_transform_op` khi đổi selection.
- Test `apply_affine_to_layer_node` trên raster, vector (live & free path), text, mask và group.
- `cargo xtask ci` pass và commit riêng Phase 1.

## Phase 2 — Repeat Last Transform

- Thêm command `painter.transform.repeat` với JSON schema chặt chẽ (`duplicate?: bool`, mặc định theo `last_transform_op.with_copy` hoặc `false`).
- Khi `duplicate == false`: áp `last_transform_op` trực tiếp lên các layer đang chọn (bỏ qua/báo lỗi khi locked).
- Khi `duplicate == true`: nhân đôi các layer đang chọn (kèm group/mask), áp `last_transform_op` lên bản sao mới và chọn bản sao mới.
- Thêm vào menu `Edit -> Transform` và phím tắt `Ctrl+Shift+T` (Repeat Transform) + `Ctrl+Alt+Shift+T` (Duplicate & Repeat Transform), không xung đột `Ctrl+D` / `Ctrl+R`.
- Đầy đủ CLI/MCP parity và i18n `En`/`Vi`.

**DoD**

- Test raster, vector, multi-layer, group, mask, locked layer, cả hai chế độ `duplicate: false` và `duplicate: true`.
- Một lần gọi tạo đúng một undo step; lỗi không để lại duplicate dở dang.
- `cargo xtask ci` pass và commit riêng Phase 2.

## Phase 3 — Transform Each

- Thêm command `painter.transform.each` (undoable) và dialog `painter.dialog.transform.each` (`Ctrl+Alt+Shift+D`).
- Tham số: `tx`, `ty`, `scale_x` (%), `scale_y` (%), `rotation_deg`, `skew_x_deg`, `skew_y_deg`, `flip_h`, `flip_v`, `anchor` (3×3), `duplicate` (Copy).
- Tính tight bounds và pivot riêng cho từng selected object/layer.
- Vector giữ dữ liệu vector; raster dùng resampling chất lượng cao; cả batch là 1 undo step duy nhất.
- Lưu `last_transform_op` sau khi Apply để có thể bấm `Ctrl+Shift+T` lặp tiếp ngay.

**DoD**

- Test nhiều object có bounds, kích thước và vị trí khác nhau (mỗi object xoay/scale quanh tâm riêng).
- Group, mask và multi-selection giữ đúng cấu trúc.
- Dialog dùng shared framework ở `ui-iced-kit`, đủ `En`/`Vi`, kiểm tra Dark/Light và `640×420`.
- `cargo xtask ci` pass và commit riêng Phase 3.

## Phase 4 — Step and Repeat

- Thêm command `painter.transform.stepRepeat` (undoable) và dialog `painter.dialog.transform.stepRepeat`.
- Tham số: `copies` (`1..=200`), `tx`, `ty`, `scale_x` (%), `scale_y` (%), `rotation_deg`, `anchor` (3×3), `pivot_mode` (`object_anchor` | `selection_center` | `custom`), `pivot_x`, `pivot_y`, `group_result` (bool, mặc định `true` khi `copies > 1`).
- Công thức bản sao thứ `i` (`1..=copies`) tính ma trận lũy tiến từ nguồn gốc (`tx*i`, `ty*i`, `rotation_deg*i`, `scale_x^i`, `scale_y^i`) và **resample trực tiếp từ layer gốc** để không bị mờ dần (generation loss).
- Từ chối số không hữu hạn hoặc vượt bounds an toàn.

**DoD**

- Tạo được hàng, cột, vòng tròn (custom pivot) và spiral (custom pivot + scale + rotation) bằng test tự động & xuất ảnh kiểm chứng bằng vision.
- CLI/MCP chạy deterministic; Undo/redo xóa hoặc khôi phục toàn bộ chuỗi trong 1 bước.
- Dialog dùng shared framework ở `ui-iced-kit`, đủ `En`/`Vi`, kiểm tra Dark/Light và `640×420`.
- `cargo xtask ci` pass và commit riêng Phase 4, sau đó archive plan vào `docs/plans/archive/`.
