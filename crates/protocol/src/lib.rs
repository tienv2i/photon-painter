use fw_protocol::ProtocolCommand;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

pub const APP_SLUG: &str = "photon-painter";
pub const APP_ID_BASE: &str = "io.github.tienv2i.Photon.Painter";
pub const APP_DISPLAY_NAME: &str = "Photon Painter";
pub const APP_ENV_PREFIX: &str = "PHOTON_PAINTER";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Locale {
    #[default]
    En,
    Vi,
}

impl Locale {
    pub const ALL: [Self; 2] = [Self::En, Self::Vi];

    pub const fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Vi => "vi",
        }
    }

    pub const fn native_label(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::Vi => "Tiếng Việt",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ThemePref {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemePref {
    pub const ALL: [Self; 3] = [Self::System, Self::Dark, Self::Light];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum FontPreset {
    #[default]
    NotoSans,
    Roboto,
    RobotoCondensed,
    NotoSerif,
    NotoSerifDisplay,
    LiberationSerif,
    NotoSansMono,
}

impl FontPreset {
    pub const ALL: [Self; 7] = [
        Self::NotoSans,
        Self::Roboto,
        Self::RobotoCondensed,
        Self::NotoSerif,
        Self::NotoSerifDisplay,
        Self::LiberationSerif,
        Self::NotoSansMono,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::NotoSans => "Noto Sans",
            Self::Roboto => "Roboto",
            Self::RobotoCondensed => "Roboto Condensed",
            Self::NotoSerif => "Noto Serif",
            Self::NotoSerifDisplay => "Noto Serif Display",
            Self::LiberationSerif => "Liberation Serif",
            Self::NotoSansMono => "Noto Sans Mono",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum AntiAliasingPref {
    Off,
    #[default]
    Smooth,
    HighQuality,
}

impl AntiAliasingPref {
    pub const ALL: [Self; 3] = [Self::Off, Self::Smooth, Self::HighQuality];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ToolId {
    Move,
    MarqueeRect,
    Lasso,
    MagicWand,
    Crop,
    Eyedropper,
    #[default]
    Brush,
    Eraser,
    Fill,
    Gradient,
    Clone,
    Blur,
    Dodge,
    SelectShape,
    Pen,
    Text,
    Shape,
    Hand,
    RotateView,
    Zoom,
}

impl ToolId {
    pub const ALL: [Self; 20] = [
        Self::Move,
        Self::MarqueeRect,
        Self::Lasso,
        Self::MagicWand,
        Self::Crop,
        Self::Eyedropper,
        Self::Brush,
        Self::Eraser,
        Self::Fill,
        Self::Gradient,
        Self::Clone,
        Self::Blur,
        Self::Dodge,
        Self::SelectShape,
        Self::Pen,
        Self::Text,
        Self::Shape,
        Self::Hand,
        Self::RotateView,
        Self::Zoom,
    ];

    pub const fn shortcut(self) -> &'static str {
        match self {
            Self::Move => "V",
            Self::MarqueeRect => "M",
            Self::Lasso => "L",
            Self::MagicWand => "W",
            Self::Crop => "C",
            Self::Eyedropper => "I",
            Self::Brush => "B",
            Self::Eraser => "E",
            Self::Fill => "G",
            Self::Gradient => "Shift+G",
            Self::Clone => "S",
            Self::Blur => "Shift+R",
            Self::Dodge => "O",
            Self::SelectShape => "A",
            Self::Pen => "P",
            Self::Text => "T",
            Self::Shape => "U",
            Self::Hand => "H",
            Self::RotateView => "R",
            Self::Zoom => "Z",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BlendMode {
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

impl BlendMode {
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

    pub const fn is_non_separable(self) -> bool {
        matches!(
            self,
            Self::Hue | Self::Saturation | Self::Color | Self::Luminosity
        )
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ColorModel {
    #[default]
    Rgba,
    GrayscaleA,
    CmykProof,
}

impl ColorModel {
    pub const ALL: [Self; 3] = [Self::Rgba, Self::GrayscaleA, Self::CmykProof];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Rgba => "RGB/Alpha",
            Self::GrayscaleA => "Grayscale/Alpha",
            Self::CmykProof => "CMYK Proof",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Rgba => "RGB",
            Self::GrayscaleA => "Gray",
            Self::CmykProof => "CMYK",
        }
    }

    pub const fn channels(self) -> u64 {
        match self {
            Self::Rgba => 4,
            Self::GrayscaleA => 2,
            Self::CmykProof => 5,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BitDepth {
    #[default]
    UInt8,
    UInt16,
    Float16,
    Float32,
}

impl BitDepth {
    pub const ALL: [Self; 4] = [Self::UInt8, Self::UInt16, Self::Float16, Self::Float32];

    pub const fn label(self) -> &'static str {
        match self {
            Self::UInt8 => "8-bit integer",
            Self::UInt16 => "16-bit integer",
            Self::Float16 => "16-bit float (HDR)",
            Self::Float32 => "32-bit float (HDR)",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::UInt8 => "8",
            Self::UInt16 => "16",
            Self::Float16 => "16F",
            Self::Float32 => "32F",
        }
    }

    pub const fn bytes_per_channel(self) -> u64 {
        match self {
            Self::UInt8 => 1,
            Self::UInt16 | Self::Float16 => 2,
            Self::Float32 => 4,
        }
    }

    pub const fn is_float(self) -> bool {
        matches!(self, Self::Float16 | Self::Float32)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ColorProfile {
    #[default]
    Srgb,
    SrgbLinear,
    DisplayP3,
    Rec2020,
}

impl ColorProfile {
    pub const ALL: [Self; 4] = [Self::Srgb, Self::SrgbLinear, Self::DisplayP3, Self::Rec2020];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Srgb => "sRGB (Default)",
            Self::SrgbLinear => "sRGB Linear",
            Self::DisplayP3 => "Display P3",
            Self::Rec2020 => "Rec.2020",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BackgroundMode {
    /// Krita-style locked Background layer below an optional empty Paint Layer.
    #[default]
    AsFirstLayer,
    /// Krita-style canvas projection background color (first layer is a transparent Paint Layer).
    AsCanvasColor,
}

impl BackgroundMode {
    pub const ALL: [Self; 2] = [Self::AsFirstLayer, Self::AsCanvasColor];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum MeasurementUnit {
    #[default]
    Pixels,
    Millimeters,
    Centimeters,
    Inches,
}

impl MeasurementUnit {
    pub const ALL: [Self; 4] = [
        Self::Pixels,
        Self::Millimeters,
        Self::Centimeters,
        Self::Inches,
    ];

    pub const fn suffix(self) -> &'static str {
        match self {
            Self::Pixels => "px",
            Self::Millimeters => "mm",
            Self::Centimeters => "cm",
            Self::Inches => "in",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Pixels => "Pixels (px)",
            Self::Millimeters => "Millimeters (mm)",
            Self::Centimeters => "Centimeters (cm)",
            Self::Inches => "Inches (in)",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LayerNodeKind {
    // 7 Krita Layer types (KisLayer)
    #[default]
    Paint,
    Vector,
    Group,
    Fill,
    Clone,
    Filter,
    File,
    // 4 Krita Mask types (KisMask child nodes)
    TransparencyMask,
    FilterMask,
    TransformMask,
    SelectionMask,
}

impl LayerNodeKind {
    pub const fn is_mask(self) -> bool {
        matches!(
            self,
            Self::TransparencyMask | Self::FilterMask | Self::TransformMask | Self::SelectionMask
        )
    }

    pub const fn is_group(self) -> bool {
        matches!(self, Self::Group)
    }

    pub const fn is_raster_paintable(self) -> bool {
        matches!(
            self,
            Self::Paint | Self::TransparencyMask | Self::SelectionMask
        )
    }

    pub const fn default_name_prefix(self) -> &'static str {
        match self {
            Self::Paint => "Paint Layer",
            Self::Vector => "Vector Layer",
            Self::Group => "Group",
            Self::Fill => "Fill Layer",
            Self::Clone => "Clone Layer",
            Self::Filter => "Filter Layer",
            Self::File => "File Layer",
            Self::TransparencyMask => "Transparency Mask",
            Self::FilterMask => "Filter Mask",
            Self::TransformMask => "Transform Mask",
            Self::SelectionMask => "Selection Mask",
        }
    }
}

/// Krita 8-color layer label tags (plus None).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum LayerColorLabel {
    #[default]
    None,
    Blue,
    Green,
    Yellow,
    Orange,
    Brown,
    Red,
    Purple,
    Gray,
}

impl LayerColorLabel {
    pub const ALL: [Self; 9] = [
        Self::None,
        Self::Blue,
        Self::Green,
        Self::Yellow,
        Self::Orange,
        Self::Brown,
        Self::Red,
        Self::Purple,
        Self::Gray,
    ];

    pub const fn rgb(self) -> Option<[u8; 3]> {
        match self {
            Self::None => None,
            Self::Blue => Some([91, 155, 213]),
            Self::Green => Some([112, 173, 71]),
            Self::Yellow => Some([235, 200, 68]),
            Self::Orange => Some([237, 125, 49]),
            Self::Brown => Some([165, 110, 72]),
            Self::Red => Some([224, 82, 82]),
            Self::Purple => Some([166, 108, 214]),
            Self::Gray => Some([140, 145, 152]),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum LayerMaskEffect {
    GaussianBlur {
        radius: u16,
    },
    Transform {
        x: i32,
        y: i32,
        scale_pct: u16,
        rotation_deg: i16,
    },
}

impl LayerMaskEffect {
    pub fn for_kind(kind: LayerNodeKind) -> Option<Self> {
        match kind {
            LayerNodeKind::FilterMask => Some(Self::GaussianBlur { radius: 4 }),
            LayerNodeKind::TransformMask => Some(Self::Transform {
                x: 0,
                y: 0,
                scale_pct: 100,
                rotation_deg: 0,
            }),
            _ => None,
        }
    }

    pub fn matches_kind(self, kind: LayerNodeKind) -> bool {
        matches!(
            (self, kind),
            (Self::GaussianBlur { .. }, LayerNodeKind::FilterMask)
                | (Self::Transform { .. }, LayerNodeKind::TransformMask)
        )
    }
}

/// Split-slider luminance range (`0..=255`) for Photoshop-style `Blend If`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct BlendIfRange {
    pub black_min: u8,
    pub black_max: u8,
    pub white_min: u8,
    pub white_max: u8,
}

impl Default for BlendIfRange {
    fn default() -> Self {
        Self {
            black_min: 0,
            black_max: 0,
            white_min: 255,
            white_max: 255,
        }
    }
}

impl BlendIfRange {
    pub const fn is_default(self) -> bool {
        self.black_min == 0 && self.black_max == 0 && self.white_min == 255 && self.white_max == 255
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct DropShadowStyle {
    pub enabled: bool,
    pub color: [u8; 3],
    pub opacity_pct: u8,
    pub angle_deg: i16,
    pub distance_px: u16,
    pub size_px: u16,
    pub blend_mode: BlendMode,
}

impl Default for DropShadowStyle {
    fn default() -> Self {
        Self {
            enabled: false,
            color: [0, 0, 0],
            opacity_pct: 65,
            angle_deg: 120,
            distance_px: 8,
            size_px: 10,
            blend_mode: BlendMode::Multiply,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct OuterGlowStyle {
    pub enabled: bool,
    pub color: [u8; 3],
    pub opacity_pct: u8,
    pub size_px: u16,
    pub blend_mode: BlendMode,
}

impl Default for OuterGlowStyle {
    fn default() -> Self {
        Self {
            enabled: false,
            color: [255, 240, 160],
            opacity_pct: 75,
            size_px: 12,
            blend_mode: BlendMode::Screen,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum StrokeStylePosition {
    #[default]
    Outside,
    Inside,
    Center,
}

impl StrokeStylePosition {
    pub const ALL: [Self; 3] = [Self::Outside, Self::Inside, Self::Center];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Outside => "Outside",
            Self::Inside => "Inside",
            Self::Center => "Center",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct StrokeStyle {
    pub enabled: bool,
    pub color: [u8; 3],
    pub opacity_pct: u8,
    pub size_px: u16,
    pub position: StrokeStylePosition,
    pub blend_mode: BlendMode,
}

impl Default for StrokeStyle {
    fn default() -> Self {
        Self {
            enabled: false,
            color: [0, 0, 0],
            opacity_pct: 100,
            size_px: 3,
            position: StrokeStylePosition::Outside,
            blend_mode: BlendMode::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct InnerShadowStyle {
    pub enabled: bool,
    pub color: [u8; 3],
    pub opacity_pct: u8,
    pub angle_deg: i16,
    pub distance_px: u16,
    pub size_px: u16,
    pub blend_mode: BlendMode,
}

impl Default for InnerShadowStyle {
    fn default() -> Self {
        Self {
            enabled: false,
            color: [0, 0, 0],
            opacity_pct: 60,
            angle_deg: 120,
            distance_px: 6,
            size_px: 8,
            blend_mode: BlendMode::Multiply,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct InnerGlowStyle {
    pub enabled: bool,
    pub color: [u8; 3],
    pub opacity_pct: u8,
    pub size_px: u16,
    pub blend_mode: BlendMode,
}

impl Default for InnerGlowStyle {
    fn default() -> Self {
        Self {
            enabled: false,
            color: [255, 250, 210],
            opacity_pct: 65,
            size_px: 10,
            blend_mode: BlendMode::Screen,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct ColorOverlayStyle {
    pub enabled: bool,
    pub color: [u8; 3],
    pub opacity_pct: u8,
    pub blend_mode: BlendMode,
}

impl Default for ColorOverlayStyle {
    fn default() -> Self {
        Self {
            enabled: false,
            color: [230, 57, 70],
            opacity_pct: 100,
            blend_mode: BlendMode::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct GradientOverlayStyle {
    pub enabled: bool,
    pub start_color: [u8; 3],
    pub end_color: [u8; 3],
    pub opacity_pct: u8,
    pub angle_deg: i16,
    pub scale_pct: u16,
    pub reverse: bool,
    pub blend_mode: BlendMode,
}

impl Default for GradientOverlayStyle {
    fn default() -> Self {
        Self {
            enabled: false,
            start_color: [30, 120, 240],
            end_color: [235, 65, 130],
            opacity_pct: 100,
            angle_deg: 90,
            scale_pct: 100,
            reverse: false,
            blend_mode: BlendMode::Normal,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct BevelEmbossStyle {
    pub enabled: bool,
    pub depth_pct: u16,
    pub size_px: u16,
    pub angle_deg: i16,
    pub highlight_color: [u8; 3],
    pub highlight_opacity_pct: u8,
    pub shadow_color: [u8; 3],
    pub shadow_opacity_pct: u8,
    pub inner: bool,
}

impl Default for BevelEmbossStyle {
    fn default() -> Self {
        Self {
            enabled: false,
            depth_pct: 100,
            size_px: 6,
            angle_deg: 120,
            highlight_color: [255, 255, 255],
            highlight_opacity_pct: 75,
            shadow_color: [0, 0, 0],
            shadow_opacity_pct: 65,
            inner: true,
        }
    }
}

/// Non-destructive Layer Blending Options & Layer Style (`fx`) configuration persisted per layer.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct LayerStyleConfig {
    pub channel_r: bool,
    pub channel_g: bool,
    pub channel_b: bool,
    pub blend_if_this: BlendIfRange,
    pub blend_if_under: BlendIfRange,
    pub drop_shadow: DropShadowStyle,
    pub inner_shadow: InnerShadowStyle,
    pub outer_glow: OuterGlowStyle,
    pub inner_glow: InnerGlowStyle,
    pub stroke: StrokeStyle,
    pub color_overlay: ColorOverlayStyle,
    pub gradient_overlay: GradientOverlayStyle,
    pub bevel_emboss: BevelEmbossStyle,
}

impl Default for LayerStyleConfig {
    fn default() -> Self {
        Self {
            channel_r: true,
            channel_g: true,
            channel_b: true,
            blend_if_this: BlendIfRange::default(),
            blend_if_under: BlendIfRange::default(),
            drop_shadow: DropShadowStyle::default(),
            inner_shadow: InnerShadowStyle::default(),
            outer_glow: OuterGlowStyle::default(),
            inner_glow: InnerGlowStyle::default(),
            stroke: StrokeStyle::default(),
            color_overlay: ColorOverlayStyle::default(),
            gradient_overlay: GradientOverlayStyle::default(),
            bevel_emboss: BevelEmbossStyle::default(),
        }
    }
}

impl LayerStyleConfig {
    /// True when any visible `fx` effect is enabled (controls the `fx` badge on Layers Panel).
    pub const fn has_fx(&self) -> bool {
        self.drop_shadow.enabled
            || self.inner_shadow.enabled
            || self.outer_glow.enabled
            || self.inner_glow.enabled
            || self.stroke.enabled
            || self.color_overlay.enabled
            || self.gradient_overlay.enabled
            || self.bevel_emboss.enabled
    }

    /// True when any `fx`, channel mask, or `Blend If` range deviates from default normal blending.
    pub const fn has_any_effect(&self) -> bool {
        self.has_fx()
            || !self.channel_r
            || !self.channel_g
            || !self.channel_b
            || !self.blend_if_this.is_default()
            || !self.blend_if_under.is_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct LayerItem {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub kind: LayerNodeKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent_id: Option<u64>,
    #[serde(default = "default_true")]
    pub expanded: bool,
    #[serde(default)]
    pub pass_through: bool,
    pub visible: bool,
    pub locked: bool,
    #[serde(default)]
    pub alpha_locked: bool,
    #[serde(default)]
    pub inherit_alpha: bool,
    #[serde(default)]
    pub color_label: LayerColorLabel,
    pub opacity_pct: u8,
    pub fill_pct: u8,
    pub blend_mode: BlendMode,
    pub has_mask: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mask_effect: Option<LayerMaskEffect>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clone_source_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_rgba: Option<[u8; 4]>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<LayerStyleConfig>,
}

/// IDs in a layer subtree, including masks, in document stacking order.
pub fn layer_subtree_ids(layers: &[LayerItem], root: u64) -> Vec<u64> {
    let mut ids = std::collections::HashSet::from([root]);
    let mut parents = vec![root];
    while let Some(parent) = parents.pop() {
        for child in layers
            .iter()
            .filter(|layer| layer.parent_id == Some(parent))
        {
            if ids.insert(child.id) {
                parents.push(child.id);
            }
        }
    }
    layers
        .iter()
        .filter(|layer| ids.contains(&layer.id))
        .map(|layer| layer.id)
        .collect()
}

impl LayerItem {
    pub fn new_of_kind(
        id: u64,
        kind: LayerNodeKind,
        name: impl Into<String>,
        parent_id: Option<u64>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            kind,
            parent_id,
            expanded: true,
            pass_through: false,
            visible: true,
            locked: false,
            alpha_locked: false,
            inherit_alpha: false,
            color_label: LayerColorLabel::None,
            opacity_pct: 100,
            fill_pct: 100,
            blend_mode: BlendMode::Normal,
            has_mask: false,
            mask_effect: LayerMaskEffect::for_kind(kind),
            clone_source_id: None,
            fill_rgba: None,
            style: None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GuideOrientation {
    #[default]
    Horizontal,
    Vertical,
}

impl GuideOrientation {
    pub const ALL: [Self; 2] = [Self::Horizontal, Self::Vertical];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Horizontal => "Horizontal",
            Self::Vertical => "Vertical",
        }
    }
}

/// Persistent per-document user guide line (`pos_tenths` stores `0.1 px` units to preserve `Eq`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
pub struct GuideLine {
    pub id: u64,
    pub orientation: GuideOrientation,
    pub pos_tenths: i32,
}

impl GuideLine {
    pub fn from_px(id: u64, orientation: GuideOrientation, pos_px: f32) -> Self {
        Self {
            id,
            orientation,
            pos_tenths: (pos_px * 10.0).round() as i32,
        }
    }

    pub fn pos_px(self) -> f32 {
        self.pos_tenths as f32 * 0.1
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GridStyle {
    #[default]
    Lines,
    Dashed,
    Dots,
}

impl GridStyle {
    pub const ALL: [Self; 3] = [Self::Lines, Self::Dashed, Self::Dots];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Lines => "Lines",
            Self::Dashed => "Dashed",
            Self::Dots => "Dots",
        }
    }
}

/// Configurable document grid settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct GridConfig {
    pub spacing_px: u16,
    pub subdivisions: u8,
    pub style: GridStyle,
    pub color_rgba: [u8; 4],
    pub sub_color_rgba: [u8; 4],
}

impl Default for GridConfig {
    fn default() -> Self {
        Self {
            spacing_px: 64,
            subdivisions: 4,
            style: GridStyle::Lines,
            color_rgba: [128, 134, 148, 96],
            sub_color_rgba: [128, 134, 148, 42],
        }
    }
}

/// Global snap & Smart Guide configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct SnapConfig {
    pub enabled: bool,
    pub snap_to_grid: bool,
    pub snap_to_guides: bool,
    pub snap_to_document_bounds: bool,
    pub snap_to_layers: bool,
    pub show_smart_guides: bool,
    /// Screen-space snap capture radius in pixels (`2..=24`).
    pub threshold_px: u8,
}

impl Default for SnapConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            snap_to_grid: true,
            snap_to_guides: true,
            snap_to_document_bounds: true,
            snap_to_layers: true,
            show_smart_guides: true,
            threshold_px: 8,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DocumentTab {
    pub id: u64,
    pub title: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file_path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_path: Option<String>,
    pub width: u32,
    pub height: u32,
    pub dpi: u32,
    #[serde(default)]
    pub unit: MeasurementUnit,
    #[serde(default)]
    pub color_model: ColorModel,
    #[serde(default)]
    pub bit_depth: BitDepth,
    #[serde(default)]
    pub color_profile: ColorProfile,
    #[serde(default)]
    pub background_mode: BackgroundMode,
    #[serde(default = "default_bg_rgba")]
    pub background_rgba: [u8; 4],
    pub zoom_pct: u32,
    pub dirty: bool,
    pub layers: Vec<LayerItem>,
    pub active_layer_id: u64,
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub selected_layer_ids: std::collections::BTreeSet<u64>,
    #[serde(default)]
    pub guides: Vec<GuideLine>,
}

const fn default_bg_rgba() -> [u8; 4] {
    [255, 255, 255, 255]
}

const fn default_true() -> bool {
    true
}

impl DocumentTab {
    /// Short Krita-style color space tag (e.g. `RGB/8`, `RGB/16F`, `Gray/16`).
    pub fn color_space_tag(&self) -> String {
        format!(
            "{}/{}",
            self.color_model.short_label(),
            self.bit_depth.short_label()
        )
    }

    /// Estimated uncompressed RAM per full paint layer in bytes.
    pub fn estimated_layer_bytes(&self) -> u64 {
        (self.width as u64)
            * (self.height as u64)
            * self.color_model.channels()
            * self.bit_depth.bytes_per_channel()
    }

    /// Returns the effective selected layer IDs in stack order.
    /// Always includes existing layers from `selected_layer_ids`, falling back to `[active_layer_id]` if empty.
    pub fn effective_selected_layer_ids(&self) -> Vec<u64> {
        let mut ids: Vec<u64> = self
            .layers
            .iter()
            .filter(|l| self.selected_layer_ids.contains(&l.id))
            .map(|l| l.id)
            .collect();
        if ids.is_empty() && self.layers.iter().any(|l| l.id == self.active_layer_id) {
            ids.push(self.active_layer_id);
        }
        ids
    }
}

/// Sanitize a document title using cross-platform (Windows-strict) filename rules while
/// preserving Unicode/Vietnamese characters.
pub fn sanitized_document_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|&c| {
            !c.is_control() && !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
        .collect();
    cleaned.trim().trim_end_matches(['.', ' ']).to_owned()
}

/// Keyboard shortcut preset selectable in Preferences.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShortcutPreset {
    /// Photoshop-aligned default (`M` = Marquee, `Shift+M` = Mirror View, `Ctrl+[/]` = Layer Order, `Ctrl+Shift+E` = Merge Visible).
    #[default]
    Photoshop,
    /// Krita-aligned preset (`M` = Mirror View, `Shift+M` = Marquee, `1..6` = Canvas Zoom/Rotate).
    Krita,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct PreferencesState {
    pub theme: ThemePref,
    pub locale: Locale,
    pub font: FontPreset,
    /// `None` = follow system UI scale; `Some(75..=200)` = explicit percentage.
    pub ui_scale_pct: Option<u16>,
    /// User font scale percentage (`80..=150`).
    pub font_scale_pct: u16,
    pub anti_aliasing: AntiAliasingPref,
    pub tool_rail_two_columns: bool,
    pub show_panel_titles: bool,
    pub live_preview_default: bool,
    #[serde(default)]
    pub shortcut_preset: ShortcutPreset,
}

impl Default for PreferencesState {
    fn default() -> Self {
        Self {
            theme: ThemePref::System,
            locale: Locale::En,
            font: FontPreset::NotoSans,
            ui_scale_pct: None,
            font_scale_pct: 100,
            anti_aliasing: AntiAliasingPref::Smooth,
            tool_rail_two_columns: false,
            show_panel_titles: true,
            live_preview_default: true,
            shortcut_preset: ShortcutPreset::Photoshop,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BrushTipShape {
    #[default]
    Round,
    Square,
    SoftStar,
    Chalk,
}

impl BrushTipShape {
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

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BrushColorSource {
    #[default]
    Solid,
    FgBgJitter,
    GradientAlongStroke,
    GradientPerDab,
}

impl BrushColorSource {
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

/// Photoshop-inspired modular Brush Style & Dynamics configuration (serializable for presets).
/// How the middle body section (`head_slice_pct..tail_slice_pct`) of a 3-Slice Art Ribbon
/// behaves when mapped along a stroke or vector path.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ArtRibbonBodyMode {
    /// Stretch only the body between the fixed-proportion Head and Tail.
    #[default]
    Stretch,
    /// Tile/repeat the body seamlessly between the fixed-proportion Head and Tail.
    Tile,
}

impl ArtRibbonBodyMode {
    pub const ALL: [Self; 2] = [Self::Stretch, Self::Tile];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Stretch => "Stretch Body",
            Self::Tile => "Tile Body",
        }
    }
}

/// 3-Slice Art-Ribbon Brush configuration (Head – Body – Tail):
/// Head (`0..head_slice_pct`) and Tail (`tail_slice_pct..100`) keep their natural aspect ratio
/// without stretching; only the middle Body stretches or tiles along the path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct ArtRibbonConfig {
    pub enabled: bool,
    /// Normalized head boundary in percent (`0..=90`, must be `< tail_slice_pct`).
    pub head_slice_pct: u8,
    /// Normalized tail boundary in percent (`10..=100`, must be `> head_slice_pct`).
    pub tail_slice_pct: u8,
    pub body_mode: ArtRibbonBodyMode,
    /// Flip artwork vertically across the path normal.
    pub flip_y: bool,
    /// Multiply artwork luminance/alpha by the active Foreground color instead of using full RGBA.
    pub tint_with_fg: bool,
}

impl Default for ArtRibbonConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            head_slice_pct: 25,
            tail_slice_pct: 75,
            body_mode: ArtRibbonBodyMode::Stretch,
            flip_y: false,
            tint_with_fg: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct BrushStyleConfig {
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

    // Color & Gradient Dynamics
    pub color_dynamics_enabled: bool,
    pub color_source: BrushColorSource,
    pub gradient_stops: Vec<GradientStop>,
    pub gradient_cycle_px: f32,
    pub gradient_repeat: GradientRepeat,
    pub hue_jitter_pct: u8,
    pub saturation_jitter_pct: u8,
    pub lightness_jitter_pct: u8,

    // Transfer & Blend / Glow
    pub transfer_enabled: bool,
    pub opacity_jitter_pct: u8,
    pub flow_jitter_pct: u8,
    pub blend_mode: BlendMode,

    // 3-Slice Art Ribbon (Head – Body – Tail)
    pub art_ribbon: ArtRibbonConfig,
}

impl Default for BrushStyleConfig {
    fn default() -> Self {
        Self {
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
            color_source: BrushColorSource::Solid,
            gradient_stops: Vec::new(),
            gradient_cycle_px: 256.0,
            gradient_repeat: GradientRepeat::Alternating,
            hue_jitter_pct: 0,
            saturation_jitter_pct: 0,
            lightness_jitter_pct: 0,
            transfer_enabled: false,
            opacity_jitter_pct: 0,
            flow_jitter_pct: 0,
            blend_mode: BlendMode::Normal,
            art_ribbon: ArtRibbonConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum BrushSmoothingMode {
    Off,
    #[default]
    Basic,
    Stabilizer,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ResampleFilter {
    Nearest,
    Bilinear,
    #[default]
    Bicubic,
    BicubicSmoother,
    BicubicSharper,
    BicubicAutomatic,
    Gaussian,
    Lanczos,
}

impl ResampleFilter {
    pub const ALL: [Self; 8] = [
        Self::Nearest,
        Self::Bilinear,
        Self::Bicubic,
        Self::BicubicSmoother,
        Self::BicubicSharper,
        Self::BicubicAutomatic,
        Self::Gaussian,
        Self::Lanczos,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Nearest => "Nearest Neighbor",
            Self::Bilinear => "Bilinear",
            Self::Bicubic => "Bicubic",
            Self::BicubicSmoother => "Bicubic Smoother",
            Self::BicubicSharper => "Bicubic Sharper",
            Self::BicubicAutomatic => "Bicubic Automatic",
            Self::Gaussian => "Gaussian",
            Self::Lanczos => "Lanczos3",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum SelectionOp {
    #[default]
    Replace,
    Add,
    Subtract,
    Intersect,
}

/// Gradient geometry shape (matching `photon-image-editor`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GradientKind {
    #[default]
    Linear,
    Bilinear,
    Radial,
    Square,
    Conical,
    Spiral,
}

impl GradientKind {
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

/// Gradient repeat policy outside `[0.0, 1.0]`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum GradientRepeat {
    #[default]
    None,
    Forwards,
    Alternating,
}

impl GradientRepeat {
    pub const ALL: [Self; 3] = [Self::None, Self::Forwards, Self::Alternating];

    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Forwards => "Forwards",
            Self::Alternating => "Alternating",
        }
    }
}

/// Single color/alpha stop along a gradient ramp (`pos` in `[0.0, 1.0]`, `alpha` in `[0.0, 1.0]`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GradientStop {
    pub pos: f64,
    pub color: [u8; 3],
    #[serde(default = "default_one_f64")]
    pub alpha: f64,
}

/// Deterministic parameters for gradient rendering.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct GradientParams {
    pub start: [f64; 2],
    pub end: [f64; 2],
    pub stops: Vec<GradientStop>,
    #[serde(default)]
    pub kind: GradientKind,
    #[serde(default)]
    pub repeat: GradientRepeat,
    #[serde(default)]
    pub blend_mode: BlendMode,
    #[serde(default = "default_one_f32")]
    pub opacity: f32,
    #[serde(default)]
    pub reverse: bool,
    #[serde(default = "default_true")]
    pub dither: bool,
}

/// Vector shape primitive kind.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum ShapeKind {
    Line,
    #[default]
    Rectangle,
    RoundedRect,
    Ellipse,
    Polygon,
    Star,
}

impl ShapeKind {
    pub const ALL: [Self; 6] = [
        Self::Line,
        Self::Rectangle,
        Self::RoundedRect,
        Self::Ellipse,
        Self::Polygon,
        Self::Star,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Line => "Line",
            Self::Rectangle => "Rectangle",
            Self::RoundedRect => "Rounded Rect",
            Self::Ellipse => "Ellipse",
            Self::Polygon => "Polygon",
            Self::Star => "Star",
        }
    }
}

const fn default_one_f64() -> f64 {
    1.0
}

const fn default_one_f32() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct AppState {
    pub revision: u64,
    pub documents: Vec<DocumentTab>,
    /// `None` displays the Home Screen tab; `Some(id)` displays that document.
    pub active_doc_id: Option<u64>,
    pub active_tool: ToolId,
    #[serde(default = "default_brush_preset_id")]
    pub brush_preset_id: String,
    pub brush_size: u16,
    pub brush_hardness: u8,
    pub brush_opacity: u8,
    pub brush_flow: u8,
    #[serde(default)]
    pub brush_tip_shape: BrushTipShape,
    #[serde(default = "default_brush_spacing")]
    pub brush_spacing_pct: u8,
    #[serde(default = "default_brush_roundness")]
    pub brush_roundness_pct: u8,
    #[serde(default)]
    pub brush_angle_deg: i16,
    #[serde(default)]
    pub brush_smoothing_mode: BrushSmoothingMode,
    #[serde(default = "default_brush_smoothing")]
    pub brush_smoothing_pct: u8,
    #[serde(default)]
    pub eraser_mode: bool,
    #[serde(default)]
    pub selection_op: SelectionOp,
    #[serde(default = "default_wand_tolerance")]
    pub wand_tolerance: u8,
    pub fg_color: [u8; 3],
    pub bg_color: [u8; 3],
    pub quick_mask: bool,
    pub show_rulers: bool,
    pub show_grid: bool,
    pub show_guides: bool,
    #[serde(default)]
    pub guides_locked: bool,
    #[serde(default)]
    pub grid_config: GridConfig,
    #[serde(default)]
    pub snap_config: SnapConfig,
    #[serde(default = "default_true")]
    pub show_pixel_grid: bool,
    #[serde(default = "default_true")]
    pub show_extras: bool,
    #[serde(default)]
    pub zoom_tool_zooms_out: bool,
    #[serde(default = "default_true")]
    pub zoom_scrubby: bool,
    pub right_sidebar_width: u16,
    pub preferences: PreferencesState,
    pub history_entries: Vec<String>,
}

fn default_brush_preset_id() -> String {
    "hard_round".to_owned()
}
const fn default_brush_spacing() -> u8 {
    12
}
const fn default_brush_roundness() -> u8 {
    100
}
const fn default_brush_smoothing() -> u8 {
    20
}
const fn default_wand_tolerance() -> u8 {
    32
}

impl Default for AppState {
    fn default() -> Self {
        let default_doc = DocumentTab {
            id: 1,
            title: "Untitled-1".to_owned(),
            file_path: None,
            import_path: None,
            width: 1920,
            height: 1080,
            dpi: 72,
            unit: MeasurementUnit::Pixels,
            color_model: ColorModel::Rgba,
            bit_depth: BitDepth::UInt8,
            color_profile: ColorProfile::Srgb,
            background_mode: BackgroundMode::AsCanvasColor,
            background_rgba: [255, 255, 255, 255],
            zoom_pct: 100,
            dirty: false,
            layers: vec![LayerItem::new_of_kind(
                2,
                LayerNodeKind::Paint,
                "Paint Layer 1",
                None,
            )],
            active_layer_id: 2,
            selected_layer_ids: std::collections::BTreeSet::new(),
            guides: Vec::new(),
        };
        Self {
            revision: 0,
            documents: vec![default_doc],
            active_doc_id: Some(1),
            active_tool: ToolId::Brush,
            brush_preset_id: default_brush_preset_id(),
            brush_size: 24,
            brush_hardness: 85,
            brush_opacity: 100,
            brush_flow: 100,
            brush_tip_shape: BrushTipShape::Round,
            brush_spacing_pct: 12,
            brush_roundness_pct: 100,
            brush_angle_deg: 0,
            brush_smoothing_mode: BrushSmoothingMode::Basic,
            brush_smoothing_pct: 20,
            eraser_mode: false,
            selection_op: SelectionOp::Replace,
            wand_tolerance: 32,
            fg_color: [0x22, 0x24, 0x2a],
            bg_color: [0xff, 0xff, 0xff],
            quick_mask: false,
            show_rulers: true,
            show_grid: false,
            show_guides: true,
            guides_locked: false,
            grid_config: GridConfig::default(),
            snap_config: SnapConfig::default(),
            show_pixel_grid: true,
            show_extras: true,
            zoom_tool_zooms_out: false,
            zoom_scrubby: true,
            right_sidebar_width: 280,
            preferences: PreferencesState::default(),
            history_entries: vec!["New Document (1920×1080)".to_owned()],
        }
    }
}

impl AppState {
    pub fn active_document(&self) -> Option<&DocumentTab> {
        let id = self.active_doc_id?;
        self.documents.iter().find(|d| d.id == id)
    }

    pub fn active_document_mut(&mut self) -> Option<&mut DocumentTab> {
        let id = self.active_doc_id?;
        self.documents.iter_mut().find(|d| d.id == id)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum AppCommand {
    NewDocument {
        title: Option<String>,
        width: Option<u32>,
        height: Option<u32>,
        dpi: Option<u32>,
        #[serde(default)]
        unit: Option<MeasurementUnit>,
        #[serde(default)]
        color_model: Option<ColorModel>,
        #[serde(default)]
        bit_depth: Option<BitDepth>,
        #[serde(default)]
        color_profile: Option<ColorProfile>,
        #[serde(default)]
        background_mode: Option<BackgroundMode>,
        #[serde(default)]
        background_rgba: Option<[u8; 4]>,
        #[serde(default)]
        add_empty_layer: Option<bool>,
    },
    OpenDocument {
        title: String,
        width: u32,
        height: u32,
        dpi: u32,
        file_path: Option<String>,
        import_path: Option<String>,
        #[serde(default)]
        background_rgba: Option<[u8; 4]>,
        layers: Vec<LayerItem>,
    },
    SetDocumentBackground {
        rgba: [u8; 4],
    },
    ResizeDocument {
        width: u32,
        height: u32,
        #[serde(default)]
        background_rgba: Option<[u8; 4]>,
    },
    CloneBackgroundToLayer,
    MarkSaved {
        id: u64,
        file_path: Option<String>,
        title: Option<String>,
    },
    MarkDirty {
        id: u64,
    },
    CloseDocument {
        id: u64,
    },
    SelectDocument {
        id: Option<u64>,
    },
    SelectTool {
        tool: ToolId,
    },
    SetBrushOptions {
        size: Option<u16>,
        hardness: Option<u8>,
        opacity: Option<u8>,
        flow: Option<u8>,
    },
    SetBrushTipOptions {
        tip_shape: Option<BrushTipShape>,
        spacing_pct: Option<u8>,
        roundness_pct: Option<u8>,
        angle_deg: Option<i16>,
        smoothing_mode: Option<BrushSmoothingMode>,
        smoothing_pct: Option<u8>,
    },
    ApplyBrushPreset {
        preset_id: String,
        tip_shape: BrushTipShape,
        size: u16,
        hardness: u8,
        opacity: u8,
        flow: u8,
        spacing_pct: u8,
        roundness_pct: u8,
        angle_deg: i16,
        smoothing_mode: BrushSmoothingMode,
        smoothing_pct: u8,
        eraser_mode: bool,
    },
    ToggleEraserMode,
    SetSelectionOptions {
        op: Option<SelectionOp>,
        wand_tolerance: Option<u8>,
    },
    SetForegroundColor {
        rgb: [u8; 3],
    },
    SetBackgroundColor {
        rgb: [u8; 3],
    },
    SwapColors,
    ResetColors,
    AddLayer {
        name: Option<String>,
    },
    AddLayerOfKind {
        kind: LayerNodeKind,
        name: Option<String>,
        #[serde(default)]
        parent_id: Option<u64>,
    },
    DuplicateLayer {
        id: u64,
    },
    RestoreLayerSubtree {
        doc_id: u64,
        index: usize,
        layers: Vec<LayerItem>,
        active_layer_id: u64,
    },
    ReplaceLayerStack {
        doc_id: u64,
        layers: Vec<LayerItem>,
        active_layer_id: u64,
    },
    MergeLayerDown {
        id: u64,
    },
    GroupSelectedLayer {
        id: u64,
        #[serde(default)]
        clipping: bool,
    },
    MoveLayerOrder {
        id: u64,
        up: bool,
    },
    RenameLayer {
        id: u64,
        name: String,
    },
    RemoveLayer {
        id: u64,
    },
    SelectLayer {
        id: u64,
    },
    SetLayerSelection {
        ids: Vec<u64>,
        #[serde(default)]
        active_layer_id: Option<u64>,
    },
    ToggleLayerSelection {
        id: u64,
    },
    SelectLayerRange {
        to_id: u64,
    },
    ToggleLayerVisibility {
        id: u64,
    },
    ToggleLayerLock {
        id: u64,
    },
    ToggleLayerAlphaLock {
        id: u64,
    },
    ToggleLayerInheritAlpha {
        id: u64,
    },
    ToggleGroupExpanded {
        id: u64,
    },
    ToggleGroupPassThrough {
        id: u64,
    },
    SetLayerColorLabel {
        id: u64,
        label: LayerColorLabel,
    },
    SetLayerMaskEffect {
        id: u64,
        effect: LayerMaskEffect,
    },
    SetLayerOpacity {
        id: u64,
        opacity_pct: u8,
    },
    SetLayerFill {
        id: u64,
        fill_pct: u8,
    },
    SetLayerBlendMode {
        id: u64,
        blend_mode: BlendMode,
    },
    SetLayerStyle {
        id: u64,
        style: Option<LayerStyleConfig>,
        opacity_pct: Option<u8>,
        fill_pct: Option<u8>,
        blend_mode: Option<BlendMode>,
    },
    SetZoom {
        zoom_pct: u32,
    },
    ToggleQuickMask,
    ToggleRulers,
    ToggleGrid,
    ToggleGuides,
    ToggleLockGuides,
    ToggleSnap,
    ToggleSmartGuides,
    UpdateGridConfig {
        config: GridConfig,
    },
    UpdateSnapConfig {
        config: SnapConfig,
    },
    AddGuide {
        orientation: GuideOrientation,
        pos_px: f32,
    },
    MoveGuide {
        id: u64,
        pos_px: f32,
    },
    RemoveGuide {
        id: u64,
    },
    ClearGuides,
    ApplyGuideLayout {
        cols: u8,
        rows: u8,
        margin_px: f32,
        gutter_px: f32,
        clear_existing: bool,
    },
    TogglePixelGrid,
    ToggleExtras,
    SetZoomToolOptions {
        zooms_out: Option<bool>,
        scrubby: Option<bool>,
    },
    SetRightSidebarWidth {
        width: u16,
    },
    UpdatePreferences {
        preferences: PreferencesState,
    },
    ResetPreferences,
    /// Ask the GUI to open a file chosen by the OS (file manager, `xdg-open`, forwarded argv).
    ///
    /// The GUI owns decoding and document creation, so the core only acknowledges the request.
    OpenExternalFile {
        path: String,
    },
}

impl ProtocolCommand for AppCommand {
    fn command_name(&self) -> &str {
        match self {
            Self::NewDocument { .. } => "new_document",
            Self::OpenDocument { .. } => "open_document",
            Self::SetDocumentBackground { .. } => "set_document_background",
            Self::ResizeDocument { .. } => "resize_document",
            Self::CloneBackgroundToLayer => "clone_background_to_layer",
            Self::MarkSaved { .. } => "mark_saved",
            Self::MarkDirty { .. } => "mark_dirty",
            Self::CloseDocument { .. } => "close_document",
            Self::SelectDocument { .. } => "select_document",
            Self::SelectTool { .. } => "select_tool",
            Self::SetBrushOptions { .. } => "set_brush_options",
            Self::SetBrushTipOptions { .. } => "set_brush_tip_options",
            Self::ApplyBrushPreset { .. } => "apply_brush_preset",
            Self::ToggleEraserMode => "toggle_eraser_mode",
            Self::SetSelectionOptions { .. } => "set_selection_options",
            Self::SetForegroundColor { .. } => "set_foreground_color",
            Self::SetBackgroundColor { .. } => "set_background_color",
            Self::SwapColors => "swap_colors",
            Self::ResetColors => "reset_colors",
            Self::AddLayer { .. } => "add_layer",
            Self::AddLayerOfKind { .. } => "add_layer_of_kind",
            Self::DuplicateLayer { .. } => "duplicate_layer",
            Self::RestoreLayerSubtree { .. } => "restore_layer_subtree",
            Self::ReplaceLayerStack { .. } => "replace_layer_stack",
            Self::MergeLayerDown { .. } => "merge_layer_down",
            Self::GroupSelectedLayer { .. } => "group_selected_layer",
            Self::MoveLayerOrder { .. } => "move_layer_order",
            Self::RenameLayer { .. } => "rename_layer",
            Self::RemoveLayer { .. } => "remove_layer",
            Self::SelectLayer { .. } => "select_layer",
            Self::SetLayerSelection { .. } => "set_layer_selection",
            Self::ToggleLayerSelection { .. } => "toggle_layer_selection",
            Self::SelectLayerRange { .. } => "select_layer_range",
            Self::ToggleLayerVisibility { .. } => "toggle_layer_visibility",
            Self::ToggleLayerLock { .. } => "toggle_layer_lock",
            Self::ToggleLayerAlphaLock { .. } => "toggle_layer_alpha_lock",
            Self::ToggleLayerInheritAlpha { .. } => "toggle_layer_inherit_alpha",
            Self::ToggleGroupExpanded { .. } => "toggle_group_expanded",
            Self::ToggleGroupPassThrough { .. } => "toggle_group_pass_through",
            Self::SetLayerColorLabel { .. } => "set_layer_color_label",
            Self::SetLayerMaskEffect { .. } => "set_layer_mask_effect",
            Self::SetLayerOpacity { .. } => "set_layer_opacity",
            Self::SetLayerFill { .. } => "set_layer_fill",
            Self::SetLayerBlendMode { .. } => "set_layer_blend_mode",
            Self::SetLayerStyle { .. } => "set_layer_style",
            Self::SetZoom { .. } => "set_zoom",
            Self::ToggleQuickMask => "toggle_quick_mask",
            Self::ToggleRulers => "toggle_rulers",
            Self::ToggleGrid => "toggle_grid",
            Self::ToggleGuides => "toggle_guides",
            Self::ToggleLockGuides => "toggle_lock_guides",
            Self::ToggleSnap => "toggle_snap",
            Self::ToggleSmartGuides => "toggle_smart_guides",
            Self::UpdateGridConfig { .. } => "update_grid_config",
            Self::UpdateSnapConfig { .. } => "update_snap_config",
            Self::AddGuide { .. } => "add_guide",
            Self::MoveGuide { .. } => "move_guide",
            Self::RemoveGuide { .. } => "remove_guide",
            Self::ClearGuides => "clear_guides",
            Self::ApplyGuideLayout { .. } => "apply_guide_layout",
            Self::TogglePixelGrid => "toggle_pixel_grid",
            Self::ToggleExtras => "toggle_extras",
            Self::SetZoomToolOptions { .. } => "set_zoom_tool_options",
            Self::SetRightSidebarWidth { .. } => "set_right_sidebar_width",
            Self::UpdatePreferences { .. } => "update_preferences",
            Self::ResetPreferences => "reset_preferences",
            Self::OpenExternalFile { .. } => "open_external_file",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "query", rename_all = "snake_case")]
pub enum AppQuery {
    State,
    Preferences,
    ActiveDocument,
    Schema,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum AppEvent {
    Updated { revision: u64 },
}

pub fn protocol_schema_json() -> serde_json::Value {
    let cmd_schema = schemars::schema_for!(AppCommand);
    let query_schema = schemars::schema_for!(AppQuery);
    let state_schema = schemars::schema_for!(AppState);
    serde_json::json!({
        "app": APP_SLUG,
        "commands": cmd_schema,
        "queries": query_schema,
        "state": state_schema,
    })
}
