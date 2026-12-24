# Analysis Plan: Non-Bézier Curve Tools (Curvature / B-Spline / Spiro / Hobby Spline)

> **Status:** Saved for future analysis (research & evaluation only — **NOT** an implementation plan).
> **Created:** 2026-12-23

---

## 1. Objective

Analyze and compare non-Bézier curve drawing paradigms (curves authored **without manual Bézier tangent handles**) to decide which curve model(s) best fit `photon-painter`'s vector & illustration workflow, existing `VectorPath` representation, and UX philosophy.

---

## 2. Candidate Curve Models to Analyze

| Curve Model | Reference Apps | Authoring UX | Key Properties to Evaluate |
| :--- | :--- | :--- | :--- |
| **Curvature Pen (Catmull-Rom)** | Photoshop, Illustrator, CSP | Click points directly **on** the curve; double-click for corner | Already partially exists in `crates/engine-painter/src/curve_math.rs` (`compute_curvature_knots`). Evaluate local vs global editability, cusp behavior, and overshoot on sharp turns. |
| **Uniform / Clamped B-Spline** | Inkscape, Krita, Blender | Place control polygon vertices; curve smoothly approximates inside hull | Guaranteed $C^2$ continuity, strong local control, zero overshoot, exact conversion to piecewise cubic Bézier. Evaluate whether "off-curve" control points feel intuitive to illustrators. |
| **Spiro (Euler Spiral / Clothoid)** | Inkscape, FontForge | Click points **on** the curve (G4/G2/corner/left/right constraints) | Optimal aesthetic curvature (linear curvature progression), ideal for line-art & lettering. Evaluate solver stability, non-local ripple when moving a point, and license/clean-room implementation (`libspiro` math). |
| **Hobby Spline** | MetaPost, Inkscape/Typst | Click points **on** the curve with optional tension | Visually pleasing mock-curvature splines, cheaper and more stable than Spiro, converts cleanly to cubic Bézier. |
| **Quadratic / Cubic Interpolating Spline** | Clip Studio Paint, Procreate | Click/tap points on curve + live drag preview | Fast, predictable, easy corner/smooth toggle. |

---

## 3. Research Questions to Answer in Future Analysis

1. **Data Model Compatibility:**
   - Can the chosen curve model convert cleanly to `VectorPath` (cubic Bézier knots) on commit, or should we store a parametric/source representation (similar to `LiveShapeSpec`) so users can re-edit points later without falling back to Bézier handles?
2. **Tool Taxonomy & Discoverability:**
   - Should this live as a sub-tool of `Pen` (e.g. `PenMode::Bezier | Curvature | BSpline | Spiro`), or a dedicated `Curve` tool?
   - How does it interact with `PathSelect` (node editing) and `Raster layer` auto-float-merge behavior?
3. **Editing Ergonomics:**
   - Adding/inserting points on an existing curve without distorting distant segments (locality).
   - Switching individual points between Smooth and Corner (double-click / Alt-click).
   - Open vs closed paths, variable stroke width, and SVG import/export fidelity.
4. **Performance & Numerical Stability:**
   - Real-time rubber-band preview latency during pointer move.
   - Behavior under extreme zoom, coincident points, or sharp acute angles.

---

## 4. Deliverable When Analysis Is Conducted

Produce a short decision memo comparing the candidates above against the 4 research questions, with a recommended primary curve mode (and optional secondary mode) before any implementation plan is drafted.

---

## 5. Findings & Decision Memo (2026-12-24)

### 5.1. Codebase Audit (`CurvaturePen` hiện trạng)
- **Đã có sẵn:** `PainterTool::CurvaturePen` (`Shift+P`), `compute_curvature_knots` trong `crates/engine-painter/src/curve_math.rs`, `painter.pen.toggleSmooth` (double-click đổi smooth/corner), và auto-float-merge trên Raster layer.
- **3 vấn đề kỹ thuật đã phát hiện:**
  1. **Uniform Catmull-Rom gây overshoot/loop:** `compute_curvature_knots` đang dùng tiếp tuyến đồng đều `(next - prev) * 0.5`, dễ vồng hoặc tự cắt khi khoảng cách giữa các điểm chênh lệch lớn. Nên nâng cấp lên **Centripetal Catmull-Rom ($\alpha = 0.5$)**.
  2. **Độ trễ rubber-band & mất góc nhọn khi preview:** `ui-iced-painter/src/lib.rs` đang cấp phát và tính lại `compute_curvature_knots` trên toàn bộ `pen_knots` ($O(N)$) ở mỗi frame di chuột (chậm khi >100 điểm) và bỏ qua cờ `smooth == false` của điểm cuối. Chỉ cần cửa sổ 4 điểm cuối ($O(1)$) và tôn trọng cờ `smooth`.
  3. **Gãy khúc khi zoom lớn:** `flatten_cubic(..., 1.5, ...)` dùng ngưỡng cố định `1.5` doc-px (ở zoom 1600% thành 24 screen-px). Cần scale theo zoom: `(1.5 / zoom).clamp(0.05, 1.5)`.

### 5.2. Trả lời 4 câu hỏi nghiên cứu
1. **Data Model Compatibility:** Giữ `VectorPath` (cubic Bézier) làm định dạng chuẩn sau khi commit để 100% tương thích `PathSelect`, Boolean ops, Variable Width, SVG/PSD/ORA export. Cả **Centripetal Catmull-Rom** và **Clamped Cubic B-Spline** đều chuyển đổi chính xác sang cubic Bézier mà không cần đổi cấu trúc PCZ.
2. **Tool Taxonomy & Discoverability:** Không thêm tool rời làm rối ToolRail. Giữ `CurvaturePen` trong nhóm Pen và thêm lựa chọn chế độ cong trên Options Toolbar (`Centripetal` mặc định | `B-Spline`), đồng bộ qua `painter.pen.options` và `painter.pen.close` (`curve_mode`).
3. **Editing Ergonomics:**
   - **Primary (`Centripetal Catmull-Rom`):** Điểm nằm trực tiếp trên đường cong (quen thuộc với người dùng Photoshop/Illustrator), điều khiển cục bộ 4 điểm lân cận, double-click/Alt-click chuyển Smooth ↔ Corner sắc nét.
   - **Secondary (`Clamped Cubic B-Spline`):** Điểm là đa giác điều khiển (quen thuộc với Inkscape/Krita), liên tục $C^2$, tuyệt đối không overshoot, lý tưởng cho nét mượt line-art.
   - **Spiro / Hobby:** Để sau vì cần solver phi tuyến lặp và cân nhắc license `libspiro`.
4. **Performance & Numerical Stability:** Rubber-band $O(1)$ trên cửa sổ cục bộ, bỏ qua các điểm trùng nhau ($\Delta < 10^{-6}$), và `flatten_cubic` thích ứng zoom đảm bảo 60fps ngay cả với >500 điểm ở zoom 1600%.

### 5.3. Quyết định
- **Primary mode:** Nâng cấp `CurvaturePen` lên **Centripetal Catmull-Rom ($\alpha = 0.5$)** + tối ưu rubber-band $O(1)$ & zoom-adaptive flatness.
- **Secondary mode:** Thêm **Clamped Cubic B-Spline** trong Options Bar của `CurvaturePen` (chuyển đổi chính xác sang cubic Bézier).
- **Kế hoạch triển khai:** Xem `docs/plans/curve-tools-upgrade.md`.
