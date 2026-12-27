//! TrueType/OpenType glyph layout & exact scanline outline rasterizer (`L2`, zero GUI).
//!
//! Uses embedded `Noto Sans` at startup (`0 ms` OS scan) and resolves installed system fonts
//! lazily only after `LazyFontCatalog` has been triggered by the Type tool or `painter.fonts.loadSystem`.

use photon_painter_engine_ui::Rgba8;
use serde::{Deserialize, Serialize};
use ttf_parser::{Face, OutlineBuilder};

use crate::geom::PixelRect;
use crate::shapes::{VectorKnot, VectorPath, VectorSubpath};
use crate::surface::TiledSurface;
use crate::text_layout::measure_text_layout;
use crate::text_spans::TextStyleSpan;
use crate::vector::{FillRule, PathOp, Rasterizer, flatten_cubic};

/// Bundled fallback & default studio UI/Type font (`NotoSans-Regular.ttf`, zero OS scan).
pub const BUNDLED_NOTO_SANS: &[u8] = include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf");
const GLYPH_FLATTEN_TOL: f64 = 0.04;

/// Paragraph horizontal alignment inside a text layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
}

impl TextAlign {
    pub const ALL: &'static [Self] = &[Self::Left, Self::Center, Self::Right];

    pub const fn id(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Center => "center",
            Self::Right => "right",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Left => "Left",
            Self::Center => "Center",
            Self::Right => "Right",
        }
    }

    pub fn from_id(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "left" => Some(Self::Left),
            "center" | "centre" => Some(Self::Center),
            "right" => Some(Self::Right),
            _ => None,
        }
    }
}

/// Payload stored inside [`crate::doc::LayerKind::Text`], caching rasterized `TiledSurface`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextLayerData {
    pub body: String,
    pub family: String,
    pub size_pt: f32,
    pub color: Rgba8,
    pub origin: [f64; 2],
    pub align: TextAlign,
    pub line_height_mul: f32,
    /// Extra horizontal letter spacing (tracking) in pixels between consecutive glyphs.
    #[serde(default)]
    pub tracking: f32,
    #[serde(default)]
    pub bold: bool,
    #[serde(default)]
    pub italic: bool,
    #[serde(default)]
    pub underline: bool,
    #[serde(default)]
    pub strikethrough: bool,
    /// Per-range local style overrides (`[start, end)` in Unicode scalar `char` indices).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spans: Vec<TextStyleSpan>,
    #[serde(default)]
    pub cache: TiledSurface,
}

impl TextLayerData {
    pub fn rebuild_cache(&mut self, doc_bounds: PixelRect, dpi: u16, system_fonts_loaded: bool) {
        self.cache = rasterize_text_surface(self, doc_bounds, dpi, system_fonts_loaded);
    }

    pub fn translate(&mut self, dx: f64, dy: f64, doc_bounds: Option<PixelRect>, dpi: u16, system_fonts_loaded: bool) {
        self.origin[0] += dx;
        self.origin[1] += dy;
        if let Some(bounds) = doc_bounds {
            self.rebuild_cache(bounds, dpi, system_fonts_loaded);
        } else {
            self.cache = self.cache.translated(dx.round() as i32, dy.round() as i32, None);
        }
    }
}

type ColorPolyGroups = Vec<(Rgba8, Vec<Vec<(f64, f64)>>)>;

/// Rasterizes [`TextLayerData`] directly into a sparse `TiledSurface` via scanline coverage.
pub fn rasterize_text_surface(
    data: &TextLayerData,
    doc_bounds: PixelRect,
    dpi: u16,
    system_fonts_loaded: bool,
) -> TiledSurface {
    if data.body.is_empty() || doc_bounds.is_empty() || (data.color.a == 0 && data.spans.is_empty()) {
        return TiledSurface::empty();
    }
    let measured = measure_text_layout(data, dpi, system_fonts_loaded);
    let mut color_groups: ColorPolyGroups = Vec::new();

    for line in &measured.lines {
        for run in &line.runs {
            if run.style.color.a == 0 || run.text.is_empty() {
                continue;
            }
            let font_slice: &[u8] = run.font_bytes.as_deref().map_or(BUNDLED_NOTO_SANS, Vec::as_slice);
            let Ok(face) = Face::parse(font_slice, run.face_idx).or_else(|_| Face::parse(BUNDLED_NOTO_SANS, 0)) else {
                continue;
            };
            let italic_shear = if run.synthetic_italic { 0.24 } else { 0.0 };
            let bold_dx = if run.synthetic_bold { (run.px_per_em * 0.045).clamp(0.6, 3.0) } else { 0.0 };

            let polys = match color_groups.iter().position(|(c, _)| *c == run.style.color) {
                Some(idx) => &mut color_groups[idx].1,
                None => {
                    color_groups.push((run.style.color, Vec::new()));
                    let last_idx = color_groups.len() - 1;
                    &mut color_groups[last_idx].1
                }
            };

            let run_start_x = line.start_x + run.start_dx;
            let mut pen_x = run_start_x;
            for (ch, &step) in run.text.chars().zip(run.char_advances.iter()) {
                let gid = face.glyph_index(ch).or_else(|| face.glyph_index('?'));
                if let Some(id) = gid {
                    let mut collector = GlyphOutlineCollector::new(pen_x, line.baseline_y, run.scale, italic_shear);
                    let _ = face.outline_glyph(id, &mut collector);
                    polys.extend(collector.finish());
                    if bold_dx > 0.0 {
                        let mut bold_col =
                            GlyphOutlineCollector::new(pen_x + bold_dx, line.baseline_y, run.scale, italic_shear);
                        let _ = face.outline_glyph(id, &mut bold_col);
                        polys.extend(bold_col.finish());
                    }
                }
                pen_x += step;
            }

            if run.width > 0.5 && (run.style.underline || run.style.strikethrough) {
                append_line_decorations_polys(
                    polys,
                    &face,
                    run_start_x,
                    run.width + bold_dx,
                    line.baseline_y,
                    run.ascent,
                    run.descent,
                    run.scale,
                    run.px_per_em,
                    run.style.underline,
                    run.style.strikethrough,
                );
            }
        }
    }

    color_groups.retain(|(_, polys)| !polys.is_empty());
    if color_groups.is_empty() {
        return TiledSurface::empty();
    }
    if color_groups.len() == 1 {
        let (color, polys) = &color_groups[0];
        let mut rast = Rasterizer::new(false);
        rast.add_component(polys, PathOp::Combine, FillRule::NonZero);
        return rast.render_to_surface(doc_bounds, *color);
    }

    let mut out = TiledSurface::empty();
    for (color, polys) in &color_groups {
        let mut rast = Rasterizer::new(false);
        rast.add_component(polys, PathOp::Combine, FillRule::NonZero);
        let layer_surf = rast.render_to_surface(doc_bounds, *color);
        composite_surface_over(&mut out, &layer_surf);
    }
    out
}

fn composite_surface_over(dst: &mut TiledSurface, src: &TiledSurface) {
    for (&(tx, ty), src_tile) in src.tiles() {
        let dst_tile = dst.tile_mut(tx, ty);
        for (d_px, s_px) in dst_tile.as_chunks_mut::<4>().0.iter_mut().zip(src_tile.as_chunks::<4>().0.iter()) {
            let sa = u32::from(s_px[3]);
            if sa == 0 {
                continue;
            }
            if sa == 255 || d_px[3] == 0 {
                d_px.copy_from_slice(s_px);
                continue;
            }
            let da = u32::from(d_px[3]);
            let inv_sa = 255 - sa;
            let out_a = sa + (da * inv_sa + 127) / 255;
            if out_a == 0 {
                d_px.copy_from_slice(&[0, 0, 0, 0]);
                continue;
            }
            let da_scaled = (da * inv_sa + 127) / 255;
            for c in 0..3 {
                let num = u32::from(s_px[c]) * sa + u32::from(d_px[c]) * da_scaled;
                d_px[c] = ((num + out_a / 2) / out_a).min(255) as u8;
            }
            d_px[3] = out_a.min(255) as u8;
        }
    }
}

struct GlyphOutlineCollector {
    origin_x: f64,
    baseline_y: f64,
    scale: f64,
    italic_shear: f64,
    current: Vec<(f64, f64)>,
    last: [f64; 2],
    polys: Vec<Vec<(f64, f64)>>,
}

impl GlyphOutlineCollector {
    fn new(origin_x: f64, baseline_y: f64, scale: f64, italic_shear: f64) -> Self {
        Self {
            origin_x,
            baseline_y,
            scale,
            italic_shear,
            current: Vec::new(),
            last: [origin_x, baseline_y],
            polys: Vec::new(),
        }
    }

    #[inline]
    fn map_pt(&self, x: f32, y: f32) -> [f64; 2] {
        let sy = f64::from(y) * self.scale;
        [self.origin_x + f64::from(x) * self.scale + sy * self.italic_shear, self.baseline_y - sy]
    }

    fn finish(mut self) -> Vec<Vec<(f64, f64)>> {
        self.flush_contour();
        self.polys
    }

    fn flush_contour(&mut self) {
        if self.current.len() >= 3 {
            self.polys.push(std::mem::take(&mut self.current));
        } else {
            self.current.clear();
        }
    }
}

impl OutlineBuilder for GlyphOutlineCollector {
    fn move_to(&mut self, x: f32, y: f32) {
        self.flush_contour();
        let p = self.map_pt(x, y);
        self.current.push((p[0], p[1]));
        self.last = p;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.map_pt(x, y);
        self.current.push((p[0], p[1]));
        self.last = p;
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let p0 = self.last;
        let q = self.map_pt(cx, cy);
        let p1 = self.map_pt(x, y);
        let c1 = [p0[0] + (2.0 / 3.0) * (q[0] - p0[0]), p0[1] + (2.0 / 3.0) * (q[1] - p0[1])];
        let c2 = [p1[0] + (2.0 / 3.0) * (q[0] - p1[0]), p1[1] + (2.0 / 3.0) * (q[1] - p1[1])];
        flatten_cubic([p0, c1, c2, p1], GLYPH_FLATTEN_TOL, &mut self.current);
        self.last = p1;
    }

    fn curve_to(&mut self, cx1: f32, cy1: f32, cx2: f32, cy2: f32, x: f32, y: f32) {
        let p0 = self.last;
        let c1 = self.map_pt(cx1, cy1);
        let c2 = self.map_pt(cx2, cy2);
        let p1 = self.map_pt(x, y);
        flatten_cubic([p0, c1, c2, p1], GLYPH_FLATTEN_TOL, &mut self.current);
        self.last = p1;
    }

    fn close(&mut self) {
        self.flush_contour();
    }
}

/// Converts [`TextLayerData`] glyph outlines into a lossless cubic Bézier [`VectorPath`].
pub fn text_to_vector_path(data: &TextLayerData, dpi: u16, system_fonts_loaded: bool) -> VectorPath {
    if data.body.is_empty() {
        return VectorPath::default();
    }
    let measured = measure_text_layout(data, dpi, system_fonts_loaded);
    let mut subpaths = Vec::new();

    for line in &measured.lines {
        for run in &line.runs {
            if run.text.is_empty() {
                continue;
            }
            let font_slice: &[u8] = run.font_bytes.as_deref().map_or(BUNDLED_NOTO_SANS, Vec::as_slice);
            let Ok(face) = Face::parse(font_slice, run.face_idx).or_else(|_| Face::parse(BUNDLED_NOTO_SANS, 0)) else {
                continue;
            };
            let italic_shear = if run.synthetic_italic { 0.24 } else { 0.0 };
            let run_start_x = line.start_x + run.start_dx;
            let mut pen_x = run_start_x;

            for (ch, &step) in run.text.chars().zip(run.char_advances.iter()) {
                let gid = face.glyph_index(ch).or_else(|| face.glyph_index('?'));
                if let Some(id) = gid {
                    let mut builder = GlyphVectorPathBuilder::new(pen_x, line.baseline_y, run.scale, italic_shear);
                    let _ = face.outline_glyph(id, &mut builder);
                    subpaths.extend(builder.finish());
                }
                pen_x += step;
            }
            if run.width > 0.5 && (run.style.underline || run.style.strikethrough) {
                append_line_decorations_subpaths(
                    &mut subpaths,
                    &face,
                    run_start_x,
                    run.width,
                    line.baseline_y,
                    run.ascent,
                    run.descent,
                    run.scale,
                    run.px_per_em,
                    run.style.underline,
                    run.style.strikethrough,
                );
            }
        }
    }
    VectorPath { subpaths, fill_rule: FillRule::NonZero, inverted: false }
}

#[allow(clippy::too_many_arguments)]
fn decoration_bars(
    face: &Face<'_>,
    line_start_x: f64,
    line_w: f64,
    baseline_y: f64,
    ascent: f64,
    descent: f64,
    scale: f64,
    px_per_em: f64,
    underline: bool,
    strikethrough: bool,
) -> Vec<[f64; 4]> {
    let mut bars = Vec::new();
    let default_thick = (px_per_em * 0.065).max(1.2);
    if underline {
        let (y_top, thick) = face.underline_metrics().map_or_else(
            || (baseline_y + descent * 0.35, default_thick),
            |m| (baseline_y - f64::from(m.position) * scale, (f64::from(m.thickness) * scale).max(1.2)),
        );
        bars.push([line_start_x, y_top, line_start_x + line_w, y_top + thick]);
    }
    if strikethrough {
        let (y_top, thick) = face.strikeout_metrics().map_or_else(
            || (baseline_y - ascent * 0.36, default_thick),
            |m| (baseline_y - f64::from(m.position) * scale, (f64::from(m.thickness) * scale).max(1.2)),
        );
        bars.push([line_start_x, y_top, line_start_x + line_w, y_top + thick]);
    }
    bars
}

#[allow(clippy::too_many_arguments)]
fn append_line_decorations_polys(
    polys: &mut Vec<Vec<(f64, f64)>>,
    face: &Face<'_>,
    line_start_x: f64,
    line_w: f64,
    baseline_y: f64,
    ascent: f64,
    descent: f64,
    scale: f64,
    px_per_em: f64,
    underline: bool,
    strikethrough: bool,
) {
    for [x0, y0, x1, y1] in decoration_bars(
        face,
        line_start_x,
        line_w,
        baseline_y,
        ascent,
        descent,
        scale,
        px_per_em,
        underline,
        strikethrough,
    ) {
        polys.push(vec![(x0, y0), (x1, y0), (x1, y1), (x0, y1)]);
    }
}

#[allow(clippy::too_many_arguments)]
fn append_line_decorations_subpaths(
    subpaths: &mut Vec<VectorSubpath>,
    face: &Face<'_>,
    line_start_x: f64,
    line_w: f64,
    baseline_y: f64,
    ascent: f64,
    descent: f64,
    scale: f64,
    px_per_em: f64,
    underline: bool,
    strikethrough: bool,
) {
    for [x0, y0, x1, y1] in decoration_bars(
        face,
        line_start_x,
        line_w,
        baseline_y,
        ascent,
        descent,
        scale,
        px_per_em,
        underline,
        strikethrough,
    ) {
        let pts = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
        let knots = pts
            .into_iter()
            .map(|p| VectorKnot {
                anchor: p,
                in_ctrl: p,
                out_ctrl: p,
                smooth: false,
                symmetric: false,
                width_scale: 1.0,
            })
            .collect();
        subpaths.push(VectorSubpath { knots, closed: true, op: PathOp::Combine });
    }
}

type CubicSeg = ([f64; 2], [f64; 2], [f64; 2], [f64; 2]);

struct GlyphVectorPathBuilder {
    origin_x: f64,
    baseline_y: f64,
    scale: f64,
    italic_shear: f64,
    start: [f64; 2],
    last: [f64; 2],
    segs: Vec<CubicSeg>,
    subpaths: Vec<VectorSubpath>,
}

impl GlyphVectorPathBuilder {
    fn new(origin_x: f64, baseline_y: f64, scale: f64, italic_shear: f64) -> Self {
        Self {
            origin_x,
            baseline_y,
            scale,
            italic_shear,
            start: [origin_x, baseline_y],
            last: [origin_x, baseline_y],
            segs: Vec::new(),
            subpaths: Vec::new(),
        }
    }

    #[inline]
    fn map_pt(&self, x: f32, y: f32) -> [f64; 2] {
        let sy = f64::from(y) * self.scale;
        [self.origin_x + f64::from(x) * self.scale + sy * self.italic_shear, self.baseline_y - sy]
    }

    fn flush_contour(&mut self) {
        if self.segs.is_empty() {
            return;
        }
        if (self.last[0] - self.start[0]).hypot(self.last[1] - self.start[1]) > 1e-4 {
            self.segs.push((self.last, self.last, self.start, self.start));
        }
        let n = self.segs.len();
        if n >= 2 {
            let mut knots = Vec::with_capacity(n);
            for i in 0..n {
                let prev = (i + n - 1) % n;
                knots.push(VectorKnot {
                    anchor: self.segs[i].0,
                    in_ctrl: self.segs[prev].2,
                    out_ctrl: self.segs[i].1,
                    smooth: false,
                    symmetric: false,
                    width_scale: 1.0,
                });
            }
            self.subpaths.push(VectorSubpath { knots, closed: true, op: PathOp::Combine });
        }
        self.segs.clear();
    }

    fn finish(mut self) -> Vec<VectorSubpath> {
        self.flush_contour();
        assign_glyph_contour_ops(&mut self.subpaths);
        self.subpaths
    }
}

/// Classifies per-glyph contours by nesting depth so inner counters (`O`, `P`, `A`, `B`, `8`)
/// become `PathOp::Subtract` holes ordered immediately after their enclosing outer contours.
fn assign_glyph_contour_ops(subpaths: &mut Vec<VectorSubpath>) {
    if subpaths.len() <= 1 {
        return;
    }
    let polys: Vec<Vec<(f64, f64)>> = subpaths.iter().map(|s| s.to_polyline(0.25).0).collect();
    let mut depths: Vec<(usize, usize)> = Vec::with_capacity(subpaths.len());
    for (i, poly) in polys.iter().enumerate() {
        let sample = poly.first().copied().unwrap_or((0.0, 0.0));
        let mut depth = 0usize;
        for (j, other) in polys.iter().enumerate() {
            if i != j && point_in_polygon(sample, other) {
                depth += 1;
            }
        }
        depths.push((i, depth));
    }
    depths.sort_by_key(|&(_, depth)| depth);
    let mut ordered = Vec::with_capacity(subpaths.len());
    let mut slots: Vec<Option<VectorSubpath>> = subpaths.drain(..).map(Some).collect();
    for (idx, depth) in depths {
        if let Some(mut sub) = slots[idx].take() {
            sub.op = if depth % 2 == 1 { PathOp::Subtract } else { PathOp::Combine };
            ordered.push(sub);
        }
    }
    *subpaths = ordered;
}

fn point_in_polygon(pt: (f64, f64), poly: &[(f64, f64)]) -> bool {
    let n = poly.len();
    if n < 3 {
        return false;
    }
    let (px, py) = pt;
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (xi, yi) = poly[i];
        let (xj, yj) = poly[j];
        let intersects = ((yi > py) != (yj > py)) && (px < (xj - xi) * (py - yi) / (yj - yi) + xi);
        if intersects {
            inside = !inside;
        }
        j = i;
    }
    inside
}

impl OutlineBuilder for GlyphVectorPathBuilder {
    fn move_to(&mut self, x: f32, y: f32) {
        self.flush_contour();
        let p = self.map_pt(x, y);
        self.start = p;
        self.last = p;
    }

    fn line_to(&mut self, x: f32, y: f32) {
        let p = self.map_pt(x, y);
        if (p[0] - self.last[0]).hypot(p[1] - self.last[1]) > 1e-5 {
            self.segs.push((self.last, self.last, p, p));
            self.last = p;
        }
    }

    fn quad_to(&mut self, cx: f32, cy: f32, x: f32, y: f32) {
        let p0 = self.last;
        let q = self.map_pt(cx, cy);
        let p1 = self.map_pt(x, y);
        let c1 = [p0[0] + (2.0 / 3.0) * (q[0] - p0[0]), p0[1] + (2.0 / 3.0) * (q[1] - p0[1])];
        let c2 = [p1[0] + (2.0 / 3.0) * (q[0] - p1[0]), p1[1] + (2.0 / 3.0) * (q[1] - p1[1])];
        self.segs.push((p0, c1, c2, p1));
        self.last = p1;
    }

    fn curve_to(&mut self, cx1: f32, cy1: f32, cx2: f32, cy2: f32, x: f32, y: f32) {
        let p0 = self.last;
        let c1 = self.map_pt(cx1, cy1);
        let c2 = self.map_pt(cx2, cy2);
        let p1 = self.map_pt(x, y);
        self.segs.push((p0, c1, c2, p1));
        self.last = p1;
    }

    fn close(&mut self) {
        self.flush_contour();
    }
}

#[cfg(test)]
mod tests {
    use photon_painter_engine_core::{CommandInvocation, EngineError, Install, Result, Session};
    use serde_json::json;

    use crate::doc::{LayerKind, PainterDocumentSlot};

    #[test]
    fn text_to_path_converts_glyphs_to_vector_knots_and_preserves_vector_layer() -> Result<()> {
        let mut install = Install::new();
        photon_painter_engine_ui::register(&mut install);
        crate::register(&mut install);
        let mut session = Session::from_install(install);

        session.execute(CommandInvocation::new("painter.doc.new", json!({ "width": 240, "height": 120 })))?;
        session.execute(CommandInvocation::new("painter.layer.addVector", json!({})))?;
        let created = session.execute(CommandInvocation::new(
            "painter.text.create",
            json!({ "body": "O", "x": 20.0, "y": 10.0, "size_pt": 72.0, "color": [30, 80, 220, 255] }),
        ))?;
        let text_lid =
            created.data["layer_id"].as_u64().ok_or_else(|| EngineError::Failed("missing text layer_id".into()))?;

        let converted = session.execute(CommandInvocation::new("painter.text.toPath", json!({})))?;
        assert_eq!(converted.data["layer_id"], json!(text_lid));
        assert!(converted.data["subpath_count"].as_u64().is_some_and(|n| n >= 2));
        assert!(converted.data["knot_count"].as_u64().is_some_and(|n| n >= 8));

        {
            let slot = session.slot::<PainterDocumentSlot>()?;
            let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
            // Must remain nested inside its parent Vector Layer container
            assert!(doc.is_inside_vector_layer(text_lid));
            let layer = doc.layer(text_lid).ok_or_else(|| EngineError::Failed("missing layer".into()))?;
            let LayerKind::Vector(v) = &layer.kind else {
                return Err(EngineError::Failed("expected LayerKind::Vector after text.toPath".into()));
            };
            assert_eq!(v.fill_color, Some(photon_painter_engine_ui::Rgba8::rgb(30, 80, 220)));
            assert!(!v.cache.is_empty());
            // Inner counter of 'O' must be a Subtract hole with transparent center pixel
            assert!(
                v.path.subpaths.iter().any(|s| s.op == crate::vector::PathOp::Subtract),
                "glyph 'O' must contain a Subtract counter subpath"
            );
            let [min_x, min_y, max_x, max_y] = v.path.object_bounds();
            let cx = ((min_x + max_x) * 0.5).round() as i32;
            let cy = ((min_y + max_y) * 0.5).round() as i32;
            let center_px = v.cache.read_pixel(cx, cy);
            assert_eq!(center_px[3], 0, "center hole of 'O' must be transparent, got {center_px:?}");
        }

        // Undo restores editable Text layer
        session.undo()?;
        let slot = session.slot::<PainterDocumentSlot>()?;
        let doc = slot.active_doc().ok_or_else(|| EngineError::Failed("no doc".into()))?;
        let layer = doc.layer(text_lid).ok_or_else(|| EngineError::Failed("missing layer".into()))?;
        assert!(matches!(layer.kind, LayerKind::Text(_)));
        Ok(())
    }
}
