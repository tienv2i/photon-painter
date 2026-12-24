# Kế hoạch: Nâng cấp Curvature Pen (Centripetal Catmull-Rom + Clamped B-Spline)

> **Status:** Active — Ready for execution (derived from `docs/plans/curve-tools-analysis.md`).
> **Created:** 2026-12-24

---

## Wave 1 — Math & Engine (`L2`, `crates/engine-painter`)
- [x] Thêm `CurveMode { Centripetal, BSpline }` (`#[serde(rename_all = "snake_case")]`, mặc định `Centripetal`) trong `curve_math.rs` & `PainterState::curvature_mode`.
- [x] Nâng cấp `compute_curvature_knots` sang **Centripetal Catmull-Rom ($\alpha = 0.5$)** với bảo vệ điểm trùng ($\Delta < 10^{-6}$) và không tạo loop/overshoot khi độ dài đoạn chênh lệch lớn.
- [x] Cài đặt `compute_bspline_knots(anchors, closed)` chuyển đổi chính xác **Clamped Uniform Cubic B-Spline** (open) và **Periodic Cubic B-Spline** (closed) sang cubic Bézier `Vec<VectorKnot>`.
- [x] Thêm command/param:
  - `painter.pen.setCurveMode` (`{ "mode": "centripetal" | "b_spline" }`, validate enum trả `InvalidParams`).
  - Hỗ trợ `curve_mode` tùy chọn trong `painter.pen.close` (CLI/MCP parity).
- [x] Unit tests trong `curve_math.rs` & `pen_curve_tests.rs`:
  - Centripetal không overshoot trên chuỗi điểm khoảng cách không đều (1px vs 200px), không NaN khi có điểm trùng.
  - B-Spline nằm trong convex hull của control polygon, đạt $C^2$ continuity ở điểm nối, hỗ trợ cả open và closed.
  - CLI/MCP command `painter.pen.setCurveMode` & `painter.pen.close` với `curve_mode`.
- **DoD:** [x] `cargo xtask ci` pass; commit Wave 1.

## Wave 2 — Rubber-band $O(1)$, Zoom-Adaptive Flatness & Options Bar UI (`L5`/`L6`)
- [x] Tối ưu rubber-band preview của `CurvaturePen` trong `crates/ui-iced-painter/src/lib.rs`:
  - Tính cục bộ $O(1)$ trên cửa sổ 4 điểm cuối (không clone toàn bộ `pen_knots` khi >100 điểm).
  - Tôn trọng `smooth == false` (góc nhọn sau double-click không bị uốn cong ở rubber-band).
  - Scale `flatten_cubic` tolerance theo zoom: `(1.5 / zoom as f64).clamp(0.05, 1.5)` cho đường cong mượt ở zoom lớn.
  - Hiển thị preview tương ứng khi `curvature_mode == BSpline`.
- [x] Thêm dropdown/segmented chọn `Curve Mode` (`Centripetal` / `B-Spline`) vào Options Toolbar của `CurvaturePen` (`options_snapshot.rs`) + i18n `En` + `Vi` (`i18n.rs`).
- [x] Unit test snapshot + i18n parity + test hiệu năng rubber-band với 250 điểm.
- **DoD:** [x] `cargo xtask ci` pass; archive plan sang `docs/plans/archive/`; commit Wave 2.
