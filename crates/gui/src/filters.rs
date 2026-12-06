//! Unified Filter & Adjustment dialog state, target resolution helpers, and studio controls.

use std::collections::HashMap;

use egui::{Ui, Vec2};
use painter_core::engine::{
    AddNoiseFilter, ApplyOptions, ApplyTarget, BoxBlurFilter, BrightnessContrastFilter,
    ChannelTarget, ColorBalanceFilter, CurvesFilter, EditBlockReason, FilterPreviewSession,
    GaussianBlurFilter, GradientMapFilter, HighPassFilter, Histogram256, HslFilter, LevelsFilter,
    MotionBlurFilter, PixelFilter, PosterizeFilter, ResolvedTargets, SharpenFilter,
    SurfaceBlurFilter, ThresholdFilter, UnsharpMaskFilter,
};
use painter_protocol::DocumentTab;
use painter_ui_components::filter_ui::{
    FilterDialogBodyKind, FilterDialogBodyProps, FilterDialogBodyState, UiHistogramRef,
    render_filter_dialog_body_ui,
};
use painter_ui_components::{
    SharpDialogState, Strings, UiApplyTarget, UiChannelTarget, UiGradientStop,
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

fn params_to_body_kind(params: &FilterDialogParams) -> FilterDialogBodyKind {
    match params {
        FilterDialogParams::BrightnessContrast(f) => FilterDialogBodyKind::BrightnessContrast {
            brightness: f.brightness,
            contrast: f.contrast,
        },
        FilterDialogParams::Hsl(f) => FilterDialogBodyKind::Hsl {
            hue_deg: f.hue_deg,
            saturation: f.saturation,
            lightness: f.lightness,
        },
        FilterDialogParams::Levels(f) => FilterDialogBodyKind::Levels {
            channel: to_ui_channel_target(f.channel),
            in_black: f.in_black,
            gamma: f.gamma,
            in_white: f.in_white,
            out_black: f.out_black,
            out_white: f.out_white,
        },
        FilterDialogParams::Curves(f) => FilterDialogBodyKind::Curves {
            channel: to_ui_channel_target(f.channel),
            points: f.points.clone(),
            lut_preview: Box::new(f.build_lut()),
        },
        FilterDialogParams::GaussianBlur { filter, link_axes } => {
            FilterDialogBodyKind::GaussianBlur {
                radius_x: filter.radius_x,
                radius_y: filter.radius_y,
                link_axes: *link_axes,
            }
        }
        FilterDialogParams::Sharpen(f) => FilterDialogBodyKind::Sharpen {
            amount: f.amount,
            radius: f.radius,
            threshold: f.threshold,
        },
        FilterDialogParams::BoxBlur { filter, link_axes } => FilterDialogBodyKind::BoxBlur {
            radius_x: filter.radius_x,
            radius_y: filter.radius_y,
            iterations: filter.iterations,
            link_axes: *link_axes,
        },
        FilterDialogParams::MotionBlur(f) => FilterDialogBodyKind::MotionBlur {
            angle_deg: f.angle_deg,
            distance: f.distance,
        },
        FilterDialogParams::SurfaceBlur(f) => FilterDialogBodyKind::SurfaceBlur {
            radius: f.radius,
            threshold: f.threshold,
        },
        FilterDialogParams::UnsharpMask(f) => FilterDialogBodyKind::UnsharpMask {
            amount: f.amount,
            radius: f.radius,
            threshold: f.threshold,
        },
        FilterDialogParams::HighPass(f) => FilterDialogBodyKind::HighPass { radius: f.radius },
        FilterDialogParams::AddNoise(f) => FilterDialogBodyKind::AddNoise {
            amount: f.amount,
            monochromatic: f.monochromatic,
            seed: f.seed,
        },
        FilterDialogParams::ColorBalance {
            filter,
            active_tone,
        } => FilterDialogBodyKind::ColorBalance {
            shadows: filter.shadows,
            midtones: filter.midtones,
            highlights: filter.highlights,
            preserve_luminosity: filter.preserve_luminosity,
            active_tone: *active_tone,
        },
        FilterDialogParams::Threshold(f) => FilterDialogBodyKind::Threshold { level: f.level },
        FilterDialogParams::Posterize(f) => FilterDialogBodyKind::Posterize { levels: f.levels },
        FilterDialogParams::GradientMap { filter, preset_idx } => {
            let stops = filter
                .stops
                .iter()
                .map(|&(pos, rgba)| UiGradientStop {
                    pos,
                    color: [rgba[0], rgba[1], rgba[2]],
                    alpha: rgba[3] as f32 / 255.0,
                })
                .collect();
            FilterDialogBodyKind::GradientMap {
                preset_idx: *preset_idx,
                stops,
                reverse: filter.reverse,
            }
        }
    }
}

fn sync_body_to_params(
    body: FilterDialogBodyKind,
    params: &mut FilterDialogParams,
    gradient_preset_changed: bool,
) {
    match (body, params) {
        (
            FilterDialogBodyKind::BrightnessContrast {
                brightness,
                contrast,
            },
            FilterDialogParams::BrightnessContrast(f),
        ) => {
            f.brightness = brightness;
            f.contrast = contrast;
        }
        (
            FilterDialogBodyKind::Hsl {
                hue_deg,
                saturation,
                lightness,
            },
            FilterDialogParams::Hsl(f),
        ) => {
            f.hue_deg = hue_deg;
            f.saturation = saturation;
            f.lightness = lightness;
        }
        (
            FilterDialogBodyKind::Levels {
                channel,
                in_black,
                gamma,
                in_white,
                out_black,
                out_white,
            },
            FilterDialogParams::Levels(f),
        ) => {
            f.channel = from_ui_channel_target(channel);
            f.in_black = in_black;
            f.gamma = gamma;
            f.in_white = in_white;
            f.out_black = out_black;
            f.out_white = out_white;
        }
        (
            FilterDialogBodyKind::Curves {
                channel, points, ..
            },
            FilterDialogParams::Curves(f),
        ) => {
            f.channel = from_ui_channel_target(channel);
            f.points = points;
        }
        (
            FilterDialogBodyKind::GaussianBlur {
                radius_x,
                radius_y,
                link_axes,
            },
            FilterDialogParams::GaussianBlur {
                filter,
                link_axes: dst_link,
            },
        ) => {
            filter.radius_x = radius_x;
            filter.radius_y = radius_y;
            *dst_link = link_axes;
        }
        (
            FilterDialogBodyKind::Sharpen {
                amount,
                radius,
                threshold,
            },
            FilterDialogParams::Sharpen(f),
        ) => {
            f.amount = amount;
            f.radius = radius;
            f.threshold = threshold;
        }
        (
            FilterDialogBodyKind::BoxBlur {
                radius_x,
                radius_y,
                iterations,
                link_axes,
            },
            FilterDialogParams::BoxBlur {
                filter,
                link_axes: dst_link,
            },
        ) => {
            filter.radius_x = radius_x;
            filter.radius_y = radius_y;
            filter.iterations = iterations;
            *dst_link = link_axes;
        }
        (
            FilterDialogBodyKind::MotionBlur {
                angle_deg,
                distance,
            },
            FilterDialogParams::MotionBlur(f),
        ) => {
            f.angle_deg = angle_deg;
            f.distance = distance;
        }
        (
            FilterDialogBodyKind::SurfaceBlur { radius, threshold },
            FilterDialogParams::SurfaceBlur(f),
        ) => {
            f.radius = radius;
            f.threshold = threshold;
        }
        (
            FilterDialogBodyKind::UnsharpMask {
                amount,
                radius,
                threshold,
            },
            FilterDialogParams::UnsharpMask(f),
        ) => {
            f.amount = amount;
            f.radius = radius;
            f.threshold = threshold;
        }
        (FilterDialogBodyKind::HighPass { radius }, FilterDialogParams::HighPass(f)) => {
            f.radius = radius;
        }
        (
            FilterDialogBodyKind::AddNoise {
                amount,
                monochromatic,
                seed,
            },
            FilterDialogParams::AddNoise(f),
        ) => {
            f.amount = amount;
            f.monochromatic = monochromatic;
            f.seed = seed;
        }
        (
            FilterDialogBodyKind::ColorBalance {
                shadows,
                midtones,
                highlights,
                preserve_luminosity,
                active_tone,
            },
            FilterDialogParams::ColorBalance {
                filter,
                active_tone: dst_tone,
            },
        ) => {
            filter.shadows = shadows;
            filter.midtones = midtones;
            filter.highlights = highlights;
            filter.preserve_luminosity = preserve_luminosity;
            *dst_tone = active_tone;
        }
        (FilterDialogBodyKind::Threshold { level }, FilterDialogParams::Threshold(f)) => {
            f.level = level;
        }
        (FilterDialogBodyKind::Posterize { levels }, FilterDialogParams::Posterize(f)) => {
            f.levels = levels;
        }
        (
            FilterDialogBodyKind::GradientMap {
                preset_idx: new_preset,
                reverse,
                ..
            },
            FilterDialogParams::GradientMap { filter, preset_idx },
        ) => {
            if gradient_preset_changed {
                *preset_idx = new_preset;
                *filter = gradient_map_for_preset(new_preset);
            }
            filter.reverse = reverse;
        }
        _ => {}
    }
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
    let mut state = FilterDialogBodyState {
        target: to_ui_apply_target(apply_options.target),
        clip_to_selection: apply_options.clip_to_selection,
        kind: params_to_body_kind(params),
    };
    let props = FilterDialogBodyProps {
        histogram: UiHistogramRef {
            luma: &histogram.luma,
            r: &histogram.r,
            g: &histogram.g,
            b: &histogram.b,
        },
        is_blocked,
        target_summary,
        has_selection,
        supports_selection_mask: kind.supports_selection_mask(),
    };
    let outcome = render_filter_dialog_body_ui(ui, &mut state, &props, s);
    if outcome.target_changed {
        apply_options.target = from_ui_apply_target(state.target);
        apply_options.clip_to_selection = state.clip_to_selection;
    }
    sync_body_to_params(state.kind, params, outcome.gradient_preset_changed);
    (outcome.target_changed, outcome.params_changed)
}
