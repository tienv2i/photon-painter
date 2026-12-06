//! Tier 3 Retouch (`Clone Stamp`, `Blur / Sharpen / Smudge`, `Dodge / Burn / Sponge`) and
//! `Text Tool (T)` state, contextual toolbar controls, canvas overlays, and `usvg`/`resvg`
//! anti-aliased multi-line Unicode/Vietnamese text rasterizer.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex, OnceLock};

use egui::{ColorImage, Context, Painter, Rect, TextureHandle, TextureOptions};
use painter_core::engine::{
    BlurBrushMode, BlurBrushSession, CloneStampSession, DodgeBurnMode, DodgeBurnSession,
    PatternStampSession, RasterizedTextBitmap, SpotHealingSession, ToneRange, VectorShapeItem,
    VectorTextData,
};
use painter_ui_components::CanvasViewTransform;
pub use painter_ui_components::EmbeddedFont;
use painter_ui_components::fonts::{FontFamilyOption, embedded_font_family_options};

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

/// Draw semi-transparent reddish-coral mask stroke while painting Spot Healing.
pub fn paint_spot_healing_overlay(
    painter: &Painter,
    xform: &CanvasViewTransform,
    points: &[[f32; 2]],
    brush_size: f32,
) {
    painter_ui_components::brush_ui::paint_spot_healing_overlay_ui(
        painter, xform, points, brush_size,
    );
}

/// Draw Clone Stamp source crosshair on the canvas.
pub fn paint_clone_source_overlay(
    painter: &Painter,
    xform: &CanvasViewTransform,
    source_doc: [f32; 2],
    brush_size: f32,
) {
    painter_ui_components::brush_ui::paint_clone_source_overlay_ui(
        painter, xform, source_doc, brush_size,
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

// ---------------------------------------------------------------------------
// 4. Text Tool State (`T`) & usvg/resvg Anti-Aliased Rasterizer
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, PartialEq, Eq)]
struct TextCacheKey {
    text: String,
    font_key: String,
    size_px_x10: u32,
    line_height_x100: u16,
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
    pub font_key: String,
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
    /// When editing an existing Text Object or selecting from the Text Toolbar swatch, preserves
    /// explicit fill/outline colors until the user changes toolbar FG/BG color.
    pub fill_override: Option<[u8; 3]>,
    pub outline_override: Option<[u8; 3]>,
    last_fg_color: Option<[u8; 3]>,
    last_bg_color: Option<[u8; 3]>,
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
            font_key: EmbeddedFont::NotoSans.serde_key().to_owned(),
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
            last_fg_color: None,
            last_bg_color: None,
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
    /// Lazily start the background OS system font scanner once when the Text Tool is activated.
    pub fn ensure_system_fonts_started(&self, ctx: &Context) {
        ensure_system_fonts_started_with_ctx(ctx);
    }

    pub fn is_system_fonts_loading(&self) -> bool {
        is_system_fonts_loading()
    }

    pub fn font_options(&self) -> Vec<FontFamilyOption> {
        available_font_options()
    }

    pub fn set_font_key(&mut self, font_key: impl Into<String>) {
        let next = font_key.into();
        if self.font_key != next {
            self.font_key = next;
            self.invalidate_cache();
        }
    }

    pub fn set_fill_color(&mut self, rgb: [u8; 3]) {
        if self.fill_override != Some(rgb) {
            self.fill_override = Some(rgb);
            self.invalidate_cache();
        }
    }

    pub fn set_outline_color(&mut self, rgb: [u8; 3]) {
        if self.outline_override != Some(rgb) {
            self.outline_override = Some(rgb);
            self.invalidate_cache();
        }
    }

    /// Synchronize active draft/edit colors when the user changes global FG/BG palette colors.
    pub fn sync_palette_colors(&mut self, fg_color: [u8; 3], bg_color: [u8; 3]) {
        if self.last_fg_color != Some(fg_color) {
            if self.last_fg_color.is_some() {
                self.fill_override = Some(fg_color);
                self.invalidate_cache();
            }
            self.last_fg_color = Some(fg_color);
        }
        if self.last_bg_color != Some(bg_color) {
            if self.last_bg_color.is_some() {
                self.outline_override = Some(bg_color);
                self.invalidate_cache();
            }
            self.last_bg_color = Some(bg_color);
        }
    }

    /// Oriented hit-test against the active text draft bounding box in document coordinates.
    pub fn hit_test_draft_box(&self, doc_pt: [f32; 2], margin_doc: f32) -> bool {
        let Some(anchor) = self.anchor_doc else {
            return false;
        };
        let box_w = self.layout_size[0].max(48.0);
        let box_h = self.layout_size[1].max((self.font_size * 1.25).max(24.0));
        let cx = anchor[0] + box_w * 0.5;
        let cy = anchor[1] + box_h * 0.5;
        let dx = doc_pt[0] - cx;
        let dy = doc_pt[1] - cy;
        let (lx, ly) = if self.rotation_rad.abs() > 1e-4 {
            let (sin, cos) = (-self.rotation_rad).sin_cos();
            (dx * cos - dy * sin, dx * sin + dy * cos)
        } else {
            (dx, dy)
        };
        lx.abs() <= box_w * 0.5 + margin_doc && ly.abs() <= box_h * 0.5 + margin_doc
    }

    pub fn has_draft(&self, doc_id: u64) -> bool {
        self.active_doc_id == Some(doc_id) && self.anchor_doc.is_some()
    }

    pub fn begin_draft(&mut self, doc_id: u64, pos: [f32; 2]) {
        self.active_doc_id = Some(doc_id);
        if self.editing_target.take().is_some() {
            self.fill_override = None;
            self.outline_override = None;
        }
        self.last_fg_color = None;
        self.last_bg_color = None;
        self.anchor_doc = Some(pos);
        self.rotation_rad = 0.0;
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
        self.font_key = if let Some(emb) = EmbeddedFont::try_from_serde_key(&t.font_key) {
            emb.serde_key().to_owned()
        } else if t.font_key.starts_with("sys:") {
            t.font_key.clone()
        } else if !t.font_key.trim().is_empty() {
            format!("sys:{}", t.font_key.trim())
        } else {
            EmbeddedFont::NotoSans.serde_key().to_owned()
        };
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
        self.last_fg_color = None;
        self.last_bg_color = None;
        self.dragging_anchor = false;
        self.invalidate_cache();
    }

    pub fn clear_draft(&mut self) {
        self.active_doc_id = None;
        self.editing_target = None;
        self.anchor_doc = None;
        self.fill_override = None;
        self.outline_override = None;
        self.last_fg_color = None;
        self.last_bg_color = None;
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
            font_key: self.font_key.clone(),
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
        self.sync_palette_colors(fg_color, bg_color);
        let eff_fg = self.effective_fg(fg_color);
        let eff_bg = self.effective_outline_rgb(bg_color);
        let key = TextCacheKey {
            text: self.content.clone(),
            font_key: self.font_key.clone(),
            size_px_x10: (self.font_size * 10.0).round() as u32,
            line_height_x100: (self.line_height * 100.0).round() as u16,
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
            font_key: self.font_key.clone(),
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

/// Paint live Text Tool preview + bounding box on the canvas.
pub fn paint_text_draft_overlay(
    painter: &Painter,
    xform: &CanvasViewTransform,
    text: &TextToolState,
) -> Option<Rect> {
    let preview_bitmap = text
        .preview_tex
        .as_ref()
        .zip(text.cached_rgba.as_ref())
        .map(|(tex, (bw, bh, _))| (tex.id(), *bw, *bh));
    painter_ui_components::brush_ui::paint_text_draft_overlay_ui(
        painter,
        xform,
        painter_ui_components::brush_ui::UiTextDraftOverlayProps {
            anchor_doc: text.anchor_doc,
            preview_bitmap,
            origin_offset: text.cached_origin_offset,
            layout_size: text.layout_size,
            font_size: text.font_size,
            rotation_rad: text.rotation_rad,
        },
    )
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

enum SystemFontCatalogState {
    Idle,
    Loading,
    Ready {
        fontdb: Arc<usvg::fontdb::Database>,
        options: Vec<FontFamilyOption>,
    },
}

struct SystemFontCatalog {
    state: Mutex<SystemFontCatalogState>,
}

fn system_font_catalog() -> &'static SystemFontCatalog {
    static CATALOG: OnceLock<SystemFontCatalog> = OnceLock::new();
    CATALOG.get_or_init(|| SystemFontCatalog {
        state: Mutex::new(SystemFontCatalogState::Idle),
    })
}

fn ensure_system_fonts_started_with_ctx(ctx: &Context) {
    let catalog = system_font_catalog();
    let should_spawn = {
        let Ok(mut guard) = catalog.state.lock() else {
            return;
        };
        if matches!(*guard, SystemFontCatalogState::Idle) {
            *guard = SystemFontCatalogState::Loading;
            true
        } else {
            false
        }
    };
    if !should_spawn {
        return;
    }
    let repaint_ctx = ctx.clone();
    let spawn_res = std::thread::Builder::new()
        .name("system-font-loader".to_owned())
        .spawn(move || {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            let mut unique = HashSet::new();
            for face in db.faces() {
                if let Some((name, _)) = face.families.first() {
                    let trimmed = name.trim();
                    if !trimmed.is_empty() {
                        unique.insert(trimmed.to_owned());
                    }
                }
            }
            let mut families: Vec<String> = unique.into_iter().collect();
            families.sort_by(|a, b| {
                a.to_lowercase()
                    .cmp(&b.to_lowercase())
                    .then_with(|| a.cmp(b))
            });
            let mut options = embedded_font_family_options();
            options.extend(families.into_iter().map(FontFamilyOption::system));
            if let Ok(mut guard) = system_font_catalog().state.lock() {
                *guard = SystemFontCatalogState::Ready {
                    fontdb: Arc::new(db),
                    options,
                };
            }
            repaint_ctx.request_repaint();
        });
    if spawn_res.is_err()
        && let Ok(mut guard) = system_font_catalog().state.lock()
    {
        *guard = SystemFontCatalogState::Idle;
    }
}

fn is_system_fonts_loading() -> bool {
    system_font_catalog()
        .state
        .lock()
        .is_ok_and(|g| matches!(*g, SystemFontCatalogState::Loading))
}

fn available_font_options() -> Vec<FontFamilyOption> {
    if let Ok(guard) = system_font_catalog().state.lock()
        && let SystemFontCatalogState::Ready { options, .. } = &*guard
    {
        return options.clone();
    }
    embedded_font_family_options()
}

fn system_fontdb() -> Option<Arc<usvg::fontdb::Database>> {
    let guard = system_font_catalog().state.lock().ok()?;
    if let SystemFontCatalogState::Ready { fontdb, .. } = &*guard {
        Some(Arc::clone(fontdb))
    } else {
        None
    }
}

/// Resolve a font key (embedded or `"sys:<family>"`) to `(fontdb, family_name, native_bold, native_italic)`.
/// Falls back cleanly to embedded `NotoSans` while OS fonts are still loading or if a family is missing.
fn resolve_fontdb_and_style(
    font_key: &str,
    want_bold: bool,
    want_italic: bool,
) -> (Arc<usvg::fontdb::Database>, String, bool, bool) {
    if let Some(emb) = EmbeddedFont::try_from_serde_key(font_key) {
        let (db, family) = cached_fontdb(emb);
        return (db, family, false, false);
    }
    let req_family = font_key.strip_prefix("sys:").unwrap_or(font_key).trim();
    if !req_family.is_empty()
        && let Some(sys_db) = system_fontdb()
    {
        let query = usvg::fontdb::Query {
            families: &[usvg::fontdb::Family::Name(req_family)],
            weight: if want_bold {
                usvg::fontdb::Weight::BOLD
            } else {
                usvg::fontdb::Weight::NORMAL
            },
            stretch: usvg::fontdb::Stretch::Normal,
            style: if want_italic {
                usvg::fontdb::Style::Italic
            } else {
                usvg::fontdb::Style::Normal
            },
        };
        if let Some(face_id) = sys_db.query(&query)
            && let Some(face) = sys_db.face(face_id)
        {
            let resolved_family = face
                .families
                .first()
                .map(|(n, _)| n.clone())
                .unwrap_or_else(|| req_family.to_owned());
            let native_bold = want_bold && face.weight.0 >= 600;
            let native_italic = want_italic && face.style != usvg::fontdb::Style::Normal;
            return (sys_db, resolved_family, native_bold, native_italic);
        }
    }
    let (db, family) = cached_fontdb(EmbeddedFont::NotoSans);
    (db, family, false, false)
}

/// Build the inner `<g>` SVG markup for multi-line text, supporting Bold + Outline simultaneously
/// without mutating baseline alignment. Uses native font faces when available and synthetic
/// stroke/skew fallback otherwise.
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
    native_bold: bool,
    native_italic: bool,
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
    let weight_attr = if bold && native_bold {
        r#" font-weight="bold""#
    } else {
        ""
    };
    let style_attr = if italic && native_italic {
        r#" font-style="italic""#
    } else {
        ""
    };
    let synth_bold = bold && !native_bold;
    let synth_italic = italic && !native_italic;

    let text_elements = match (outline, synth_bold) {
        (Some((oc, ow)), true) => {
            let out_hex = format!("#{:02x}{:02x}{:02x}", oc[0], oc[1], oc[2]);
            let total_out = (ow * 2.0 + bold_w).max(1.0);
            format!(
                r#"<text font-family="{fam_esc}"{weight_attr}{style_attr} font-size="{fsz:.2}" fill="none" stroke="{out_hex}" stroke-width="{total_out:.2}" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>
    <text font-family="{fam_esc}"{weight_attr}{style_attr} font-size="{fsz:.2}" fill="{fill_hex}" stroke="{fill_hex}" stroke-width="{bold_w:.2}" paint-order="stroke fill" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>"#
            )
        }
        (Some((oc, ow)), false) => {
            let out_hex = format!("#{:02x}{:02x}{:02x}", oc[0], oc[1], oc[2]);
            format!(
                r#"<text font-family="{fam_esc}"{weight_attr}{style_attr} font-size="{fsz:.2}" fill="{fill_hex}" stroke="{out_hex}" stroke-width="{:.2}" paint-order="stroke fill" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>"#,
                (ow * 2.0).max(1.0)
            )
        }
        (None, true) => {
            format!(
                r#"<text font-family="{fam_esc}"{weight_attr}{style_attr} font-size="{fsz:.2}" fill="{fill_hex}" stroke="{fill_hex}" stroke-width="{bold_w:.2}" paint-order="stroke fill" stroke-linejoin="round" text-anchor="{text_anchor}">{tspans}</text>"#
            )
        }
        (None, false) => {
            format!(
                r#"<text font-family="{fam_esc}"{weight_attr}{style_attr} font-size="{fsz:.2}" fill="{fill_hex}" text-anchor="{text_anchor}">{tspans}</text>"#
            )
        }
    };

    if synth_italic {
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
    let (fontdb, family, native_bold, native_italic) =
        resolve_fontdb_and_style(&text.font_key, text.bold, text.italic);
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
        native_bold,
        native_italic,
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

struct PreparedTextLayout<'a> {
    fontdb: Arc<usvg::fontdb::Database>,
    family: String,
    native_bold: bool,
    native_italic: bool,
    lines: Vec<&'a str>,
    fsz: f32,
    line_h: f32,
    layout_size: [f32; 2],
}

fn prepare_text_layout<'a>(
    data: &'a VectorTextData,
    fill_rgb: [u8; 3],
    outline: Option<([u8; 3], f32)>,
) -> Option<PreparedTextLayout<'a>> {
    if data.content.is_empty() {
        return None;
    }
    let (fontdb, family, native_bold, native_italic) =
        resolve_fontdb_and_style(&data.font_key, data.bold, data.italic);
    let opts = usvg::Options {
        fontdb: Arc::clone(&fontdb),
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
        native_bold,
        native_italic,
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
    Some(PreparedTextLayout {
        fontdb,
        family,
        native_bold,
        native_italic,
        lines,
        fsz,
        line_h,
        layout_size: [box_w, box_h],
    })
}

/// Fast layout measurement using Pass 1 (`usvg::Tree` glyph bounds) without allocating or
/// rendering a pixel buffer.
pub fn measure_text_layout_size(
    data: &VectorTextData,
    fill_rgb: [u8; 3],
    outline: Option<([u8; 3], f32)>,
) -> Option<[f32; 2]> {
    prepare_text_layout(data, fill_rgb, outline).map(|p| p.layout_size)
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
    let prepared = prepare_text_layout(data, fill_rgb, outline)?;
    let opts = usvg::Options {
        fontdb: prepared.fontdb,
        ..usvg::Options::default()
    };
    let [box_w, box_h] = prepared.layout_size;
    let fsz = prepared.fsz;

    // Pass 2: build aligned text inside local [0..box_w, 0..box_h], padded safely for diacritics,
    // descenders, italic overhang, outline stroke, and optional rotation.
    let (text_anchor, anchor_x) = match data.align {
        TextAlign::Left => ("start", 0.0f32),
        TextAlign::Center => ("middle", box_w * 0.5),
        TextAlign::Right => ("end", box_w),
    };
    let group_svg = build_text_group_svg(
        &prepared.lines,
        &prepared.family,
        fsz,
        prepared.line_h,
        anchor_x,
        text_anchor,
        data.bold,
        data.italic,
        prepared.native_bold,
        prepared.native_italic,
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
        prepared.layout_size,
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
    if let Some(layout_size) = measure_text_layout_size(data, [fill[0], fill[1], fill[2]], outline)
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

    #[test]
    fn palette_sync_overrides_existing_edit_color_on_fg_bg_change() {
        let mut st = TextToolState::default();
        let item = VectorShapeItem::from_text(
            1,
            VectorTextData {
                content: "Color Test".to_owned(),
                font_key: EmbeddedFont::NotoSans.serde_key().to_owned(),
                font_size: 32.0,
                bold: false,
                italic: false,
                align: TextAlign::Left,
                box_width: None,
                line_height: 1.25,
                anchor: [10.0, 20.0],
                rotation_rad: 0.0,
                layout_size: [120.0, 40.0],
            },
            [200, 10, 10, 255],
            Some([10, 200, 10, 255]),
            2.0,
        );
        st.begin_edit_item(1, 2, &item);
        // First frame initializes palette tracking without overwriting item's existing colors
        st.sync_palette_colors([0, 0, 0], [255, 255, 255]);
        assert_eq!(st.effective_fg([0, 0, 0]), [200, 10, 10]);
        assert_eq!(st.effective_outline_rgb([255, 255, 255]), [10, 200, 10]);

        // Changing FG/BG in Color Panel immediately updates active edit color
        st.sync_palette_colors([25, 80, 240], [255, 255, 0]);
        assert_eq!(st.effective_fg([25, 80, 240]), [25, 80, 240]);
        assert_eq!(st.effective_outline_rgb([255, 255, 0]), [255, 255, 0]);
    }

    #[test]
    fn hit_test_draft_box_handles_upright_and_rotated_boxes() {
        let mut st = TextToolState::default();
        st.begin_draft(1, [100.0, 100.0]);
        st.font_size = 24.0;
        st.layout_size = [100.0, 40.0];
        assert!(st.hit_test_draft_box([150.0, 120.0], 4.0));
        assert!(!st.hit_test_draft_box([300.0, 300.0], 4.0));

        // Rotate 90 degrees around box center (150, 120) -> box spans x:[130..170], y:[70..170]
        st.rotation_rad = std::f32::consts::FRAC_PI_2;
        assert!(st.hit_test_draft_box([150.0, 75.0], 2.0));
        assert!(!st.hit_test_draft_box([105.0, 120.0], 2.0));
    }

    #[test]
    fn missing_system_font_falls_back_cleanly_to_embedded_noto_sans() {
        let (db, fam, nb, ni) = resolve_fontdb_and_style("sys:NonExistentFont_XYZ_123", true, true);
        assert!(!fam.is_empty());
        assert!(!nb);
        assert!(!ni);
        assert!(db.faces().count() >= 1);
    }
}
