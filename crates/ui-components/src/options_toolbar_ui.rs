//! Pure Tier 2 Options Toolbar widgets (`0% painter-core`, `0% fw-*`).
//!
//! Covers discrete canvas sampling, measurement, flood-fill, viewport navigation,
//! selection tools (`Marquee` / `Lasso` / `MagicWand`), and brush scalar + symmetry controls.

use std::ops::RangeInclusive;

use egui::{Ui, Vec2};

use crate::button::{ButtonVariant, sharp_button, sharp_icon_button};
use crate::chrome::{
    VectorSwatchOutcome, sharp_dropdown_tipped, sharp_menu_item, sharp_popup_frame, sharp_scrubber,
    toolbar_divider, vector_style_swatch_popup,
};
use crate::dialog::sharp_checkbox;
use crate::fonts::{FontFamilyOption, embedded_font_family_options};
use crate::gradient_ui::{
    GradientPresetEntry, GradientPresetRef, UiGradientStop, UserGradientPreset,
    gradient_preset_dropdown,
};
use crate::i18n::Strings;
use crate::icons::PainterIcon;
use crate::intent::{
    UiBlurMode, UiCloneMode, UiEditPathSubMode, UiLassoMode, UiMagicWandMode, UiShapeKind,
    UiTransformMode,
};
use crate::theme::{ICON_BTN_SIZE, sharp_palette};
use crate::tool_rail::ui_shape_kind_label;

/// Display units for the Measure / Ruler tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum MeasureUnitUi {
    #[default]
    Px,
    Mm,
    In,
}

impl MeasureUnitUi {
    /// Short unit suffix for toolbar and canvas badge readouts.
    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Px => "px",
            Self::Mm => "mm",
            Self::In => "in",
        }
    }

    /// Multiplicative conversion factor from document pixels to this unit.
    pub fn scale_from_px(self, dpi: f32) -> f32 {
        match self {
            Self::Px => 1.0,
            Self::In => 1.0 / dpi.max(1.0),
            Self::Mm => 25.4 / dpi.max(1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MeasureMetrics {
    pub dist: f32,
    pub dx: f32,
    pub dy: f32,
    pub angle_deg: f32,
    pub unit_str: &'static str,
}

/// Compute screen/document measurement readout for distance, delta X/Y, and angle.
pub fn compute_measure_metrics(
    start: [f32; 2],
    end: [f32; 2],
    dpi: f32,
    unit: MeasureUnitUi,
) -> MeasureMetrics {
    let dx_px = end[0] - start[0];
    let dy_px = end[1] - start[1];
    let dist_px = dx_px.hypot(dy_px);
    let mut angle_deg = if dist_px <= 1e-4 {
        0.0
    } else {
        (-dy_px).atan2(dx_px).to_degrees()
    };
    if angle_deg.abs() < 0.05 {
        angle_deg = 0.0;
    }
    let scale = unit.scale_from_px(dpi);
    let clean_zero = |v: f32| if v.abs() < 0.05 { 0.0 } else { v };
    MeasureMetrics {
        dist: dist_px * scale,
        dx: clean_zero(dx_px * scale),
        dy: clean_zero(dy_px * scale),
        angle_deg,
        unit_str: unit.suffix(),
    }
}

/// Pure options bar for `ToolId::Eyedropper` (`sample_radius`, `sample_all_layers`).
pub fn render_eyedropper_options_bar(
    ui: &mut Ui,
    sample_radius: &mut u32,
    sample_all_layers: &mut bool,
    s: &Strings,
) -> bool {
    let sample_opts = [(0u32, "Point (1x1)"), (1u32, "3x3 Avg"), (2u32, "5x5 Avg")];
    let mut changed = sharp_dropdown_tipped(
        ui,
        "eyedropper_sample_dd",
        sample_radius,
        &sample_opts,
        96.0,
        "Eyedropper sample area size",
    );
    toolbar_divider(ui);
    changed |= sharp_checkbox(ui, sample_all_layers, s.eyedropper_all_layers)
        .on_hover_text("Sample composite color across all visible layers")
        .changed();
    changed
}

/// Pure options bar for Measure / Ruler sub-mode. Returns `true` when "Clear measurement" is clicked.
pub fn render_measure_options_bar(
    ui: &mut Ui,
    unit: &mut MeasureUnitUi,
    endpoints: Option<([f32; 2], [f32; 2])>,
    dpi: f32,
    s: &Strings,
) -> bool {
    let p = sharp_palette(ui.ctx());
    let unit_opts = [
        (MeasureUnitUi::Px, "px"),
        (MeasureUnitUi::Mm, "mm"),
        (MeasureUnitUi::In, "in"),
    ];
    let unit_tip = format!("{} ({})", s.tool_measure, s.new_doc_unit);
    sharp_dropdown_tipped(ui, "measure_unit_dd", unit, &unit_opts, 64.0, &unit_tip);
    toolbar_divider(ui);
    if let Some((a, b)) = endpoints {
        let m = compute_measure_metrics(a, b, dpi, *unit);
        let readout = format!(
            "D: {:.1} {}  Δx: {:.1}  Δy: {:.1}  ∠: {:.1}°",
            m.dist, m.unit_str, m.dx, m.dy, m.angle_deg
        );
        ui.label(
            egui::RichText::new(readout)
                .monospace()
                .color(p.text_primary),
        );
        ui.add_space(4.0);
        sharp_icon_button(
            ui,
            PainterIcon::Close,
            Vec2::new(24.0, 22.0),
            false,
            "Clear measurement",
        )
        .clicked()
    } else {
        ui.label(egui::RichText::new("D: —").monospace().color(p.text_muted))
            .on_hover_text("Drag on canvas to measure distance and angle");
        false
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FillToolUiParams {
    pub tolerance: u8,
    pub grow_px: u32,
    pub contiguous: bool,
    pub sample_all_layers: bool,
    pub use_bg_color: bool,
}

/// Pure options bar for `ToolId::Fill` (`tolerance`, `grow_px`, `contiguous`, `sample_all_layers`, `use_bg_color`).
pub fn render_fill_options_bar(ui: &mut Ui, params: &mut FillToolUiParams, s: &Strings) -> bool {
    let mut changed = false;
    let mut tol = params.tolerance as f32;
    if sharp_scrubber(ui, s.fill_tolerance, &mut tol, 0.0..=255.0, "", 104.0) {
        params.tolerance = tol.round().clamp(0.0, 255.0) as u8;
        changed = true;
    }
    let mut grow = params.grow_px as f32;
    if sharp_scrubber(ui, s.fill_grow_px, &mut grow, 0.0..=8.0, " px", 88.0) {
        params.grow_px = grow.round().clamp(0.0, 8.0) as u32;
        changed = true;
    }
    toolbar_divider(ui);
    changed |= sharp_checkbox(ui, &mut params.contiguous, s.sel_contiguous)
        .on_hover_text("Fill only adjacent connected pixels")
        .changed();
    ui.add_space(4.0);
    changed |= sharp_checkbox(ui, &mut params.sample_all_layers, s.sel_sample_all_layers)
        .on_hover_text("Detect fill boundaries across all visible layers")
        .changed();
    toolbar_divider(ui);
    let src_opts = [(false, s.fill_fg), (true, s.fill_bg)];
    changed |= sharp_dropdown_tipped(
        ui,
        "fill_src_dd",
        &mut params.use_bg_color,
        &src_opts,
        84.0,
        "Fill color source (Foreground or Background)",
    );
    changed
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct NavOptionsOutcome {
    pub set_zooms_out: Option<bool>,
    pub set_scrubby: Option<bool>,
    pub zoom_actual: bool,
    pub zoom_fit: bool,
    pub zoom_fill: bool,
    pub set_angle_deg: Option<f64>,
}

fn render_zoom_fit_fill_strip(ui: &mut Ui, out: &mut NavOptionsOutcome, s: &Strings) {
    if sharp_icon_button(
        ui,
        PainterIcon::ActualSize,
        ICON_BTN_SIZE,
        false,
        "100% — Actual Pixels (Ctrl+1)",
    )
    .clicked()
    {
        out.zoom_actual = true;
    }
    if sharp_icon_button(
        ui,
        PainterIcon::FitView,
        ICON_BTN_SIZE,
        false,
        &format!("{} (Ctrl+0)", s.fit_canvas),
    )
    .clicked()
    {
        out.zoom_fit = true;
    }
    if sharp_icon_button(
        ui,
        PainterIcon::FillScreen,
        ICON_BTN_SIZE,
        false,
        s.fill_canvas,
    )
    .clicked()
    {
        out.zoom_fill = true;
    }
}

/// Pure options bar for `ToolId::Zoom`.
pub fn render_zoom_options_bar(
    ui: &mut Ui,
    zooms_out: bool,
    scrubby: bool,
    s: &Strings,
) -> NavOptionsOutcome {
    let mut out = NavOptionsOutcome::default();
    if sharp_icon_button(
        ui,
        PainterIcon::ZoomIn,
        Vec2::new(24.0, 22.0),
        !zooms_out,
        s.zoom_in,
    )
    .clicked()
    {
        out.set_zooms_out = Some(false);
    }
    if sharp_icon_button(
        ui,
        PainterIcon::ZoomOut,
        Vec2::new(24.0, 22.0),
        zooms_out,
        s.zoom_out,
    )
    .clicked()
    {
        out.set_zooms_out = Some(true);
    }
    toolbar_divider(ui);
    let mut scrub = scrubby;
    if sharp_checkbox(ui, &mut scrub, s.scrubby_zoom)
        .on_hover_text("Drag left/right on canvas to zoom smoothly")
        .changed()
    {
        out.set_scrubby = Some(scrub);
    }
    toolbar_divider(ui);
    render_zoom_fit_fill_strip(ui, &mut out, s);
    out
}

/// Pure options bar for `ToolId::Hand`.
pub fn render_hand_options_bar(ui: &mut Ui, s: &Strings) -> NavOptionsOutcome {
    let mut out = NavOptionsOutcome::default();
    render_zoom_fit_fill_strip(ui, &mut out, s);
    out
}

/// Pure options bar for `ToolId::RotateView`.
pub fn render_rotate_view_options_bar(
    ui: &mut Ui,
    cur_angle_deg: f64,
    s: &Strings,
) -> NavOptionsOutcome {
    let mut out = NavOptionsOutcome::default();
    let mut ang = cur_angle_deg as f32;
    if sharp_scrubber(ui, s.rotation_angle, &mut ang, -180.0..=180.0, "°", 112.0) {
        out.set_angle_deg = Some(ang as f64);
    }
    toolbar_divider(ui);
    if sharp_icon_button(
        ui,
        PainterIcon::RotateView,
        ICON_BTN_SIZE,
        false,
        s.reset_rotation,
    )
    .clicked()
    {
        out.set_angle_deg = Some(0.0);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSelectionToolKind {
    MarqueeRect,
    Lasso,
    MagicWand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSelectionOp {
    Replace,
    Add,
    Subtract,
    Intersect,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectionOptionsUiState {
    pub marquee_ellipse_mode: bool,
    pub lasso_mode: UiLassoMode,
    pub magnetic_width_px: i32,
    pub magic_wand_mode: UiMagicWandMode,
    pub selection_op: UiSelectionOp,
    pub wand_tolerance: u8,
    pub wand_contiguous: bool,
    pub wand_sample_all_layers: bool,
    pub anti_alias: bool,
    pub feather_px: f32,
    pub quick_select_radius: f32,
    pub quick_select_tolerance: f32,
    pub quick_select_edge_sensitivity: f32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SelectionToolbarOutcome {
    pub lasso_mode_changed: bool,
    pub magic_wand_mode_changed: bool,
    pub wand_contiguous_changed: bool,
    pub selection_op_changed: Option<UiSelectionOp>,
    pub wand_tolerance_changed: Option<u8>,
    pub deselect: bool,
}

/// Pure options bar for `MarqueeRect`, `Lasso`, and `MagicWand`.
pub fn render_selection_options_bar(
    ui: &mut Ui,
    kind: UiSelectionToolKind,
    state: &mut SelectionOptionsUiState,
    s: &Strings,
) -> SelectionToolbarOutcome {
    let mut out = SelectionToolbarOutcome::default();
    match kind {
        UiSelectionToolKind::MarqueeRect => {
            let opts = [(false, s.tool_marquee_rect), (true, s.tool_marquee_ellipse)];
            sharp_dropdown_tipped(
                ui,
                "marquee_mode_dd",
                &mut state.marquee_ellipse_mode,
                &opts,
                132.0,
                "Switch between Rectangular and Elliptical Marquee",
            );
            toolbar_divider(ui);
        }
        UiSelectionToolKind::Lasso => {
            let prev = state.lasso_mode;
            let opts = [
                (UiLassoMode::Freehand, s.tool_lasso),
                (UiLassoMode::Polygonal, s.tool_lasso_poly),
                (UiLassoMode::Magnetic, s.tool_lasso_magnetic),
                (UiLassoMode::Bezier, s.tool_lasso_bezier),
            ];
            sharp_dropdown_tipped(
                ui,
                "lasso_mode_dd",
                &mut state.lasso_mode,
                &opts,
                136.0,
                "Switch Lasso mode (Shift+L to cycle)",
            );
            if state.lasso_mode != prev {
                out.lasso_mode_changed = true;
            }
            if state.lasso_mode == UiLassoMode::Magnetic {
                toolbar_divider(ui);
                let mut w_f = state.magnetic_width_px as f32;
                if sharp_scrubber(ui, s.opt_width_px, &mut w_f, 4.0..=32.0, " px", 92.0) {
                    state.magnetic_width_px = w_f.round().clamp(4.0, 32.0) as i32;
                }
            }
            toolbar_divider(ui);
        }
        UiSelectionToolKind::MagicWand => {
            let prev = state.magic_wand_mode;
            let opts = [
                (UiMagicWandMode::MagicWand, s.tool_magic_wand),
                (UiMagicWandMode::SimilarColor, s.tool_similar_color),
                (UiMagicWandMode::QuickSelection, s.tool_quick_selection),
            ];
            sharp_dropdown_tipped(
                ui,
                "wand_mode_dd",
                &mut state.magic_wand_mode,
                &opts,
                148.0,
                "Switch Wand / Similar Color / Quick Selection (Shift+W to cycle)",
            );
            if state.magic_wand_mode != prev {
                out.magic_wand_mode_changed = true;
            }
            toolbar_divider(ui);
        }
    }

    let op_opts = [
        (UiSelectionOp::Replace, s.sel_op_replace),
        (UiSelectionOp::Add, s.sel_op_add),
        (UiSelectionOp::Subtract, s.sel_op_sub),
        (UiSelectionOp::Intersect, s.sel_op_intersect),
    ];
    if sharp_dropdown_tipped(
        ui,
        "sel_op_dd",
        &mut state.selection_op,
        &op_opts,
        92.0,
        "Selection combination mode (Shift = Add, Alt = Subtract, Shift+Alt = Intersect)",
    ) {
        out.selection_op_changed = Some(state.selection_op);
    }

    toolbar_divider(ui);
    if kind == UiSelectionToolKind::MagicWand {
        if state.magic_wand_mode == UiMagicWandMode::QuickSelection {
            sharp_scrubber(
                ui,
                s.opt_size,
                &mut state.quick_select_radius,
                4.0..=200.0,
                " px",
                96.0,
            );
            toolbar_divider(ui);
            sharp_scrubber(
                ui,
                s.sel_tolerance,
                &mut state.quick_select_tolerance,
                1.0..=100.0,
                "",
                96.0,
            );
            toolbar_divider(ui);
            let mut edge_pct = state.quick_select_edge_sensitivity * 100.0;
            if sharp_scrubber(
                ui,
                s.opt_edge_sensitivity,
                &mut edge_pct,
                0.0..=100.0,
                "%",
                92.0,
            ) {
                state.quick_select_edge_sensitivity = (edge_pct / 100.0).clamp(0.0, 1.0);
            }
            toolbar_divider(ui);
            sharp_checkbox(
                ui,
                &mut state.wand_sample_all_layers,
                s.sel_sample_all_layers,
            )
            .on_hover_text("Sample colors across all visible layers");
        } else {
            let mut tol = state.wand_tolerance as f32;
            if sharp_scrubber(ui, s.sel_tolerance, &mut tol, 0.0..=255.0, "", 104.0) {
                let next_tol = tol.round().clamp(0.0, 255.0) as u8;
                state.wand_tolerance = next_tol;
                out.wand_tolerance_changed = Some(next_tol);
            }
            toolbar_divider(ui);
            if sharp_checkbox(ui, &mut state.wand_contiguous, s.sel_contiguous)
                .on_hover_text("Select only adjacent connected pixels")
                .changed()
            {
                out.wand_contiguous_changed = true;
            }
            ui.add_space(4.0);
            sharp_checkbox(
                ui,
                &mut state.wand_sample_all_layers,
                s.sel_sample_all_layers,
            )
            .on_hover_text("Sample colors across all visible layers");
            ui.add_space(4.0);
            sharp_checkbox(ui, &mut state.anti_alias, s.sel_anti_alias)
                .on_hover_text("Smooth jagged diagonal and curved selection edges");
        }
    } else {
        sharp_checkbox(ui, &mut state.anti_alias, s.sel_anti_alias)
            .on_hover_text("Smooth jagged diagonal and curved selection edges");
        toolbar_divider(ui);
        sharp_scrubber(
            ui,
            s.sel_feather_px,
            &mut state.feather_px,
            0.0..=64.0,
            " px",
            104.0,
        );
    }

    toolbar_divider(ui);
    if sharp_button(
        ui,
        s.sel_deselect,
        Some(PainterIcon::CancelCircle),
        ButtonVariant::Secondary,
        Vec2::new(82.0, 22.0),
    )
    .on_hover_text("Clear active selection (Ctrl+D)")
    .clicked()
    {
        out.deselect = true;
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiSymmetryMode {
    Off,
    Vertical,
    Horizontal,
    DualAxis,
    Radial,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BrushScalarsUiProps {
    pub eraser_active: bool,
    pub brush_size: u16,
    pub hardness: u8,
    pub opacity: u8,
    pub flow: u8,
    pub smoothing_pct: u8,
    pub symmetry_mode: UiSymmetryMode,
    pub radial_segments: u8,
    pub has_active_doc: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BrushScalarsOutcome {
    pub toggle_eraser: bool,
    pub size_changed: Option<u16>,
    pub hardness_changed: Option<u8>,
    pub opacity_changed: Option<u8>,
    pub flow_changed: Option<u8>,
    pub smoothing_changed: Option<u8>,
    pub symmetry_mode_changed: Option<UiSymmetryMode>,
    pub radial_segments_changed: Option<u8>,
    pub reset_symmetry_axis: bool,
}

/// Pure scalar + symmetry controls for `ToolId::Brush` / `ToolId::Eraser`.
pub fn render_brush_scalars_and_symmetry_bar(
    ui: &mut Ui,
    props: BrushScalarsUiProps,
    s: &Strings,
) -> BrushScalarsOutcome {
    let mut out = BrushScalarsOutcome::default();
    if sharp_icon_button(
        ui,
        PainterIcon::Eraser,
        Vec2::new(24.0, 22.0),
        props.eraser_active,
        s.brush_eraser_mode_tip,
    )
    .clicked()
    {
        out.toggle_eraser = true;
    }
    toolbar_divider(ui);

    let mut size = props.brush_size as f32;
    if sharp_scrubber(ui, s.opt_size, &mut size, 1.0..=500.0, " px", 86.0) {
        out.size_changed = Some(size.round() as u16);
    }
    let mut hardness = props.hardness as f32;
    if sharp_scrubber(ui, s.opt_hardness, &mut hardness, 0.0..=100.0, "%", 96.0) {
        out.hardness_changed = Some(hardness.round() as u8);
    }
    let mut opacity = props.opacity as f32;
    if sharp_scrubber(ui, s.opt_opacity, &mut opacity, 0.0..=100.0, "%", 92.0) {
        out.opacity_changed = Some(opacity.round() as u8);
    }
    let mut flow = props.flow as f32;
    if sharp_scrubber(ui, s.opt_flow, &mut flow, 0.0..=100.0, "%", 82.0) {
        out.flow_changed = Some(flow.round() as u8);
    }
    let mut smooth = props.smoothing_pct as f32;
    if sharp_scrubber(ui, s.brush_smoothing, &mut smooth, 0.0..=100.0, "%", 90.0) {
        out.smoothing_changed = Some(smooth.round() as u8);
    }
    toolbar_divider(ui);

    let sym_opts = [
        (UiSymmetryMode::Off, s.symmetry_off),
        (UiSymmetryMode::Vertical, s.symmetry_vertical),
        (UiSymmetryMode::Horizontal, s.symmetry_horizontal),
        (UiSymmetryMode::DualAxis, s.symmetry_dual),
        (UiSymmetryMode::Radial, s.symmetry_radial),
    ];
    let mut sym_mode = props.symmetry_mode;
    if sharp_dropdown_tipped(
        ui,
        "brush_sym_dd",
        &mut sym_mode,
        &sym_opts,
        88.0,
        s.symmetry_label,
    ) {
        out.symmetry_mode_changed = Some(sym_mode);
    }
    if sym_mode == UiSymmetryMode::Radial {
        let mut segs = props.radial_segments.clamp(2, 16) as f32;
        if sharp_scrubber(ui, "N", &mut segs, 2.0..=16.0, "", 54.0) {
            out.radial_segments_changed = Some(segs.round().clamp(2.0, 16.0) as u8);
        }
    }
    if sym_mode != UiSymmetryMode::Off
        && sharp_icon_button(
            ui,
            PainterIcon::AlignCenterH,
            Vec2::new(24.0, 22.0),
            false,
            "Reset symmetry axis to canvas center",
        )
        .clicked()
        && props.has_active_doc
    {
        out.reset_symmetry_axis = true;
    }
    out
}

// ---------------------------------------------------------------------------
// 1. Crop Options Bar
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiCropAspectMode {
    #[default]
    Free,
    Original,
    Square1x1,
    Ratio4x3,
    Ratio16x9,
}

impl UiCropAspectMode {
    pub const ALL: [Self; 5] = [
        Self::Free,
        Self::Original,
        Self::Square1x1,
        Self::Ratio4x3,
        Self::Ratio16x9,
    ];

    pub fn label(self, s: &Strings) -> &str {
        match self {
            Self::Free => s.crop_free,
            Self::Original => s.crop_original,
            Self::Square1x1 => "1:1",
            Self::Ratio4x3 => "4:3",
            Self::Ratio16x9 => "16:9",
        }
    }

    pub fn ratio(self, doc_w: u32, doc_h: u32) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Original => Some(doc_w.max(1) as f32 / doc_h.max(1) as f32),
            Self::Square1x1 => Some(1.0),
            Self::Ratio4x3 => Some(4.0 / 3.0),
            Self::Ratio16x9 => Some(16.0 / 9.0),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CropOptionsProps {
    pub doc_width: u32,
    pub doc_height: u32,
    pub aspect_mode: UiCropAspectMode,
    pub delete_cropped_pixels: bool,
    /// Optional `[x0, y0, x1, y1]` pixel bounds when a crop rectangle is active.
    pub rect: Option<[u32; 4]>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct CropOptionsOutcome {
    pub aspect_mode_changed: Option<UiCropAspectMode>,
    pub delete_cropped_changed: Option<bool>,
    pub rect_changed: Option<[u32; 4]>,
    pub apply: bool,
    pub cancel: bool,
}

/// Pure options bar for `ToolId::Crop`.
pub fn render_crop_options_bar(
    ui: &mut Ui,
    props: CropOptionsProps,
    s: &Strings,
) -> CropOptionsOutcome {
    let mut out = CropOptionsOutcome::default();
    let dw = props.doc_width;
    let dh = props.doc_height;

    let mut aspect_mode = props.aspect_mode;
    let aspect_opts: Vec<(UiCropAspectMode, &str)> = UiCropAspectMode::ALL
        .iter()
        .map(|&m| (m, m.label(s)))
        .collect();
    if sharp_dropdown_tipped(
        ui,
        "crop_aspect_dd",
        &mut aspect_mode,
        &aspect_opts,
        92.0,
        "Crop aspect ratio constraint",
    ) {
        out.aspect_mode_changed = Some(aspect_mode);
        if let Some([x0, y0, x1, _]) = props.rect
            && let Some(ratio) = aspect_mode.ratio(dw, dh)
        {
            let w = x1.saturating_sub(x0) as f32;
            let target_h = (w / ratio).round().clamp(1.0, dh.saturating_sub(y0) as f32) as u32;
            out.rect_changed = Some([x0, y0, x1, (y0 + target_h).min(dh)]);
        }
    }

    toolbar_divider(ui);
    let mut delete_cropped = props.delete_cropped_pixels;
    if sharp_checkbox(ui, &mut delete_cropped, "Delete Cropped")
        .on_hover_text(
            "When unchecked (default), Crop shrinks the canvas non-destructively and keeps out-of-bounds Paint layer pixels intact",
        )
        .changed()
    {
        out.delete_cropped_changed = Some(delete_cropped);
    }

    toolbar_divider(ui);
    let [cx0, cy0, cx1, cy1] = props.rect.unwrap_or([0, 0, dw, dh]);
    let mut x = cx0 as f32;
    let mut y = cy0 as f32;
    let mut w = cx1.saturating_sub(cx0) as f32;
    let mut h = cy1.saturating_sub(cy0) as f32;
    let mut edited = false;

    if sharp_scrubber(
        ui,
        "X",
        &mut x,
        0.0..=(dw.saturating_sub(1) as f32),
        "",
        64.0,
    ) {
        edited = true;
    }
    if sharp_scrubber(
        ui,
        "Y",
        &mut y,
        0.0..=(dh.saturating_sub(1) as f32),
        "",
        64.0,
    ) {
        edited = true;
    }
    if sharp_scrubber(ui, "W", &mut w, 1.0..=(dw as f32), "", 68.0) {
        if let Some(ratio) = aspect_mode.ratio(dw, dh) {
            h = (w / ratio).clamp(1.0, dh as f32);
        }
        edited = true;
    }
    if sharp_scrubber(ui, "H", &mut h, 1.0..=(dh as f32), "", 68.0) {
        if let Some(ratio) = aspect_mode.ratio(dw, dh) {
            w = (h * ratio).clamp(1.0, dw as f32);
        }
        edited = true;
    }
    if edited {
        let nx0 = (x.round() as u32).min(dw.saturating_sub(1));
        let ny0 = (y.round() as u32).min(dh.saturating_sub(1));
        let nx1 = (nx0 + (w.round() as u32).max(1)).min(dw);
        let ny1 = (ny0 + (h.round() as u32).max(1)).min(dh);
        out.rect_changed = Some([nx0, ny0, nx1, ny1]);
    }

    toolbar_divider(ui);
    let has_crop = props.rect.is_some();
    ui.add_enabled_ui(has_crop, |ui| {
        if sharp_icon_button(
            ui,
            PainterIcon::Check,
            ICON_BTN_SIZE,
            true,
            "Apply Crop (Enter)",
        )
        .clicked()
        {
            out.apply = true;
        }
        if sharp_icon_button(
            ui,
            PainterIcon::CancelCircle,
            ICON_BTN_SIZE,
            false,
            "Cancel Crop (Esc)",
        )
        .clicked()
        {
            out.cancel = true;
        }
    });
    out
}

// ---------------------------------------------------------------------------
// 2. Move Options Bar
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAlignEdge {
    Left,
    CenterH,
    Right,
    Top,
    CenterV,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiDistributeMode {
    Top,
    CenterV,
    Bottom,
    Left,
    CenterH,
    Right,
    SpacingH,
    SpacingV,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MoveOptionsProps {
    pub unit_count: usize,
    pub align_to_canvas: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MoveOptionsOutcome {
    pub start_transform: Option<UiTransformMode>,
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub rotate_90_cw: bool,
    pub align: Option<UiAlignEdge>,
    pub distribute: Option<UiDistributeMode>,
    pub align_to_canvas_changed: Option<bool>,
}

fn toolbar_icon_btn_enabled(ui: &mut Ui, icon: PainterIcon, tooltip: &str, enabled: bool) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        sharp_icon_button(ui, icon, Vec2::new(24.0, 22.0), false, tooltip).clicked()
    })
    .inner
}

/// Pure options bar for `ToolId::Move`.
pub fn render_move_options_bar(
    ui: &mut Ui,
    props: MoveOptionsProps,
    s: &Strings,
) -> MoveOptionsOutcome {
    let mut out = MoveOptionsOutcome::default();

    let move_tip = format!("{} (V)", s.tool_move);
    let _ = sharp_icon_button(
        ui,
        PainterIcon::Move,
        Vec2::new(24.0, 22.0),
        true,
        &move_tip,
    );
    let ft_tip = format!("{} (Ctrl+T)", s.menu_free_transform);
    let transform_specs = [
        (
            PainterIcon::Transform,
            ft_tip.as_str(),
            UiTransformMode::Free,
        ),
        (
            PainterIcon::TransformSkew,
            s.tip_transform_skew,
            UiTransformMode::Skew,
        ),
        (
            PainterIcon::TransformDistort,
            s.tip_transform_distort,
            UiTransformMode::Distort,
        ),
        (
            PainterIcon::TransformPerspective,
            s.tip_transform_perspective,
            UiTransformMode::Perspective,
        ),
        (
            PainterIcon::TransformWarp,
            s.tip_transform_warp,
            UiTransformMode::Warp,
        ),
    ];
    for (icon, tip, mode) in transform_specs {
        if toolbar_icon_btn_enabled(ui, icon, tip, true) {
            out.start_transform = Some(mode);
        }
    }

    toolbar_divider(ui);

    if toolbar_icon_btn_enabled(
        ui,
        PainterIcon::FlipHorizontal,
        s.tip_transform_flip_h,
        true,
    ) {
        out.flip_horizontal = true;
    }
    if toolbar_icon_btn_enabled(ui, PainterIcon::FlipVertical, s.tip_transform_flip_v, true) {
        out.flip_vertical = true;
    }
    if toolbar_icon_btn_enabled(
        ui,
        PainterIcon::RotateClockwise,
        s.tip_transform_rot90,
        true,
    ) {
        out.rotate_90_cw = true;
    }

    toolbar_divider(ui);

    let can_align = props.unit_count >= 1;
    let align_specs = [
        (
            PainterIcon::AlignLeft,
            "Align Left Edges",
            UiAlignEdge::Left,
        ),
        (
            PainterIcon::AlignCenterH,
            "Align Horizontal Centers",
            UiAlignEdge::CenterH,
        ),
        (
            PainterIcon::AlignRight,
            "Align Right Edges",
            UiAlignEdge::Right,
        ),
        (PainterIcon::AlignTop, "Align Top Edges", UiAlignEdge::Top),
        (
            PainterIcon::AlignCenterV,
            "Align Vertical Centers",
            UiAlignEdge::CenterV,
        ),
        (
            PainterIcon::AlignBottom,
            "Align Bottom Edges",
            UiAlignEdge::Bottom,
        ),
    ];
    for (icon, tip, edge) in align_specs {
        if toolbar_icon_btn_enabled(ui, icon, tip, can_align) {
            out.align = Some(edge);
        }
    }

    toolbar_divider(ui);

    let can_dist = props.unit_count >= 3;
    let dist_specs = [
        (
            PainterIcon::DistributeTop,
            "Distribute Top Edges (3+ items)",
            UiDistributeMode::Top,
        ),
        (
            PainterIcon::DistributeCenterV,
            "Distribute Vertical Centers (3+ items)",
            UiDistributeMode::CenterV,
        ),
        (
            PainterIcon::DistributeBottom,
            "Distribute Bottom Edges (3+ items)",
            UiDistributeMode::Bottom,
        ),
        (
            PainterIcon::DistributeLeft,
            "Distribute Left Edges (3+ items)",
            UiDistributeMode::Left,
        ),
        (
            PainterIcon::DistributeCenterH,
            "Distribute Horizontal Centers (3+ items)",
            UiDistributeMode::CenterH,
        ),
        (
            PainterIcon::DistributeRight,
            "Distribute Right Edges (3+ items)",
            UiDistributeMode::Right,
        ),
    ];
    for (icon, tip, mode) in dist_specs {
        if toolbar_icon_btn_enabled(ui, icon, tip, can_dist) {
            out.distribute = Some(mode);
        }
    }

    let more_resp = sharp_icon_button(
        ui,
        PainterIcon::MoreHorizontal,
        Vec2::new(22.0, 22.0),
        false,
        "Distribute spacing and choose what to align to",
    );
    egui::Popup::menu(&more_resp)
        .id(ui.make_persistent_id("move_align_more_popup"))
        .frame(sharp_popup_frame(ui.ctx()))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(204.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_enabled_ui(can_dist, |ui| {
                if sharp_menu_item(ui, "Distribute Horizontal Spacing", None) {
                    out.distribute = Some(UiDistributeMode::SpacingH);
                    ui.close();
                }
                if sharp_menu_item(ui, "Distribute Vertical Spacing", None) {
                    out.distribute = Some(UiDistributeMode::SpacingV);
                    ui.close();
                }
            });
            ui.add_space(2.0);
            ui.separator();
            ui.add_space(2.0);
            let mut align_sel = !props.align_to_canvas;
            if sharp_checkbox(ui, &mut align_sel, "Align to Selection / Auto").changed()
                && align_sel
            {
                out.align_to_canvas_changed = Some(false);
                ui.close();
            }
            let mut align_canvas = props.align_to_canvas;
            if sharp_checkbox(ui, &mut align_canvas, "Align to Canvas").changed() && align_canvas {
                out.align_to_canvas_changed = Some(true);
                ui.close();
            }
        });

    out
}

// ---------------------------------------------------------------------------
// 3. Gradient Options Bar
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiGradientKind {
    #[default]
    Linear,
    Bilinear,
    Radial,
    Square,
    Conical,
    Spiral,
}

impl UiGradientKind {
    pub const ALL: [Self; 6] = [
        Self::Linear,
        Self::Bilinear,
        Self::Radial,
        Self::Square,
        Self::Conical,
        Self::Spiral,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Linear => "Linear",
            Self::Bilinear => "Bilinear",
            Self::Radial => "Radial",
            Self::Square => "Square",
            Self::Conical => "Conical",
            Self::Spiral => "Spiral",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiGradientRepeat {
    #[default]
    None,
    Forwards,
    Alternating,
}

impl UiGradientRepeat {
    pub const ALL: [Self; 3] = [Self::None, Self::Forwards, Self::Alternating];

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Forwards => "Forwards",
            Self::Alternating => "Alternating",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiGradientBlendMode {
    #[default]
    Normal,
    Darken,
    Multiply,
    ColorBurn,
    LinearBurn,
    Lighten,
    Screen,
    ColorDodge,
    LinearDodge,
    Overlay,
    SoftLight,
    HardLight,
    Difference,
    Exclusion,
    Hue,
    Saturation,
    Color,
    Luminosity,
}

impl UiGradientBlendMode {
    pub const ALL: [Self; 18] = [
        Self::Normal,
        Self::Darken,
        Self::Multiply,
        Self::ColorBurn,
        Self::LinearBurn,
        Self::Lighten,
        Self::Screen,
        Self::ColorDodge,
        Self::LinearDodge,
        Self::Overlay,
        Self::SoftLight,
        Self::HardLight,
        Self::Difference,
        Self::Exclusion,
        Self::Hue,
        Self::Saturation,
        Self::Color,
        Self::Luminosity,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Normal => "Normal",
            Self::Darken => "Darken",
            Self::Multiply => "Multiply",
            Self::ColorBurn => "Color Burn",
            Self::LinearBurn => "Linear Burn",
            Self::Lighten => "Lighten",
            Self::Screen => "Screen",
            Self::ColorDodge => "Color Dodge",
            Self::LinearDodge => "Linear Dodge (Add)",
            Self::Overlay => "Overlay",
            Self::SoftLight => "Soft Light",
            Self::HardLight => "Hard Light",
            Self::Difference => "Difference",
            Self::Exclusion => "Exclusion",
            Self::Hue => "Hue",
            Self::Saturation => "Saturation",
            Self::Color => "Color",
            Self::Luminosity => "Luminosity",
        }
    }
}

pub struct GradientOptionsProps<'a> {
    pub stops: &'a [UiGradientStop],
    pub active_label: &'a str,
    pub active_preset: GradientPresetRef,
    pub builtins: &'a [GradientPresetEntry],
    pub customs: &'a [UserGradientPreset],
    pub kind: UiGradientKind,
    pub repeat: UiGradientRepeat,
    pub blend_mode: UiGradientBlendMode,
    pub opacity_pct: f32,
    pub reverse: bool,
    pub dither: bool,
    pub editor_open: bool,
    pub manager_open: bool,
    pub has_live_draft: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct GradientOptionsOutcome {
    pub picked_preset: Option<GradientPresetRef>,
    pub open_editor: bool,
    pub open_manager: bool,
    pub kind_changed: Option<UiGradientKind>,
    pub repeat_changed: Option<UiGradientRepeat>,
    pub blend_mode_changed: Option<UiGradientBlendMode>,
    pub opacity_pct_changed: Option<f32>,
    pub reverse_changed: Option<bool>,
    pub dither_changed: Option<bool>,
    pub apply: bool,
    pub cancel: bool,
}

/// Pure options bar for `ToolId::Gradient`.
pub fn render_gradient_options_bar(
    ui: &mut Ui,
    props: GradientOptionsProps<'_>,
    s: &Strings,
) -> GradientOptionsOutcome {
    let mut out = GradientOptionsOutcome {
        picked_preset: gradient_preset_dropdown(
            ui,
            props.stops,
            props.active_label,
            props.active_preset,
            props.reverse,
            props.builtins,
            props.customs,
        ),
        ..Default::default()
    };

    if sharp_icon_button(
        ui,
        PainterIcon::Sliders,
        Vec2::new(24.0, 22.0),
        props.editor_open,
        "Edit Gradient...",
    )
    .clicked()
    {
        out.open_editor = true;
    }
    if sharp_icon_button(
        ui,
        PainterIcon::Settings,
        Vec2::new(24.0, 22.0),
        props.manager_open,
        "Manage Gradient Presets...",
    )
    .clicked()
    {
        out.open_manager = true;
    }

    toolbar_divider(ui);

    let mut kind = props.kind;
    let kind_opts: Vec<(UiGradientKind, &str)> = UiGradientKind::ALL
        .iter()
        .map(|&k| (k, k.label()))
        .collect();
    if sharp_dropdown_tipped(
        ui,
        "grad_kind_dd",
        &mut kind,
        &kind_opts,
        82.0,
        "Gradient geometry type",
    ) {
        out.kind_changed = Some(kind);
    }
    ui.add_space(4.0);

    let mut repeat = props.repeat;
    let repeat_opts: Vec<(UiGradientRepeat, &str)> = UiGradientRepeat::ALL
        .iter()
        .map(|&r| (r, r.label()))
        .collect();
    if sharp_dropdown_tipped(
        ui,
        "grad_repeat_dd",
        &mut repeat,
        &repeat_opts,
        82.0,
        "Gradient repeat mode",
    ) {
        out.repeat_changed = Some(repeat);
    }
    ui.add_space(4.0);

    let mut blend_mode = props.blend_mode;
    let blend_opts: Vec<(UiGradientBlendMode, &str)> = UiGradientBlendMode::ALL
        .iter()
        .map(|&b| (b, b.label()))
        .collect();
    if sharp_dropdown_tipped(
        ui,
        "grad_blend_dd",
        &mut blend_mode,
        &blend_opts,
        86.0,
        "Gradient blend mode",
    ) {
        out.blend_mode_changed = Some(blend_mode);
    }
    ui.add_space(4.0);

    let mut opacity_pct = props.opacity_pct;
    if sharp_scrubber(ui, s.opt_opacity, &mut opacity_pct, 1.0..=100.0, "%", 90.0) {
        out.opacity_pct_changed = Some(opacity_pct);
    }

    toolbar_divider(ui);
    let mut reverse = props.reverse;
    if sharp_checkbox(ui, &mut reverse, s.grad_reverse)
        .on_hover_text("Reverse gradient color direction")
        .changed()
    {
        out.reverse_changed = Some(reverse);
    }
    ui.add_space(4.0);
    let mut dither = props.dither;
    if sharp_checkbox(ui, &mut dither, s.grad_dither)
        .on_hover_text("Reduce color banding with subtle dithering")
        .changed()
    {
        out.dither_changed = Some(dither);
    }

    if props.has_live_draft {
        toolbar_divider(ui);
        if sharp_button(
            ui,
            s.apply_action,
            Some(PainterIcon::Check),
            ButtonVariant::Primary,
            Vec2::new(68.0, 22.0),
        )
        .on_hover_text("Apply Gradient (Enter)")
        .clicked()
        {
            out.apply = true;
        }
        if sharp_button(
            ui,
            s.dialog_cancel,
            Some(PainterIcon::CancelCircle),
            ButtonVariant::Danger,
            Vec2::new(68.0, 22.0),
        )
        .on_hover_text("Cancel Gradient (Esc)")
        .clicked()
        {
            out.cancel = true;
        }
    }

    out
}

// ---------------------------------------------------------------------------
// 4. Shape & Pen Options Bars
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiVectorDrawTarget {
    #[default]
    VectorLayer,
    FlattenToLayer,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ShapeOptionsProps {
    pub target: UiVectorDrawTarget,
    pub kind: UiShapeKind,
    pub fill_enabled: bool,
    pub stroke_enabled: bool,
    pub stroke_width: f32,
    pub corner_radius: f32,
    pub sides: u32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct ShapeOptionsOutcome {
    pub target_changed: Option<UiVectorDrawTarget>,
    pub kind_changed: Option<UiShapeKind>,
    pub fill_enabled_changed: Option<bool>,
    pub stroke_enabled_changed: Option<bool>,
    pub stroke_width_changed: Option<f32>,
    pub corner_radius_changed: Option<f32>,
    pub sides_changed: Option<u32>,
}

/// Pure options bar for `ToolId::Shape`.
pub fn render_shape_options_bar(
    ui: &mut Ui,
    props: ShapeOptionsProps,
    s: &Strings,
) -> ShapeOptionsOutcome {
    let mut out = ShapeOptionsOutcome::default();
    let target_opts = [
        (UiVectorDrawTarget::VectorLayer, "Vector Layer"),
        (UiVectorDrawTarget::FlattenToLayer, "Flatten Layer"),
    ];
    let mut target = props.target;
    if sharp_dropdown_tipped(
        ui,
        "shape_target_dd",
        &mut target,
        &target_opts,
        108.0,
        "Vector Layer: auto-create/use a Vector layer; Flatten Layer: rasterize directly onto active layer",
    ) {
        out.target_changed = Some(target);
    }

    toolbar_divider(ui);
    let mut kind = props.kind;
    let kind_opts: Vec<(UiShapeKind, &str)> = UiShapeKind::ALL
        .iter()
        .map(|&k| (k, ui_shape_kind_label(s, k)))
        .collect();
    if sharp_dropdown_tipped(
        ui,
        "shape_kind_dd",
        &mut kind,
        &kind_opts,
        112.0,
        "Vector shape type",
    ) {
        out.kind_changed = Some(kind);
    }

    toolbar_divider(ui);
    if kind != UiShapeKind::Line {
        let mut fill_enabled = props.fill_enabled;
        if sharp_checkbox(ui, &mut fill_enabled, s.shape_fill)
            .on_hover_text("Enable shape interior fill")
            .changed()
        {
            out.fill_enabled_changed = Some(fill_enabled);
        }
        ui.add_space(4.0);
        let mut stroke_enabled = props.stroke_enabled;
        if sharp_checkbox(ui, &mut stroke_enabled, s.shape_stroke)
            .on_hover_text("Enable shape outline stroke")
            .changed()
        {
            out.stroke_enabled_changed = Some(stroke_enabled);
        }
        ui.add_space(4.0);
    }

    let mut stroke_width = props.stroke_width;
    if sharp_scrubber(
        ui,
        s.shape_stroke_width,
        &mut stroke_width,
        1.0..=64.0,
        " px",
        104.0,
    ) {
        out.stroke_width_changed = Some(stroke_width);
    }

    if kind == UiShapeKind::RoundedRect {
        toolbar_divider(ui);
        let mut corner_radius = props.corner_radius;
        if sharp_scrubber(
            ui,
            s.shape_corner_radius,
            &mut corner_radius,
            0.0..=128.0,
            " px",
            104.0,
        ) {
            out.corner_radius_changed = Some(corner_radius);
        }
    } else if matches!(kind, UiShapeKind::Polygon | UiShapeKind::Star) {
        toolbar_divider(ui);
        let mut sides = props.sides as f32;
        if sharp_scrubber(ui, s.shape_sides, &mut sides, 3.0..=24.0, "", 82.0) {
            out.sides_changed = Some(sides.round().clamp(3.0, 24.0) as u32);
        }
    }

    out
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiPenMode {
    #[default]
    DrawCurve,
    EditNodes,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PenOptionsProps {
    pub target: UiVectorDrawTarget,
    pub mode: UiPenMode,
    pub fill_enabled: bool,
    pub stroke_enabled: bool,
    pub stroke_width: f32,
    pub can_finish_draft: bool,
    pub has_vector_paths: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct PenOptionsOutcome {
    pub target_changed: Option<UiVectorDrawTarget>,
    pub mode_changed: Option<UiPenMode>,
    pub fill_enabled_changed: Option<bool>,
    pub stroke_enabled_changed: Option<bool>,
    pub stroke_width_changed: Option<f32>,
    pub commit_draft: bool,
    pub cancel_draft: bool,
    pub stroke_brush: bool,
}

fn render_stroke_brush_button(ui: &mut Ui, enabled: bool, tooltip: &str) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        sharp_button(
            ui,
            "Stroke Brush",
            Some(PainterIcon::Brush),
            ButtonVariant::Secondary,
            Vec2::new(104.0, 22.0),
        )
        .on_hover_text(tooltip)
    })
    .inner
    .clicked()
}

/// Pure options bar for `ToolId::Pen`.
pub fn render_pen_options_bar(
    ui: &mut Ui,
    props: PenOptionsProps,
    s: &Strings,
) -> PenOptionsOutcome {
    let mut out = PenOptionsOutcome::default();
    let p = sharp_palette(ui.ctx());

    let target_opts = [
        (UiVectorDrawTarget::VectorLayer, "Vector Layer"),
        (UiVectorDrawTarget::FlattenToLayer, "Flatten Layer"),
    ];
    let mut target = props.target;
    if sharp_dropdown_tipped(
        ui,
        "pen_target_dd",
        &mut target,
        &target_opts,
        108.0,
        "Vector Layer: auto-create/use a Vector layer; Flatten Layer: rasterize directly onto active layer",
    ) {
        out.target_changed = Some(target);
    }

    toolbar_divider(ui);
    let mut mode = props.mode;
    let mode_opts = [
        (UiPenMode::DrawCurve, s.pen_draw_mode),
        (UiPenMode::EditNodes, s.pen_node_edit),
    ];
    if sharp_dropdown_tipped(
        ui,
        "pen_mode_dd",
        &mut mode,
        &mode_opts,
        108.0,
        "Pen mode: Draw new Bézier curve or Edit existing anchor nodes",
    ) {
        out.mode_changed = Some(mode);
        if props.mode == UiPenMode::DrawCurve && props.can_finish_draft {
            out.commit_draft = true;
        }
    }

    toolbar_divider(ui);
    let mut fill_enabled = props.fill_enabled;
    if sharp_checkbox(ui, &mut fill_enabled, s.shape_fill)
        .on_hover_text("Fill closed path interior")
        .changed()
    {
        out.fill_enabled_changed = Some(fill_enabled);
    }
    ui.add_space(4.0);
    let mut stroke_enabled = props.stroke_enabled;
    if sharp_checkbox(ui, &mut stroke_enabled, s.shape_stroke)
        .on_hover_text("Stroke path outline")
        .changed()
    {
        out.stroke_enabled_changed = Some(stroke_enabled);
    }
    ui.add_space(4.0);
    let mut stroke_width = props.stroke_width;
    if sharp_scrubber(
        ui,
        s.shape_stroke_width,
        &mut stroke_width,
        1.0..=64.0,
        " px",
        104.0,
    ) {
        out.stroke_width_changed = Some(stroke_width);
    }

    if mode == UiPenMode::DrawCurve && props.can_finish_draft {
        toolbar_divider(ui);
        if sharp_icon_button(
            ui,
            PainterIcon::Check,
            Vec2::new(24.0, 22.0),
            false,
            "Finish path (Enter / Double-click)",
        )
        .clicked()
        {
            out.commit_draft = true;
        }
        if sharp_icon_button(
            ui,
            PainterIcon::Close,
            Vec2::new(24.0, 22.0),
            false,
            "Cancel draft path (Esc)",
        )
        .clicked()
        {
            out.cancel_draft = true;
        }
    }

    toolbar_divider(ui);
    ui.label(
        egui::RichText::new(s.pen_node_hint)
            .small()
            .color(p.text_muted),
    );
    toolbar_divider(ui);
    if render_stroke_brush_button(
        ui,
        props.has_vector_paths,
        "Stroke vector paths onto a new raster layer using the active Brush Style / 3-Slice Art Ribbon",
    ) {
        out.stroke_brush = true;
    }

    out
}

// ---------------------------------------------------------------------------
// 5-7. Retouch Options Bars (Clone, Blur/Sharpen/Smudge, Dodge/Burn/Sponge)
// ---------------------------------------------------------------------------

fn scrub_u16(
    ui: &mut Ui,
    label: &str,
    value: u16,
    range: RangeInclusive<f32>,
    suffix: &str,
    width: f32,
) -> Option<u16> {
    let mut f = value as f32;
    if sharp_scrubber(ui, label, &mut f, range.clone(), suffix, width) {
        Some(f.round().clamp(*range.start(), *range.end()) as u16)
    } else {
        None
    }
}

fn scrub_u8(
    ui: &mut Ui,
    label: &str,
    value: u8,
    range: RangeInclusive<f32>,
    suffix: &str,
    width: f32,
) -> Option<u8> {
    let mut f = value as f32;
    if sharp_scrubber(ui, label, &mut f, range.clone(), suffix, width) {
        Some(f.round().clamp(*range.start(), *range.end()) as u8)
    } else {
        None
    }
}

pub struct CloneOptionsProps<'a> {
    pub mode: UiCloneMode,
    pub brush_size: u16,
    pub brush_hardness: u8,
    pub brush_opacity: u8,
    pub aligned: bool,
    pub sample_all_layers: bool,
    pub source_pos: Option<[f32; 2]>,
    pub pattern_index: usize,
    pub pattern_options: &'a [(usize, &'a str)],
    pub pattern_scale_pct: f32,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct CloneOptionsOutcome {
    pub mode_changed: Option<UiCloneMode>,
    pub brush_size_changed: Option<u16>,
    pub brush_hardness_changed: Option<u8>,
    pub brush_opacity_changed: Option<u8>,
    pub aligned_changed: Option<bool>,
    pub sample_all_layers_changed: Option<bool>,
    pub pattern_index_changed: Option<usize>,
    pub pattern_scale_pct_changed: Option<f32>,
}

/// Pure options bar for `ToolId::Clone`.
pub fn render_clone_options_bar(
    ui: &mut Ui,
    props: CloneOptionsProps<'_>,
    s: &Strings,
) -> CloneOptionsOutcome {
    let mut out = CloneOptionsOutcome::default();
    let mode_opts = [
        (UiCloneMode::CloneStamp, s.tool_clone),
        (UiCloneMode::PatternStamp, s.tool_pattern_stamp),
        (UiCloneMode::SpotHealing, s.tool_spot_healing),
    ];
    let mut mode = props.mode;
    if sharp_dropdown_tipped(
        ui,
        "clone_mode_dd",
        &mut mode,
        &mode_opts,
        132.0,
        "Retouch stamp mode: Clone Stamp, Pattern Stamp, or Spot Healing",
    ) {
        out.mode_changed = Some(mode);
    }

    toolbar_divider(ui);
    out.brush_size_changed = scrub_u16(ui, s.opt_size, props.brush_size, 1.0..=500.0, " px", 104.0);
    out.brush_hardness_changed = scrub_u8(
        ui,
        s.opt_hardness,
        props.brush_hardness,
        0.0..=100.0,
        "%",
        104.0,
    );
    out.brush_opacity_changed = scrub_u8(
        ui,
        s.opt_opacity,
        props.brush_opacity,
        1.0..=100.0,
        "%",
        104.0,
    );

    match mode {
        UiCloneMode::CloneStamp => {
            toolbar_divider(ui);
            let mut aligned = props.aligned;
            if sharp_checkbox(ui, &mut aligned, s.clone_aligned)
                .on_hover_text("Keep constant offset from Alt+Click source across strokes")
                .changed()
            {
                out.aligned_changed = Some(aligned);
            }
            ui.add_space(6.0);
            let mut sample_all = props.sample_all_layers;
            if sharp_checkbox(ui, &mut sample_all, s.eyedropper_all_layers)
                .on_hover_text("Sample clone source from all visible layers")
                .changed()
            {
                out.sample_all_layers_changed = Some(sample_all);
            }
            toolbar_divider(ui);
            let p = sharp_palette(ui.ctx());
            let hint = if let Some([sx, sy]) = props.source_pos {
                format!("Source: ({:.0}, {:.0}) · {}", sx, sy, s.clone_hint)
            } else {
                s.clone_hint.to_owned()
            };
            ui.label(egui::RichText::new(hint).small().color(p.text_muted));
        }
        UiCloneMode::PatternStamp => {
            toolbar_divider(ui);
            let mut pat_idx = if props.pattern_index < props.pattern_options.len() {
                props.pattern_index
            } else {
                0
            };
            if sharp_dropdown_tipped(
                ui,
                "pattern_stamp_dd",
                &mut pat_idx,
                props.pattern_options,
                128.0,
                "Seamless pattern tile to stamp",
            ) {
                out.pattern_index_changed = Some(pat_idx);
            }
            ui.add_space(4.0);
            let mut scale_pct = props.pattern_scale_pct;
            if sharp_scrubber(
                ui,
                s.layer_mask_scale,
                &mut scale_pct,
                10.0..=500.0,
                "%",
                104.0,
            ) {
                out.pattern_scale_pct_changed = Some(scale_pct);
            }
            ui.add_space(6.0);
            let mut aligned = props.aligned;
            if sharp_checkbox(ui, &mut aligned, s.clone_aligned)
                .on_hover_text("Keep pattern tiling aligned to canvas coordinates across strokes")
                .changed()
            {
                out.aligned_changed = Some(aligned);
            }
        }
        UiCloneMode::SpotHealing => {
            toolbar_divider(ui);
            let p = sharp_palette(ui.ctx());
            ui.label(
                egui::RichText::new("Paint over blemish to heal")
                    .small()
                    .color(p.text_muted),
            );
        }
    }

    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlurOptionsProps {
    pub mode: UiBlurMode,
    pub brush_size: u16,
    pub brush_hardness: u8,
    pub strength: u8,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct BlurOptionsOutcome {
    pub mode_changed: Option<UiBlurMode>,
    pub brush_size_changed: Option<u16>,
    pub brush_hardness_changed: Option<u8>,
    pub strength_changed: Option<u8>,
}

/// Pure options bar for `ToolId::Blur` (`Blur` / `Sharpen` / `Smudge`).
pub fn render_blur_options_bar(
    ui: &mut Ui,
    props: BlurOptionsProps,
    s: &Strings,
) -> BlurOptionsOutcome {
    let mut out = BlurOptionsOutcome::default();
    let mode_opts = [
        (UiBlurMode::Blur, s.retouch_blur),
        (UiBlurMode::Sharpen, s.retouch_sharpen),
        (UiBlurMode::Smudge, s.retouch_smudge),
    ];
    let mut mode = props.mode;
    if sharp_dropdown_tipped(
        ui,
        "blur_mode_dd",
        &mut mode,
        &mode_opts,
        96.0,
        "Retouch brush mode: Blur, Sharpen, or Smudge",
    ) {
        out.mode_changed = Some(mode);
    }

    toolbar_divider(ui);
    out.brush_size_changed = scrub_u16(ui, s.opt_size, props.brush_size, 1.0..=500.0, " px", 104.0);
    out.brush_hardness_changed = scrub_u8(
        ui,
        s.opt_hardness,
        props.brush_hardness,
        0.0..=100.0,
        "%",
        104.0,
    );
    out.strength_changed = scrub_u8(
        ui,
        s.retouch_strength,
        props.strength,
        1.0..=100.0,
        "%",
        112.0,
    );
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiDodgeToolMode {
    Dodge,
    Burn,
    SpongeSaturate,
    SpongeDesaturate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiToneRange {
    Shadows,
    Midtones,
    Highlights,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DodgeOptionsProps {
    pub mode: UiDodgeToolMode,
    pub range: UiToneRange,
    pub brush_size: u16,
    pub brush_hardness: u8,
    pub exposure: u8,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct DodgeOptionsOutcome {
    pub mode_changed: Option<UiDodgeToolMode>,
    pub range_changed: Option<UiToneRange>,
    pub brush_size_changed: Option<u16>,
    pub brush_hardness_changed: Option<u8>,
    pub exposure_changed: Option<u8>,
}

/// Pure options bar for `ToolId::Dodge` (`Dodge` / `Burn` / `Sponge`).
pub fn render_dodge_options_bar(
    ui: &mut Ui,
    props: DodgeOptionsProps,
    s: &Strings,
) -> DodgeOptionsOutcome {
    let mut out = DodgeOptionsOutcome::default();
    let mode_opts = [
        (UiDodgeToolMode::Dodge, s.dodge_mode),
        (UiDodgeToolMode::Burn, s.burn_mode),
        (UiDodgeToolMode::SpongeSaturate, s.sponge_sat),
        (UiDodgeToolMode::SpongeDesaturate, s.sponge_desat),
    ];
    let mut mode = props.mode;
    if sharp_dropdown_tipped(
        ui,
        "dodge_mode_dd",
        &mut mode,
        &mode_opts,
        104.0,
        "Tonal / saturation brush mode",
    ) {
        out.mode_changed = Some(mode);
    }

    ui.add_space(4.0);
    let range_opts = [
        (UiToneRange::Shadows, s.tone_shadows),
        (UiToneRange::Midtones, s.tone_midtones),
        (UiToneRange::Highlights, s.tone_highlights),
    ];
    let mut range = props.range;
    if sharp_dropdown_tipped(
        ui,
        "dodge_range_dd",
        &mut range,
        &range_opts,
        96.0,
        "Target luminance range: Shadows, Midtones, or Highlights",
    ) {
        out.range_changed = Some(range);
    }

    toolbar_divider(ui);
    out.brush_size_changed = scrub_u16(ui, s.opt_size, props.brush_size, 1.0..=500.0, " px", 100.0);
    out.brush_hardness_changed = scrub_u8(
        ui,
        s.opt_hardness,
        props.brush_hardness,
        0.0..=100.0,
        "%",
        100.0,
    );
    out.exposure_changed = scrub_u8(
        ui,
        s.dodge_exposure,
        props.exposure,
        1.0..=100.0,
        "%",
        112.0,
    );
    out
}

// ---------------------------------------------------------------------------
// 8. Text Options Bar
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiTextAlign {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TextOptionsProps<'a> {
    pub font_key: &'a str,
    pub font_options: &'a [FontFamilyOption],
    pub system_fonts_loading: bool,
    pub font_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub fill_color: [u8; 3],
    pub outline_enabled: bool,
    pub outline_color: [u8; 3],
    pub outline_width: f32,
    pub fg_color: [u8; 3],
    pub bg_color: [u8; 3],
    pub align: UiTextAlign,
    pub has_draft: bool,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct TextOptionsOutcome {
    pub font_key_changed: Option<String>,
    pub font_size_changed: Option<f32>,
    pub bold_changed: Option<bool>,
    pub italic_changed: Option<bool>,
    pub fill_color_changed: Option<[u8; 3]>,
    pub outline_enabled_changed: Option<bool>,
    pub outline_color_changed: Option<[u8; 3]>,
    pub outline_width_changed: Option<f32>,
    pub align_changed: Option<UiTextAlign>,
    pub commit: bool,
    pub cancel: bool,
}

/// Pure options bar for `ToolId::Text`.
pub fn render_text_options_bar(
    ui: &mut Ui,
    props: TextOptionsProps<'_>,
    s: &Strings,
) -> TextOptionsOutcome {
    let mut out = TextOptionsOutcome::default();
    let fallback_opts;
    let font_list = if props.font_options.is_empty() {
        fallback_opts = embedded_font_family_options();
        fallback_opts.as_slice()
    } else {
        props.font_options
    };
    let mut dd_opts: Vec<(usize, &str)> = font_list
        .iter()
        .enumerate()
        .map(|(i, opt)| (i, opt.label.as_str()))
        .collect();
    let matched_idx = font_list
        .iter()
        .position(|opt| opt.serde_key == props.font_key);
    let missing_label = props
        .font_key
        .strip_prefix("sys:")
        .unwrap_or(props.font_key);
    let mut selected_idx = match matched_idx {
        Some(idx) => idx,
        None => {
            dd_opts.insert(0, (usize::MAX, missing_label));
            usize::MAX
        }
    };
    let font_tip = if props.system_fonts_loading {
        "Typeface family (loading OS fonts...)"
    } else {
        "Typeface family (Embedded + OS fonts)"
    };
    if sharp_dropdown_tipped(
        ui,
        "text_font_dd",
        &mut selected_idx,
        &dd_opts,
        140.0,
        font_tip,
    ) && let Some(chosen) = font_list.get(selected_idx)
    {
        out.font_key_changed = Some(chosen.serde_key.clone());
    }
    ui.add_space(4.0);
    let mut sz = props.font_size;
    if sharp_scrubber(ui, s.text_size, &mut sz, 6.0..=512.0, " px", 96.0) {
        out.font_size_changed = Some(sz.round().clamp(6.0, 512.0));
    }

    toolbar_divider(ui);
    let mut bold = props.bold;
    if sharp_checkbox(ui, &mut bold, s.text_bold)
        .on_hover_text("Toggle bold text weight")
        .changed()
    {
        out.bold_changed = Some(bold);
    }
    ui.add_space(4.0);
    let mut italic = props.italic;
    if sharp_checkbox(ui, &mut italic, s.text_italic)
        .on_hover_text("Toggle italic slant")
        .changed()
    {
        out.italic_changed = Some(italic);
    }

    toolbar_divider(ui);
    if let Some(sw) = vector_style_swatch_popup(
        ui,
        "text_fill_swatch",
        s.vector_fill,
        Some([
            props.fill_color[0],
            props.fill_color[1],
            props.fill_color[2],
            255,
        ]),
        None,
        false,
        props.fg_color,
        props.bg_color,
        "Text fill color",
    ) {
        match sw {
            VectorSwatchOutcome::SetSolid(rgba) => {
                out.fill_color_changed = Some([rgba[0], rgba[1], rgba[2]]);
            }
            VectorSwatchOutcome::SetNone => {
                out.fill_color_changed = Some(props.fg_color);
            }
            VectorSwatchOutcome::ToggleGradient(st, _) => {
                out.fill_color_changed = Some([st[0], st[1], st[2]]);
            }
        }
    }
    ui.add_space(4.0);
    let mut outline = props.outline_enabled;
    if sharp_checkbox(ui, &mut outline, s.text_outline)
        .on_hover_text("Toggle text outline stroke")
        .changed()
    {
        out.outline_enabled_changed = Some(outline);
    }
    if let Some(sw) = vector_style_swatch_popup(
        ui,
        "text_outline_swatch",
        s.text_outline,
        outline.then_some([
            props.outline_color[0],
            props.outline_color[1],
            props.outline_color[2],
            255,
        ]),
        None,
        false,
        props.fg_color,
        props.bg_color,
        "Text outline color",
    ) {
        match sw {
            VectorSwatchOutcome::SetSolid(rgba) => {
                out.outline_color_changed = Some([rgba[0], rgba[1], rgba[2]]);
                if !outline {
                    out.outline_enabled_changed = Some(true);
                }
            }
            VectorSwatchOutcome::SetNone => {
                out.outline_enabled_changed = Some(false);
            }
            VectorSwatchOutcome::ToggleGradient(st, _) => {
                out.outline_color_changed = Some([st[0], st[1], st[2]]);
                if !outline {
                    out.outline_enabled_changed = Some(true);
                }
            }
        }
    }
    if outline {
        let mut ow = props.outline_width;
        if sharp_scrubber(ui, "", &mut ow, 1.0..=32.0, " px", 52.0) {
            out.outline_width_changed = Some(ow.round().clamp(1.0, 32.0));
        }
    }

    toolbar_divider(ui);
    let align_specs = [
        (PainterIcon::AlignLeft, UiTextAlign::Left, "Align Left"),
        (
            PainterIcon::AlignCenterH,
            UiTextAlign::Center,
            "Align Center",
        ),
        (PainterIcon::AlignRight, UiTextAlign::Right, "Align Right"),
    ];
    for (icon, align, tip) in align_specs {
        if sharp_icon_button(ui, icon, Vec2::new(24.0, 22.0), props.align == align, tip).clicked() {
            out.align_changed = Some(align);
        }
    }

    toolbar_divider(ui);
    if props.has_draft {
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

// ---------------------------------------------------------------------------
// 9. SelectShape & DirectSelect Options Bars
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiVectorStrokeAlign {
    #[default]
    Center,
    Inside,
    Outside,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiVectorFillRule {
    #[default]
    NonZero,
    EvenOdd,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct UiVectorStyleSummary {
    pub fill_on: bool,
    pub current_fill: Option<[u8; 4]>,
    pub current_grad: Option<([u8; 4], [u8; 4])>,
    pub stroke_on: bool,
    pub current_stroke: Option<[u8; 4]>,
    pub stroke_width: f32,
    pub dash_preset: u8,
    pub stroke_align: UiVectorStrokeAlign,
    pub fill_rule: UiVectorFillRule,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiSelectShapeAction {
    SetFill(Option<[u8; 4]>),
    ToggleGradientFill([u8; 4], [u8; 4]),
    SetStroke(Option<[u8; 4]>),
    SetStrokeWidth(f32),
    SetStrokeDashPreset(u8),
    SetStrokeAlign(UiVectorStrokeAlign),
    SetFillRule(UiVectorFillRule),
    BringToFront,
    Raise,
    Lower,
    SendToBack,
    Duplicate,
    Delete,
    ToSelection,
    TransformEach,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiDirectSelectAction {
    SetNodeCorner,
    SetNodeCusp,
    SetNodeSmooth,
    CutAtNode,
    SplitSegment,
    SegmentToLine,
    SegmentToCurve,
    BreakSegment,
    DetachSegment,
    JoinEndpoints,
    DeleteNodes,
    ToggleClosed,
}

/// Pure vector Fill / Stroke / Width / Align controls shared by `SelectShape` and `DirectSelection`.
pub fn render_vector_style_controls_bar(
    ui: &mut Ui,
    id_prefix: &str,
    summary: UiVectorStyleSummary,
    fg_color: [u8; 3],
    bg_color: [u8; 3],
    compact: bool,
    s: &Strings,
) -> Option<UiSelectShapeAction> {
    let fg_rgba = [fg_color[0], fg_color[1], fg_color[2], 255];
    let mut action = None;

    let fallback_fill = summary
        .current_fill
        .or_else(|| summary.current_grad.map(|(st, _)| st))
        .unwrap_or(fg_rgba);
    let mut next_fill_on = summary.fill_on;
    if sharp_checkbox(ui, &mut next_fill_on, s.vector_fill).changed() {
        action = Some(UiSelectShapeAction::SetFill(if next_fill_on {
            Some(fallback_fill)
        } else {
            None
        }));
    }
    if let Some(out) = vector_style_swatch_popup(
        ui,
        &format!("{id_prefix}_fill_swatch"),
        s.vector_fill,
        summary.current_fill,
        summary.current_grad,
        true,
        fg_color,
        bg_color,
        s.vector_fill,
    ) {
        action = Some(match out {
            VectorSwatchOutcome::SetNone => UiSelectShapeAction::SetFill(None),
            VectorSwatchOutcome::SetSolid(rgba) => UiSelectShapeAction::SetFill(Some(rgba)),
            VectorSwatchOutcome::ToggleGradient(st, en) => {
                UiSelectShapeAction::ToggleGradientFill(st, en)
            }
        });
    }

    toolbar_divider(ui);

    let fallback_stroke = summary.current_stroke.unwrap_or(fg_rgba);
    let mut next_stroke_on = summary.stroke_on;
    if sharp_checkbox(ui, &mut next_stroke_on, s.vector_stroke).changed() {
        action = Some(UiSelectShapeAction::SetStroke(if next_stroke_on {
            Some(fallback_stroke)
        } else {
            None
        }));
    }
    if let Some(out) = vector_style_swatch_popup(
        ui,
        &format!("{id_prefix}_stroke_swatch"),
        s.vector_stroke,
        summary.current_stroke,
        None,
        false,
        fg_color,
        bg_color,
        s.vector_stroke,
    ) {
        action = Some(match out {
            VectorSwatchOutcome::SetNone => UiSelectShapeAction::SetStroke(None),
            VectorSwatchOutcome::SetSolid(rgba) => UiSelectShapeAction::SetStroke(Some(rgba)),
            VectorSwatchOutcome::ToggleGradient(st, _) => UiSelectShapeAction::SetStroke(Some(st)),
        });
    }

    let mut stroke_width = summary.stroke_width.clamp(1.0, 64.0);
    if sharp_scrubber(
        ui,
        s.vector_stroke_width,
        &mut stroke_width,
        1.0..=64.0,
        " px",
        if compact { 82.0 } else { 96.0 },
    ) {
        action = Some(UiSelectShapeAction::SetStrokeWidth(stroke_width));
    }

    if !compact {
        let mut dash_preset = summary.dash_preset;
        if sharp_dropdown_tipped(
            ui,
            format!("{id_prefix}_dash_dd"),
            &mut dash_preset,
            &[(0u8, "Solid"), (1u8, "Dash"), (2u8, "Dot")],
            56.0,
            s.vector_tip_dash,
        ) {
            action = Some(UiSelectShapeAction::SetStrokeDashPreset(dash_preset));
        }

        let mut align = summary.stroke_align;
        if sharp_dropdown_tipped(
            ui,
            format!("{id_prefix}_align_dd"),
            &mut align,
            &[
                (UiVectorStrokeAlign::Center, "Ctr"),
                (UiVectorStrokeAlign::Inside, "In"),
                (UiVectorStrokeAlign::Outside, "Out"),
            ],
            48.0,
            s.vector_tip_stroke_align,
        ) {
            action = Some(UiSelectShapeAction::SetStrokeAlign(align));
        }

        let mut fill_rule = summary.fill_rule;
        if sharp_dropdown_tipped(
            ui,
            format!("{id_prefix}_rule_dd"),
            &mut fill_rule,
            &[
                (UiVectorFillRule::NonZero, "NZ"),
                (UiVectorFillRule::EvenOdd, "EO"),
            ],
            42.0,
            s.vector_tip_fill_rule,
        ) {
            action = Some(UiSelectShapeAction::SetFillRule(fill_rule));
        }
    }

    action
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SelectShapeOptionsProps {
    pub style: Option<UiVectorStyleSummary>,
    pub fg_color: [u8; 3],
    pub bg_color: [u8; 3],
    pub show_stroke_brush: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct SelectShapeOptionsOutcome {
    pub action: Option<UiSelectShapeAction>,
    pub stroke_brush: bool,
}

/// Pure options bar for `ToolId::SelectShape` in `PathSelection` mode.
pub fn render_select_shape_options_bar(
    ui: &mut Ui,
    props: SelectShapeOptionsProps,
    s: &Strings,
) -> SelectShapeOptionsOutcome {
    let mut out = SelectShapeOptionsOutcome::default();
    let p = sharp_palette(ui.ctx());

    if let Some(style) = props.style {
        out.action = render_vector_style_controls_bar(
            ui,
            "sel_shape",
            style,
            props.fg_color,
            props.bg_color,
            false,
            s,
        );

        toolbar_divider(ui);

        let ib = Vec2::new(24.0, 22.0);
        if sharp_icon_button(ui, PainterIcon::OrderFront, ib, false, s.vector_bring_front).clicked()
        {
            out.action = Some(UiSelectShapeAction::BringToFront);
        }
        if sharp_icon_button(ui, PainterIcon::OrderForward, ib, false, s.vector_raise).clicked() {
            out.action = Some(UiSelectShapeAction::Raise);
        }
        if sharp_icon_button(ui, PainterIcon::OrderBackward, ib, false, s.vector_lower).clicked() {
            out.action = Some(UiSelectShapeAction::Lower);
        }
        if sharp_icon_button(ui, PainterIcon::OrderBack, ib, false, s.vector_send_back).clicked() {
            out.action = Some(UiSelectShapeAction::SendToBack);
        }

        toolbar_divider(ui);

        if sharp_icon_button(ui, PainterIcon::Plus, ib, false, s.vector_tip_duplicate).clicked() {
            out.action = Some(UiSelectShapeAction::Duplicate);
        }
        if sharp_icon_button(ui, PainterIcon::Trash, ib, false, s.vector_tip_delete).clicked() {
            out.action = Some(UiSelectShapeAction::Delete);
        }
        if sharp_icon_button(
            ui,
            PainterIcon::MarqueeRect,
            ib,
            false,
            "Convert selected vector/text objects into a pixel selection",
        )
        .clicked()
        {
            out.action = Some(UiSelectShapeAction::ToSelection);
        }
        if sharp_icon_button(ui, PainterIcon::Transform, ib, false, s.menu_transform_each).clicked()
        {
            out.action = Some(UiSelectShapeAction::TransformEach);
        }
    } else {
        ui.label(egui::RichText::new("0").small().color(p.text_muted))
            .on_hover_text(s.vector_select_hint);
    }

    if props.show_stroke_brush {
        toolbar_divider(ui);
        if render_stroke_brush_button(
            ui,
            true,
            "Stroke selected vector paths (or all paths on layer) using the active Brush Style / 3-Slice Art Ribbon",
        ) {
            out.stroke_brush = true;
        }
    }

    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DirectSelectOptionsProps {
    pub sub_mode: UiEditPathSubMode,
    pub selected_node_count: usize,
    pub single_node_pos: Option<[f32; 2]>,
    pub has_segment: bool,
    pub style_summary: Option<UiVectorStyleSummary>,
    pub fg_color: [u8; 3],
    pub bg_color: [u8; 3],
    pub show_stroke_brush: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub struct DirectSelectOptionsOutcome {
    pub sub_mode_changed: Option<UiEditPathSubMode>,
    pub action: Option<UiDirectSelectAction>,
    pub style_action: Option<UiSelectShapeAction>,
    pub stroke_brush: bool,
}

/// Pure options bar for `ToolId::SelectShape` in `DirectSelection` (`Edit Path`) mode.
pub fn render_direct_select_options_bar(
    ui: &mut Ui,
    props: DirectSelectOptionsProps,
    s: &Strings,
) -> DirectSelectOptionsOutcome {
    let mut out = DirectSelectOptionsOutcome::default();
    let p = sharp_palette(ui.ctx());
    let has_nodes = props.selected_node_count > 0;
    let ib = Vec2::new(24.0, 22.0);

    for (mode, icon, tip) in [
        (
            UiEditPathSubMode::Select,
            PainterIcon::DirectSelect,
            s.tool_edit_path,
        ),
        (
            UiEditPathSubMode::AddNode,
            PainterIcon::NodeAdd,
            s.tool_edit_path_add,
        ),
        (
            UiEditPathSubMode::DeleteNode,
            PainterIcon::NodeDelete,
            s.tool_edit_path_delete,
        ),
        (
            UiEditPathSubMode::SlicePath,
            PainterIcon::PathSlice,
            s.tool_edit_path_slice,
        ),
        (
            UiEditPathSubMode::ConvertPoint,
            PainterIcon::NodeCusp,
            s.tool_edit_path_convert,
        ),
    ] {
        if sharp_icon_button(ui, icon, ib, props.sub_mode == mode, tip).clicked() {
            out.sub_mode_changed = Some(mode);
        }
    }
    toolbar_divider(ui);

    if let Some([nx, ny]) = props.single_node_pos
        && props.selected_node_count == 1
        && !props.has_segment
    {
        ui.label(
            egui::RichText::new(format!("{nx:.0}, {ny:.0}"))
                .monospace()
                .small()
                .color(p.text_secondary),
        )
        .on_hover_text("Selected anchor node coordinates (px)");
        toolbar_divider(ui);
    } else if props.has_segment {
        ui.label(egui::RichText::new("1 seg").small().color(p.text_secondary))
            .on_hover_text("Selected segment (Del = Break, Double-click = Split at cursor)");
        toolbar_divider(ui);
    } else if props.selected_node_count > 1 {
        ui.label(
            egui::RichText::new(format!("{}", props.selected_node_count))
                .small()
                .color(p.text_secondary),
        )
        .on_hover_text("Selected anchor nodes");
        toolbar_divider(ui);
    }

    if props.has_segment {
        if sharp_icon_button(
            ui,
            PainterIcon::SegmentToLine,
            ib,
            false,
            "Convert selected segment to a straight line",
        )
        .clicked()
        {
            out.action = Some(UiDirectSelectAction::SegmentToLine);
        }
        if sharp_icon_button(
            ui,
            PainterIcon::SegmentToCurve,
            ib,
            false,
            "Convert selected segment to an editable cubic Bézier curve",
        )
        .clicked()
        {
            out.action = Some(UiDirectSelectAction::SegmentToCurve);
        }
        if sharp_icon_button(
            ui,
            PainterIcon::SegmentSplit,
            ib,
            false,
            "Split segment at midpoint (or double-click segment to split at cursor)",
        )
        .clicked()
        {
            out.action = Some(UiDirectSelectAction::SplitSegment);
        }
        if sharp_icon_button(
            ui,
            PainterIcon::SegmentDetach,
            ib,
            false,
            "Detach segment as an independent open path",
        )
        .clicked()
        {
            out.action = Some(UiDirectSelectAction::DetachSegment);
        }
        if sharp_icon_button(
            ui,
            PainterIcon::SegmentBreak,
            ib,
            false,
            "Break / delete selected segment while keeping both anchor nodes (Del)",
        )
        .clicked()
        {
            out.action = Some(UiDirectSelectAction::BreakSegment);
        }
    } else {
        ui.add_enabled_ui(has_nodes, |ui| {
            if sharp_icon_button(
                ui,
                PainterIcon::NodeCorner,
                ib,
                false,
                "Convert selected anchor node(s) to sharp corner (collapse handles)",
            )
            .clicked()
            {
                out.action = Some(UiDirectSelectAction::SetNodeCorner);
            }
            if sharp_icon_button(ui, PainterIcon::NodeCusp, ib, false, s.ctx_cusp_node).clicked() {
                out.action = Some(UiDirectSelectAction::SetNodeCusp);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::NodeSmooth,
                ib,
                false,
                "Convert selected anchor node(s) to smooth mirrored tangents",
            )
            .clicked()
            {
                out.action = Some(UiDirectSelectAction::SetNodeSmooth);
            }
            if sharp_icon_button(ui, PainterIcon::PathSlice, ib, false, s.ctx_cut_at_node).clicked()
            {
                out.action = Some(UiDirectSelectAction::CutAtNode);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::SegmentSplit,
                ib,
                false,
                "Insert midpoint anchor node after selected node (de Casteljau)",
            )
            .clicked()
            {
                out.action = Some(UiDirectSelectAction::SplitSegment);
            }
            if props.selected_node_count == 2
                && sharp_icon_button(
                    ui,
                    PainterIcon::PathJoin,
                    ib,
                    false,
                    "Connect two selected open endpoint nodes with a segment",
                )
                .clicked()
            {
                out.action = Some(UiDirectSelectAction::JoinEndpoints);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::PathClose,
                ib,
                false,
                "Toggle open / closed path",
            )
            .clicked()
            {
                out.action = Some(UiDirectSelectAction::ToggleClosed);
            }
            if sharp_icon_button(
                ui,
                PainterIcon::Trash,
                ib,
                false,
                "Delete selected anchor node(s) (Del)",
            )
            .clicked()
            {
                out.action = Some(UiDirectSelectAction::DeleteNodes);
            }
        });
    }

    if let Some(style) = props.style_summary {
        toolbar_divider(ui);
        out.style_action = render_vector_style_controls_bar(
            ui,
            "edit_path",
            style,
            props.fg_color,
            props.bg_color,
            true,
            s,
        );
    }

    if props.show_stroke_brush {
        toolbar_divider(ui);
        if render_stroke_brush_button(
            ui,
            true,
            "Stroke selected vector paths (or all paths on layer) using the active Brush Style / 3-Slice Art Ribbon",
        ) {
            out.stroke_brush = true;
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLocale;

    #[test]
    fn options_toolbar_widgets_render_cleanly_in_en_and_vi() {
        let ctx = egui::Context::default();
        for loc in [UiLocale::En, UiLocale::Vi] {
            let s = Strings::for_locale(loc);
            let mut radius = 1u32;
            let mut sample_all = true;
            let mut unit = MeasureUnitUi::Mm;
            let mut fill = FillToolUiParams {
                tolerance: 32,
                grow_px: 1,
                contiguous: true,
                sample_all_layers: false,
                use_bg_color: true,
            };
            let mut sel = SelectionOptionsUiState {
                marquee_ellipse_mode: false,
                lasso_mode: UiLassoMode::Magnetic,
                magnetic_width_px: 12,
                magic_wand_mode: UiMagicWandMode::QuickSelection,
                selection_op: UiSelectionOp::Replace,
                wand_tolerance: 32,
                wand_contiguous: true,
                wand_sample_all_layers: false,
                anti_alias: true,
                feather_px: 2.0,
                quick_select_radius: 24.0,
                quick_select_tolerance: 18.0,
                quick_select_edge_sensitivity: 0.6,
            };
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.horizontal(|ui| {
                    render_eyedropper_options_bar(ui, &mut radius, &mut sample_all, &s);
                    let cleared = render_measure_options_bar(
                        ui,
                        &mut unit,
                        Some(([0.0, 0.0], [72.0, 0.0])),
                        72.0,
                        &s,
                    );
                    assert!(!cleared);
                    render_fill_options_bar(ui, &mut fill, &s);
                    let nav = render_zoom_options_bar(ui, false, true, &s);
                    assert!(!nav.zoom_fit);
                    let rot = render_rotate_view_options_bar(ui, 15.0, &s);
                    assert!(rot.set_angle_deg.is_none());
                    render_selection_options_bar(ui, UiSelectionToolKind::MagicWand, &mut sel, &s);
                    render_selection_options_bar(ui, UiSelectionToolKind::Lasso, &mut sel, &s);
                    render_brush_scalars_and_symmetry_bar(
                        ui,
                        BrushScalarsUiProps {
                            eraser_active: false,
                            brush_size: 24,
                            hardness: 80,
                            opacity: 100,
                            flow: 100,
                            smoothing_pct: 25,
                            symmetry_mode: UiSymmetryMode::Radial,
                            radial_segments: 6,
                            has_active_doc: true,
                        },
                        &s,
                    );
                });
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn measure_metrics_converts_px_inches_and_mm() {
        let px = compute_measure_metrics([0.0, 0.0], [72.0, 0.0], 72.0, MeasureUnitUi::Px);
        assert!((px.dist - 72.0).abs() < 1e-3);
        let inch = compute_measure_metrics([0.0, 0.0], [72.0, 0.0], 72.0, MeasureUnitUi::In);
        assert!((inch.dist - 1.0).abs() < 1e-3);
        let mm = compute_measure_metrics([0.0, 0.0], [72.0, 0.0], 72.0, MeasureUnitUi::Mm);
        assert!((mm.dist - 25.4).abs() < 1e-3);
    }

    #[test]
    fn all_extracted_tool_option_bars_render_cleanly_in_en_and_vi() {
        let ctx = egui::Context::default();
        let stops = [
            UiGradientStop {
                pos: 0.0,
                color: [0, 0, 0],
                alpha: 1.0,
            },
            UiGradientStop {
                pos: 1.0,
                color: [255, 255, 255],
                alpha: 1.0,
            },
        ];
        let builtins = [GradientPresetEntry {
            name: "FG to BG".to_owned(),
            stops: stops.to_vec(),
        }];
        let pat_opts = [(0usize, "Checker"), (1usize, "Dots")];
        let style_summary = UiVectorStyleSummary {
            fill_on: true,
            current_fill: Some([40, 120, 220, 255]),
            current_grad: None,
            stroke_on: true,
            current_stroke: Some([20, 20, 20, 255]),
            stroke_width: 3.0,
            dash_preset: 1,
            stroke_align: UiVectorStrokeAlign::Center,
            fill_rule: UiVectorFillRule::NonZero,
        };

        for loc in [UiLocale::En, UiLocale::Vi] {
            let s = Strings::for_locale(loc);
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let crop = render_crop_options_bar(
                            ui,
                            CropOptionsProps {
                                doc_width: 800,
                                doc_height: 600,
                                aspect_mode: UiCropAspectMode::Ratio4x3,
                                delete_cropped_pixels: false,
                                rect: Some([10, 10, 410, 310]),
                            },
                            &s,
                        );
                        assert!(!crop.apply && !crop.cancel);
                    });
                    ui.horizontal(|ui| {
                        let mv = render_move_options_bar(
                            ui,
                            MoveOptionsProps {
                                unit_count: 3,
                                align_to_canvas: false,
                            },
                            &s,
                        );
                        assert!(mv.start_transform.is_none());
                    });
                    ui.horizontal(|ui| {
                        let grad = render_gradient_options_bar(
                            ui,
                            GradientOptionsProps {
                                stops: &stops,
                                active_label: "FG to BG",
                                active_preset: GradientPresetRef::BuiltIn(0),
                                builtins: &builtins,
                                customs: &[],
                                kind: UiGradientKind::Linear,
                                repeat: UiGradientRepeat::None,
                                blend_mode: UiGradientBlendMode::Normal,
                                opacity_pct: 100.0,
                                reverse: false,
                                dither: true,
                                editor_open: false,
                                manager_open: false,
                                has_live_draft: true,
                            },
                            &s,
                        );
                        assert!(!grad.apply && !grad.cancel);
                    });
                    ui.horizontal(|ui| {
                        let shape = render_shape_options_bar(
                            ui,
                            ShapeOptionsProps {
                                target: UiVectorDrawTarget::VectorLayer,
                                kind: UiShapeKind::RoundedRect,
                                fill_enabled: true,
                                stroke_enabled: true,
                                stroke_width: 3.0,
                                corner_radius: 12.0,
                                sides: 5,
                            },
                            &s,
                        );
                        assert!(shape.kind_changed.is_none());
                    });
                    ui.horizontal(|ui| {
                        let pen = render_pen_options_bar(
                            ui,
                            PenOptionsProps {
                                target: UiVectorDrawTarget::VectorLayer,
                                mode: UiPenMode::DrawCurve,
                                fill_enabled: false,
                                stroke_enabled: true,
                                stroke_width: 3.0,
                                can_finish_draft: true,
                                has_vector_paths: true,
                            },
                            &s,
                        );
                        assert!(!pen.commit_draft && !pen.stroke_brush);
                    });
                    ui.horizontal(|ui| {
                        let clone = render_clone_options_bar(
                            ui,
                            CloneOptionsProps {
                                mode: UiCloneMode::PatternStamp,
                                brush_size: 32,
                                brush_hardness: 75,
                                brush_opacity: 100,
                                aligned: true,
                                sample_all_layers: false,
                                source_pos: Some([120.0, 80.0]),
                                pattern_index: 0,
                                pattern_options: &pat_opts,
                                pattern_scale_pct: 100.0,
                            },
                            &s,
                        );
                        assert!(clone.mode_changed.is_none());
                    });
                    ui.horizontal(|ui| {
                        let blur = render_blur_options_bar(
                            ui,
                            BlurOptionsProps {
                                mode: UiBlurMode::Smudge,
                                brush_size: 24,
                                brush_hardness: 50,
                                strength: 60,
                            },
                            &s,
                        );
                        assert!(blur.strength_changed.is_none());
                    });
                    ui.horizontal(|ui| {
                        let dodge = render_dodge_options_bar(
                            ui,
                            DodgeOptionsProps {
                                mode: UiDodgeToolMode::Dodge,
                                range: UiToneRange::Midtones,
                                brush_size: 28,
                                brush_hardness: 40,
                                exposure: 45,
                            },
                            &s,
                        );
                        assert!(dodge.exposure_changed.is_none());
                    });
                    ui.horizontal(|ui| {
                        let font_opts = embedded_font_family_options();
                        let txt = render_text_options_bar(
                            ui,
                            TextOptionsProps {
                                font_key: "noto_sans",
                                font_options: &font_opts,
                                system_fonts_loading: false,
                                font_size: 48.0,
                                bold: true,
                                italic: false,
                                fill_color: [220, 40, 40],
                                outline_enabled: true,
                                outline_color: [0, 0, 0],
                                outline_width: 2.0,
                                fg_color: [220, 40, 40],
                                bg_color: [255, 255, 255],
                                align: UiTextAlign::Center,
                                has_draft: true,
                            },
                            &s,
                        );
                        assert!(!txt.commit && !txt.cancel);
                    });
                    ui.horizontal(|ui| {
                        let sel = render_select_shape_options_bar(
                            ui,
                            SelectShapeOptionsProps {
                                style: Some(style_summary),
                                fg_color: [0, 0, 0],
                                bg_color: [255, 255, 255],
                                show_stroke_brush: true,
                            },
                            &s,
                        );
                        assert!(sel.action.is_none());
                    });
                    ui.horizontal(|ui| {
                        let direct = render_direct_select_options_bar(
                            ui,
                            DirectSelectOptionsProps {
                                sub_mode: UiEditPathSubMode::Select,
                                selected_node_count: 2,
                                single_node_pos: None,
                                has_segment: false,
                                style_summary: Some(style_summary),
                                fg_color: [0, 0, 0],
                                bg_color: [255, 255, 255],
                                show_stroke_brush: true,
                            },
                            &s,
                        );
                        assert!(direct.action.is_none());
                    });
                });
            });
            out.textures_delta.clear();
        }
    }

    #[test]
    fn crop_and_move_and_select_shape_click_interactions_emit_outcomes() {
        let ctx = egui::Context::default();
        let s = Strings::for_locale(UiLocale::En);
        let mut crop_apply_rect = None;
        let mut move_flip_rect = None;
        let mut text_commit_rect = None;

        // Pass 1: discover button screen positions.
        let mut out1 = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.horizontal(|ui| {
                render_crop_options_bar(
                    ui,
                    CropOptionsProps {
                        doc_width: 400,
                        doc_height: 300,
                        aspect_mode: UiCropAspectMode::Free,
                        delete_cropped_pixels: false,
                        rect: Some([0, 0, 200, 150]),
                    },
                    &s,
                );
                // First icon button in crop is Apply (Check).
                crop_apply_rect = Some(ui.min_rect());
            });
            ui.horizontal(|ui| {
                render_move_options_bar(
                    ui,
                    MoveOptionsProps {
                        unit_count: 2,
                        align_to_canvas: false,
                    },
                    &s,
                );
                move_flip_rect = Some(ui.min_rect());
            });
            ui.horizontal(|ui| {
                let font_opts = embedded_font_family_options();
                render_text_options_bar(
                    ui,
                    TextOptionsProps {
                        font_key: "noto_sans",
                        font_options: &font_opts,
                        system_fonts_loading: false,
                        font_size: 24.0,
                        bold: false,
                        italic: false,
                        fill_color: [0, 0, 0],
                        outline_enabled: false,
                        outline_color: [255, 255, 255],
                        outline_width: 2.0,
                        fg_color: [0, 0, 0],
                        bg_color: [255, 255, 255],
                        align: UiTextAlign::Left,
                        has_draft: true,
                    },
                    &s,
                );
                text_commit_rect = Some(ui.min_rect());
            });
        });
        out1.textures_delta.clear();

        // Click the "Apply Crop" icon button near the end of crop bar (2nd-to-last icon button).
        let crop_rect = crop_apply_rect.unwrap();
        let apply_pos = egui::pos2(crop_rect.right() - 36.0, crop_rect.center().y);
        let click_input = egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(apply_pos),
                egui::Event::PointerButton {
                    pos: apply_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: apply_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut saw_crop_apply = false;
        let mut out2 = ctx.run_ui(click_input, |ui| {
            ui.horizontal(|ui| {
                let crop = render_crop_options_bar(
                    ui,
                    CropOptionsProps {
                        doc_width: 400,
                        doc_height: 300,
                        aspect_mode: UiCropAspectMode::Free,
                        delete_cropped_pixels: false,
                        rect: Some([0, 0, 200, 150]),
                    },
                    &s,
                );
                saw_crop_apply = crop.apply;
            });
        });
        out2.textures_delta.clear();
        assert!(
            saw_crop_apply,
            "clicking Apply Crop button should emit apply=true"
        );

        // Click the "Delete Cropped" checkbox on crop bar and verify toggle outcome.
        let cb_pos = egui::pos2(crop_rect.left() + 115.0, crop_rect.center().y);
        let cb_input = egui::RawInput {
            events: vec![
                egui::Event::PointerMoved(cb_pos),
                egui::Event::PointerButton {
                    pos: cb_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: cb_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut saw_delete_toggle = None;
        let mut out3 = ctx.run_ui(cb_input, |ui| {
            ui.horizontal(|ui| {
                let crop = render_crop_options_bar(
                    ui,
                    CropOptionsProps {
                        doc_width: 400,
                        doc_height: 300,
                        aspect_mode: UiCropAspectMode::Free,
                        delete_cropped_pixels: false,
                        rect: Some([0, 0, 200, 150]),
                    },
                    &s,
                );
                saw_delete_toggle = crop.delete_cropped_changed;
            });
        });
        out3.textures_delta.clear();
        assert_eq!(saw_delete_toggle, Some(true));

        // Verify UiCropAspectMode ratio math.
        assert_eq!(UiCropAspectMode::Free.ratio(800, 600), None);
        assert!((UiCropAspectMode::Original.ratio(800, 400).unwrap() - 2.0).abs() < 1e-4);
        assert!((UiCropAspectMode::Square1x1.ratio(800, 600).unwrap() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn text_options_bar_supports_custom_fonts_and_fill_outline_swatches() {
        let ctx = egui::Context::default();
        let s = Strings::for_locale(UiLocale::En);
        let mut custom_opts = embedded_font_family_options();
        custom_opts.push(FontFamilyOption::system("Custom Test Sans"));

        let mut bar_rect = None;
        let mut out1 = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.horizontal(|ui| {
                let txt = render_text_options_bar(
                    ui,
                    TextOptionsProps {
                        font_key: "sys:Pending Font",
                        font_options: &custom_opts,
                        system_fonts_loading: true,
                        font_size: 32.0,
                        bold: false,
                        italic: false,
                        fill_color: [20, 120, 220],
                        outline_enabled: true,
                        outline_color: [240, 200, 40],
                        outline_width: 3.0,
                        fg_color: [10, 20, 30],
                        bg_color: [250, 240, 230],
                        align: UiTextAlign::Left,
                        has_draft: true,
                    },
                    &s,
                );
                assert!(txt.font_key_changed.is_none());
                assert!(txt.fill_color_changed.is_none());
                assert!(txt.outline_color_changed.is_none());
                bar_rect = Some(ui.min_rect());
            });
        });
        out1.textures_delta.clear();
        assert!(bar_rect.is_some_and(|r| r.width() > 250.0));
    }
}
