//! Tier 2 Brush Studio UI: Read-only Brush Preset Dropdown, Photoshop-style `Brush Style`
//! 2-Column Editor Dialog (with Live Stroke Preview), and Master–Detail `Manage Brush Presets`
//! Dialog (`0%` `painter-core` / `fw-*` dependencies, strictly following `docs/UI_GUIDELINES.md`).

use egui::{Color32, CornerRadius, Pos2, Rect, Sense, Stroke, StrokeKind, TextureId, Ui, Vec2};
use serde::{Deserialize, Serialize};

use crate::brush_ui::paint_brush_tip_preview;
use crate::button::{ButtonVariant, sharp_button, sharp_icon_button};
use crate::chrome::{
    sharp_dropdown_tipped, sharp_popup_frame, sharp_scrubber, sharp_section_frame, sharp_text_input,
};
use crate::dialog::{
    SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox, sharp_modal_dialog,
};
use crate::gradient_ui::{
    GradientPresetEntry, GradientPresetRef, UiGradientStop, UserGradientPreset,
    gradient_preset_dropdown,
};
use crate::i18n::Strings;
use crate::icons::{PainterIcon, paint_svg_icon};
use crate::theme::sharp_palette;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiBrushTipShape {
    #[default]
    Round,
    Square,
    SoftStar,
    Chalk,
}

impl UiBrushTipShape {
    pub const ALL: [Self; 4] = [Self::Round, Self::Square, Self::SoftStar, Self::Chalk];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Round => "Round",
            Self::Square => "Square",
            Self::SoftStar => "Soft Star",
            Self::Chalk => "Chalk",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiBrushSmoothing {
    Off,
    #[default]
    Basic,
    Stabilizer,
}

impl UiBrushSmoothing {
    pub const ALL: [Self; 3] = [Self::Off, Self::Basic, Self::Stabilizer];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Basic => "Basic",
            Self::Stabilizer => "Stabilizer",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiBrushColorSource {
    #[default]
    Solid,
    FgBgJitter,
    GradientAlongStroke,
    GradientPerDab,
}

impl UiBrushColorSource {
    pub const ALL: [Self; 4] = [
        Self::Solid,
        Self::FgBgJitter,
        Self::GradientAlongStroke,
        Self::GradientPerDab,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Solid => "Solid (FG)",
            Self::FgBgJitter => "FG / BG Jitter",
            Self::GradientAlongStroke => "Gradient (Stroke)",
            Self::GradientPerDab => "Gradient (Random)",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiBrushBlendMode {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    SoftLight,
    Difference,
}

impl UiBrushBlendMode {
    pub const ALL: [Self; 8] = [
        Self::Normal,
        Self::Multiply,
        Self::Screen,
        Self::Overlay,
        Self::Darken,
        Self::Lighten,
        Self::SoftLight,
        Self::Difference,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Multiply => "Multiply",
            Self::Screen => "Screen (Glow)",
            Self::Overlay => "Overlay",
            Self::Darken => "Darken",
            Self::Lighten => "Lighten",
            Self::SoftLight => "Soft Light",
            Self::Difference => "Difference",
        }
    }
}

/// Serializable 8-bit custom brush tip mask captured from a layer or selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiBrushCustomTip {
    pub width: u32,
    pub height: u32,
    pub alpha: Vec<u8>,
}

/// How the middle body section of a 3-Slice Art Ribbon maps along a path.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiArtRibbonBodyMode {
    #[default]
    Stretch,
    Tile,
}

impl UiArtRibbonBodyMode {
    pub const ALL: [Self; 2] = [Self::Stretch, Self::Tile];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Stretch => "Stretch Body",
            Self::Tile => "Tile Body",
        }
    }
}

/// Serializable RGBA8 artwork for a 3-Slice Art-Ribbon Brush (Head – Body – Tail).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiArtRibbonImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Complete Tier 2 Brush specification (persisted in `brush_presets.json`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiBrushSpec {
    pub tip_shape: UiBrushTipShape,
    pub size: u16,
    pub hardness: u8,
    pub opacity: u8,
    pub flow: u8,
    pub spacing_pct: u8,
    pub roundness_pct: u8,
    pub angle_deg: i16,
    pub smoothing_mode: UiBrushSmoothing,
    pub smoothing_pct: u8,
    pub eraser_mode: bool,

    // Shape Dynamics & Dual Taper
    pub shape_dynamics_enabled: bool,
    pub size_jitter_pct: u8,
    pub angle_jitter_pct: u8,
    pub roundness_jitter_pct: u8,
    pub follow_direction: bool,
    pub start_taper_pct: u8,
    pub end_taper_pct: u8,

    // Scattering
    pub scattering_enabled: bool,
    pub scatter_pct: u16,
    pub scatter_count: u8,
    pub scatter_count_jitter_pct: u8,

    // Color & Gradient
    pub color_dynamics_enabled: bool,
    pub color_source: UiBrushColorSource,
    pub gradient_stops: Vec<UiGradientStop>,
    pub gradient_cycle_px: f32,
    pub hue_jitter_pct: u8,
    pub saturation_jitter_pct: u8,
    pub lightness_jitter_pct: u8,

    // Transfer & Blend / Glow
    pub transfer_enabled: bool,
    pub opacity_jitter_pct: u8,
    pub flow_jitter_pct: u8,
    pub blend_mode: UiBrushBlendMode,

    // Optional Custom Image Tip
    pub custom_tip: Option<UiBrushCustomTip>,

    // 3-Slice Art Ribbon (Head – Body – Tail)
    pub art_ribbon_enabled: bool,
    pub art_ribbon_head_pct: u8,
    pub art_ribbon_tail_pct: u8,
    pub art_ribbon_body_mode: UiArtRibbonBodyMode,
    pub art_ribbon_flip_y: bool,
    pub art_ribbon_tint_fg: bool,
    pub art_ribbon_image: Option<UiArtRibbonImage>,
}

impl Default for UiBrushSpec {
    fn default() -> Self {
        Self {
            tip_shape: UiBrushTipShape::Round,
            size: 24,
            hardness: 88,
            opacity: 100,
            flow: 100,
            spacing_pct: 12,
            roundness_pct: 100,
            angle_deg: 0,
            smoothing_mode: UiBrushSmoothing::Basic,
            smoothing_pct: 20,
            eraser_mode: false,
            shape_dynamics_enabled: false,
            size_jitter_pct: 0,
            angle_jitter_pct: 0,
            roundness_jitter_pct: 0,
            follow_direction: false,
            start_taper_pct: 0,
            end_taper_pct: 0,
            scattering_enabled: false,
            scatter_pct: 0,
            scatter_count: 1,
            scatter_count_jitter_pct: 0,
            color_dynamics_enabled: false,
            color_source: UiBrushColorSource::Solid,
            gradient_stops: Vec::new(),
            gradient_cycle_px: 256.0,
            hue_jitter_pct: 0,
            saturation_jitter_pct: 0,
            lightness_jitter_pct: 0,
            transfer_enabled: false,
            opacity_jitter_pct: 0,
            flow_jitter_pct: 0,
            blend_mode: UiBrushBlendMode::Normal,
            custom_tip: None,
            art_ribbon_enabled: false,
            art_ribbon_head_pct: 25,
            art_ribbon_tail_pct: 75,
            art_ribbon_body_mode: UiArtRibbonBodyMode::Stretch,
            art_ribbon_flip_y: false,
            art_ribbon_tint_fg: false,
            art_ribbon_image: None,
        }
    }
}

/// User-saved custom brush preset persisted in `brush_presets.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UserBrushPreset {
    pub name: String,
    pub spec: UiBrushSpec,
}

/// Which brush preset the active Brush Tool currently tracks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrushPresetRef {
    BuiltIn(usize),
    Custom(usize),
    Detached,
}

/// Read-only built-in brush entry passed into Tier 2 dropdown/manager widgets.
#[derive(Debug, Clone)]
pub struct BrushPresetEntry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub spec: UiBrushSpec,
}

/// Tier 2 read-only Brush Preset Dropdown (`168×22px`) for the options toolbar.
pub fn brush_preset_dropdown(
    ui: &mut Ui,
    active_spec: &UiBrushSpec,
    active_label: &str,
    active_preset: BrushPresetRef,
    builtins: &[BrushPresetEntry],
    customs: &[UserBrushPreset],
) -> Option<BrushPresetRef> {
    let p = sharp_palette(ui.ctx());
    let (dd_rect, dd_resp) = ui.allocate_exact_size(Vec2::new(168.0, 22.0), Sense::click());
    {
        let painter = ui.painter();
        let bg_col = if dd_resp.hovered() {
            p.bg_hover
        } else {
            p.bg_surface
        };
        let border_col = if dd_resp.hovered() {
            p.accent
        } else {
            p.border_strong
        };
        painter.rect_filled(dd_rect, CornerRadius::ZERO, bg_col);
        painter.rect_stroke(
            dd_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, border_col),
            StrokeKind::Inside,
        );
        let tip_rect = Rect::from_min_size(
            Pos2::new(dd_rect.left() + 4.0, dd_rect.top() + 3.0),
            Vec2::splat(16.0),
        );
        paint_brush_tip_preview(
            painter,
            tip_rect,
            active_spec.tip_shape == UiBrushTipShape::Square,
            active_spec.hardness,
            active_spec.roundness_pct,
            active_spec.angle_deg,
            if active_spec.eraser_mode {
                p.text_muted
            } else {
                p.text_primary
            },
        );
        let text_rect = Rect::from_min_max(
            Pos2::new(tip_rect.right() + 6.0, dd_rect.top()),
            Pos2::new(dd_rect.right() - 18.0, dd_rect.bottom()),
        );
        let galley = painter.layout_no_wrap(
            active_label.to_owned(),
            egui::TextStyle::Small.resolve(ui.style()),
            p.text_primary,
        );
        painter.with_clip_rect(text_rect).galley(
            Pos2::new(text_rect.left(), dd_rect.center().y - galley.size().y * 0.5),
            galley,
            p.text_primary,
        );
        let chev_rect = Rect::from_center_size(
            Pos2::new(dd_rect.right() - 9.0, dd_rect.center().y),
            Vec2::splat(10.0),
        );
        paint_svg_icon(
            painter,
            chev_rect,
            PainterIcon::ChevronDown,
            p.text_secondary,
        );
    }

    let dd_resp = dd_resp.on_hover_text("Brush Presets");
    let mut picked: Option<BrushPresetRef> = None;
    egui::Popup::menu(&dd_resp)
        .frame(sharp_popup_frame(ui.ctx()))
        .show(|ui| {
            let p = sharp_palette(ui.ctx());
            let popup_w = 236.0;
            ui.set_width(popup_w);
            ui.set_max_width(popup_w);
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
            egui::ScrollArea::vertical()
                .id_salt("brush_dd_list_scroll")
                .max_width(popup_w)
                .max_height(320.0)
                .auto_shrink([true, true])
                .show(ui, |ui| {
                    let row_w = popup_w - 14.0;
                    ui.set_width(row_w);
                    ui.label(
                        egui::RichText::new("Painting")
                            .small()
                            .color(p.text_secondary),
                    );
                    for (idx, b) in builtins.iter().enumerate() {
                        if b.category != "Painting" {
                            continue;
                        }
                        let active = active_preset == BrushPresetRef::BuiltIn(idx);
                        if render_brush_list_row(ui, &b.spec, &b.name, active, true, row_w) {
                            picked = Some(BrushPresetRef::BuiltIn(idx));
                            ui.close();
                        }
                    }
                    ui.add_space(2.0);
                    ui.separator();
                    ui.add_space(2.0);
                    ui.label(
                        egui::RichText::new("Effects & Gradient")
                            .small()
                            .color(p.text_secondary),
                    );
                    for (idx, b) in builtins.iter().enumerate() {
                        if b.category == "Painting" {
                            continue;
                        }
                        let active = active_preset == BrushPresetRef::BuiltIn(idx);
                        if render_brush_list_row(ui, &b.spec, &b.name, active, true, row_w) {
                            picked = Some(BrushPresetRef::BuiltIn(idx));
                            ui.close();
                        }
                    }
                    if !customs.is_empty() {
                        ui.add_space(2.0);
                        ui.separator();
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new("Custom")
                                .small()
                                .color(p.text_secondary),
                        );
                        for (idx, c) in customs.iter().enumerate() {
                            let active = active_preset == BrushPresetRef::Custom(idx);
                            if render_brush_list_row(ui, &c.spec, &c.name, active, false, row_w) {
                                picked = Some(BrushPresetRef::Custom(idx));
                                ui.close();
                            }
                        }
                    }
                });
        });
    picked
}

fn render_brush_list_row(
    ui: &mut Ui,
    spec: &UiBrushSpec,
    name: &str,
    active: bool,
    read_only: bool,
    width: f32,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, 24.0), Sense::click());
    let painter = ui.painter();
    let fill = if active {
        p.bg_selected
    } else if resp.hovered() {
        p.bg_hover
    } else {
        Color32::TRANSPARENT
    };
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    let tip_rect = Rect::from_min_size(
        Pos2::new(rect.left() + 6.0, rect.top() + 4.0),
        Vec2::splat(16.0),
    );
    paint_brush_tip_preview(
        painter,
        tip_rect,
        spec.tip_shape == UiBrushTipShape::Square,
        spec.hardness,
        spec.roundness_pct,
        spec.angle_deg,
        if spec.eraser_mode {
            p.text_muted
        } else {
            p.text_primary
        },
    );
    let text_right = if read_only {
        rect.right() - 22.0
    } else {
        rect.right() - 6.0
    };
    let text_rect = Rect::from_min_max(
        Pos2::new(tip_rect.right() + 8.0, rect.top()),
        Pos2::new(text_right, rect.bottom()),
    );
    let galley = painter.layout_no_wrap(
        name.to_owned(),
        egui::TextStyle::Small.resolve(ui.style()),
        p.text_primary,
    );
    painter.with_clip_rect(text_rect).galley(
        Pos2::new(text_rect.left(), rect.center().y - galley.size().y * 0.5),
        galley,
        p.text_primary,
    );
    if read_only {
        let lock_rect = Rect::from_center_size(
            Pos2::new(rect.right() - 12.0, rect.center().y),
            Vec2::splat(10.0),
        );
        paint_svg_icon(painter, lock_rect, PainterIcon::Lock, p.text_secondary);
    }
    resp.clicked()
}

fn paint_preview_box(ui: &mut Ui, width: f32, height: f32, tex: Option<TextureId>) {
    let p = sharp_palette(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, height), Sense::hover());
    let painter = ui.painter();
    let inner = rect.shrink(1.0);
    // Transparency checkerboard behind the preview so Eraser Mode reveals real transparency
    {
        let clipped = painter.with_clip_rect(inner);
        let cell = 6.0_f32;
        let light = Color32::from_gray(196);
        let dark = Color32::from_gray(140);
        clipped.rect_filled(inner, CornerRadius::ZERO, light);
        let cols = (inner.width() / cell).ceil() as usize;
        let rows = (inner.height() / cell).ceil() as usize;
        for r in 0..rows {
            for c in 0..cols {
                if (r + c) % 2 == 1 {
                    let cr = Rect::from_min_size(
                        Pos2::new(
                            inner.left() + c as f32 * cell,
                            inner.top() + r as f32 * cell,
                        ),
                        Vec2::splat(cell),
                    );
                    clipped.rect_filled(cr, CornerRadius::ZERO, dark);
                }
            }
        }
    }
    if let Some(tid) = tex {
        painter.image(
            tid,
            inner,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );
}

/// Interactive 3-Slice Guide box: displays captured/imported ribbon artwork over a checkerboard
/// with draggable cyan (`Head`) and amber (`Tail`) vertical slice lines.
fn paint_3slice_guide_box(
    ui: &mut Ui,
    width: f32,
    height: f32,
    ribbon_tex: Option<(TextureId, [u32; 2])>,
    head_pct: &mut u8,
    tail_pct: &mut u8,
    drag_state: &mut RibbonSliceDrag,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width.max(120.0), height), Sense::drag());
    let inner = rect.shrink(1.0);
    let painter = ui.painter();

    // Checkerboard background
    let cell = 7.0_f32;
    let light = Color32::from_rgb(204, 204, 204);
    let dark = Color32::from_rgb(162, 162, 162);
    painter.rect_filled(inner, CornerRadius::ZERO, light);
    let clipped = painter.with_clip_rect(inner);
    let cols = (inner.width() / cell).ceil() as i32;
    let rows = (inner.height() / cell).ceil() as i32;
    for r in 0..rows {
        for c in 0..cols {
            if (r + c) % 2 == 1 {
                let cr = Rect::from_min_size(
                    Pos2::new(
                        inner.left() + c as f32 * cell,
                        inner.top() + r as f32 * cell,
                    ),
                    Vec2::splat(cell),
                )
                .intersect(inner);
                if cr.is_positive() {
                    clipped.rect_filled(cr, CornerRadius::ZERO, dark);
                }
            }
        }
    }

    // Fit artwork rect centered inside `inner` while preserving aspect ratio
    let art_rect = if let Some((tid, [tw, th])) = ribbon_tex
        && tw > 0
        && th > 0
    {
        let pad_rect = inner.shrink(4.0);
        let aspect = tw as f32 / th as f32;
        let box_aspect = pad_rect.width() / pad_rect.height().max(1.0);
        let (aw, ah) = if aspect >= box_aspect {
            (pad_rect.width(), (pad_rect.width() / aspect).max(4.0))
        } else {
            ((pad_rect.height() * aspect).max(4.0), pad_rect.height())
        };
        let r = Rect::from_center_size(pad_rect.center(), Vec2::new(aw, ah));
        clipped.image(
            tid,
            r,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        r
    } else {
        // Subtle placeholder hint when no artwork is loaded yet
        let g = clipped.layout_no_wrap(
            "Capture or Import artwork (Head | Body | Tail)".to_owned(),
            egui::TextStyle::Small.resolve(ui.style()),
            p.text_muted,
        );
        clipped.rect_filled(inner, CornerRadius::ZERO, p.bg_canvas);
        clipped.galley(
            Pos2::new(
                inner.center().x - g.size().x * 0.5,
                inner.center().y - g.size().y * 0.5,
            ),
            g,
            p.text_muted,
        );
        inner.shrink(4.0)
    };

    let head_x = art_rect.left() + (*head_pct as f32 / 100.0) * art_rect.width();
    let tail_x = art_rect.left() + (*tail_pct as f32 / 100.0) * art_rect.width();
    let head_col = Color32::from_rgb(56, 189, 248);
    let tail_col = Color32::from_rgb(251, 191, 36);

    // Draw Head & Tail vertical slice guides + top indicator triangles
    for (gx, col) in [(head_x, head_col), (tail_x, tail_col)] {
        clipped.line_segment(
            [Pos2::new(gx, inner.top()), Pos2::new(gx, inner.bottom())],
            Stroke::new(1.5, col),
        );
        clipped.add(egui::Shape::convex_polygon(
            vec![
                Pos2::new(gx - 4.0, inner.top()),
                Pos2::new(gx + 4.0, inner.top()),
                Pos2::new(gx, inner.top() + 5.0),
            ],
            col,
            Stroke::NONE,
        ));
    }

    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, p.border_strong),
        StrokeKind::Inside,
    );

    // Handle drag interaction on the two vertical guides
    let mut changed = false;
    if (resp.hovered() || resp.dragged())
        && let Some(pos) = resp.hover_pos().or_else(|| resp.interact_pointer_pos())
    {
        let near_head = (pos.x - head_x).abs() <= 8.0;
        let near_tail = (pos.x - tail_x).abs() <= 8.0;
        if near_head || near_tail || *drag_state != RibbonSliceDrag::None {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if resp.drag_started() {
            if (pos.x - head_x).abs() <= (pos.x - tail_x).abs() {
                *drag_state = RibbonSliceDrag::Head;
            } else {
                *drag_state = RibbonSliceDrag::Tail;
            }
        }
        if resp.dragged() && *drag_state != RibbonSliceDrag::None {
            let pct = (((pos.x - art_rect.left()) / art_rect.width().max(1.0)) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            match *drag_state {
                RibbonSliceDrag::Head => {
                    let next = pct.min((*tail_pct).saturating_sub(5));
                    if next != *head_pct {
                        *head_pct = next;
                        changed = true;
                    }
                }
                RibbonSliceDrag::Tail => {
                    let next = pct.max((*head_pct).saturating_add(5));
                    if next != *tail_pct {
                        *tail_pct = next;
                        changed = true;
                    }
                }
                RibbonSliceDrag::None => {}
            }
        }
    }
    if resp.drag_stopped() {
        *drag_state = RibbonSliceDrag::None;
    }
    resp.on_hover_text("Drag cyan (Head) and amber (Tail) guides to lock unstretched ends");
    changed
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrushStyleModule {
    TipShape,
    ShapeTaper,
    Scattering,
    ColorGradient,
    TransferGlow,
    ArtRibbon,
    Smoothing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RibbonSliceDrag {
    None,
    Head,
    Tail,
}

/// Tier 2 state for the Studio 2-Column `Brush Style` modal dialog (Pattern C).
pub struct BrushStyleDialogState {
    pub dialog: SharpDialogState,
    pub spec: UiBrushSpec,
    pub source_preset: BrushPresetRef,
    pub active_module: BrushStyleModule,
    pub save_as_name: String,
    pub dirty: bool,
    pub preview_dirty: bool,
    pub ribbon_tex_dirty: bool,
    ribbon_slice_drag: RibbonSliceDrag,
}

impl BrushStyleDialogState {
    pub fn open(spec: UiBrushSpec, source_preset: BrushPresetRef, default_name: String) -> Self {
        let mut dialog = SharpDialogState::new(Vec2::new(620.0, 468.0), Vec2::new(560.0, 420.0));
        dialog.request_auto_fit();
        Self {
            dialog,
            spec,
            source_preset,
            active_module: BrushStyleModule::TipShape,
            save_as_name: default_name,
            dirty: false,
            preview_dirty: true,
            ribbon_tex_dirty: true,
            ribbon_slice_drag: RibbonSliceDrag::None,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BrushStyleOutcome {
    pub applied: bool,
    pub cancelled: bool,
    pub presets_changed: bool,
    pub capture_tip_from_layer: bool,
    pub import_tip_from_file: bool,
    pub capture_ribbon_from_layer: bool,
    pub import_ribbon_from_file: bool,
}

/// Tier 2 Studio 2-Column `Brush Style` modal dialog (Pattern C, `dim_backdrop: false`).
#[allow(clippy::too_many_arguments)]
pub fn show_brush_style_dialog(
    ctx: &egui::Context,
    dlg: &mut BrushStyleDialogState,
    custom_presets: &mut Vec<UserBrushPreset>,
    gradient_builtins: &[GradientPresetEntry],
    gradient_customs: &[UserGradientPreset],
    preview_tex: Option<TextureId>,
    ribbon_preview_tex: Option<(TextureId, [u32; 2])>,
    s: &Strings,
) -> BrushStyleOutcome {
    let mut out = BrushStyleOutcome::default();
    let spec = SharpDialogSpec {
        id: "painter_brush_style_dialog",
        title: "Brush Style",
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: false,
    };

    let modal_out = sharp_modal_dialog(ctx, &mut dlg.dialog, &spec, None, |ui| {
        let p = sharp_palette(ui.ctx());
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        let total_w = ui.available_width();

        // 1. Top Live Stroke Preview Strip
        sharp_section_frame(ui, |ui| {
            let pw = ui.available_width();
            paint_preview_box(ui, pw, 62.0, preview_tex);
        });

        // 2. Bottom 2-Column Studio Layout (Left: Module Checklist, Right: Module Settings + Preset)
        let gutter = 10.0;
        let left_w = 176.0_f32;
        let right_w = (total_w - left_w - gutter).max(260.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gutter;

            // Left Column: Photoshop-style module checklist
            ui.allocate_ui_with_layout(
                Vec2::new(left_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    sharp_section_frame(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                        let row_w = ui.available_width();
                        let modules: &[(BrushStyleModule, &str, Option<bool>)] = &[
                            (BrushStyleModule::TipShape, "Tip Shape", None),
                            (
                                BrushStyleModule::ShapeTaper,
                                "Shape & Taper",
                                Some(dlg.spec.shape_dynamics_enabled),
                            ),
                            (
                                BrushStyleModule::Scattering,
                                "Scattering",
                                Some(dlg.spec.scattering_enabled),
                            ),
                            (
                                BrushStyleModule::ColorGradient,
                                "Color & Gradient",
                                Some(dlg.spec.color_dynamics_enabled),
                            ),
                            (
                                BrushStyleModule::TransferGlow,
                                "Transfer & Glow",
                                Some(dlg.spec.transfer_enabled),
                            ),
                            (
                                BrushStyleModule::ArtRibbon,
                                "Art Ribbon (3-Slice)",
                                Some(dlg.spec.art_ribbon_enabled),
                            ),
                            (BrushStyleModule::Smoothing, "Smoothing", None),
                        ];
                        for &(m, label, enabled_opt) in modules {
                            let selected = dlg.active_module == m;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::new(row_w, 24.0), Sense::click());
                            let fill = if selected {
                                p.bg_selected
                            } else if resp.hovered() {
                                p.bg_hover
                            } else {
                                Color32::TRANSPARENT
                            };
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
                            if selected {
                                let bar = Rect::from_min_size(
                                    rect.left_top(),
                                    Vec2::new(2.0, rect.height()),
                                );
                                ui.painter().rect_filled(bar, CornerRadius::ZERO, p.accent);
                            }
                            let mut label_left = rect.left() + 8.0;
                            if let Some(mut checked) = enabled_opt {
                                let cb_rect = Rect::from_center_size(
                                    Pos2::new(rect.left() + 14.0, rect.center().y),
                                    Vec2::splat(16.0),
                                );
                                ui.scope_builder(egui::UiBuilder::new().max_rect(cb_rect), |ui| {
                                    if sharp_checkbox(ui, &mut checked, "").changed() {
                                        match m {
                                            BrushStyleModule::ShapeTaper => {
                                                dlg.spec.shape_dynamics_enabled = checked;
                                            }
                                            BrushStyleModule::Scattering => {
                                                dlg.spec.scattering_enabled = checked;
                                            }
                                            BrushStyleModule::ColorGradient => {
                                                dlg.spec.color_dynamics_enabled = checked;
                                            }
                                            BrushStyleModule::TransferGlow => {
                                                dlg.spec.transfer_enabled = checked;
                                            }
                                            BrushStyleModule::ArtRibbon => {
                                                dlg.spec.art_ribbon_enabled = checked;
                                            }
                                            _ => {}
                                        }
                                        dlg.dirty = true;
                                        dlg.preview_dirty = true;
                                        dlg.active_module = m;
                                    }
                                });
                                label_left = rect.left() + 26.0;
                            }
                            let g = ui.painter().layout_no_wrap(
                                label.to_owned(),
                                egui::TextStyle::Small.resolve(ui.style()),
                                if selected {
                                    p.text_primary
                                } else {
                                    p.text_secondary
                                },
                            );
                            ui.painter().galley(
                                Pos2::new(label_left, rect.center().y - g.size().y * 0.5),
                                g,
                                p.text_primary,
                            );
                            if resp.clicked() {
                                dlg.active_module = m;
                            }
                        }
                    });
                },
            );

            // Right Column: Active Module Settings + Preset Save As / Update
            ui.allocate_ui_with_layout(
                Vec2::new(right_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    sharp_section_frame(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        let mut changed = false;

                        match dlg.active_module {
                            BrushStyleModule::TipShape => {
                                let tip_opts: Vec<(UiBrushTipShape, &str)> = UiBrushTipShape::ALL
                                    .iter()
                                    .map(|&t| (t, t.label()))
                                    .collect();
                                setting_row(ui, "Tip", |ui| {
                                    let w = ui.available_width().max(100.0);
                                    if sharp_dropdown_tipped(
                                        ui,
                                        "brush_style_tip_dd",
                                        &mut dlg.spec.tip_shape,
                                        &tip_opts,
                                        w,
                                        "Procedural brush tip shape",
                                    ) {
                                        changed = true;
                                    }
                                });
                                setting_row(ui, s.opt_size, |ui| {
                                    let mut v = dlg.spec.size as f32;
                                    let w = ui.available_width().max(80.0);
                                    if sharp_scrubber(ui, "", &mut v, 1.0..=500.0, " px", w) {
                                        dlg.spec.size = v.round() as u16;
                                        changed = true;
                                    }
                                });
                                setting_row(ui, s.opt_hardness, |ui| {
                                    let mut v = dlg.spec.hardness as f32;
                                    let w = ui.available_width().max(80.0);
                                    if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                        dlg.spec.hardness = v.round() as u8;
                                        changed = true;
                                    }
                                });
                                setting_row(ui, s.brush_spacing, |ui| {
                                    let mut v = dlg.spec.spacing_pct as f32;
                                    let w = ui.available_width().max(80.0);
                                    if sharp_scrubber(ui, "", &mut v, 2.0..=200.0, "%", w) {
                                        dlg.spec.spacing_pct = v.round() as u8;
                                        changed = true;
                                    }
                                });
                                setting_row(ui, s.brush_roundness, |ui| {
                                    let mut v = dlg.spec.roundness_pct as f32;
                                    let w = ui.available_width().max(80.0);
                                    if sharp_scrubber(ui, "", &mut v, 10.0..=100.0, "%", w) {
                                        dlg.spec.roundness_pct = v.round() as u8;
                                        changed = true;
                                    }
                                });
                                setting_row(ui, s.brush_angle, |ui| {
                                    let mut v = dlg.spec.angle_deg as f32;
                                    let w = ui.available_width().max(80.0);
                                    if sharp_scrubber(ui, "", &mut v, -180.0..=180.0, "°", w) {
                                        dlg.spec.angle_deg = v.round() as i16;
                                        changed = true;
                                    }
                                });
                                setting_row(ui, "Image Tip", |ui| {
                                    ui.with_layout(
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            let has_tip = dlg.spec.custom_tip.is_some();
                                            let trash_w = if has_tip { 28.0 } else { 0.0 };
                                            let each_w =
                                                ((ui.available_width() - trash_w - 4.0) * 0.5)
                                                    .max(64.0);
                                            if sharp_button(
                                                ui,
                                                "Capture",
                                                Some(PainterIcon::Layers),
                                                ButtonVariant::Secondary,
                                                Vec2::new(each_w, 22.0),
                                            )
                                            .on_hover_text(
                                                "Capture custom brush tip from active layer or selection",
                                            )
                                            .clicked()
                                            {
                                                out.capture_tip_from_layer = true;
                                            }
                                            if sharp_button(
                                                ui,
                                                "Import...",
                                                Some(PainterIcon::OpenFile),
                                                ButtonVariant::Secondary,
                                                Vec2::new(each_w, 22.0),
                                            )
                                            .on_hover_text("Import custom brush tip from an image file (PNG/JPG/WebP)")
                                            .clicked()
                                            {
                                                out.import_tip_from_file = true;
                                            }
                                            if has_tip
                                                && sharp_icon_button(
                                                    ui,
                                                    PainterIcon::Trash,
                                                    Vec2::new(24.0, 22.0),
                                                    false,
                                                    "Clear custom image tip",
                                                )
                                                .clicked()
                                            {
                                                dlg.spec.custom_tip = None;
                                                changed = true;
                                            }
                                        },
                                    );
                                });
                            }
                            BrushStyleModule::ShapeTaper => {
                                ui.add_enabled_ui(dlg.spec.shape_dynamics_enabled, |ui| {
                                    setting_row(ui, "Size Jitter", |ui| {
                                        let mut v = dlg.spec.size_jitter_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                            dlg.spec.size_jitter_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Angle Jitter", |ui| {
                                        let mut v = dlg.spec.angle_jitter_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                            dlg.spec.angle_jitter_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Roundness Jitter", |ui| {
                                        let mut v = dlg.spec.roundness_jitter_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                            dlg.spec.roundness_jitter_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Start Taper", |ui| {
                                        let mut v = dlg.spec.start_taper_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=50.0, "%", w) {
                                            dlg.spec.start_taper_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "End Taper", |ui| {
                                        let mut v = dlg.spec.end_taper_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=50.0, "%", w) {
                                            dlg.spec.end_taper_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Direction", |ui| {
                                        if sharp_checkbox(
                                            ui,
                                            &mut dlg.spec.follow_direction,
                                            "Follow Stroke",
                                        )
                                        .on_hover_text("Rotate tip along stroke direction")
                                        .changed()
                                        {
                                            changed = true;
                                        }
                                    });
                                });
                            }
                            BrushStyleModule::Scattering => {
                                ui.add_enabled_ui(dlg.spec.scattering_enabled, |ui| {
                                    setting_row(ui, "Scatter", |ui| {
                                        let mut v = dlg.spec.scatter_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=300.0, "%", w) {
                                            dlg.spec.scatter_pct = v.round() as u16;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Count", |ui| {
                                        let mut v = dlg.spec.scatter_count as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 1.0..=8.0, "", w) {
                                            dlg.spec.scatter_count = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Count Jitter", |ui| {
                                        let mut v = dlg.spec.scatter_count_jitter_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                            dlg.spec.scatter_count_jitter_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                });
                            }
                            BrushStyleModule::ColorGradient => {
                                ui.add_enabled_ui(dlg.spec.color_dynamics_enabled, |ui| {
                                    let src_opts: Vec<(UiBrushColorSource, &str)> =
                                        UiBrushColorSource::ALL
                                            .iter()
                                            .map(|&cs| (cs, cs.label()))
                                            .collect();
                                    setting_row(ui, "Source", |ui| {
                                        let w = ui.available_width().max(100.0);
                                        if sharp_dropdown_tipped(
                                            ui,
                                            "brush_color_src_dd",
                                            &mut dlg.spec.color_source,
                                            &src_opts,
                                            w,
                                            "Brush color or gradient source",
                                        ) {
                                            if matches!(
                                                dlg.spec.color_source,
                                                UiBrushColorSource::GradientAlongStroke
                                                    | UiBrushColorSource::GradientPerDab
                                            ) && dlg.spec.gradient_stops.is_empty()
                                                && let Some(first) = gradient_builtins.get(3)
                                            {
                                                dlg.spec.gradient_stops = first.stops.clone();
                                            }
                                            changed = true;
                                        }
                                    });
                                    if matches!(
                                        dlg.spec.color_source,
                                        UiBrushColorSource::GradientAlongStroke
                                            | UiBrushColorSource::GradientPerDab
                                    ) {
                                        setting_row(ui, "Gradient", |ui| {
                                            if let Some(picked) = gradient_preset_dropdown(
                                                ui,
                                                &dlg.spec.gradient_stops,
                                                "Select Gradient",
                                                GradientPresetRef::Detached,
                                                false,
                                                gradient_builtins,
                                                gradient_customs,
                                            ) {
                                                match picked {
                                                    GradientPresetRef::BuiltIn(i) => {
                                                        if let Some(b) = gradient_builtins.get(i) {
                                                            dlg.spec.gradient_stops =
                                                                b.stops.clone();
                                                            changed = true;
                                                        }
                                                    }
                                                    GradientPresetRef::Custom(i) => {
                                                        if let Some(c) = gradient_customs.get(i) {
                                                            dlg.spec.gradient_stops =
                                                                c.stops.clone();
                                                            changed = true;
                                                        }
                                                    }
                                                    GradientPresetRef::Detached => {}
                                                }
                                            }
                                        });
                                        if dlg.spec.color_source
                                            == UiBrushColorSource::GradientAlongStroke
                                        {
                                            setting_row(ui, "Cycle", |ui| {
                                                let mut v = dlg.spec.gradient_cycle_px;
                                                let w = ui.available_width().max(80.0);
                                                if sharp_scrubber(
                                                    ui,
                                                    "",
                                                    &mut v,
                                                    32.0..=1024.0,
                                                    " px",
                                                    w,
                                                ) {
                                                    dlg.spec.gradient_cycle_px = v;
                                                    changed = true;
                                                }
                                            });
                                        }
                                    }
                                    setting_row(ui, "Hue Jitter", |ui| {
                                        let mut v = dlg.spec.hue_jitter_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                            dlg.spec.hue_jitter_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Sat Jitter", |ui| {
                                        let mut v = dlg.spec.saturation_jitter_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                            dlg.spec.saturation_jitter_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Light Jitter", |ui| {
                                        let mut v = dlg.spec.lightness_jitter_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                            dlg.spec.lightness_jitter_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                });
                            }
                            BrushStyleModule::TransferGlow => {
                                ui.add_enabled_ui(dlg.spec.transfer_enabled, |ui| {
                                    let blend_opts: Vec<(UiBrushBlendMode, &str)> =
                                        UiBrushBlendMode::ALL
                                            .iter()
                                            .map(|&b| (b, b.label()))
                                            .collect();
                                    setting_row(ui, "Blend Mode", |ui| {
                                        let w = ui.available_width().max(100.0);
                                        if sharp_dropdown_tipped(
                                            ui,
                                            "brush_blend_dd",
                                            &mut dlg.spec.blend_mode,
                                            &blend_opts,
                                            w,
                                            "Per-brush blend mode (use Screen for Glow)",
                                        ) {
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, s.opt_opacity, |ui| {
                                        let mut v = dlg.spec.opacity as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 1.0..=100.0, "%", w) {
                                            dlg.spec.opacity = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, s.opt_flow, |ui| {
                                        let mut v = dlg.spec.flow as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 1.0..=100.0, "%", w) {
                                            dlg.spec.flow = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Opacity Jitter", |ui| {
                                        let mut v = dlg.spec.opacity_jitter_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                            dlg.spec.opacity_jitter_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Flow Jitter", |ui| {
                                        let mut v = dlg.spec.flow_jitter_pct as f32;
                                        let w = ui.available_width().max(80.0);
                                        if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                            dlg.spec.flow_jitter_pct = v.round() as u8;
                                            changed = true;
                                        }
                                    });
                                });
                            }
                            BrushStyleModule::ArtRibbon => {
                                setting_row(ui, "Artwork", |ui| {
                                    ui.with_layout(
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 4.0;
                                            let has_img = dlg.spec.art_ribbon_image.is_some();
                                            let trash_w = if has_img { 28.0 } else { 0.0 };
                                            let each_w =
                                                ((ui.available_width() - trash_w - 4.0) * 0.5)
                                                    .max(64.0);
                                            if sharp_button(
                                                ui,
                                                "Capture",
                                                Some(PainterIcon::Layers),
                                                ButtonVariant::Secondary,
                                                Vec2::new(each_w, 22.0),
                                            )
                                            .on_hover_text(
                                                "Capture 3-Slice Art Ribbon from active layer or selection",
                                            )
                                            .clicked()
                                            {
                                                out.capture_ribbon_from_layer = true;
                                            }
                                            if sharp_button(
                                                ui,
                                                "Import...",
                                                Some(PainterIcon::OpenFile),
                                                ButtonVariant::Secondary,
                                                Vec2::new(each_w, 22.0),
                                            )
                                            .on_hover_text(
                                                "Import 3-Slice Art Ribbon artwork from an image file (PNG/JPG/WebP)",
                                            )
                                            .clicked()
                                            {
                                                out.import_ribbon_from_file = true;
                                            }
                                            if has_img
                                                && sharp_icon_button(
                                                    ui,
                                                    PainterIcon::Trash,
                                                    Vec2::new(24.0, 22.0),
                                                    false,
                                                    "Clear Art Ribbon artwork",
                                                )
                                                .clicked()
                                            {
                                                dlg.spec.art_ribbon_image = None;
                                                dlg.ribbon_tex_dirty = true;
                                                changed = true;
                                            }
                                        },
                                    );
                                });

                                // Interactive 3-Slice Visual Guide (drag cyan Head / amber Tail guides)
                                let guide_w = ui.available_width();
                                if paint_3slice_guide_box(
                                    ui,
                                    guide_w,
                                    58.0,
                                    ribbon_preview_tex,
                                    &mut dlg.spec.art_ribbon_head_pct,
                                    &mut dlg.spec.art_ribbon_tail_pct,
                                    &mut dlg.ribbon_slice_drag,
                                ) {
                                    changed = true;
                                }

                                ui.add_enabled_ui(dlg.spec.art_ribbon_enabled, |ui| {
                                    let body_opts: Vec<(UiArtRibbonBodyMode, &str)> =
                                        UiArtRibbonBodyMode::ALL
                                            .iter()
                                            .map(|&m| (m, m.label()))
                                            .collect();
                                    setting_row(ui, "Body Mode", |ui| {
                                        let w = ui.available_width().max(100.0);
                                        if sharp_dropdown_tipped(
                                            ui,
                                            "brush_ribbon_body_dd",
                                            &mut dlg.spec.art_ribbon_body_mode,
                                            &body_opts,
                                            w,
                                            "Stretch or tile the middle body while keeping Head & Tail unstretched",
                                        ) {
                                            changed = true;
                                        }
                                    });
                                    setting_row(ui, "Head / Tail", |ui| {
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 6.0;
                                                let sw =
                                                    ((ui.available_width() - 6.0) * 0.5).max(60.0);
                                                let mut hv = dlg.spec.art_ribbon_head_pct as f32;
                                                let max_h = dlg
                                                    .spec
                                                    .art_ribbon_tail_pct
                                                    .saturating_sub(5)
                                                    .max(5)
                                                    as f32;
                                                if sharp_scrubber(
                                                    ui,
                                                    "H:",
                                                    &mut hv,
                                                    0.0..=max_h,
                                                    "%",
                                                    sw,
                                                ) {
                                                    dlg.spec.art_ribbon_head_pct =
                                                        hv.round() as u8;
                                                    changed = true;
                                                }
                                                let mut tv = dlg.spec.art_ribbon_tail_pct as f32;
                                                let min_t = dlg
                                                    .spec
                                                    .art_ribbon_head_pct
                                                    .saturating_add(5)
                                                    .min(95)
                                                    as f32;
                                                if sharp_scrubber(
                                                    ui,
                                                    "T:",
                                                    &mut tv,
                                                    min_t..=100.0,
                                                    "%",
                                                    sw,
                                                ) {
                                                    dlg.spec.art_ribbon_tail_pct =
                                                        tv.round() as u8;
                                                    changed = true;
                                                }
                                            },
                                        );
                                    });
                                    setting_row(ui, "Options", |ui| {
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.spacing_mut().item_spacing.x = 12.0;
                                                if sharp_checkbox(
                                                    ui,
                                                    &mut dlg.spec.art_ribbon_flip_y,
                                                    "Flip Y",
                                                )
                                                .on_hover_text(
                                                    "Flip ribbon artwork vertically across the path",
                                                )
                                                .changed()
                                                {
                                                    changed = true;
                                                }
                                                if sharp_checkbox(
                                                    ui,
                                                    &mut dlg.spec.art_ribbon_tint_fg,
                                                    "Tint FG",
                                                )
                                                .on_hover_text(
                                                    "Recolor ribbon artwork with the active Foreground color",
                                                )
                                                .changed()
                                                {
                                                    changed = true;
                                                }
                                            },
                                        );
                                    });
                                });
                            }
                            BrushStyleModule::Smoothing => {
                                let sm_opts: Vec<(UiBrushSmoothing, &str)> = UiBrushSmoothing::ALL
                                    .iter()
                                    .map(|&m| (m, m.label()))
                                    .collect();
                                setting_row(ui, "Mode", |ui| {
                                    let w = ui.available_width().max(100.0);
                                    if sharp_dropdown_tipped(
                                        ui,
                                        "brush_smooth_dd",
                                        &mut dlg.spec.smoothing_mode,
                                        &sm_opts,
                                        w,
                                        "Stroke stabilizer mode",
                                    ) {
                                        changed = true;
                                    }
                                });
                                setting_row(ui, s.brush_smoothing, |ui| {
                                    let mut v = dlg.spec.smoothing_pct as f32;
                                    let w = ui.available_width().max(80.0);
                                    if sharp_scrubber(ui, "", &mut v, 0.0..=100.0, "%", w) {
                                        dlg.spec.smoothing_pct = v.round() as u8;
                                        changed = true;
                                    }
                                });
                                setting_row(ui, "Mode", |ui| {
                                    if sharp_checkbox(ui, &mut dlg.spec.eraser_mode, "Eraser Mode")
                                        .on_hover_text("Paint transparency using this brush tip")
                                        .changed()
                                    {
                                        changed = true;
                                    }
                                });
                            }
                        }

                        if changed {
                            dlg.dirty = true;
                            dlg.preview_dirty = true;
                        }

                        ui.add_space(4.0);
                        ui.separator();
                        ui.add_space(4.0);

                        let is_builtin = matches!(dlg.source_preset, BrushPresetRef::BuiltIn(_));
                        setting_row(ui, "Preset", |ui| {
                            let w = ui.available_width().max(80.0);
                            sharp_text_input(
                                ui,
                                &mut dlg.save_as_name,
                                "Preset name...",
                                Vec2::new(w, 24.0),
                            )
                            .on_hover_text("Name for saving as a custom brush preset");
                        });

                        let btn_w = ((ui.available_width() - 6.0) * 0.5).max(80.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if sharp_button(
                                ui,
                                "Save As",
                                Some(PainterIcon::Save),
                                ButtonVariant::Secondary,
                                Vec2::new(btn_w, 24.0),
                            )
                            .on_hover_text("Save as a new custom brush preset")
                            .clicked()
                            {
                                let trimmed = dlg.save_as_name.trim();
                                let name = if trimmed.is_empty() {
                                    format!("Brush {}", custom_presets.len() + 1)
                                } else {
                                    trimmed.to_owned()
                                };
                                custom_presets.push(UserBrushPreset {
                                    name,
                                    spec: dlg.spec.clone(),
                                });
                                dlg.source_preset =
                                    BrushPresetRef::Custom(custom_presets.len() - 1);
                                dlg.dirty = false;
                                out.presets_changed = true;
                            }

                            let can_update =
                                matches!(dlg.source_preset, BrushPresetRef::Custom(_));
                            ui.add_enabled_ui(can_update, |ui| {
                                let tip = if is_builtin {
                                    "Built-in presets are read-only — use Save As"
                                } else {
                                    "Overwrite this custom brush preset"
                                };
                                if sharp_button(
                                    ui,
                                    "Update",
                                    Some(if is_builtin {
                                        PainterIcon::Lock
                                    } else {
                                        PainterIcon::Check
                                    }),
                                    ButtonVariant::Secondary,
                                    Vec2::new(btn_w, 24.0),
                                )
                                .on_hover_text(tip)
                                .clicked()
                                    && let BrushPresetRef::Custom(idx) = dlg.source_preset
                                    && let Some(preset) = custom_presets.get_mut(idx)
                                {
                                    preset.spec = dlg.spec.clone();
                                    dlg.dirty = false;
                                    out.presets_changed = true;
                                }
                            });
                        });
                    });
                },
            );
        });
    });

    if modal_out.ok {
        out.applied = true;
    } else if modal_out.cancel {
        out.cancelled = true;
    }
    out
}

/// Tier 2 state for the Master–Detail `Manage Brush Presets` modal dialog (Pattern D).
pub struct BrushManagerDialogState {
    pub dialog: SharpDialogState,
    pub search_query: String,
    pub selected: BrushPresetRef,
    pub renaming: bool,
    pub rename_buf: String,
    pub preview_dirty: bool,
}

impl BrushManagerDialogState {
    pub fn open(active: BrushPresetRef) -> Self {
        let mut dialog = SharpDialogState::new(Vec2::new(560.0, 424.0), Vec2::new(500.0, 360.0));
        dialog.request_auto_fit();
        let selected = match active {
            BrushPresetRef::Detached => BrushPresetRef::BuiltIn(0),
            other => other,
        };
        Self {
            dialog,
            search_query: String::new(),
            selected,
            renaming: false,
            rename_buf: String::new(),
            preview_dirty: true,
        }
    }
}

#[derive(Debug, Default, Clone, Copy)]
pub struct BrushManagerOutcome {
    pub closed: bool,
    pub use_preset: Option<BrushPresetRef>,
    pub edit_custom: Option<usize>,
    pub presets_changed: bool,
}

/// Tier 2 Master–Detail `Manage Brush Presets` modal dialog (Pattern D).
pub fn show_brush_manager_dialog(
    ctx: &egui::Context,
    mgr: &mut BrushManagerDialogState,
    builtins: &[BrushPresetEntry],
    custom_presets: &mut Vec<UserBrushPreset>,
    active_spec: &UiBrushSpec,
    preview_tex: Option<TextureId>,
    s: &Strings,
) -> BrushManagerOutcome {
    let mut out = BrushManagerOutcome::default();
    let spec = SharpDialogSpec {
        id: "painter_brush_manager_dialog",
        title: "Brush Presets",
        ok_label: "Close",
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: true,
    };

    if let BrushPresetRef::Custom(idx) = mgr.selected
        && idx >= custom_presets.len()
    {
        mgr.selected = if custom_presets.is_empty() {
            BrushPresetRef::BuiltIn(0)
        } else {
            BrushPresetRef::Custom(custom_presets.len() - 1)
        };
        mgr.renaming = false;
        mgr.preview_dirty = true;
    }

    let modal_out = sharp_modal_dialog(ctx, &mut mgr.dialog, &spec, None, |ui| {
        let p = sharp_palette(ui.ctx());
        let total_w = ui.available_width();
        let gutter = 10.0;
        let detail_w = 200.0_f32;
        let master_w = (total_w - detail_w - gutter).max(200.0);

        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gutter;

            // Left Column (Master): Search + Save Current + Clean List
            ui.allocate_ui_with_layout(
                Vec2::new(master_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let search_w = (ui.available_width() - 28.0).max(80.0);
                        sharp_text_input(
                            ui,
                            &mut mgr.search_query,
                            "Search...",
                            Vec2::new(search_w, 24.0),
                        );
                        if sharp_icon_button(
                            ui,
                            PainterIcon::Plus,
                            Vec2::new(24.0, 24.0),
                            false,
                            "Save active brush as a new custom preset",
                        )
                        .clicked()
                        {
                            let name = format!("Brush {}", custom_presets.len() + 1);
                            custom_presets.push(UserBrushPreset {
                                name,
                                spec: active_spec.clone(),
                            });
                            mgr.selected = BrushPresetRef::Custom(custom_presets.len() - 1);
                            mgr.renaming = false;
                            mgr.preview_dirty = true;
                            out.presets_changed = true;
                        }
                    });

                    let q = mgr.search_query.trim().to_lowercase();
                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0, p.border))
                        .inner_margin(egui::Margin::same(4))
                        .corner_radius(CornerRadius::ZERO)
                        .show(ui, |ui| {
                            let list_w = ui.available_width();
                            egui::ScrollArea::vertical()
                                .id_salt("brush_mgr_master_list")
                                .max_height(282.0)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing = Vec2::new(4.0, 2.0);
                                    let row_w = ui.available_width().min(list_w);
                                    ui.label(
                                        egui::RichText::new("Painting")
                                            .small()
                                            .color(p.text_secondary),
                                    );
                                    for (idx, b) in builtins.iter().enumerate() {
                                        if b.category != "Painting" {
                                            continue;
                                        }
                                        if !q.is_empty() && !b.name.to_lowercase().contains(&q) {
                                            continue;
                                        }
                                        let sel = mgr.selected == BrushPresetRef::BuiltIn(idx);
                                        if render_brush_list_row(
                                            ui, &b.spec, &b.name, sel, true, row_w,
                                        ) {
                                            mgr.selected = BrushPresetRef::BuiltIn(idx);
                                            mgr.renaming = false;
                                            mgr.preview_dirty = true;
                                        }
                                    }
                                    ui.add_space(4.0);
                                    ui.separator();
                                    ui.add_space(2.0);
                                    ui.label(
                                        egui::RichText::new("Effects & Gradient")
                                            .small()
                                            .color(p.text_secondary),
                                    );
                                    for (idx, b) in builtins.iter().enumerate() {
                                        if b.category == "Painting" {
                                            continue;
                                        }
                                        if !q.is_empty() && !b.name.to_lowercase().contains(&q) {
                                            continue;
                                        }
                                        let sel = mgr.selected == BrushPresetRef::BuiltIn(idx);
                                        if render_brush_list_row(
                                            ui, &b.spec, &b.name, sel, true, row_w,
                                        ) {
                                            mgr.selected = BrushPresetRef::BuiltIn(idx);
                                            mgr.renaming = false;
                                            mgr.preview_dirty = true;
                                        }
                                    }
                                    if !custom_presets.is_empty() {
                                        ui.add_space(4.0);
                                        ui.separator();
                                        ui.add_space(2.0);
                                        ui.label(
                                            egui::RichText::new("Custom")
                                                .small()
                                                .color(p.text_secondary),
                                        );
                                        for (idx, c) in custom_presets.iter().enumerate() {
                                            if !q.is_empty() && !c.name.to_lowercase().contains(&q)
                                            {
                                                continue;
                                            }
                                            let sel = mgr.selected == BrushPresetRef::Custom(idx);
                                            if render_brush_list_row(
                                                ui, &c.spec, &c.name, sel, false, row_w,
                                            ) {
                                                mgr.selected = BrushPresetRef::Custom(idx);
                                                mgr.renaming = false;
                                                mgr.preview_dirty = true;
                                            }
                                        }
                                    }
                                });
                        });
                },
            );

            // Right Column (Detail): Live Stroke Preview + Uniform Actions
            ui.allocate_ui_with_layout(
                Vec2::new(detail_w, 0.0),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    sharp_section_frame(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        let inner_w = ui.available_width();
                        let (sel_name, sel_spec, is_builtin) = match mgr.selected {
                            BrushPresetRef::BuiltIn(idx) => builtins
                                .get(idx)
                                .map(|b| (b.name.clone(), b.spec.clone(), true))
                                .unwrap_or_else(|| (String::new(), UiBrushSpec::default(), true)),
                            BrushPresetRef::Custom(idx) => custom_presets
                                .get(idx)
                                .map(|c| (c.name.clone(), c.spec.clone(), false))
                                .unwrap_or_else(|| (String::new(), UiBrushSpec::default(), false)),
                            BrushPresetRef::Detached => {
                                (String::new(), UiBrushSpec::default(), true)
                            }
                        };

                        paint_preview_box(ui, inner_w, 52.0, preview_tex);

                        if mgr.renaming
                            && let BrushPresetRef::Custom(idx) = mgr.selected
                        {
                            let mut commit = false;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let inp_w = (inner_w - 28.0).max(60.0);
                                let te = sharp_text_input(
                                    ui,
                                    &mut mgr.rename_buf,
                                    "Name...",
                                    Vec2::new(inp_w, 24.0),
                                );
                                if te.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    commit = true;
                                }
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Check,
                                    Vec2::new(24.0, 24.0),
                                    false,
                                    "Confirm Rename",
                                )
                                .clicked()
                                {
                                    commit = true;
                                }
                            });
                            if commit {
                                let trimmed = mgr.rename_buf.trim();
                                if !trimmed.is_empty()
                                    && let Some(c) = custom_presets.get_mut(idx)
                                {
                                    c.name = trimmed.to_owned();
                                    out.presets_changed = true;
                                }
                                mgr.renaming = false;
                            }
                        } else {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                if is_builtin {
                                    let (lk, lk_resp) =
                                        ui.allocate_exact_size(Vec2::splat(13.0), Sense::hover());
                                    paint_svg_icon(
                                        ui.painter(),
                                        lk,
                                        PainterIcon::Lock,
                                        p.text_secondary,
                                    );
                                    lk_resp.on_hover_text("Built-in preset (Read-only)");
                                }
                                ui.label(
                                    egui::RichText::new(&sel_name)
                                        .strong()
                                        .color(p.text_primary),
                                );
                            });
                        }

                        ui.label(
                            egui::RichText::new(format!(
                                "{} px · {}",
                                sel_spec.size,
                                if sel_spec.custom_tip.is_some() {
                                    "Image Tip"
                                } else {
                                    sel_spec.tip_shape.label()
                                }
                            ))
                            .small()
                            .color(p.text_secondary),
                        );
                        ui.separator();

                        if sharp_button(
                            ui,
                            "Use",
                            Some(PainterIcon::Check),
                            ButtonVariant::Primary,
                            Vec2::new(inner_w, 24.0),
                        )
                        .on_hover_text("Apply this preset to Brush Tool")
                        .clicked()
                        {
                            out.use_preset = Some(mgr.selected);
                        }

                        if sharp_button(
                            ui,
                            "Duplicate",
                            Some(PainterIcon::Plus),
                            ButtonVariant::Secondary,
                            Vec2::new(inner_w, 24.0),
                        )
                        .on_hover_text("Create an editable custom copy")
                        .clicked()
                        {
                            custom_presets.push(UserBrushPreset {
                                name: format!("{sel_name} Copy"),
                                spec: sel_spec.clone(),
                            });
                            mgr.selected = BrushPresetRef::Custom(custom_presets.len() - 1);
                            mgr.renaming = false;
                            mgr.preview_dirty = true;
                            out.presets_changed = true;
                        }

                        if let BrushPresetRef::Custom(idx) = mgr.selected {
                            if sharp_button(
                                ui,
                                "Edit",
                                Some(PainterIcon::Sliders),
                                ButtonVariant::Secondary,
                                Vec2::new(inner_w, 24.0),
                            )
                            .on_hover_text("Open in Brush Style Editor")
                            .clicked()
                            {
                                out.use_preset = Some(BrushPresetRef::Custom(idx));
                                out.edit_custom = Some(idx);
                            }

                            if sharp_button(
                                ui,
                                "Rename",
                                None,
                                ButtonVariant::Secondary,
                                Vec2::new(inner_w, 24.0),
                            )
                            .on_hover_text("Rename this custom preset")
                            .clicked()
                            {
                                mgr.renaming = true;
                                mgr.rename_buf = sel_name.clone();
                            }

                            let half_w = ((inner_w - 4.0) * 0.5).max(40.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.add_enabled_ui(idx > 0, |ui| {
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::ChevronUp,
                                        Vec2::new(half_w, 24.0),
                                        false,
                                        "Move Up",
                                    )
                                    .clicked()
                                    {
                                        custom_presets.swap(idx, idx - 1);
                                        mgr.selected = BrushPresetRef::Custom(idx - 1);
                                        out.presets_changed = true;
                                    }
                                });
                                ui.add_enabled_ui(idx + 1 < custom_presets.len(), |ui| {
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::ChevronDown,
                                        Vec2::new(half_w, 24.0),
                                        false,
                                        "Move Down",
                                    )
                                    .clicked()
                                    {
                                        custom_presets.swap(idx, idx + 1);
                                        mgr.selected = BrushPresetRef::Custom(idx + 1);
                                        out.presets_changed = true;
                                    }
                                });
                            });

                            if sharp_button(
                                ui,
                                "Delete",
                                Some(PainterIcon::Trash),
                                ButtonVariant::Danger,
                                Vec2::new(inner_w, 24.0),
                            )
                            .on_hover_text("Delete this custom preset")
                            .clicked()
                            {
                                custom_presets.remove(idx);
                                mgr.renaming = false;
                                mgr.preview_dirty = true;
                                out.presets_changed = true;
                            }
                        }
                    });
                },
            );
        });
    });

    if modal_out.ok || modal_out.cancel {
        out.closed = true;
    }
    out
}
