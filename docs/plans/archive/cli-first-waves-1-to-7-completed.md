# Kế hoạch đã hoàn tất (Archived): CLI-First Two-Plane Migration — Waves #1 – #7

- **Ngày hoàn tất & lưu trữ**: 2026-12-06 (Commit `79f35fb`)
- **Trạng thái**: **Hoàn tất 100% & Lưu trữ** — Phần còn lại (Giai đoạn 5 Cutover `--strict-gui` & Giai đoạn 6 Dev Logs/Signals + GUI↔Headless Replay) tiếp tục theo dõi tại [../cli-first-architecture-migration.md](../cli-first-architecture-migration.md).
- **Chi tiết nghiệm thu**: Xem thêm [HANDOFF.md](../../HANDOFF.md) (Upgrade Wave 14).

---

## Tóm tắt Hạng mục Đã Hoàn thành

1. **Giai đoạn 1 & 2 — Single Authoritative `PainterCore` & CLI Parity (`0` `pending_gui_commands`)**:
   - Đưa toàn bộ dữ liệu tài liệu (`TiledSurface`, `VectorShapeItem`, `SelectionMask`, `SavedChannel`, `HistoryTimeline`), bộ lọc và công cụ về `CoreDocumentRuntime` trong `crates/core`.
   - Hoàn thiện parity trong `painter-protocol` (`AppCommand` / `AppQuery` / `WorkspaceUiState`), `painter-core`, `painter-headless` và `photon-painter-ctl` cho:
     - `RetouchStroke` (`Clone`, `HealingBrush`, `SpotHeal`, `Blur`/`Sharpen`/`Smudge`, `Dodge`/`Burn`/`Sponge`) & `ApplyLiquify`
     - Interactive Sessions (`Transform`, `Crop`, `FilterPreview`, `Gradient`, `LayerStylePreview`)
     - `EditFill`, `StrokeSelection`, `TransformEach`, `AlignLayers`, `DistributeLayers`, `MergeVisible`, `FlattenImage`
     - `VectorPathOps` (`Boolean`, `ExpandStroke`, `OffsetPath`, `Join`, `Cut`) & `VectorTextOps` (`AddVectorText`, `UpdateVectorText`, `RasterizeTextLayer` bằng `usvg`/`resvg`)
     - `CoreRenderSnapshot` + `composite_doc_region_rgba`, kịch bản replay `scenarios/agent_paint_vector_export.jsonl`, và `scripts/check_architecture.py`.

2. **Giai đoạn 4 — Component hóa Tầng 2 (`crates/ui-components`, `0%` `painter-core`/`fw-*`)**:
   - Tách thuần UI (`Props -> Outcome / UiIntent`) cho: `ColorPanel`, `LiquifyDialog`, toàn bộ `OptionsToolbar`, 3 tab dock phải (`Layers`, `Channels`, `Paths`), menu chuột phải bảng `Layers` (`Blending Options`, `Rasterize Layer`, `Rasterize Text`, `Merge Visible`, `Flatten Image`, background/empty-space menus), `CanvasContextMenu` 18 ngữ cảnh, `CanvasSize`/`ImageSize` dialogs/overlays, `FilterDialogBodyUi` 16 bộ lọc, `StudioHomeScreen`, `ShortcutsReference`, và toàn bộ Selection/Move/Vector/Gradient/Symmetry/Measure/Retouch/Text/Warp overlays.

3. **Nâng cấp Text Tool (`T`) & Sửa lỗi Trực quan**:
   - Bổ sung Fill & Outline swatches + đồng bộ palette khi sửa lại text object cũ.
   - Tải font hệ thống không block UI (`SystemFontCatalog` chạy nền).
   - Khắc phục render preview xoay bằng UV `Mesh` 4 góc, sửa cache key `line_height`, tối ưu layout measurement và hit-test hộp text khi xoay.

## Cổng Kiểm chứng Đạt được trước Commit `79f35fb`
- `python3 scripts/check_architecture.py`: **PASS** (`pending_gui_commands = 0`, Tier 1/2 clean, metric Giai đoạn 5 = `58`)
- `cargo fmt --all -- --check`: **0 lỗi**
- `cargo clippy --workspace --all-targets -- -D warnings`: **0 cảnh báo**
- `cargo test --workspace`: **278 passed, 0 failed** (`painter-core` 140, `painter-ui-components` 81, `painter-gui` 41, `painter-cli` 10, `painter-plugin-runtime` 6 [1 ignored]).
