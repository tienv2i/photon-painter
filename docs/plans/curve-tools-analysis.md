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
