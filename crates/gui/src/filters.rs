//! Unified Filter & Adjustment dialog state, target resolution helpers, and studio controls.

use std::collections::HashMap;

use egui::{RichText, Stroke, Ui, Vec2};
use painter_core::engine::{
    AddNoiseFilter, ApplyOptions, ApplyTarget, BoxBlurFilter, BrightnessContrastFilter,
    ChannelTarget, ColorBalanceFilter, CurvesFilter, EditBlockReason, FilterPreviewSession,
    GaussianBlurFilter, GradientMapFilter, HighPassFilter, Histogram256, HslFilter, LevelsFilter,
    MotionBlurFilter, PixelFilter, PosterizeFilter, ResolvedTargets, SharpenFilter,
    SurfaceBlurFilter, ThresholdFilter, UnsharpMaskFilter,
};
use painter_protocol::DocumentTab;
use painter_ui_components::{
    ApplyTargetLabels, SharpDialogState, Strings, UiApplyTarget, UiChannelTarget, UiGradientStop,
    apply_target_bar, curves_editor_widget, levels_histogram_widget, paint_gradient_swatch,
    setting_row, sharp_checkbox, sharp_dropdown, sharp_inline_slider_row, sharp_palette,
    sharp_scrubber, sharp_segmented_control,
};

/// Map a structured `EditBlockReason` to its localized studio message.
pub fn block_reason_message(s: &Strings, reason: EditBlockReason) -> &'static str {
    match reason {
        EditBlockReason::NoDocument => "No active document",
        EditBlockReason::NoActiveLayer => s.block_no_editable_layers,
        EditBlockReason::LayerLocked => s.block_layer_locked,
        EditBlockReason::LayerHidden => s.block_layer_hidden,
        EditBlockReason::NonRasterLayer => s.block_non_raster_layer,
        EditBlockReason::GroupNotPaintable => s.block_group_not_paintable,
        EditBlockReason::NoActiveSelection => s.block_no_active_selection,
        EditBlockReason::NoEditableLayers => s.block_no_editable_layers,
    }
}

pub fn to_ui_apply_target(target: ApplyTarget) -> UiApplyTarget {
    match target {
        ApplyTarget::ActiveLayer => UiApplyTarget::ActiveLayer,
        ApplyTarget::AllLayers => UiApplyTarget::AllLayers,
        ApplyTarget::SelectionMask => UiApplyTarget::SelectionMask,
    }
}

pub fn from_ui_apply_target(target: UiApplyTarget) -> ApplyTarget {
    match target {
        UiApplyTarget::ActiveLayer => ApplyTarget::ActiveLayer,
        UiApplyTarget::AllLayers => ApplyTarget::AllLayers,
        UiApplyTarget::SelectionMask => ApplyTarget::SelectionMask,
    }
}

pub fn to_ui_channel_target(channel: ChannelTarget) -> UiChannelTarget {
    match channel {
        ChannelTarget::Rgb => UiChannelTarget::Rgb,
        ChannelTarget::Red => UiChannelTarget::Red,
        ChannelTarget::Green => UiChannelTarget::Green,
        ChannelTarget::Blue => UiChannelTarget::Blue,
    }
}

pub fn from_ui_channel_target(channel: UiChannelTarget) -> ChannelTarget {
    match channel {
        UiChannelTarget::Rgb => ChannelTarget::Rgb,
        UiChannelTarget::Red => ChannelTarget::Red,
        UiChannelTarget::Green => ChannelTarget::Green,
        UiChannelTarget::Blue => ChannelTarget::Blue,
    }
}

/// Interactive filter & adjustment dialog variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterDialogKind {
    BrightnessContrast,
    Hsl,
    Levels,
    Curves,
    GaussianBlur,
    Sharpen,
    BoxBlur,
    MotionBlur,
    SurfaceBlur,
    UnsharpMask,
    HighPass,
    AddNoise,
    ColorBalance,
    Threshold,
    Posterize,
    GradientMap,
}

impl FilterDialogKind {
    pub fn dialog_id(self) -> &'static str {
        match self {
            Self::BrightnessContrast => "filter_brightness_contrast",
            Self::Hsl => "filter_hsl",
            Self::Levels => "filter_levels",
            Self::Curves => "filter_curves",
            Self::GaussianBlur => "filter_gaussian_blur",
            Self::Sharpen => "filter_sharpen",
            Self::BoxBlur => "filter_box_blur",
            Self::MotionBlur => "filter_motion_blur",
            Self::SurfaceBlur => "filter_surface_blur",
            Self::UnsharpMask => "filter_unsharp_mask",
            Self::HighPass => "filter_high_pass",
            Self::AddNoise => "filter_add_noise",
            Self::ColorBalance => "filter_color_balance",
            Self::Threshold => "filter_threshold",
            Self::Posterize => "filter_posterize",
            Self::GradientMap => "filter_gradient_map",
        }
    }

    pub fn title(self, s: &Strings) -> &str {
        match self {
            Self::BrightnessContrast => s.menu_brightness_contrast,
            Self::Hsl => s.menu_hsl,
            Self::Levels => s.menu_levels,
            Self::Curves => s.menu_curves,
            Self::GaussianBlur => s.menu_gaussian_blur,
            Self::Sharpen => s.menu_sharpen,
            Self::BoxBlur => s.menu_box_blur,
            Self::MotionBlur => s.menu_motion_blur,
            Self::SurfaceBlur => s.menu_surface_blur,
            Self::UnsharpMask => s.menu_unsharp_mask,
            Self::HighPass => s.menu_high_pass,
            Self::AddNoise => s.menu_add_noise,
            Self::ColorBalance => s.menu_color_balance,
            Self::Threshold => s.menu_threshold,
            Self::Posterize => s.menu_posterize,
            Self::GradientMap => s.menu_gradient_map,
        }
    }

    pub fn supports_selection_mask(self) -> bool {
        !matches!(
            self,
            Self::Hsl | Self::AddNoise | Self::ColorBalance | Self::GradientMap
        )
    }

    pub fn initial_size(self) -> Vec2 {
        match self {
            Self::HighPass | Self::Threshold | Self::Posterize => Vec2::new(430.0, 220.0),
            Self::BrightnessContrast
            | Self::GaussianBlur
            | Self::Sharpen
            | Self::MotionBlur
            | Self::SurfaceBlur => Vec2::new(430.0, 260.0),
            Self::Hsl | Self::BoxBlur | Self::AddNoise | Self::GradientMap => {
                Vec2::new(430.0, 290.0)
            }
            Self::UnsharpMask => Vec2::new(430.0, 310.0),
            Self::ColorBalance => Vec2::new(440.0, 350.0),
            Self::Levels => Vec2::new(450.0, 380.0),
            Self::Curves => Vec2::new(450.0, 420.0),
        }
    }

    pub fn min_size(self) -> Vec2 {
        match self {
            Self::Levels | Self::Curves => Vec2::new(380.0, 320.0),
            Self::ColorBalance => Vec2::new(380.0, 300.0),
            _ => Vec2::new(360.0, 220.0),
        }
    }
}

/// Parameter state for each interactive filter dialog.
#[derive(Debug, Clone)]
pub enum FilterDialogParams {
    BrightnessContrast(BrightnessContrastFilter),
    Hsl(HslFilter),
    Levels(LevelsFilter),
    Curves(CurvesFilter),
    GaussianBlur {
        filter: GaussianBlurFilter,
        link_axes: bool,
    },
    Sharpen(SharpenFilter),
    BoxBlur {
        filter: BoxBlurFilter,
        link_axes: bool,
    },
    MotionBlur(MotionBlurFilter),
    SurfaceBlur(SurfaceBlurFilter),
    UnsharpMask(UnsharpMaskFilter),
    HighPass(HighPassFilter),
    AddNoise(AddNoiseFilter),
    ColorBalance {
        filter: ColorBalanceFilter,
        active_tone: u8,
    },
    Threshold(ThresholdFilter),
    Posterize(PosterizeFilter),
    GradientMap {
        filter: GradientMapFilter,
        preset_idx: usize,
    },
}

fn gradient_map_for_preset(idx: usize) -> GradientMapFilter {
    match idx {
        1 => GradientMapFilter::preset_black_white(),
        2 => GradientMapFilter::preset_sepia(),
        3 => GradientMapFilter::preset_cyber_teal(),
        _ => GradientMapFilter::preset_duotone_sunset(),
    }
}

impl FilterDialogParams {
    pub fn for_open(kind: FilterDialogKind) -> Self {
        match kind {
            FilterDialogKind::BrightnessContrast => {
                Self::BrightnessContrast(BrightnessContrastFilter::default())
            }
            FilterDialogKind::Hsl => Self::Hsl(HslFilter::default()),
            FilterDialogKind::Levels => Self::Levels(LevelsFilter::default()),
            FilterDialogKind::Curves => Self::Curves(CurvesFilter::default()),
            FilterDialogKind::GaussianBlur => Self::GaussianBlur {
                filter: GaussianBlurFilter {
                    radius_x: 3.0,
                    radius_y: 3.0,
                },
                link_axes: true,
            },
            FilterDialogKind::Sharpen => Self::Sharpen(SharpenFilter {
                amount: 1.0,
                radius: 1.0,
                threshold: 0,
            }),
            FilterDialogKind::BoxBlur => Self::BoxBlur {
                filter: BoxBlurFilter::default(),
                link_axes: true,
            },
            FilterDialogKind::MotionBlur => Self::MotionBlur(MotionBlurFilter::default()),
            FilterDialogKind::SurfaceBlur => Self::SurfaceBlur(SurfaceBlurFilter::default()),
            FilterDialogKind::UnsharpMask => Self::UnsharpMask(UnsharpMaskFilter::default()),
            FilterDialogKind::HighPass => Self::HighPass(HighPassFilter::default()),
            FilterDialogKind::AddNoise => Self::AddNoise(AddNoiseFilter::default()),
            FilterDialogKind::ColorBalance => Self::ColorBalance {
                filter: ColorBalanceFilter::default(),
                active_tone: 1,
            },
            FilterDialogKind::Threshold => Self::Threshold(ThresholdFilter::default()),
            FilterDialogKind::Posterize => Self::Posterize(PosterizeFilter::default()),
            FilterDialogKind::GradientMap => Self::GradientMap {
                filter: GradientMapFilter::preset_duotone_sunset(),
                preset_idx: 0,
            },
        }
    }

    pub fn reset_to_identity(&mut self) {
        match self {
            Self::BrightnessContrast(f) => *f = BrightnessContrastFilter::default(),
            Self::Hsl(f) => *f = HslFilter::default(),
            Self::Levels(f) => *f = LevelsFilter::default(),
            Self::Curves(f) => *f = CurvesFilter::default(),
            Self::GaussianBlur { filter, link_axes } => {
                filter.radius_x = 0.0;
                filter.radius_y = 0.0;
                *link_axes = true;
            }
            Self::Sharpen(f) => {
                f.amount = 0.0;
                f.radius = 1.0;
                f.threshold = 0;
            }
            Self::BoxBlur { filter, link_axes } => {
                filter.radius_x = 0.0;
                filter.radius_y = 0.0;
                filter.iterations = 1;
                *link_axes = true;
            }
            Self::MotionBlur(f) => {
                f.angle_deg = 0.0;
                f.distance = 0.0;
            }
            Self::SurfaceBlur(f) => {
                f.radius = 0;
                f.threshold = 20;
            }
            Self::UnsharpMask(f) => {
                f.amount = 0.0;
                f.radius = 1.5;
                f.threshold = 0;
            }
            Self::HighPass(f) => *f = HighPassFilter::default(),
            Self::AddNoise(f) => {
                f.amount = 0.0;
                f.monochromatic = false;
                f.seed = 1337;
            }
            Self::ColorBalance {
                filter,
                active_tone,
            } => {
                *filter = ColorBalanceFilter::default();
                *active_tone = 1;
            }
            Self::Threshold(f) => *f = ThresholdFilter::default(),
            Self::Posterize(f) => *f = PosterizeFilter::default(),
            Self::GradientMap { filter, preset_idx } => {
                *preset_idx = 0;
                *filter = GradientMapFilter::preset_duotone_sunset();
            }
        }
    }

    pub fn as_filter(&self) -> &dyn PixelFilter {
        match self {
            Self::BrightnessContrast(f) => f,
            Self::Hsl(f) => f,
            Self::Levels(f) => f,
            Self::Curves(f) => f,
            Self::GaussianBlur { filter, .. } => filter,
            Self::Sharpen(f) => f,
            Self::BoxBlur { filter, .. } => filter,
            Self::MotionBlur(f) => f,
            Self::SurfaceBlur(f) => f,
            Self::UnsharpMask(f) => f,
            Self::HighPass(f) => f,
            Self::AddNoise(f) => f,
            Self::ColorBalance { filter, .. } => filter,
            Self::Threshold(f) => f,
            Self::Posterize(f) => f,
            Self::GradientMap { filter, .. } => filter,
        }
    }
}

/// Active interactive filter dialog state held by `PainterGuiApp`.
pub struct ActiveFilterDialog {
    pub doc_id: u64,
    pub kind: FilterDialogKind,
    pub params: FilterDialogParams,
    pub dialog_state: SharpDialogState,
    pub live_preview: bool,
    pub apply_options: ApplyOptions,
    pub session: Option<FilterPreviewSession>,
    pub histogram: Histogram256,
    pub block_reason: Option<EditBlockReason>,
    pub target_summary: String,
    pub target_layer_ids: Vec<u64>,
}

impl ActiveFilterDialog {
    pub fn new(
        doc_id: u64,
        kind: FilterDialogKind,
        mut apply_options: ApplyOptions,
        live_preview: bool,
    ) -> Self {
        if !kind.supports_selection_mask() && apply_options.target == ApplyTarget::SelectionMask {
            apply_options.target = ApplyTarget::ActiveLayer;
        }
        Self {
            doc_id,
            kind,
            params: FilterDialogParams::for_open(kind),
            dialog_state: SharpDialogState::new(kind.initial_size(), kind.min_size()),
            live_preview,
            apply_options,
            session: None,
            histogram: Histogram256::default(),
            block_reason: None,
            target_summary: String::new(),
            target_layer_ids: Vec::new(),
        }
    }
}

/// Build a concise human-readable summary of resolved targets for the dialog status line.
pub fn format_target_summary(doc: &DocumentTab, resolved: &ResolvedTargets, s: &Strings) -> String {
    if resolved.target_selection_mask {
        return s.apply_selection_mask.to_owned();
    }
    let count = resolved.layer_ids.len();
    let base = if count == 1 {
        let name = doc
            .layers
            .iter()
            .find(|l| l.id == resolved.layer_ids[0])
            .map(|l| l.name.as_str())
            .unwrap_or("Layer");
        format!("{}: {name}", s.apply_active_layer)
    } else {
        format!("{}: {count} layers", s.apply_all_layers)
    };
    let mut notes = Vec::new();
    if resolved.effective_clip {
        notes.push(s.clip_to_selection.to_owned());
    }
    let skipped = resolved.skipped_non_raster + resolved.skipped_locked_or_hidden;
    if skipped > 0 {
        notes.push(format!("{skipped} skipped"));
    }
    if notes.is_empty() {
        base
    } else {
        format!("{base} ({})", notes.join(", "))
    }
}

/// Temporarily borrow targeted layer pixel buffers from `layer_pixels` (`HashMap<u64, (u32, u32, Vec<u8>)>`)
/// into a `HashMap<u64, Vec<u8>>` with zero buffer copies, invoke `f`, and move buffers back.
pub fn with_borrowed_layer_buffers<R>(
    layer_pixels: &mut HashMap<u64, (u32, u32, Vec<u8>)>,
    target_ids: &[u64],
    doc_width: u32,
    doc_height: u32,
    f: impl FnOnce(&mut HashMap<u64, Vec<u8>>) -> R,
) -> R {
    let byte_len = (doc_width as usize) * (doc_height as usize) * 4;
    let mut temp: HashMap<u64, Vec<u8>> = HashMap::with_capacity(target_ids.len());
    for &lid in target_ids {
        let entry = layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc_width, doc_height, vec![0u8; byte_len]));
        let buf = std::mem::take(&mut entry.2);
        temp.insert(lid, buf);
    }
    let result = f(&mut temp);
    for (lid, buf) in temp {
        if let Some(entry) = layer_pixels.get_mut(&lid) {
            entry.2 = buf;
        }
    }
    result
}

fn histogram_bins_for_channel(hist: &Histogram256, channel: ChannelTarget) -> &[u32; 256] {
    match channel {
        ChannelTarget::Rgb => &hist.luma,
        ChannelTarget::Red => &hist.r,
        ChannelTarget::Green => &hist.g,
        ChannelTarget::Blue => &hist.b,
    }
}

fn render_channel_selector(ui: &mut Ui, channel: &mut ChannelTarget, s: &Strings) -> bool {
    let p = sharp_palette(ui.ctx());
    let mut ui_ch = to_ui_channel_target(*channel);
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(RichText::new(s.channel).color(p.text_secondary));
        let options = [
            (UiChannelTarget::Rgb, s.channel_rgb),
            (UiChannelTarget::Red, s.channel_red),
            (UiChannelTarget::Green, s.channel_green),
            (UiChannelTarget::Blue, s.channel_blue),
        ];
        let seg_w = ui.available_width().max(180.0);
        ui.allocate_ui(Vec2::new(seg_w, 22.0), |ui| {
            ui.set_width(seg_w);
            if sharp_segmented_control(ui, &mut ui_ch, &options, 22.0) {
                *channel = from_ui_channel_target(ui_ch);
                changed = true;
            }
        });
    });
    changed
}

fn render_labeled_slider(
    ui: &mut Ui,
    label: &str,
    id_salt: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    suffix: &str,
) -> bool {
    let p = sharp_palette(ui.ctx());
    ui.label(RichText::new(label).color(p.text_secondary));
    let (changed, _committed) = sharp_inline_slider_row(ui, id_salt, value, range, suffix);
    changed
}

/// Render the Target Scope Bar and filter-specific controls inside `sharp_modal_dialog`.
/// Returns `(target_changed, params_changed)`.
#[allow(clippy::too_many_arguments)]
pub fn render_filter_dialog_body(
    ui: &mut Ui,
    kind: FilterDialogKind,
    apply_options: &mut ApplyOptions,
    params: &mut FilterDialogParams,
    histogram: &Histogram256,
    is_blocked: bool,
    target_summary: &str,
    has_selection: bool,
    s: &Strings,
) -> (bool, bool) {
    let p = sharp_palette(ui.ctx());
    let labels = ApplyTargetLabels {
        apply_to: s.apply_to,
        active_layer: s.apply_active_layer,
        all_layers: s.apply_all_layers,
        selection_mask: s.apply_selection_mask,
        clip_to_selection: s.clip_to_selection,
    };

    let mut ui_target = to_ui_apply_target(apply_options.target);
    let target_changed = apply_target_bar(
        ui,
        &mut ui_target,
        &mut apply_options.clip_to_selection,
        has_selection,
        kind.supports_selection_mask(),
        target_summary,
        is_blocked,
        &labels,
    );
    if target_changed {
        apply_options.target = from_ui_apply_target(ui_target);
    }

    ui.add_space(6.0);
    let targeting_mask = apply_options.target == ApplyTarget::SelectionMask;
    let mut params_changed = false;

    ui.add_enabled_ui(!is_blocked, |ui| match params {
        FilterDialogParams::BrightnessContrast(f) => {
            if render_labeled_slider(
                ui,
                s.brightness,
                "bc_brightness",
                &mut f.brightness,
                -100.0..=100.0,
                "",
            ) {
                params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                s.contrast,
                "bc_contrast",
                &mut f.contrast,
                -100.0..=100.0,
                "",
            ) {
                params_changed = true;
            }
        }
        FilterDialogParams::Hsl(f) => {
            if render_labeled_slider(ui, s.hue, "hsl_hue", &mut f.hue_deg, -180.0..=180.0, "°") {
                params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                s.saturation,
                "hsl_saturation",
                &mut f.saturation,
                -100.0..=100.0,
                "",
            ) {
                params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                s.lightness,
                "hsl_lightness",
                &mut f.lightness,
                -100.0..=100.0,
                "",
            ) {
                params_changed = true;
            }
        }
        FilterDialogParams::Levels(f) => {
            if !targeting_mask {
                if render_channel_selector(ui, &mut f.channel, s) {
                    params_changed = true;
                }
                ui.add_space(6.0);
            }
            let bins = histogram_bins_for_channel(histogram, f.channel);
            if levels_histogram_widget(
                ui,
                bins,
                &mut f.in_black,
                &mut f.gamma,
                &mut f.in_white,
                &mut f.out_black,
                &mut f.out_white,
            ) {
                params_changed = true;
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: {} · {}: {:.2} · {}",
                        s.input_levels, f.in_black, s.gamma, f.gamma, f.in_white
                    ))
                    .small()
                    .color(p.text_secondary),
                );
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{}: {} – {}",
                        s.output_levels, f.out_black, f.out_white
                    ))
                    .small()
                    .color(p.text_secondary),
                );
            });
        }
        FilterDialogParams::Curves(f) => {
            if !targeting_mask {
                if render_channel_selector(ui, &mut f.channel, s) {
                    params_changed = true;
                }
                ui.add_space(6.0);
            }
            let bins = histogram_bins_for_channel(histogram, f.channel);
            let lut_preview = f.build_lut();
            if curves_editor_widget(ui, bins, &mut f.points, &lut_preview) {
                params_changed = true;
            }
            ui.add_space(4.0);
            ui.label(RichText::new(s.curves_hint).small().color(p.text_muted));
        }
        FilterDialogParams::GaussianBlur { filter, link_axes } => {
            let prev_x = filter.radius_x;
            let prev_y = filter.radius_y;
            if render_labeled_slider(
                ui,
                s.radius_x,
                "blur_radius_x",
                &mut filter.radius_x,
                0.0..=100.0,
                " px",
            ) {
                if *link_axes && (filter.radius_x - prev_x).abs() > 1e-4 {
                    filter.radius_y = filter.radius_x;
                }
                params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                s.radius_y,
                "blur_radius_y",
                &mut filter.radius_y,
                0.0..=100.0,
                " px",
            ) {
                if *link_axes && (filter.radius_y - prev_y).abs() > 1e-4 {
                    filter.radius_x = filter.radius_y;
                }
                params_changed = true;
            }
            ui.add_space(6.0);
            if sharp_checkbox(ui, link_axes, s.link_axes).changed() && *link_axes {
                filter.radius_y = filter.radius_x;
                params_changed = true;
            }
        }
        FilterDialogParams::Sharpen(f) => {
            let mut amount_pct = (f.amount * 100.0).clamp(0.0, 500.0);
            if render_labeled_slider(
                ui,
                s.amount,
                "sharpen_amount",
                &mut amount_pct,
                0.0..=500.0,
                "%",
            ) {
                f.amount = amount_pct / 100.0;
                params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                s.radius,
                "sharpen_radius",
                &mut f.radius,
                0.1..=20.0,
                " px",
            ) {
                params_changed = true;
            }
            ui.add_space(6.0);
            let mut threshold_f = f.threshold as f32;
            if render_labeled_slider(
                ui,
                s.threshold,
                "sharpen_threshold",
                &mut threshold_f,
                0.0..=255.0,
                "",
            ) {
                f.threshold = threshold_f.round().clamp(0.0, 255.0) as u8;
                params_changed = true;
            }
        }
        FilterDialogParams::BoxBlur { filter, link_axes } => {
            let prev_x = filter.radius_x;
            let prev_y = filter.radius_y;
            if render_labeled_slider(
                ui,
                s.radius_x,
                "box_blur_radius_x",
                &mut filter.radius_x,
                0.0..=100.0,
                " px",
            ) {
                if *link_axes && (filter.radius_x - prev_x).abs() > 1e-4 {
                    filter.radius_y = filter.radius_x;
                }
                params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                s.radius_y,
                "box_blur_radius_y",
                &mut filter.radius_y,
                0.0..=100.0,
                " px",
            ) {
                if *link_axes && (filter.radius_y - prev_y).abs() > 1e-4 {
                    filter.radius_x = filter.radius_y;
                }
                params_changed = true;
            }
            ui.add_space(6.0);
            let mut iters_f = filter.iterations as f32;
            if render_labeled_slider(
                ui,
                s.filter_iterations,
                "box_blur_iterations",
                &mut iters_f,
                1.0..=5.0,
                "",
            ) {
                filter.iterations = iters_f.round().clamp(1.0, 5.0) as u8;
                params_changed = true;
            }
            ui.add_space(6.0);
            if sharp_checkbox(ui, link_axes, s.link_axes).changed() && *link_axes {
                filter.radius_y = filter.radius_x;
                params_changed = true;
            }
        }
        FilterDialogParams::MotionBlur(f) => {
            if render_labeled_slider(
                ui,
                s.filter_angle,
                "motion_blur_angle",
                &mut f.angle_deg,
                -180.0..=180.0,
                "°",
            ) {
                params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                s.filter_distance,
                "motion_blur_distance",
                &mut f.distance,
                0.0..=200.0,
                " px",
            ) {
                params_changed = true;
            }
        }
        FilterDialogParams::SurfaceBlur(f) => {
            let mut radius_f = f.radius as f32;
            if render_labeled_slider(
                ui,
                s.radius,
                "surface_blur_radius",
                &mut radius_f,
                0.0..=25.0,
                " px",
            ) {
                f.radius = radius_f.round().clamp(0.0, 25.0) as u32;
                params_changed = true;
            }
            ui.add_space(6.0);
            let mut threshold_f = f.threshold as f32;
            if render_labeled_slider(
                ui,
                s.threshold,
                "surface_blur_threshold",
                &mut threshold_f,
                1.0..=255.0,
                "",
            ) {
                f.threshold = threshold_f.round().clamp(1.0, 255.0) as u8;
                params_changed = true;
            }
        }
        FilterDialogParams::UnsharpMask(f) => {
            let mut amount_pct = (f.amount * 100.0).clamp(0.0, 500.0);
            if render_labeled_slider(
                ui,
                s.amount,
                "usm_amount",
                &mut amount_pct,
                0.0..=500.0,
                "%",
            ) {
                f.amount = amount_pct / 100.0;
                params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(ui, s.radius, "usm_radius", &mut f.radius, 0.1..=50.0, " px") {
                params_changed = true;
            }
            ui.add_space(6.0);
            let mut threshold_f = f.threshold as f32;
            if render_labeled_slider(
                ui,
                s.threshold,
                "usm_threshold",
                &mut threshold_f,
                0.0..=255.0,
                "",
            ) {
                f.threshold = threshold_f.round().clamp(0.0, 255.0) as u8;
                params_changed = true;
            }
        }
        FilterDialogParams::HighPass(f) => {
            if render_labeled_slider(
                ui,
                s.radius,
                "high_pass_radius",
                &mut f.radius,
                0.1..=100.0,
                " px",
            ) {
                params_changed = true;
            }
        }
        FilterDialogParams::AddNoise(f) => {
            if render_labeled_slider(
                ui,
                s.amount,
                "add_noise_amount",
                &mut f.amount,
                0.0..=100.0,
                "%",
            ) {
                params_changed = true;
            }
            ui.add_space(6.0);
            let mut seed_f = (f.seed % 100_000) as f32;
            setting_row(ui, s.filter_seed, |ui| {
                let w = ui.available_width().max(80.0);
                if sharp_scrubber(ui, "", &mut seed_f, 0.0..=99_999.0, "", w) {
                    f.seed = seed_f.round().clamp(0.0, 99_999.0) as u32;
                    params_changed = true;
                }
            });
            ui.add_space(6.0);
            if sharp_checkbox(ui, &mut f.monochromatic, s.filter_monochromatic).changed() {
                params_changed = true;
            }
        }
        FilterDialogParams::ColorBalance {
            filter,
            active_tone,
        } => {
            let tone_options = [
                (0u8, s.filter_shadows),
                (1u8, s.filter_midtones),
                (2u8, s.filter_highlights),
            ];
            let seg_w = ui.available_width().max(180.0);
            ui.allocate_ui(Vec2::new(seg_w, 22.0), |ui| {
                ui.set_width(seg_w);
                sharp_segmented_control(ui, active_tone, &tone_options, 22.0);
            });
            ui.add_space(6.0);
            let (vals, id_cr, id_mg, id_yb) = match *active_tone {
                0 => (&mut filter.shadows, "cb_s_cr", "cb_s_mg", "cb_s_yb"),
                2 => (&mut filter.highlights, "cb_h_cr", "cb_h_mg", "cb_h_yb"),
                _ => (&mut filter.midtones, "cb_m_cr", "cb_m_mg", "cb_m_yb"),
            };
            if render_labeled_slider(ui, "Cyan – Red", id_cr, &mut vals[0], -100.0..=100.0, "") {
                params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(
                ui,
                "Magenta – Green",
                id_mg,
                &mut vals[1],
                -100.0..=100.0,
                "",
            ) {
                params_changed = true;
            }
            ui.add_space(6.0);
            if render_labeled_slider(ui, "Yellow – Blue", id_yb, &mut vals[2], -100.0..=100.0, "")
            {
                params_changed = true;
            }
            ui.add_space(6.0);
            if sharp_checkbox(ui, &mut filter.preserve_luminosity, s.filter_preserve_luma).changed()
            {
                params_changed = true;
            }
        }
        FilterDialogParams::Threshold(f) => {
            let mut level_f = f.level as f32;
            if render_labeled_slider(
                ui,
                s.filter_threshold_level,
                "threshold_level",
                &mut level_f,
                0.0..=255.0,
                "",
            ) {
                f.level = level_f.round().clamp(0.0, 255.0) as u8;
                params_changed = true;
            }
        }
        FilterDialogParams::Posterize(f) => {
            let mut levels_f = f.levels as f32;
            if render_labeled_slider(
                ui,
                s.filter_posterize_levels,
                "posterize_levels",
                &mut levels_f,
                2.0..=64.0,
                "",
            ) {
                f.levels = levels_f.round().clamp(2.0, 64.0) as u8;
                params_changed = true;
            }
        }
        FilterDialogParams::GradientMap { filter, preset_idx } => {
            let options = [
                (0usize, "Sunset"),
                (1usize, "Black & White"),
                (2usize, "Sepia"),
                (3usize, "Cyber Teal"),
            ];
            setting_row(ui, s.filter_gradient_preset, |ui| {
                let w = ui.available_width().max(120.0);
                if sharp_dropdown(ui, "gradient_map_preset", preset_idx, &options, w) {
                    let reverse = filter.reverse;
                    *filter = gradient_map_for_preset(*preset_idx);
                    filter.reverse = reverse;
                    params_changed = true;
                }
            });
            ui.add_space(6.0);
            let ui_stops: Vec<UiGradientStop> = filter
                .stops
                .iter()
                .map(|&(pos, rgba)| UiGradientStop {
                    pos,
                    color: [rgba[0], rgba[1], rgba[2]],
                    alpha: rgba[3] as f32 / 255.0,
                })
                .collect();
            let preview_w = ui.available_width().max(120.0);
            let (rect, _) =
                ui.allocate_exact_size(Vec2::new(preview_w, 22.0), egui::Sense::hover());
            paint_gradient_swatch(
                ui.painter(),
                rect,
                &ui_stops,
                filter.reverse,
                Stroke::new(1.0, p.border_strong),
            );
            ui.add_space(6.0);
            if sharp_checkbox(ui, &mut filter.reverse, s.filter_reverse).changed() {
                params_changed = true;
            }
        }
    });

    (target_changed, params_changed)
}
