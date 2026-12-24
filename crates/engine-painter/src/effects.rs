//! Non-destructive Layer Effects (`Drop Shadow`, `Stroke`, `Color Overlay`, `Outer Glow`, `L2`).

use photon_painter_engine_ui::Rgba8;
use serde::{Deserialize, Serialize};

use crate::color::BlendMode;

/// Placement of a layer [`StrokeEffect`] relative to layer alpha silhouette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StrokePosition {
    #[default]
    Outside,
    Inside,
    Center,
}

impl StrokePosition {
    pub const fn key(self) -> &'static str {
        match self {
            Self::Outside => "outside",
            Self::Inside => "inside",
            Self::Center => "center",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "outside" => Some(Self::Outside),
            "inside" => Some(Self::Inside),
            "center" | "centre" => Some(Self::Center),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DropShadowEffect {
    pub enabled: bool,
    pub color: Rgba8,
    pub opacity: f32,
    /// Light direction in degrees (CCW from 3 o'clock, Photoshop convention; default `120°`).
    pub angle_deg: f32,
    pub distance: f32,
    pub blur_radius: f32,
    pub blend: BlendMode,
    #[serde(default)]
    pub contour: Contour,
}

impl Default for DropShadowEffect {
    fn default() -> Self {
        Self {
            enabled: false,
            color: Rgba8::rgb(0, 0, 0),
            opacity: 0.75,
            angle_deg: 120.0,
            distance: 6.0,
            blur_radius: 8.0,
            blend: BlendMode::Multiply,
            contour: Contour::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct StrokeEffect {
    pub enabled: bool,
    pub color: Rgba8,
    pub opacity: f32,
    pub size: f32,
    pub position: StrokePosition,
    pub blend: BlendMode,
}

impl Default for StrokeEffect {
    fn default() -> Self {
        Self {
            enabled: false,
            color: Rgba8::rgb(0, 0, 0),
            opacity: 1.0,
            size: 3.0,
            position: StrokePosition::Outside,
            blend: BlendMode::Normal,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorOverlayEffect {
    pub enabled: bool,
    pub color: Rgba8,
    pub opacity: f32,
    pub blend: BlendMode,
}

impl Default for ColorOverlayEffect {
    fn default() -> Self {
        Self { enabled: false, color: Rgba8::rgb(220, 48, 48), opacity: 1.0, blend: BlendMode::Normal }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct OuterGlowEffect {
    pub enabled: bool,
    pub color: Rgba8,
    pub opacity: f32,
    pub blur_radius: f32,
    pub spread: f32,
    pub blend: BlendMode,
    #[serde(default)]
    pub contour: Contour,
}

impl Default for OuterGlowEffect {
    fn default() -> Self {
        Self {
            enabled: false,
            color: Rgba8::rgb(255, 240, 128),
            opacity: 0.75,
            blur_radius: 10.0,
            spread: 0.0,
            blend: BlendMode::Screen,
            contour: Contour::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct InnerShadowEffect {
    pub enabled: bool,
    pub color: Rgba8,
    pub opacity: f32,
    pub angle_deg: f32,
    pub distance: f32,
    pub blur_radius: f32,
    pub blend: BlendMode,
    #[serde(default)]
    pub contour: Contour,
}

impl Default for InnerShadowEffect {
    fn default() -> Self {
        Self {
            enabled: false,
            color: Rgba8::rgb(0, 0, 0),
            opacity: 0.75,
            angle_deg: 120.0,
            distance: 5.0,
            blur_radius: 6.0,
            blend: BlendMode::Multiply,
            contour: Contour::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct InnerGlowEffect {
    pub enabled: bool,
    pub color: Rgba8,
    pub opacity: f32,
    pub blur_radius: f32,
    pub choke: f32,
    pub blend: BlendMode,
    #[serde(default)]
    pub contour: Contour,
}

impl Default for InnerGlowEffect {
    fn default() -> Self {
        Self {
            enabled: false,
            color: Rgba8::rgb(255, 240, 128),
            opacity: 0.75,
            blur_radius: 8.0,
            choke: 0.0,
            blend: BlendMode::Screen,
            contour: Contour::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientOverlayEffect {
    pub enabled: bool,
    pub start_color: Rgba8,
    pub end_color: Rgba8,
    pub opacity: f32,
    pub angle_deg: f32,
    pub blend: BlendMode,
}

impl Default for GradientOverlayEffect {
    fn default() -> Self {
        Self {
            enabled: false,
            start_color: Rgba8::rgb(0, 0, 0),
            end_color: Rgba8::rgb(255, 255, 255),
            opacity: 1.0,
            angle_deg: 90.0,
            blend: BlendMode::Normal,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct BevelEmbossEffect {
    pub enabled: bool,
    pub depth: f32,
    pub size: f32,
    pub angle_deg: f32,
    pub altitude_deg: f32,
    pub highlight_color: Rgba8,
    pub highlight_opacity: f32,
    pub shadow_color: Rgba8,
    pub shadow_opacity: f32,
    #[serde(default)]
    pub contour: Contour,
}

impl Default for BevelEmbossEffect {
    fn default() -> Self {
        Self {
            enabled: false,
            depth: 100.0,
            size: 5.0,
            angle_deg: 120.0,
            altitude_deg: 30.0,
            highlight_color: Rgba8::rgb(255, 255, 255),
            highlight_opacity: 0.75,
            shadow_color: Rgba8::rgb(0, 0, 0),
            shadow_opacity: 0.75,
            contour: Contour::default(),
        }
    }
}

/// Independent per-channel Blend If range (`This Layer` + `Underlying Layer`), with split handles `[lo, hi]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlendIfChannel {
    pub this_black: [u8; 2],
    pub this_white: [u8; 2],
    pub under_black: [u8; 2],
    pub under_white: [u8; 2],
}

impl BlendIfChannel {
    pub const FULL: Self =
        Self { this_black: [0, 0], this_white: [255, 255], under_black: [0, 0], under_white: [255, 255] };

    pub const fn is_full(&self) -> bool {
        self.this_black[0] == 0
            && self.this_black[1] == 0
            && self.this_white[0] == 255
            && self.this_white[1] == 255
            && self.under_black[0] == 0
            && self.under_black[1] == 0
            && self.under_white[0] == 255
            && self.under_white[1] == 255
    }
}

impl Default for BlendIfChannel {
    fn default() -> Self {
        Self::FULL
    }
}

/// Photoshop-style `Blend If` per-channel ramps (`Gray`, `Red`, `Green`, `Blue`) and R/G/B output channel exclusions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlendIfRamp {
    pub this_black: [u8; 2],
    pub this_white: [u8; 2],
    pub under_black: [u8; 2],
    pub under_white: [u8; 2],
    pub channel_mask: [bool; 3],
    /// Independent per-channel Blend If ramps for `[Red, Green, Blue]`.
    #[serde(default)]
    pub rgb_channels: [BlendIfChannel; 3],
}

impl Default for BlendIfRamp {
    fn default() -> Self {
        Self {
            this_black: [0, 0],
            this_white: [255, 255],
            under_black: [0, 0],
            under_white: [255, 255],
            channel_mask: [true, true, true],
            rgb_channels: [BlendIfChannel::FULL; 3],
        }
    }
}

impl BlendIfRamp {
    /// Returns channel `idx` (`0 = Gray`, `1 = Red`, `2 = Green`, `3 = Blue`).
    pub const fn channel(&self, idx: usize) -> BlendIfChannel {
        match idx {
            0 => BlendIfChannel {
                this_black: self.this_black,
                this_white: self.this_white,
                under_black: self.under_black,
                under_white: self.under_white,
            },
            1 => self.rgb_channels[0],
            2 => self.rgb_channels[1],
            3 => self.rgb_channels[2],
            _ => BlendIfChannel::FULL,
        }
    }

    /// Updates channel `idx` (`0 = Gray`, `1 = Red`, `2 = Green`, `3 = Blue`).
    pub fn set_channel(&mut self, idx: usize, ch: BlendIfChannel) {
        match idx {
            0 => {
                self.this_black = ch.this_black;
                self.this_white = ch.this_white;
                self.under_black = ch.under_black;
                self.under_white = ch.under_white;
            }
            1 => self.rgb_channels[0] = ch,
            2 => self.rgb_channels[1] = ch,
            3 => self.rgb_channels[2] = ch,
            _ => {}
        }
    }

    /// Resets all Gray/R/G/B Blend If thresholds to full range while keeping `channel_mask` intact.
    pub fn reset_ranges(&mut self) {
        self.this_black = [0, 0];
        self.this_white = [255, 255];
        self.under_black = [0, 0];
        self.under_white = [255, 255];
        self.rgb_channels = [BlendIfChannel::FULL; 3];
    }

    pub const fn is_active(&self) -> bool {
        self.this_black[0] > 0
            || self.this_black[1] > 0
            || self.this_white[0] < 255
            || self.this_white[1] < 255
            || self.under_black[0] > 0
            || self.under_black[1] > 0
            || self.under_white[0] < 255
            || self.under_white[1] < 255
            || !self.rgb_channels[0].is_full()
            || !self.rgb_channels[1].is_full()
            || !self.rgb_channels[2].is_full()
            || !self.channel_mask[0]
            || !self.channel_mask[1]
            || !self.channel_mask[2]
    }

    /// Photoshop 8-bit level weight for value `v` (`0..=255`) against `[black_lo, black_hi]` and `[white_lo, white_hi]`.
    ///
    /// Unsplit points are hard thresholds (`v >= black` and `v <= white`). Split points ramp linearly
    /// across both endpoints: `(v - lo + 1) / (hi - lo + 1)` on the black side and
    /// `(hi - v + 1) / (hi - lo + 1)` on the white side.
    #[inline]
    pub fn weight_8bit(v: f32, black: [u8; 2], white: [u8; 2]) -> f32 {
        let ramp = |lo: u8, hi: u8, x: f32| -> f32 {
            let (lo, hi) = (f32::from(lo.min(hi)), f32::from(hi.max(lo)));
            if hi <= lo {
                if x >= lo { 1.0 } else { 0.0 }
            } else {
                let lo_end = lo - 1.0;
                ((x - lo_end) / (hi - lo_end)).clamp(0.0, 1.0)
            }
        };
        let lo = ramp(black[0], black[1], v);
        let hi = ramp(255 - white[1], 255 - white[0], 255.0 - v);
        (lo * hi).clamp(0.0, 1.0)
    }

    #[inline]
    fn gray_8bit(px: [u8; 4]) -> f32 {
        ((u32::from(px[0]) * 30 + u32::from(px[1]) * 59 + u32::from(px[2]) * 11 + 50) / 100) as f32
    }

    /// Returns the `0.0..=1.0` opacity multiplier for `(src, dst)` across Gray + R + G + B channels.
    ///
    /// Skips the `Underlying Layer` side when `dst[3] == 0` (transparent backdrop) and skips
    /// `This Layer` when `src[3] == 0`, matching Photoshop/PhotoCraft semantics.
    #[inline]
    pub fn eval_factor(&self, src: [u8; 4], dst: [u8; 4]) -> f32 {
        let src_has_px = src[3] > 0;
        let dst_has_px = dst[3] > 0;
        let mut factor = 1.0f32;

        // Channel 0: Gray (30/59/11 rounded)
        if src_has_px {
            factor *= Self::weight_8bit(Self::gray_8bit(src), self.this_black, self.this_white);
        }
        if dst_has_px && factor > 0.0 {
            factor *= Self::weight_8bit(Self::gray_8bit(dst), self.under_black, self.under_white);
        }

        // Channels 1..=3: Red, Green, Blue
        for (c, ch) in self.rgb_channels.iter().enumerate() {
            if factor <= 0.0 {
                return 0.0;
            }
            if ch.is_full() {
                continue;
            }
            if src_has_px {
                factor *= Self::weight_8bit(f32::from(src[c]), ch.this_black, ch.this_white);
            }
            if dst_has_px && factor > 0.0 {
                factor *= Self::weight_8bit(f32::from(dst[c]), ch.under_black, ch.under_white);
            }
        }
        factor.clamp(0.0, 1.0)
    }
}

/// Blending Options › Advanced Blending › Knockout mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnockoutMode {
    #[default]
    None,
    Shallow,
    Deep,
}

impl KnockoutMode {
    pub const fn key(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Shallow => "shallow",
            Self::Deep => "deep",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "none" => Some(Self::None),
            "shallow" => Some(Self::Shallow),
            "deep" => Some(Self::Deep),
            _ => None,
        }
    }
}

/// Photoshop-compatible Advanced Blending switches (`Layer Style › Blending Options`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedBlending {
    pub knockout: KnockoutMode,
    /// Combine interior effects (Color/Gradient Overlay, Inner Glow) with content before Fill & Blend Mode.
    pub blend_interior_effects: bool,
    /// Composite clipping group as a whole in base layer's blend mode (default `true`).
    pub blend_clipped_layers: bool,
    /// Layer transparency shapes effects & knockout (default `true`).
    pub transparency_shapes_layer: bool,
    /// Layer mask hides effects instead of shaping their silhouette (default `false`).
    pub layer_mask_hides_effects: bool,
}

impl Default for AdvancedBlending {
    fn default() -> Self {
        Self {
            knockout: KnockoutMode::None,
            blend_interior_effects: false,
            blend_clipped_layers: true,
            transparency_shapes_layer: true,
            layer_mask_hides_effects: false,
        }
    }
}

impl AdvancedBlending {
    pub const fn is_default(&self) -> bool {
        matches!(self.knockout, KnockoutMode::None)
            && !self.blend_interior_effects
            && self.blend_clipped_layers
            && self.transparency_shapes_layer
            && !self.layer_mask_hides_effects
    }
}

/// Built-in contour curves for Layer Style effects (Photoshop-style contour), sampled at
/// `t = 0..1`. `Range` controls how far inward the contour pattern extends.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Contour {
    pub enabled: bool,
    pub kind: ContourKind,
    pub anti_aliased: bool,
    /// Percentage (`0..=100`) of the effect blur/size the contour pattern spans.
    pub range: f32,
}

impl Default for Contour {
    fn default() -> Self {
        // Inactive by default so existing documents and PCZ files keep bit-identical
        // rendering; once enabled, Soft at 50% range gives a visible falloff immediately.
        Self { enabled: false, kind: ContourKind::Soft, anti_aliased: true, range: 50.0 }
    }
}

impl Contour {
    pub const fn is_active(&self) -> bool {
        self.enabled && self.range > 0.0
    }

    /// Samples the contour falloff multiplier at `t` in `0.0..=1.0` (0 = edge/full alpha,
    /// 1 = outer/transparent limit). `Linear` is the identity contour (no modulation).
    pub fn sample(&self, t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        let v = match self.kind {
            ContourKind::Linear => 1.0,
            ContourKind::Soft => 1.0 - t * t,
            ContourKind::Gaussian => (-3.0 * t * t).exp(),
        };
        v.clamp(0.0, 1.0)
    }
}

/// Built-in contour curve types offered in the Layer Style contour picker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContourKind {
    #[default]
    Linear,
    Soft,
    Gaussian,
}

impl ContourKind {
    pub const ALL: [Self; 3] = [Self::Linear, Self::Soft, Self::Gaussian];

    pub const fn key(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::Soft => "soft",
            Self::Gaussian => "gaussian",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "linear" => Some(Self::Linear),
            "soft" => Some(Self::Soft),
            "gaussian" => Some(Self::Gaussian),
            _ => None,
        }
    }
}

/// Non-destructive layer style stack attached to [`crate::doc::LayerNode`].
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LayerEffects {
    pub enabled: bool,
    pub drop_shadow: DropShadowEffect,
    #[serde(default)]
    pub inner_shadow: InnerShadowEffect,
    pub stroke: StrokeEffect,
    pub color_overlay: ColorOverlayEffect,
    #[serde(default)]
    pub gradient_overlay: GradientOverlayEffect,
    pub outer_glow: OuterGlowEffect,
    #[serde(default)]
    pub inner_glow: InnerGlowEffect,
    #[serde(default)]
    pub bevel_emboss: BevelEmbossEffect,
    #[serde(default)]
    pub blend_if: BlendIfRamp,
    #[serde(default)]
    pub advanced: AdvancedBlending,
}

impl Default for LayerEffects {
    fn default() -> Self {
        Self {
            enabled: true,
            drop_shadow: DropShadowEffect::default(),
            inner_shadow: InnerShadowEffect::default(),
            stroke: StrokeEffect::default(),
            color_overlay: ColorOverlayEffect::default(),
            gradient_overlay: GradientOverlayEffect::default(),
            outer_glow: OuterGlowEffect::default(),
            inner_glow: InnerGlowEffect::default(),
            bevel_emboss: BevelEmbossEffect::default(),
            blend_if: BlendIfRamp::default(),
            advanced: AdvancedBlending::default(),
        }
    }
}

impl LayerEffects {
    pub fn has_any_enabled(&self) -> bool {
        self.enabled
            && (self.drop_shadow.enabled
                || self.inner_shadow.enabled
                || self.stroke.enabled
                || self.color_overlay.enabled
                || self.gradient_overlay.enabled
                || self.outer_glow.enabled
                || self.inner_glow.enabled
                || self.bevel_emboss.enabled)
    }

    /// Maximum pixel padding outside a dirty region needed to accurately evaluate effects.
    pub fn max_pad(&self) -> i32 {
        if !self.enabled {
            return 0;
        }
        let mut pad = 0i32;
        if self.drop_shadow.enabled {
            let p = (self.drop_shadow.distance.abs() + self.drop_shadow.blur_radius.abs() * 2.0).ceil() as i32;
            pad = pad.max(p);
        }
        if self.inner_shadow.enabled {
            let p = (self.inner_shadow.distance.abs() + self.inner_shadow.blur_radius.abs() * 2.0).ceil() as i32;
            pad = pad.max(p);
        }
        if self.outer_glow.enabled {
            let p = (self.outer_glow.blur_radius.abs() * 2.0 + self.outer_glow.spread.abs()).ceil() as i32;
            pad = pad.max(p);
        }
        if self.inner_glow.enabled {
            let p = (self.inner_glow.blur_radius.abs() * 2.0 + self.inner_glow.choke.abs()).ceil() as i32;
            pad = pad.max(p);
        }
        if self.bevel_emboss.enabled {
            pad = pad.max((self.bevel_emboss.size.abs() * 2.0).ceil() as i32 + 2);
        }
        if self.stroke.enabled {
            pad = pad.max(self.stroke.size.abs().ceil() as i32 + 1);
        }
        pad.min(128)
    }
}

/// Applies a Layer Style [`Contour`] falloff to an effect alpha/height buffer in place.
/// Only pixels with partial alpha and within `range` of the edge are modulated; `Linear`
/// or a disabled contour leaves the buffer untouched.
pub(crate) fn apply_contour_alpha(alpha: &mut [u8], contour: &Contour) {
    if !contour.is_active() || contour.kind == ContourKind::Linear {
        return;
    }
    let r = (contour.range / 100.0).clamp(0.01, 1.0);
    for a in alpha.iter_mut() {
        if *a == 0 || *a == 255 {
            continue;
        }
        let t = 1.0 - f32::from(*a) / 255.0;
        if t >= r {
            continue;
        }
        let level = contour.sample(t / r);
        *a = (f32::from(*a) * level).round() as u8;
    }
}

/// Fast separable box blur (3-pass Gaussian approximation) on a single-channel `w x h` buffer.
pub(crate) fn blur_alpha_u8(src: &[u8], w: usize, h: usize, radius: f32) -> Vec<u8> {
    let r = (radius.round() as isize).clamp(0, 64);
    if r == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut a = src.to_vec();
    let mut b = vec![0u8; w * h];
    let pass_r = ((r as f32 / 1.732).round() as isize).max(1);
    for _ in 0..3 {
        box_blur_h(&a, &mut b, w, h, pass_r);
        box_blur_v(&b, &mut a, w, h, pass_r);
    }
    a
}

fn box_blur_h(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: isize) {
    let diam = (2 * r + 1) as u32;
    for y in 0..h {
        let row = y * w;
        let mut sum: u32 = 0;
        for dx in -r..=r {
            let sx = dx.clamp(0, w as isize - 1) as usize;
            sum += u32::from(src[row + sx]);
        }
        for x in 0..w {
            dst[row + x] = ((sum + diam / 2) / diam) as u8;
            let rem_x = (x as isize - r).clamp(0, w as isize - 1) as usize;
            let add_x = (x as isize + r + 1).clamp(0, w as isize - 1) as usize;
            sum = sum + u32::from(src[row + add_x]) - u32::from(src[row + rem_x]);
        }
    }
}

fn box_blur_v(src: &[u8], dst: &mut [u8], w: usize, h: usize, r: isize) {
    let diam = (2 * r + 1) as u32;
    for x in 0..w {
        let mut sum: u32 = 0;
        for dy in -r..=r {
            let sy = dy.clamp(0, h as isize - 1) as usize;
            sum += u32::from(src[sy * w + x]);
        }
        for y in 0..h {
            dst[y * w + x] = ((sum + diam / 2) / diam) as u8;
            let rem_y = (y as isize - r).clamp(0, h as isize - 1) as usize;
            let add_y = (y as isize + r + 1).clamp(0, h as isize - 1) as usize;
            sum = sum + u32::from(src[add_y * w + x]) - u32::from(src[rem_y * w + x]);
        }
    }
}

/// Circular morphological dilation (`is_max = true`) or erosion (`is_max = false`) of an alpha buffer.
pub(crate) fn morph_alpha_u8(src: &[u8], w: usize, h: usize, radius: f32, dilate: bool) -> Vec<u8> {
    let r = (radius.ceil() as isize).clamp(0, 64);
    if r == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let r_sq = (radius + 0.35) * (radius + 0.35);
    let mut offsets = Vec::new();
    for dy in -r..=r {
        for dx in -r..=r {
            if (dx * dx + dy * dy) as f32 <= r_sq {
                offsets.push((dx, dy));
            }
        }
    }
    let mut out = vec![if dilate { 0 } else { 255 }; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = if dilate { 0u8 } else { 255u8 };
            for &(dx, dy) in &offsets {
                let sx = x as isize + dx;
                let sy = y as isize + dy;
                let v = if sx >= 0 && sy >= 0 && sx < w as isize && sy < h as isize {
                    src[sy as usize * w + sx as usize]
                } else {
                    0
                };
                if dilate {
                    if v > acc {
                        acc = v;
                        if acc == 255 {
                            break;
                        }
                    }
                } else if v < acc {
                    acc = v;
                    if acc == 0 {
                        break;
                    }
                }
            }
            out[y * w + x] = acc;
        }
    }
    out
}
