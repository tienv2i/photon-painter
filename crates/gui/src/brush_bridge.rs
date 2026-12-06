//! Tier 3 bridge converting between Tier 2 `UiBrushSpec` and Tier 1 `BrushStrokeParams` /
//! `BrushStyleConfig`, rendering Live Stroke Previews via `stroke_polyline_with_brush`, and
//! loading/saving custom brush presets in `config_dir/brush_presets.json`.

use std::path::Path;
use std::sync::Arc;

use egui::ColorImage;
use painter_core::engine::{
    ArtRibbonImage, BUILTIN_BRUSH_PRESETS, BrushPresetSpec, BrushStrokeParams, CustomBrushTipMask,
    stroke_polyline_with_brush,
};
use painter_protocol::{
    AppCommand, AppState, ArtRibbonBodyMode, ArtRibbonConfig, BlendMode, BrushColorSource,
    BrushSmoothingMode, BrushStyleConfig, BrushTipShape, GradientRepeat, GradientStop,
};
use painter_ui_components::{
    BrushPresetEntry, UiArtRibbonBodyMode, UiArtRibbonImage, UiBrushBlendMode, UiBrushColorSource,
    UiBrushCustomTip, UiBrushSmoothing, UiBrushSpec, UiBrushTipShape, UiGradientStop,
    UserBrushPreset,
};

pub fn to_proto_tip(t: UiBrushTipShape) -> BrushTipShape {
    match t {
        UiBrushTipShape::Round => BrushTipShape::Round,
        UiBrushTipShape::Square => BrushTipShape::Square,
        UiBrushTipShape::SoftStar => BrushTipShape::SoftStar,
        UiBrushTipShape::Chalk => BrushTipShape::Chalk,
    }
}

pub fn from_proto_tip(t: BrushTipShape) -> UiBrushTipShape {
    match t {
        BrushTipShape::Round => UiBrushTipShape::Round,
        BrushTipShape::Square => UiBrushTipShape::Square,
        BrushTipShape::SoftStar => UiBrushTipShape::SoftStar,
        BrushTipShape::Chalk => UiBrushTipShape::Chalk,
    }
}

pub fn to_proto_smoothing(m: UiBrushSmoothing) -> BrushSmoothingMode {
    match m {
        UiBrushSmoothing::Off => BrushSmoothingMode::Off,
        UiBrushSmoothing::Basic => BrushSmoothingMode::Basic,
        UiBrushSmoothing::Stabilizer => BrushSmoothingMode::Stabilizer,
    }
}

pub fn from_proto_smoothing(m: BrushSmoothingMode) -> UiBrushSmoothing {
    match m {
        BrushSmoothingMode::Off => UiBrushSmoothing::Off,
        BrushSmoothingMode::Basic => UiBrushSmoothing::Basic,
        BrushSmoothingMode::Stabilizer => UiBrushSmoothing::Stabilizer,
    }
}

pub fn to_proto_color_source(c: UiBrushColorSource) -> BrushColorSource {
    match c {
        UiBrushColorSource::Solid => BrushColorSource::Solid,
        UiBrushColorSource::FgBgJitter => BrushColorSource::FgBgJitter,
        UiBrushColorSource::GradientAlongStroke => BrushColorSource::GradientAlongStroke,
        UiBrushColorSource::GradientPerDab => BrushColorSource::GradientPerDab,
    }
}

pub fn from_proto_color_source(c: BrushColorSource) -> UiBrushColorSource {
    match c {
        BrushColorSource::Solid => UiBrushColorSource::Solid,
        BrushColorSource::FgBgJitter => UiBrushColorSource::FgBgJitter,
        BrushColorSource::GradientAlongStroke => UiBrushColorSource::GradientAlongStroke,
        BrushColorSource::GradientPerDab => UiBrushColorSource::GradientPerDab,
    }
}

pub fn to_proto_blend(b: UiBrushBlendMode) -> BlendMode {
    match b {
        UiBrushBlendMode::Normal => BlendMode::Normal,
        UiBrushBlendMode::Multiply => BlendMode::Multiply,
        UiBrushBlendMode::Screen => BlendMode::Screen,
        UiBrushBlendMode::Overlay => BlendMode::Overlay,
        UiBrushBlendMode::Darken => BlendMode::Darken,
        UiBrushBlendMode::Lighten => BlendMode::Lighten,
        UiBrushBlendMode::SoftLight => BlendMode::SoftLight,
        UiBrushBlendMode::Difference => BlendMode::Difference,
    }
}

pub fn from_proto_blend(b: BlendMode) -> UiBrushBlendMode {
    match b {
        BlendMode::Normal => UiBrushBlendMode::Normal,
        BlendMode::Multiply => UiBrushBlendMode::Multiply,
        BlendMode::Screen => UiBrushBlendMode::Screen,
        BlendMode::Overlay => UiBrushBlendMode::Overlay,
        BlendMode::Darken => UiBrushBlendMode::Darken,
        BlendMode::Lighten => UiBrushBlendMode::Lighten,
        BlendMode::SoftLight => UiBrushBlendMode::SoftLight,
        BlendMode::Difference => UiBrushBlendMode::Difference,
        _ => UiBrushBlendMode::Normal,
    }
}

pub fn to_proto_ribbon_body_mode(m: UiArtRibbonBodyMode) -> ArtRibbonBodyMode {
    match m {
        UiArtRibbonBodyMode::Stretch => ArtRibbonBodyMode::Stretch,
        UiArtRibbonBodyMode::Tile => ArtRibbonBodyMode::Tile,
    }
}

pub fn from_proto_ribbon_body_mode(m: ArtRibbonBodyMode) -> UiArtRibbonBodyMode {
    match m {
        ArtRibbonBodyMode::Stretch => UiArtRibbonBodyMode::Stretch,
        ArtRibbonBodyMode::Tile => UiArtRibbonBodyMode::Tile,
    }
}

pub fn ui_spec_from_builtin(bp: &BrushPresetSpec) -> UiBrushSpec {
    let st = bp.style_config();
    UiBrushSpec {
        tip_shape: from_proto_tip(bp.tip_shape),
        size: bp.size,
        hardness: bp.hardness,
        opacity: bp.opacity,
        flow: bp.flow,
        spacing_pct: bp.spacing_pct,
        roundness_pct: bp.roundness_pct,
        angle_deg: bp.angle_deg,
        smoothing_mode: from_proto_smoothing(bp.smoothing_mode),
        smoothing_pct: bp.smoothing_pct,
        eraser_mode: bp.eraser_mode,
        shape_dynamics_enabled: st.shape_dynamics_enabled,
        size_jitter_pct: st.size_jitter_pct,
        angle_jitter_pct: st.angle_jitter_pct,
        roundness_jitter_pct: st.roundness_jitter_pct,
        follow_direction: st.follow_direction,
        start_taper_pct: st.start_taper_pct,
        end_taper_pct: st.end_taper_pct,
        scattering_enabled: st.scattering_enabled,
        scatter_pct: st.scatter_pct,
        scatter_count: st.scatter_count,
        scatter_count_jitter_pct: st.scatter_count_jitter_pct,
        color_dynamics_enabled: st.color_dynamics_enabled,
        color_source: from_proto_color_source(st.color_source),
        gradient_stops: st
            .gradient_stops
            .iter()
            .map(|gs| UiGradientStop {
                pos: gs.pos as f32,
                color: gs.color,
                alpha: gs.alpha as f32,
            })
            .collect(),
        gradient_cycle_px: st.gradient_cycle_px,
        hue_jitter_pct: st.hue_jitter_pct,
        saturation_jitter_pct: st.saturation_jitter_pct,
        lightness_jitter_pct: st.lightness_jitter_pct,
        transfer_enabled: st.transfer_enabled,
        opacity_jitter_pct: st.opacity_jitter_pct,
        flow_jitter_pct: st.flow_jitter_pct,
        blend_mode: from_proto_blend(st.blend_mode),
        custom_tip: None,
        art_ribbon_enabled: st.art_ribbon.enabled,
        art_ribbon_head_pct: st.art_ribbon.head_slice_pct,
        art_ribbon_tail_pct: st.art_ribbon.tail_slice_pct,
        art_ribbon_body_mode: from_proto_ribbon_body_mode(st.art_ribbon.body_mode),
        art_ribbon_flip_y: st.art_ribbon.flip_y,
        art_ribbon_tint_fg: st.art_ribbon.tint_with_fg,
        art_ribbon_image: None,
    }
}

pub fn builtin_brush_entries() -> Vec<BrushPresetEntry> {
    BUILTIN_BRUSH_PRESETS
        .iter()
        .map(|bp| BrushPresetEntry {
            id: bp.id.to_owned(),
            name: bp.name.to_owned(),
            category: bp.category.to_owned(),
            spec: ui_spec_from_builtin(bp),
        })
        .collect()
}

pub fn style_config_from_ui_spec(spec: &UiBrushSpec) -> BrushStyleConfig {
    BrushStyleConfig {
        shape_dynamics_enabled: spec.shape_dynamics_enabled,
        size_jitter_pct: spec.size_jitter_pct,
        angle_jitter_pct: spec.angle_jitter_pct,
        roundness_jitter_pct: spec.roundness_jitter_pct,
        follow_direction: spec.follow_direction,
        start_taper_pct: spec.start_taper_pct,
        end_taper_pct: spec.end_taper_pct,
        scattering_enabled: spec.scattering_enabled,
        scatter_pct: spec.scatter_pct,
        scatter_count: spec.scatter_count,
        scatter_count_jitter_pct: spec.scatter_count_jitter_pct,
        color_dynamics_enabled: spec.color_dynamics_enabled,
        color_source: to_proto_color_source(spec.color_source),
        gradient_stops: spec
            .gradient_stops
            .iter()
            .map(|s| GradientStop {
                pos: s.pos as f64,
                color: s.color,
                alpha: s.alpha as f64,
            })
            .collect(),
        gradient_cycle_px: spec.gradient_cycle_px,
        gradient_repeat: GradientRepeat::Alternating,
        hue_jitter_pct: spec.hue_jitter_pct,
        saturation_jitter_pct: spec.saturation_jitter_pct,
        lightness_jitter_pct: spec.lightness_jitter_pct,
        transfer_enabled: spec.transfer_enabled,
        opacity_jitter_pct: spec.opacity_jitter_pct,
        flow_jitter_pct: spec.flow_jitter_pct,
        blend_mode: to_proto_blend(spec.blend_mode),
        art_ribbon: ArtRibbonConfig {
            enabled: spec.art_ribbon_enabled,
            head_slice_pct: spec.art_ribbon_head_pct,
            tail_slice_pct: spec.art_ribbon_tail_pct,
            body_mode: to_proto_ribbon_body_mode(spec.art_ribbon_body_mode),
            flip_y: spec.art_ribbon_flip_y,
            tint_with_fg: spec.art_ribbon_tint_fg,
        },
    }
}

pub fn art_ribbon_from_ui(img: &Option<UiArtRibbonImage>) -> Option<Arc<ArtRibbonImage>> {
    img.as_ref().map(|r| {
        Arc::new(ArtRibbonImage {
            width: r.width,
            height: r.height,
            rgba: r.rgba.clone(),
        })
    })
}

pub fn art_ribbon_to_ui(img: &ArtRibbonImage) -> UiArtRibbonImage {
    UiArtRibbonImage {
        width: img.width,
        height: img.height,
        rgba: img.rgba.clone(),
    }
}

/// Load an image file (PNG/JPG/WebP) as a custom brush tip alpha mask.
/// If the image has transparency, uses its alpha channel; otherwise uses inverted luminance
/// (dark ink on white background -> opaque tip).
pub fn import_brush_tip_from_file(path: &Path) -> Option<CustomBrushTipMask> {
    let dyn_img = image::open(path).ok()?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut raw = rgba.into_raw();
    let has_transparency = raw.as_chunks::<4>().0.iter().any(|px| px[3] < 250);
    if !has_transparency {
        for px in raw.as_chunks_mut::<4>().0 {
            let luma = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32)
                .round()
                .clamp(0.0, 255.0) as u8;
            px[3] = 255u8.saturating_sub(luma);
        }
    }
    CustomBrushTipMask::from_rgba_surface(&raw, w, h, None, 128)
}

/// Load an image file (PNG/JPG/WebP) as a full-color 3-Slice Art Ribbon artwork.
pub fn import_art_ribbon_from_file(path: &Path) -> Option<ArtRibbonImage> {
    let dyn_img = image::open(path).ok()?;
    let rgba = dyn_img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let raw = rgba.into_raw();
    ArtRibbonImage::from_rgba_surface(&raw, w, h, None, 256)
}

pub fn custom_tip_from_ui(tip: &Option<UiBrushCustomTip>) -> Option<Arc<CustomBrushTipMask>> {
    tip.as_ref().map(|t| {
        Arc::new(CustomBrushTipMask {
            width: t.width,
            height: t.height,
            alpha: t.alpha.clone(),
        })
    })
}

pub fn custom_tip_to_ui(mask: &CustomBrushTipMask) -> UiBrushCustomTip {
    UiBrushCustomTip {
        width: mask.width,
        height: mask.height,
        alpha: mask.alpha.clone(),
    }
}

/// Build a synced `UiBrushSpec` merging live `AppState` toolbar sliders with active style/tip.
pub fn current_ui_brush_spec(
    state: &AppState,
    style: &BrushStyleConfig,
    custom_tip: &Option<Arc<CustomBrushTipMask>>,
    art_ribbon: &Option<Arc<ArtRibbonImage>>,
) -> UiBrushSpec {
    UiBrushSpec {
        tip_shape: from_proto_tip(state.brush_tip_shape),
        size: state.brush_size,
        hardness: state.brush_hardness,
        opacity: state.brush_opacity,
        flow: state.brush_flow,
        spacing_pct: state.brush_spacing_pct,
        roundness_pct: state.brush_roundness_pct,
        angle_deg: state.brush_angle_deg,
        smoothing_mode: from_proto_smoothing(state.brush_smoothing_mode),
        smoothing_pct: state.brush_smoothing_pct,
        eraser_mode: state.eraser_mode,
        shape_dynamics_enabled: style.shape_dynamics_enabled,
        size_jitter_pct: style.size_jitter_pct,
        angle_jitter_pct: style.angle_jitter_pct,
        roundness_jitter_pct: style.roundness_jitter_pct,
        follow_direction: style.follow_direction,
        start_taper_pct: style.start_taper_pct,
        end_taper_pct: style.end_taper_pct,
        scattering_enabled: style.scattering_enabled,
        scatter_pct: style.scatter_pct,
        scatter_count: style.scatter_count,
        scatter_count_jitter_pct: style.scatter_count_jitter_pct,
        color_dynamics_enabled: style.color_dynamics_enabled,
        color_source: from_proto_color_source(style.color_source),
        gradient_stops: style
            .gradient_stops
            .iter()
            .map(|gs| UiGradientStop {
                pos: gs.pos as f32,
                color: gs.color,
                alpha: gs.alpha as f32,
            })
            .collect(),
        gradient_cycle_px: style.gradient_cycle_px,
        hue_jitter_pct: style.hue_jitter_pct,
        saturation_jitter_pct: style.saturation_jitter_pct,
        lightness_jitter_pct: style.lightness_jitter_pct,
        transfer_enabled: style.transfer_enabled,
        opacity_jitter_pct: style.opacity_jitter_pct,
        flow_jitter_pct: style.flow_jitter_pct,
        blend_mode: from_proto_blend(style.blend_mode),
        custom_tip: custom_tip.as_deref().map(custom_tip_to_ui),
        art_ribbon_enabled: style.art_ribbon.enabled,
        art_ribbon_head_pct: style.art_ribbon.head_slice_pct,
        art_ribbon_tail_pct: style.art_ribbon.tail_slice_pct,
        art_ribbon_body_mode: from_proto_ribbon_body_mode(style.art_ribbon.body_mode),
        art_ribbon_flip_y: style.art_ribbon.flip_y,
        art_ribbon_tint_fg: style.art_ribbon.tint_with_fg,
        art_ribbon_image: art_ribbon.as_deref().map(art_ribbon_to_ui),
    }
}

pub fn apply_ui_brush_spec_command(preset_id: String, spec: &UiBrushSpec) -> AppCommand {
    AppCommand::ApplyBrushPreset {
        preset_id,
        tip_shape: to_proto_tip(spec.tip_shape),
        size: spec.size,
        hardness: spec.hardness,
        opacity: spec.opacity,
        flow: spec.flow,
        spacing_pct: spec.spacing_pct,
        roundness_pct: spec.roundness_pct,
        angle_deg: spec.angle_deg,
        smoothing_mode: to_proto_smoothing(spec.smoothing_mode),
        smoothing_pct: spec.smoothing_pct,
        eraser_mode: spec.eraser_mode,
    }
}

/// Render a smooth S-curve live stroke preview `ColorImage` using Tier 1 `stroke_polyline_with_brush`
/// with the real `fg_color` painted over a real `bg_color` backdrop (including true BlendMode & Eraser).
pub fn render_brush_preview_image(
    spec: &UiBrushSpec,
    fg_color: [u8; 3],
    bg_color: [u8; 3],
    width: u32,
    height: u32,
) -> ColorImage {
    let w = width.max(64);
    let h = height.max(32);
    let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
    for px in buf.as_chunks_mut::<4>().0 {
        px[0] = bg_color[0];
        px[1] = bg_color[1];
        px[2] = bg_color[2];
        px[3] = 255;
    }
    let preview_size = (spec.size as f32).clamp(3.0, (h as f32) * 0.42);
    let style = style_config_from_ui_spec(spec);
    let params = BrushStrokeParams {
        color: fg_color,
        bg_color,
        tip_shape: to_proto_tip(spec.tip_shape),
        size: preview_size,
        hardness: spec.hardness as f32 / 100.0,
        opacity: (spec.opacity as f32 / 100.0).max(0.05),
        flow: (spec.flow as f32 / 100.0).max(0.05),
        spacing: (spec.spacing_pct as f32 / 100.0).clamp(0.04, 2.0),
        roundness: (spec.roundness_pct as f32 / 100.0).clamp(0.1, 1.0),
        angle_deg: spec.angle_deg as f32,
        smoothing_mode: BrushSmoothingMode::Off,
        smoothing_amount: 0.0,
        blend_mode: BlendMode::Normal,
        alpha_locked: false,
        eraser_mode: spec.eraser_mode,
        style,
        custom_tip: custom_tip_from_ui(&spec.custom_tip),
        art_ribbon: art_ribbon_from_ui(&spec.art_ribbon_image),
    };

    let steps = 48usize;
    let margin_x = (preview_size * 0.7).max(16.0);
    let span_x = (w as f32 - margin_x * 2.0).max(10.0);
    let cy = h as f32 * 0.5;
    let amp = (h as f32 * 0.28).min((h as f32 * 0.5 - preview_size * 0.55).max(4.0));
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = margin_x + t * span_x;
        let y = cy - (t * std::f32::consts::TAU).sin() * amp;
        pts.push((x, y));
    }
    let _ = stroke_polyline_with_brush(0, 0, w, h, &mut buf, None, params, &pts);
    ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &buf)
}

pub fn load_brush_presets(config_dir: &Path) -> Vec<UserBrushPreset> {
    let path = config_dir.join("brush_presets.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_brush_presets(config_dir: &Path, presets: &[UserBrushPreset]) {
    let _ = std::fs::create_dir_all(config_dir);
    let path = config_dir.join("brush_presets.json");
    let tmp = config_dir.join(".brush_presets.json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(presets)
        && std::fs::write(&tmp, json).is_ok()
    {
        let _ = std::fs::rename(&tmp, &path);
    }
}

pub fn load_active_brush_style(config_dir: &Path) -> BrushStyleConfig {
    let path = config_dir.join("active_brush_style.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_active_brush_style(config_dir: &Path, style: &BrushStyleConfig) {
    let _ = std::fs::create_dir_all(config_dir);
    let path = config_dir.join("active_brush_style.json");
    let tmp = config_dir.join(".active_brush_style.json.tmp");
    if let Ok(json) = serde_json::to_string_pretty(style)
        && std::fs::write(&tmp, json).is_ok()
    {
        let _ = std::fs::rename(&tmp, &path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn active_brush_style_persists_atomically_across_sessions() {
        let dir = std::env::temp_dir().join(format!(
            "photon-painter-brush-style-test-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        let style = BrushStyleConfig {
            scatter_pct: 25,
            size_jitter_pct: 35,
            ..Default::default()
        };
        save_active_brush_style(&dir, &style);
        let loaded = load_active_brush_style(&dir);
        assert_eq!(loaded, style);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
