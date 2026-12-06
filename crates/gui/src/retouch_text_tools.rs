//! Tier 3 Retouch (`Clone Stamp`, `Blur / Sharpen / Smudge`, `Dodge / Burn / Sponge`) and
//! `Text Tool (T)` state, contextual toolbar controls, canvas overlays, and `usvg`/`resvg`
//! anti-aliased multi-line Unicode/Vietnamese text rasterizer.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use egui::{
    Color32, ColorImage, Context, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind,
    TextureHandle, TextureOptions, Ui, Vec2,
};
use painter_core::engine::{
    BlurBrushMode, BlurBrushSession, CloneStampSession, DodgeBurnMode, DodgeBurnSession,
    PatternStampSession, RasterizedTextBitmap, SpotHealingSession, ToneRange, VectorShapeItem,
    VectorTextData, builtin_patterns,
};
use painter_ui_components::{
    ButtonVariant, CanvasViewTransform, EmbeddedFont, PainterIcon, Strings, sharp_button,
    sharp_checkbox, sharp_dropdown_tipped, sharp_icon_button, sharp_palette, sharp_scrubber,
    toolbar_divider,
};

pub use painter_core::engine::VectorTextAlign as TextAlign;

// ---------------------------------------------------------------------------
// 1. Clone Stamp / Pattern Stamp / Spot Healing Tool State (`S`)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CloneToolMode {
    #[default]
    CloneStamp,
    PatternStamp,
    SpotHealing,
}

fn builtin_pattern_options() -> &'static [(usize, &'static str)] {
    static OPTS: OnceLock<Vec<(usize, &'static str)>> = OnceLock::new();
    OPTS.get_or_init(|| {
        builtin_patterns()
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                let name: &'static str = Box::leak(p.name.into_boxed_str());
                (i, name)
            })
            .collect()
    })
}

pub struct CloneToolState {
    pub mode: CloneToolMode,
    pub aligned: bool,
    pub sample_all_layers: bool,
    /// Document-space source anchor set via `Alt + Click`.
    pub source_pos: Option<[f32; 2]>,
    /// Persistent `src - dst` offset when `aligned` is true.
    pub aligned_offset: Option<[f32; 2]>,
    pub active_session: Option<CloneStampSession>,
    /// Live source cursor position in document space while stroking.
    pub live_source_pos: Option<[f32; 2]>,
    /// Index into `builtin_patterns()` for `CloneToolMode::PatternStamp`.
    pub pattern_index: usize,
    /// Pattern tile scale percentage (`10.0..=500.0`) for `CloneToolMode::PatternStamp`.
    pub pattern_scale_pct: f32,
    pub active_pattern_session: Option<PatternStampSession>,
    pub active_healing_session: Option<SpotHealingSession>,
    /// Document-space stroke path points for live translucent overlay while painting Spot Healing.
    pub healing_stroke_points: Vec<[f32; 2]>,
}

impl Default for CloneToolState {
    fn default() -> Self {
        Self {
            mode: CloneToolMode::CloneStamp,
            aligned: true,
            sample_all_layers: false,
            source_pos: None,
            aligned_offset: None,
            active_session: None,
            live_source_pos: None,
            pattern_index: 0,
            pattern_scale_pct: 100.0,
            active_pattern_session: None,
            active_healing_session: None,
            healing_stroke_points: Vec::new(),
        }
    }
}

pub fn render_clone_toolbar(
    ui: &mut Ui,
    s: &Strings,
    clone: &mut CloneToolState,
    brush_size: &mut f32,
    brush_hardness: &mut f32,
    brush_opacity: &mut f32,
) -> (bool, bool, bool) {
    let mode_opts = [
        (CloneToolMode::CloneStamp, s.tool_clone),
        (CloneToolMode::PatternStamp, s.tool_pattern_stamp),
        (CloneToolMode::SpotHealing, s.tool_spot_healing),
    ];
    sharp_dropdown_tipped(
        ui,
        "clone_mode_dd",
        &mut clone.mode,
        &mode_opts,
        132.0,
        "Retouch stamp mode: Clone Stamp, Pattern Stamp, or Spot Healing",
    );
    toolbar_divider(ui);
    let sz_c = sharp_scrubber(ui, s.opt_size, brush_size, 1.0..=500.0, " px", 104.0);
    let hd_c = sharp_scrubber(ui, s.opt_hardness, brush_hardness, 0.0..=100.0, "%", 104.0);
    let op_c = sharp_scrubber(ui, s.opt_opacity, brush_opacity, 1.0..=100.0, "%", 104.0);
    match clone.mode {
        CloneToolMode::CloneStamp => {
            toolbar_divider(ui);
            sharp_checkbox(ui, &mut clone.aligned, s.clone_aligned)
                .on_hover_text("Keep constant offset from Alt+Click source across strokes");
            ui.add_space(6.0);
            sharp_checkbox(ui, &mut clone.sample_all_layers, s.eyedropper_all_layers)
                .on_hover_text("Sample clone source from all visible layers");
            toolbar_divider(ui);
            let p = sharp_palette(ui.ctx());
            let hint = if let Some([sx, sy]) = clone.source_pos {
                format!("Source: ({:.0}, {:.0}) · {}", sx, sy, s.clone_hint)
            } else {
                s.clone_hint.to_owned()
            };
            ui.label(egui::RichText::new(hint).small().color(p.text_muted));
        }
        CloneToolMode::PatternStamp => {
            toolbar_divider(ui);
            let pat_opts = builtin_pattern_options();
            if clone.pattern_index >= pat_opts.len() {
                clone.pattern_index = 0;
            }
            sharp_dropdown_tipped(
                ui,
                "pattern_stamp_dd",
                &mut clone.pattern_index,
                pat_opts,
                128.0,
                "Seamless pattern tile to stamp",
            );
            ui.add_space(4.0);
            sharp_scrubber(
                ui,
                s.layer_mask_scale,
                &mut clone.pattern_scale_pct,
                10.0..=500.0,
                "%",
                104.0,
            );
            ui.add_space(6.0);
            sharp_checkbox(ui, &mut clone.aligned, s.clone_aligned)
                .on_hover_text("Keep pattern tiling aligned to canvas coordinates across strokes");
        }
        CloneToolMode::SpotHealing => {
            toolbar_divider(ui);
            let p = sharp_palette(ui.ctx());
            ui.label(
                egui::RichText::new("Paint over blemish to heal")
                    .small()
                    .color(p.text_muted),
            );
        }
    }
    (sz_c, hd_c, op_c)
}

/// Draw semi-transparent reddish-coral mask stroke while painting Spot Healing.
pub fn paint_spot_healing_overlay(
    painter: &Painter,
    xform: &CanvasViewTransform,
    points: &[[f32; 2]],
    brush_size: f32,
) {
    if points.is_empty() {
        return;
    }
    let color = Color32::from_rgba_unmultiplied(230, 72, 72, 95);
    let radius = (brush_size * 0.5 * xform.zoom() as f32).max(1.5);
    let mut widget_pts: Vec<Pos2> = Vec::with_capacity(points.len());
    for &[x, y] in points {
        let p = xform.map_to_widget(Pos2::new(x, y));
        if widget_pts
            .last()
            .is_none_or(|prev| prev.distance_sq(p) >= 0.25)
        {
            widget_pts.push(p);
        }
    }
    if widget_pts.len() <= 1 {
        let p = widget_pts
            .first()
            .copied()
            .unwrap_or_else(|| xform.map_to_widget(Pos2::new(points[0][0], points[0][1])));
        painter.circle_filled(p, radius, color);
    } else {
        painter.line(widget_pts, Stroke::new(radius * 2.0, color));
    }
}

/// Draw Clone Stamp source crosshair on the canvas.
pub fn paint_clone_source_overlay(
    painter: &Painter,
    xform: &CanvasViewTransform,
    source_doc: [f32; 2],
    brush_size: f32,
) {
    let center = xform.map_to_widget(Pos2::new(source_doc[0], source_doc[1]));
    let r = (brush_size * 0.5 * xform.zoom() as f32).max(6.0);
    let arm = (r * 0.6).clamp(6.0, 14.0);
    let dark = Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 200));
    let light = Stroke::new(1.0, Color32::WHITE);
    painter.circle_stroke(center, r, dark);
    painter.circle_stroke(center, r, light);
    painter.line_segment(
        [
            Pos2::new(center.x - arm, center.y),
            Pos2::new(center.x + arm, center.y),
        ],
        dark,
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - arm),
            Pos2::new(center.x, center.y + arm),
        ],
        dark,
    );
    painter.line_segment(
        [
            Pos2::new(center.x - arm, center.y),
            Pos2::new(center.x + arm, center.y),
        ],
        light,
    );
    painter.line_segment(
        [
            Pos2::new(center.x, center.y - arm),
            Pos2::new(center.x, center.y + arm),
        ],
        light,
    );
}

// ---------------------------------------------------------------------------
// 2. Blur / Sharpen / Smudge Brush Tool State (`Shift+R`)
// ---------------------------------------------------------------------------

pub struct BlurBrushToolState {
    pub mode: BlurBrushMode,
    pub strength: u8,
    pub active_session: Option<BlurBrushSession>,
}

impl Default for BlurBrushToolState {
    fn default() -> Self {
        Self {
            mode: BlurBrushMode::Blur,
            strength: 50,
            active_session: None,
        }
    }
}

pub fn render_blur_brush_toolbar(
    ui: &mut Ui,
    s: &Strings,
    tool: &mut BlurBrushToolState,
    brush_size: &mut f32,
    brush_hardness: &mut f32,
) -> (bool, bool) {
    let mode_opts = [
        (BlurBrushMode::Blur, s.retouch_blur),
        (BlurBrushMode::Sharpen, s.retouch_sharpen),
        (BlurBrushMode::Smudge, s.retouch_smudge),
    ];
    sharp_dropdown_tipped(
        ui,
        "blur_mode_dd",
        &mut tool.mode,
        &mode_opts,
        96.0,
        "Retouch brush mode: Blur, Sharpen, or Smudge",
    );
    toolbar_divider(ui);
    let sz_c = sharp_scrubber(ui, s.opt_size, brush_size, 1.0..=500.0, " px", 104.0);
    let hd_c = sharp_scrubber(ui, s.opt_hardness, brush_hardness, 0.0..=100.0, "%", 104.0);
    let mut st = tool.strength as f32;
    if sharp_scrubber(ui, s.retouch_strength, &mut st, 1.0..=100.0, "%", 112.0) {
        tool.strength = st.round().clamp(1.0, 100.0) as u8;
    }
    (sz_c, hd_c)
}

// ---------------------------------------------------------------------------
// 3. Dodge / Burn / Sponge Tool State (`O`)
// ---------------------------------------------------------------------------

pub struct DodgeToolState {
    pub mode: DodgeBurnMode,
    pub range: ToneRange,
    pub exposure: u8,
    pub active_session: Option<DodgeBurnSession>,
}

impl Default for DodgeToolState {
    fn default() -> Self {
        Self {
            mode: DodgeBurnMode::Dodge,
            range: ToneRange::Midtones,
            exposure: 40,
            active_session: None,
        }
    }
}

pub fn render_dodge_toolbar(
    ui: &mut Ui,
    s: &Strings,
    tool: &mut DodgeToolState,
    brush_size: &mut f32,
    brush_hardness: &mut f32,
) -> (bool, bool) {
    let mode_opts = [
        (DodgeBurnMode::Dodge, s.dodge_mode),
        (DodgeBurnMode::Burn, s.burn_mode),
        (DodgeBurnMode::SpongeSaturate, s.sponge_sat),
        (DodgeBurnMode::SpongeDesaturate, s.sponge_desat),
    ];
    sharp_dropdown_tipped(
        ui,
        "dodge_mode_dd",
        &mut tool.mode,
        &mode_opts,
        104.0,
        "Tonal / saturation brush mode",
    );
    ui.add_space(4.0);
    let range_opts = [
        (ToneRange::Shadows, s.tone_shadows),
        (ToneRange::Midtones, s.tone_midtones),
        (ToneRange::Highlights, s.tone_highlights),
    ];
    sharp_dropdown_tipped(
        ui,
        "dodge_range_dd",
        &mut tool.range,
        &range_opts,
        96.0,
        "Target luminance range: Shadows, Midtones, or Highlights",
    );
    toolbar_divider(ui);
    let sz_c = sharp_scrubber(ui, s.opt_size, brush_size, 1.0..=500.0, " px", 100.0);
    let hd_c = sharp_scrubber(ui, s.opt_hardness, brush_hardness, 0.0..=100.0, "%", 100.0);
    let mut exp = tool.exposure as f32;
    if sharp_scrubber(ui, s.dodge_exposure, &mut exp, 1.0..=100.0, "%", 112.0) {
        tool.exposure = exp.round().clamp(1.0, 100.0) as u8;
    }
    (sz_c, hd_c)
}

// ---------------------------------------------------------------------------
// 4. Text Tool State (`T`) & usvg/resvg Anti-Aliased Rasterizer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct TextCacheKey {
    text: String,
    font: EmbeddedFont,
    size_px_x10: u32,
    bold: bool,
    italic: bool,
    align: TextAlign,
    fg_color: [u8; 3],
    outline: bool,
    outline_color: [u8; 3],
    outline_width_x10: u16,
    rotation_mrad: i32,
}

pub struct TextToolState {
    pub font: EmbeddedFont,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub align: TextAlign,
    pub outline_enabled: bool,
    pub outline_width: f32,
    pub line_height: f32,
    pub rotation_rad: f32,
    /// Active draft placement on canvas (`doc_id`, `anchor_doc_pos`, `text`).
    pub active_doc_id: Option<u64>,
    /// When `Some((layer_id, item_id))`, we are re-editing an existing Text Object on a Vector Layer
    /// instead of creating a brand-new Text Object.
    pub editing_target: Option<(u64, u64)>,
    pub anchor_doc: Option<[f32; 2]>,
    pub layout_size: [f32; 2],
    pub content: String,
    /// When editing an existing Text Object, preserves its own fill/outline colors unless user
    /// changes toolbar fg/bg color.
    pub fill_override: Option<[u8; 3]>,
    pub outline_override: Option<[u8; 3]>,
    pub dragging_anchor: bool,
    pub drag_offset: [f32; 2],
    /// Cached rasterized preview RGBA & GPU texture.
    cache_key: Option<TextCacheKey>,
    pub cached_rgba: Option<(u32, u32, Vec<u8>)>,
    /// Offset from `anchor_doc` to the top-left of `cached_rgba` (accounts for padding & rotation).
    pub cached_origin_offset: [f32; 2],
    pub preview_tex: Option<TextureHandle>,
}

impl Default for TextToolState {
    fn default() -> Self {
        Self {
            font: EmbeddedFont::NotoSans,
            font_size: 48.0,
            bold: false,
            italic: false,
            align: TextAlign::Left,
            outline_enabled: false,
            outline_width: 2.0,
            line_height: 1.25,
            rotation_rad: 0.0,
            active_doc_id: None,
            editing_target: None,
            anchor_doc: None,
            layout_size: [120.0, 60.0],
            content: String::new(),
            fill_override: None,
            outline_override: None,
            dragging_anchor: false,
            drag_offset: [0.0, 0.0],
            cache_key: None,
            cached_rgba: None,
            cached_origin_offset: [0.0, 0.0],
            preview_tex: None,
        }
    }
}

impl TextToolState {
    pub fn has_draft(&self, doc_id: u64) -> bool {
        self.active_doc_id == Some(doc_id) && self.anchor_doc.is_some()
    }

    pub fn begin_draft(&mut self, doc_id: u64, pos: [f32; 2]) {
        self.active_doc_id = Some(doc_id);
        self.editing_target = None;
        self.anchor_doc = Some(pos);
        self.rotation_rad = 0.0;
        self.fill_override = None;
        self.outline_override = None;
        if self.content.is_empty() {
            self.content = "Photon Painter".to_owned();
        }
        self.invalidate_cache();
    }

    /// Open an existing Text Object from a Vector Layer for live non-destructive re-editing.
    pub fn begin_edit_item(&mut self, doc_id: u64, layer_id: u64, item: &VectorShapeItem) {
        let Some(t) = &item.text else {
            return;
        };
        self.active_doc_id = Some(doc_id);
        self.editing_target = Some((layer_id, item.id));
        self.anchor_doc = Some(t.anchor);
        self.content = t.content.clone();
        self.font = EmbeddedFont::from_serde_key(&t.font_key);
        self.font_size = t.font_size.clamp(6.0, 512.0);
        self.bold = t.bold;
        self.italic = t.italic;
        self.align = t.align;
        self.line_height = t.line_height.clamp(0.8, 3.0);
        self.rotation_rad = t.rotation_rad;
        self.layout_size = t.layout_size;
        self.fill_override = item.fill.map(|c| [c[0], c[1], c[2]]);
        if let Some(st) = item.stroke {
            self.outline_enabled = true;
            self.outline_width = item.stroke_width.clamp(1.0, 32.0);
            self.outline_override = Some([st[0], st[1], st[2]]);
        } else {
            self.outline_enabled = false;
            self.outline_override = None;
        }
        self.dragging_anchor = false;
        self.invalidate_cache();
    }

    pub fn clear_draft(&mut self) {
        self.active_doc_id = None;
        self.editing_target = None;
        self.anchor_doc = None;
        self.fill_override = None;
        self.outline_override = None;
        self.rotation_rad = 0.0;
        self.dragging_anchor = false;
        self.invalidate_cache();
    }

    pub fn invalidate_cache(&mut self) {
        self.cache_key = None;
        self.cached_rgba = None;
        self.preview_tex = None;
    }

    /// Effective fill RGB (preserves an edited object's color until overridden).
    pub fn effective_fg(&self, fg_color: [u8; 3]) -> [u8; 3] {
        self.fill_override.unwrap_or(fg_color)
    }

    /// Effective outline RGB.
    pub fn effective_outline_rgb(&self, bg_color: [u8; 3]) -> [u8; 3] {
        self.outline_override.unwrap_or(bg_color)
    }

    /// Build a [`VectorShapeItem`] representing the current draft / edited Text Object.
    pub fn build_vector_text_item(
        &self,
        id: u64,
        fg_color: [u8; 3],
        bg_color: [u8; 3],
    ) -> Option<VectorShapeItem> {
        let anchor = self.anchor_doc?;
        if self.content.trim().is_empty() {
            return None;
        }
        let fg = self.effective_fg(fg_color);
        let fill = [fg[0], fg[1], fg[2], 255];
        let (stroke, stroke_width) = if self.outline_enabled {
            let oc = self.effective_outline_rgb(bg_color);
            (
                Some([oc[0], oc[1], oc[2], 255]),
                self.outline_width.clamp(1.0, 32.0),
            )
        } else {
            (None, 0.0)
        };
        let data = VectorTextData {
            content: self.content.clone(),
            font_key: self.font.serde_key().to_owned(),
            font_size: self.font_size.clamp(6.0, 512.0),
            bold: self.bold,
            italic: self.italic,
            align: self.align,
            box_width: None,
            line_height: self.line_height.clamp(0.8, 3.0),
            anchor,
            rotation_rad: self.rotation_rad,
            layout_size: self.layout_size,
        };
        let mut item = VectorShapeItem::from_text(id, data, fill, stroke, stroke_width);
        sync_vector_text_layout(&mut item);
        Some(item)
    }

    /// Ensure cached RGBA & GPU preview texture match current text/style/colors.
    pub fn ensure_preview(&mut self, ctx: &Context, fg_color: [u8; 3], bg_color: [u8; 3]) {
        let eff_fg = self.effective_fg(fg_color);
        let eff_bg = self.effective_outline_rgb(bg_color);
        let key = TextCacheKey {
            text: self.content.clone(),
            font: self.font,
            size_px_x10: (self.font_size * 10.0).round() as u32,
            bold: self.bold,
            italic: self.italic,
            align: self.align,
            fg_color: eff_fg,
            outline: self.outline_enabled,
            outline_color: eff_bg,
            outline_width_x10: (self.outline_width * 10.0).round() as u16,
            rotation_mrad: (self.rotation_rad * 1000.0).round() as i32,
        };
        if self.cache_key.as_ref() == Some(&key) && self.preview_tex.is_some() {
            return;
        }
        self.cache_key = Some(key);
        if self.content.trim().is_empty() {
            self.cached_rgba = None;
            self.preview_tex = None;
            return;
        }
        let anchor = self.anchor_doc.unwrap_or([0.0, 0.0]);
        let data = VectorTextData {
            content: self.content.clone(),
            font_key: self.font.serde_key().to_owned(),
            font_size: self.font_size.clamp(6.0, 512.0),
            bold: self.bold,
            italic: self.italic,
            align: self.align,
            box_width: None,
            line_height: self.line_height.clamp(0.8, 3.0),
            anchor,
            rotation_rad: self.rotation_rad,
            layout_size: self.layout_size,
        };
        let outline = self
            .outline_enabled
            .then_some((eff_bg, self.outline_width.clamp(1.0, 32.0)));
        if let Some((bmp, layout_size)) = rasterize_text_data(&data, eff_fg, outline) {
            self.layout_size = layout_size;
            self.cached_origin_offset = [
                bmp.origin_x as f32 - anchor[0],
                bmp.origin_y as f32 - anchor[1],
            ];
            let img = ColorImage::from_rgba_unmultiplied(
                [bmp.width as usize, bmp.height as usize],
                &bmp.rgba,
            );
            self.preview_tex =
                Some(ctx.load_texture("text_tool_live_preview", img, TextureOptions::LINEAR));
            self.cached_rgba = Some((bmp.width, bmp.height, bmp.rgba));
        } else {
            self.cached_rgba = None;
            self.preview_tex = None;
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct TextToolbarOutcome {
    pub commit: bool,
    pub cancel: bool,
}

pub fn render_text_toolbar(
    ui: &mut Ui,
    s: &Strings,
    text: &mut TextToolState,
    has_draft: bool,
) -> TextToolbarOutcome {
    let mut out = TextToolbarOutcome::default();
    let font_opts: Vec<(EmbeddedFont, &str)> =
        EmbeddedFont::ALL.iter().map(|&f| (f, f.label())).collect();
    sharp_dropdown_tipped(
        ui,
        "text_font_dd",
        &mut text.font,
        &font_opts,
        132.0,
        "Embedded typeface family",
    );
    ui.add_space(4.0);
    let mut sz = text.font_size;
    if sharp_scrubber(ui, s.text_size, &mut sz, 6.0..=512.0, " px", 96.0) {
        text.font_size = sz.round().clamp(6.0, 512.0);
    }
    toolbar_divider(ui);
    sharp_checkbox(ui, &mut text.bold, s.text_bold).on_hover_text("Toggle bold text weight");
    ui.add_space(4.0);
    sharp_checkbox(ui, &mut text.italic, s.text_italic).on_hover_text("Toggle italic slant");
    ui.add_space(4.0);
    sharp_checkbox(ui, &mut text.outline_enabled, s.text_outline)
        .on_hover_text("Toggle text outline stroke");
    if text.outline_enabled {
        let mut ow = text.outline_width;
        if sharp_scrubber(ui, "", &mut ow, 1.0..=32.0, " px", 52.0) {
            text.outline_width = ow.round().clamp(1.0, 32.0);
        }
    }
    toolbar_divider(ui);
    if sharp_icon_button(
        ui,
        PainterIcon::AlignLeft,
        Vec2::new(24.0, 22.0),
        text.align == TextAlign::Left,
        "Align Left",
    )
    .clicked()
    {
        text.align = TextAlign::Left;
    }
    if sharp_icon_button(
        ui,
        PainterIcon::AlignCenterH,
        Vec2::new(24.0, 22.0),
        text.align == TextAlign::Center,
        "Align Center",
    )
    .clicked()
    {
        text.align = TextAlign::Center;
    }
    if sharp_icon_button(
        ui,
        PainterIcon::AlignRight,
        Vec2::new(24.0, 22.0),
        text.align == TextAlign::Right,
        "Align Right",
    )
    .clicked()
    {
        text.align = TextAlign::Right;
    }
    toolbar_divider(ui);
    if has_draft {
        if sharp_button(
            ui,
            s.dialog_ok,
            Some(PainterIcon::Check),
            ButtonVariant::Primary,
            Vec2::new(66.0, 22.0),
        )
        .on_hover_text("Commit Text Object (Ctrl+Enter)")
        .clicked()
        {
            out.commit = true;
        }
        ui.add_space(4.0);
        if sharp_button(
            ui,
            s.dialog_cancel,
            Some(PainterIcon::CancelCircle),
            ButtonVariant::Danger,
            Vec2::new(68.0, 22.0),
        )
        .on_hover_text("Cancel text edit (Esc)")
        .clicked()
        {
            out.cancel = true;
        }
    } else {
        let p = sharp_palette(ui.ctx());
        ui.label(egui::RichText::new(s.text_hint).small().color(p.text_muted));
    }
    out
}

/// Paint live Text Tool preview + bounding box on the canvas.
pub fn paint_text_draft_overlay(
    painter: &Painter,
    xform: &CanvasViewTransform,
    text: &TextToolState,
) -> Option<Rect> {
    let anchor = text.anchor_doc?;
    if let (Some(tex), Some((bw, bh, _))) = (&text.preview_tex, &text.cached_rgba) {
        let ox = anchor[0] + text.cached_origin_offset[0];
        let oy = anchor[1] + text.cached_origin_offset[1];
        let p0 = xform.map_to_widget(Pos2::new(ox, oy));
        let p1 = xform.map_to_widget(Pos2::new(ox + *bw as f32, oy + *bh as f32));
        painter.image(
            tex.id(),
            Rect::from_two_pos(p0, p1),
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }

    let box_w = text.layout_size[0].max(48.0);
    let box_h = text.layout_size[1].max((text.font_size * 1.25).max(24.0));
    let b0 = xform.map_to_widget(Pos2::new(anchor[0], anchor[1]));
    let b1 = xform.map_to_widget(Pos2::new(anchor[0] + box_w, anchor[1] + box_h));
    let rect = Rect::from_two_pos(b0, b1);

    if text.rotation_rad.abs() > 1e-4 {
        let tmp = VectorTextData {
            content: String::new(),
            font_key: String::new(),
            font_size: text.font_size,
            bold: false,
            italic: false,
            align: text.align,
            box_width: None,
            line_height: text.line_height,
            anchor,
            rotation_rad: text.rotation_rad,
            layout_size: [box_w, box_h],
        };
        let corners = tmp.oriented_corners();
        let pts: Vec<Pos2> = corners
            .iter()
            .map(|c| xform.map_to_widget(Pos2::new(c[0], c[1])))
            .collect();
        for i in 0..4 {
            painter.line_segment(
                [pts[i], pts[(i + 1) % 4]],
                Stroke::new(1.0, Color32::from_rgb(0x4d, 0x9c, 0xff)),
            );
        }
    } else {
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::from_rgb(0x4d, 0x9c, 0xff)),
            StrokeKind::Outside,
        );
    }
    Some(rect)
}

fn xml_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

type FontDbEntry = (Arc<usvg::fontdb::Database>, String);

/// Process-wide cache of parsed `usvg::fontdb::Database` per [`EmbeddedFont`] so keystrokes and
/// live vector re-renders never re-parse TTF font bytes.
fn cached_fontdb(font: EmbeddedFont) -> FontDbEntry {
    static CACHE: OnceLock<Mutex<HashMap<EmbeddedFont, FontDbEntry>>> = OnceLock::new();
    let map_mutex = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = map_mutex.lock()
        && let Some(entry) = guard.get(&font)
    {
        return entry.clone();
    }
    let mut db = usvg::fontdb::Database::new();
    db.load_font_data(font.font_bytes().to_vec());
    let family = db
        .faces()
        .next()
        .and_then(|f| f.families.first().map(|(name, _)| name.clone()))
        .unwrap_or_else(|| font.label().to_owned());
    let entry = (Arc::new(db), family);
    if let Ok(mut guard) = map_mutex.lock() {
        guard.insert(font, entry.clone());
    }
    entry
}

/// Build the inner `<g>` SVG markup for multi-line text, supporting Bold + Outline simultaneously
/// without mutating baseline alignment.
#[allow(clippy::too_many_arguments)]
fn build_text_group_svg(
    lines: &[&str],
    family: &str,
    fsz: f32,
    line_h: f32,
    anchor_x: f32,
    text_anchor: &str,
    bold: bool,
    italic: bool,
    fill_rgb: [u8; 3],
    outline: Option<([u8; 3], f32)>,
) -> String {
    let mut tspans = String::new();
    for (idx, line) in lines.iter().enumerate() {
        let y = fsz * 0.92 + (idx as f32) * line_h;
        let esc = xml_escape(line);
        tspans.push_str(&format!(
            r#"<tspan x="{anchor_x:.2}" y="{y:.2}">{esc}</tspan>"#
        ));
    }

    let fill_hex = format!("#{:02x}{:02x}{:02x}", fill_rgb[0], fill_rgb[1], fill_rgb[2]);
    let bold_w = (fsz * 0.045).max(0.8);
    let fam_esc = xml_escape(family);

    let text_elements = match (outline, bold) {
        (Some((oc, ow)), true) => {
            let out_hex = format!("#{:02x}{:02x}{:02x}", oc[0], oc[1], oc[2]);
            let total_out = (ow * 2.0 + bold_w).max(1.0);
            format!(
                r#"<text font-family="{fam_esc}" font-size="{fsz:.2}" fill="none" stroke="{out_hex}" stroke-width="{total_out:.2}" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>
    <text font-family="{fam_esc}" font-size="{fsz:.2}" fill="{fill_hex}" stroke="{fill_hex}" stroke-width="{bold_w:.2}" paint-order="stroke fill" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>"#
            )
        }
        (Some((oc, ow)), false) => {
            let out_hex = format!("#{:02x}{:02x}{:02x}", oc[0], oc[1], oc[2]);
            format!(
                r#"<text font-family="{fam_esc}" font-size="{fsz:.2}" fill="{fill_hex}" stroke="{out_hex}" stroke-width="{:.2}" paint-order="stroke fill" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>"#,
                (ow * 2.0).max(1.0)
            )
        }
        (None, true) => {
            format!(
                r#"<text font-family="{fam_esc}" font-size="{fsz:.2}" fill="{fill_hex}" stroke="{fill_hex}" stroke-width="{bold_w:.2}" paint-order="stroke fill" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>"#
            )
        }
        (None, false) => {
            format!(
                r#"<text font-family="{fam_esc}" font-size="{fsz:.2}" fill="{fill_hex}" text-anchor="{text_anchor}">{tspans}</text>"#
            )
        }
    };

    if italic {
        // Skew around the vertical midpoint of the first line so horizontal drift stays minimal.
        let pivot_y = fsz * 0.5;
        format!(
            r#"<g transform="translate(0, {pivot_y:.2}) skewX(-12) translate(0, {:.2})">{text_elements}</g>"#,
            -pivot_y
        )
    } else {
        format!("<g>{text_elements}</g>")
    }
}

/// Generate the same aligned and rotated text geometry for standalone SVG export.
pub fn vector_text_svg(item: &VectorShapeItem) -> Option<String> {
    let text = item.text.as_ref()?;
    let (fontdb, family) = cached_fontdb(EmbeddedFont::from_serde_key(&text.font_key));
    let [r, g, b, alpha] = item.fill.unwrap_or([0, 0, 0, 255]);
    let outline = item
        .stroke
        .map(|[r, g, b, _]| ([r, g, b], item.stroke_width));
    let fsz = text.font_size.clamp(6.0, 512.0);
    let line_h = (fsz * text.line_height.clamp(0.8, 3.0)).ceil();
    let (align, x) = match text.align {
        TextAlign::Left => ("start", 0.0),
        TextAlign::Center => ("middle", text.layout_size[0] * 0.5),
        TextAlign::Right => ("end", text.layout_size[0]),
    };
    let group = build_text_group_svg(
        &text.content.split('\n').collect::<Vec<_>>(),
        &family,
        fsz,
        line_h,
        x,
        align,
        text.bold,
        text.italic,
        [r, g, b],
        outline,
    );
    // Keep the export self-contained by converting embedded-font glyphs to paths.
    let source = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="4096" height="4096">{group}</svg>"#
    );
    let options = usvg::Options {
        fontdb,
        ..Default::default()
    };
    let converted = usvg::Tree::from_str(&source, &options)
        .ok()?
        .to_string(&usvg::WriteOptions::default());
    let start = converted.find("<svg")?;
    let start = start + converted[start..].find('>')? + 1;
    let end = converted.rfind("</svg>")?;
    let [ax, ay] = text.anchor;
    let [cx, cy] = text.layout_size.map(|size| size * 0.5);
    let angle = text.rotation_rad.to_degrees();
    let opacity = f32::from(alpha) / 255.0;
    Some(format!(
        r#"<g opacity="{opacity}" transform="translate({ax} {ay}) rotate({angle} {cx} {cy})">{}</g>"#,
        &converted[start..end]
    ))
}

/// Measure & rasterize a [`VectorTextData`] into a straight RGBA8 [`RasterizedTextBitmap`] with
/// exact document coordinates (`origin_x`, `origin_y`) and stable baseline-relative `layout_size`
/// (zero anchor jumping when typing Vietnamese diacritics, zero glyph clipping, Bold + Outline
/// supported simultaneously, and crisp non-destructive rotation).
pub fn rasterize_text_data(
    data: &VectorTextData,
    fill_rgb: [u8; 3],
    outline: Option<([u8; 3], f32)>,
) -> Option<(RasterizedTextBitmap, [f32; 2])> {
    if data.content.is_empty() {
        return None;
    }
    let font = EmbeddedFont::from_serde_key(&data.font_key);
    let (fontdb, family) = cached_fontdb(font);
    let opts = usvg::Options {
        fontdb,
        ..usvg::Options::default()
    };

    let lines: Vec<&str> = data.content.split('\n').collect();
    let fsz = data.font_size.clamp(6.0, 512.0);
    let line_h = (fsz * data.line_height.clamp(0.8, 3.0)).ceil();
    let box_h = ((lines.len().max(1) as f32) * line_h).max(line_h);

    // Pass 1: measure true glyph width via usvg's exact glyph bounding box (no heuristic clipping).
    let measure_group = build_text_group_svg(
        &lines,
        &family,
        fsz,
        line_h,
        0.0,
        "start",
        data.bold,
        data.italic,
        fill_rgb,
        outline,
    );
    let measure_svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="4096" height="4096" viewBox="0 0 4096 4096">{measure_group}</svg>"#
    );
    let measure_tree = usvg::Tree::from_str(&measure_svg, &opts).ok()?;
    let bbox = measure_tree.root().abs_stroke_bounding_box();
    let measured_w = bbox.width().max(fsz * 0.5);
    let box_w = data
        .box_width
        .map_or(measured_w, |bw| bw.max(measured_w))
        .ceil()
        .clamp(8.0, 4096.0);
    let layout_size = [box_w, box_h];

    // Pass 2: build aligned text inside local [0..box_w, 0..box_h], padded safely for diacritics,
    // descenders, italic overhang, outline stroke, and optional rotation.
    let (text_anchor, anchor_x) = match data.align {
        TextAlign::Left => ("start", 0.0f32),
        TextAlign::Center => ("middle", box_w * 0.5),
        TextAlign::Right => ("end", box_w),
    };
    let group_svg = build_text_group_svg(
        &lines,
        &family,
        fsz,
        line_h,
        anchor_x,
        text_anchor,
        data.bold,
        data.italic,
        fill_rgb,
        outline,
    );

    let extra_pad = (fsz * 0.45
        + outline.map_or(0.0, |(_, ow)| ow * 2.5)
        + if data.italic { fsz * 0.25 } else { 0.0 })
    .ceil();

    // Compute rotated bounding box of the padded local box around the text box center.
    let cx = box_w * 0.5;
    let cy = box_h * 0.5;
    let half_w = box_w * 0.5 + extra_pad;
    let half_h = box_h * 0.5 + extra_pad;
    let (sin, cos) = data.rotation_rad.sin_cos();
    let rot_half_w = (half_w * cos.abs() + half_h * sin.abs()).ceil();
    let rot_half_h = (half_w * sin.abs() + half_h * cos.abs()).ceil();

    let canvas_w = ((rot_half_w * 2.0).ceil() as u32).clamp(1, 4096);
    let canvas_h = ((rot_half_h * 2.0).ceil() as u32).clamp(1, 4096);

    // Offset so local text-box center (cx, cy) maps to canvas center (rot_half_w, rot_half_h).
    let tx = rot_half_w - cx;
    let ty = rot_half_h - cy;
    let rot_deg = data.rotation_rad.to_degrees();

    let render_svg = if data.rotation_rad.abs() > 1e-5 {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{canvas_w}" height="{canvas_h}" viewBox="0 0 {canvas_w} {canvas_h}">
  <g transform="rotate({rot_deg:.3}, {rot_half_w:.2}, {rot_half_h:.2}) translate({tx:.2}, {ty:.2})">
    {group_svg}
  </g>
</svg>"#
        )
    } else {
        format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{canvas_w}" height="{canvas_h}" viewBox="0 0 {canvas_w} {canvas_h}">
  <g transform="translate({tx:.2}, {ty:.2})">
    {group_svg}
  </g>
</svg>"#
        )
    };

    let tree = usvg::Tree::from_str(&render_svg, &opts).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(canvas_w, canvas_h)?;
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::identity(),
        &mut pixmap.as_mut(),
    );

    // Unpremultiply tiny_skia premultiplied RGBA8 into straight RGBA8 (keep deterministic
    // origin_x/origin_y relative to anchor so diacritics never cause anchor drift).
    let raw = pixmap.data();
    let mut straight = vec![0u8; raw.len()];
    let mut any_visible = false;
    for (src, dst) in raw
        .as_chunks::<4>()
        .0
        .iter()
        .zip(straight.as_chunks_mut::<4>().0.iter_mut())
    {
        let a = src[3];
        if a == 0 {
            continue;
        }
        any_visible = true;
        if a == 255 {
            *dst = *src;
        } else {
            let af = a as f32 / 255.0;
            dst[0] = ((src[0] as f32 / af).clamp(0.0, 255.0)).round() as u8;
            dst[1] = ((src[1] as f32 / af).clamp(0.0, 255.0)).round() as u8;
            dst[2] = ((src[2] as f32 / af).clamp(0.0, 255.0)).round() as u8;
            dst[3] = a;
        }
    }
    if !any_visible {
        return None;
    }

    let origin_x = (data.anchor[0] - tx).round() as i32;
    let origin_y = (data.anchor[1] - ty).round() as i32;
    Some((
        RasterizedTextBitmap {
            width: canvas_w,
            height: canvas_h,
            origin_x,
            origin_y,
            rgba: straight,
        },
        layout_size,
    ))
}

/// Rasterize a [`VectorShapeItem`] Text Object into a [`RasterizedTextBitmap`] for Vector Layer
/// compositing (`render_vector_layer_rgba_with_text`).
pub fn rasterize_vector_text_item(item: &VectorShapeItem) -> Option<RasterizedTextBitmap> {
    let data = item.text.as_ref()?;
    let fill = item.fill.unwrap_or([255, 255, 255, 255]);
    if fill[3] == 0 && item.stroke.is_none() {
        return None;
    }
    let outline = item.stroke.and_then(|st| {
        if st[3] > 0 && item.stroke_width > 0.0 {
            Some(([st[0], st[1], st[2]], item.stroke_width))
        } else {
            None
        }
    });
    rasterize_text_data(data, [fill[0], fill[1], fill[2]], outline).map(|(bmp, _)| bmp)
}

/// Measure and update `layout_size` + oriented bounding-box `nodes` on a Text Object item.
pub fn sync_vector_text_layout(item: &mut VectorShapeItem) {
    let Some(data) = item.text.as_ref() else {
        return;
    };
    let fill = item.fill.unwrap_or([255, 255, 255, 255]);
    let outline = item
        .stroke
        .filter(|st| st[3] > 0 && item.stroke_width > 0.0)
        .map(|st| ([st[0], st[1], st[2]], item.stroke_width));
    if let Some((_, layout_size)) = rasterize_text_data(data, [fill[0], fill[1], fill[2]], outline)
        && let Some(t) = item.text.as_mut()
    {
        t.layout_size = layout_size;
    }
    item.sync_text_nodes();
}

/// Legacy helper: rasterize multi-line UTF-8 text (full Latin + Vietnamese support) to straight RGBA8.
#[cfg(test)]
#[allow(clippy::too_many_arguments)]
pub fn rasterize_text_to_rgba(
    text: &str,
    font: EmbeddedFont,
    font_size: u16,
    bold: bool,
    italic: bool,
    align: TextAlign,
    fg_rgb: [u8; 3],
    outline: Option<([u8; 3], u8)>,
) -> Option<(u32, u32, Vec<u8>)> {
    let data = VectorTextData {
        content: text.to_owned(),
        font_key: font.serde_key().to_owned(),
        font_size: font_size as f32,
        bold,
        italic,
        align,
        box_width: None,
        line_height: 1.25,
        anchor: [0.0, 0.0],
        rotation_rad: 0.0,
        layout_size: [0.0, 0.0],
    };
    rasterize_text_data(&data, fg_rgb, outline.map(|(c, w)| (c, w as f32)))
        .map(|(bmp, _)| (bmp.width, bmp.height, bmp.rgba))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_rasterizer_renders_vietnamese_multiline_with_alpha() {
        let res = rasterize_text_to_rgba(
            "Xin chào\nPhoton Painter",
            EmbeddedFont::NotoSans,
            32,
            true,
            false,
            TextAlign::Center,
            [240, 80, 40],
            Some(([0, 0, 0], 2)),
        );
        let (w, h, rgba) = res.expect("rasterized Vietnamese text");
        assert!(w > 20 && h > 20);
        assert_eq!(rgba.len(), (w as usize) * (h as usize) * 4);
        assert!(
            rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 200),
            "expected visible opaque glyph pixels"
        );
    }

    #[test]
    fn text_object_anchor_is_stable_across_diacritics_and_supports_rotation() {
        let base = VectorTextData {
            content: "a".to_owned(),
            font_key: EmbeddedFont::NotoSans.serde_key().to_owned(),
            font_size: 48.0,
            bold: true,
            italic: false,
            align: TextAlign::Left,
            box_width: None,
            line_height: 1.25,
            anchor: [100.0, 120.0],
            rotation_rad: 0.0,
            layout_size: [0.0, 0.0],
        };
        let accented = VectorTextData {
            content: "ấ".to_owned(),
            ..base.clone()
        };
        let (bmp_a, size_a) = rasterize_text_data(&base, [255, 255, 255], Some(([0, 0, 0], 2.0)))
            .expect("rasterize plain a");
        let (bmp_b, size_b) =
            rasterize_text_data(&accented, [255, 255, 255], Some(([0, 0, 0], 2.0)))
                .expect("rasterize accented ấ");
        // Stable vertical origin and height: typing Vietnamese accents does not jump baseline!
        assert_eq!(bmp_a.origin_y, bmp_b.origin_y);
        assert_eq!(size_a[1], size_b[1]);

        // Rotated VectorShapeItem::from_text rasterizes cleanly
        let mut item = VectorShapeItem::from_text(
            7,
            VectorTextData {
                content: "Rotated".to_owned(),
                rotation_rad: 0.5,
                ..base
            },
            [255, 40, 40, 255],
            Some([0, 0, 0, 255]),
            2.0,
        );
        sync_vector_text_layout(&mut item);
        let bmp = rasterize_vector_text_item(&item).expect("rasterized rotated text");
        assert!(bmp.width > 40 && bmp.height > 40);
        assert!(bmp.rgba.as_chunks::<4>().0.iter().any(|px| px[3] > 200));
    }
}
