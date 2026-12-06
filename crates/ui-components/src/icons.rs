//! 100% SVG icon registry with DPI-aware `resvg` rasterization and GPU texture caching.
//!
//! Zero Unicode/emoji glyphs are used for UI icons; every icon is rasterized cleanly at
//! exact physical pixel resolution (`size_pt * pixels_per_point`) and tinted via `Color32`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use egui::{Color32, ColorImage, Context, Id, Painter, Rect, TextureHandle, TextureOptions, Vec2};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PainterIcon {
    // App & Chrome
    Home,
    Close,
    Plus,
    Minus,
    Check,
    Search,
    Settings,
    ChevronDown,
    ChevronRight,
    ChevronUp,
    ResizeGrip,
    Undo,
    Redo,
    Save,
    OpenFile,
    NewFile,
    Export,

    // Painting & Selection Tools (Patchy-style Tool Rail)
    Move,
    MarqueeRect,
    MarqueeEllipse,
    Lasso,
    LassoPolygonal,
    LassoMagnetic,
    LassoBezier,
    MagicWand,
    QuickSelect,
    SimilarColor,
    Crop,
    Eyedropper,
    Brush,
    Eraser,
    FillBucket,
    Gradient,
    CloneStamp,
    PatternStamp,
    SpotHealing,
    BlurDrop,
    SharpenTriangle,
    SmudgeFinger,
    DodgeSun,
    BurnMoon,
    Sponge,
    SelectShape,
    DirectSelect,
    PenTool,
    TextTool,
    ShapeTool,
    ShapeEllipse,
    ShapeLine,
    ShapePolygon,
    HandPan,
    RotateView,
    ZoomLens,
    ZoomIn,
    ZoomOut,
    FillScreen,

    // Colors, Layers & View
    SwapColors,
    ResetColors,
    QuickMask,
    Layers,
    Eye,
    EyeOff,
    Lock,
    Unlock,
    Mask,
    Trash,
    Palette,
    Sliders,
    History,
    Info,
    Ruler,
    Grid,
    Guides,
    FitView,
    ActualSize,
    Folder,
    AlphaLock,
    InheritAlpha,

    // Transform, Flip, Align & Distribute (Patchy-exact icon set)
    Transform,
    TransformSkew,
    TransformDistort,
    TransformPerspective,
    TransformWarp,
    FlipHorizontal,
    FlipVertical,
    RotateClockwise,
    LinkChain,
    CancelCircle,
    MoreHorizontal,
    AlignLeft,
    AlignCenterH,
    AlignRight,
    AlignTop,
    AlignCenterV,
    AlignBottom,
    DistributeTop,
    DistributeCenterV,
    DistributeBottom,
    DistributeLeft,
    DistributeCenterH,
    DistributeRight,
    DistributeSpacingH,
    DistributeSpacingV,

    // Vector Node, Segment, Boolean, Z-Order & Blend Icons (18x18 crisp SVG)
    NodeSmooth,
    NodeCorner,
    NodeCusp,
    NodeAdd,
    NodeDelete,
    PathSlice,
    SegmentToLine,
    SegmentToCurve,
    SegmentSplit,
    SegmentBreak,
    SegmentDetach,
    PathJoin,
    PathClose,
    BooleanUnion,
    BooleanSubtract,
    BooleanIntersect,
    BooleanExclude,
    OrderFront,
    OrderForward,
    OrderBackward,
    OrderBack,
    VectorBlend,
}

impl PainterIcon {
    pub const fn svg_source(self) -> &'static str {
        match self {
            Self::Home => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square" stroke-linejoin="miter"><path d="M3 10.5 12 3l9 7.5"/><path d="M5 9.5V20h14V9.5"/><path d="M9.5 20v-6h5v6"/></svg>"##
            }
            Self::Close => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="square"><path d="M6 6l12 12M18 6 6 18"/></svg>"##
            }
            Self::Plus => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="square"><path d="M12 5v14M5 12h14"/></svg>"##
            }
            Self::Minus => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="square"><path d="M5 12h14"/></svg>"##
            }
            Self::Check => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="square" stroke-linejoin="miter"><path d="M4 12.5 9.5 18 20 6.5"/></svg>"##
            }
            Self::Search => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 5 5"/></svg>"##
            }
            Self::Settings => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><circle cx="12" cy="12" r="3"/><path d="M12 2v3M12 19v3M4.9 4.9l2.1 2.1M17 17l2.1 2.1M2 12h3M19 12h3M4.9 19.1 7 17M17 7l2.1-2.1"/></svg>"##
            }
            Self::ChevronDown => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="square"><path d="m6 9 6 6 6-6"/></svg>"##
            }
            Self::ChevronRight => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="square"><path d="m9 6 6 6-6 6"/></svg>"##
            }
            Self::ChevronUp => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="square"><path d="m6 15 6-6 6 6"/></svg>"##
            }
            Self::ResizeGrip => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="square"><path d="M20 8 8 20M20 14l-6 6M20 20h0"/></svg>"##
            }
            Self::Undo => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><path d="M9 14 4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/></svg>"##
            }
            Self::Redo => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><path d="m15 14 5-5-5-5"/><path d="M20 9H9.5a5.5 5.5 0 0 0 0 11H13"/></svg>"##
            }
            Self::Save => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M4 4h13l3 3v13H4V4Z"/><path d="M8 4v6h8V4M8 20v-6h8v6"/></svg>"##
            }
            Self::OpenFile => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M3 6h6l2 2h10v11H3V6Z"/><path d="M3 11h18"/></svg>"##
            }
            Self::NewFile => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M6 3h8l4 4v14H6V3Z"/><path d="M14 3v4h4M12 11v6M9 14h6"/></svg>"##
            }
            Self::Export => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M12 15V4M8 8l4-4 4 4"/><path d="M4 15v5h16v-5"/></svg>"##
            }
            Self::Move => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><path d="M12 3v18M3 12h18"/><path d="m9 6 3-3 3 3M9 18l3 3 3-3M6 9l-3 3 3 3M18 9l3 3-3 3"/></svg>"##
            }
            Self::MarqueeRect => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-dasharray="3 2.5"><rect x="4" y="4" width="16" height="16"/></svg>"##
            }
            Self::MarqueeEllipse => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-dasharray="3 2.5"><ellipse cx="12" cy="12" rx="8.5" ry="6.5"/></svg>"##
            }
            Self::Lasso => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><ellipse cx="12" cy="10" rx="7" ry="5.5"/><circle cx="8" cy="15.5" r="2"/><path d="M8 17.5c0 2 1.5 3.5 3.5 3.5"/></svg>"##
            }
            Self::LassoPolygonal => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="miter"><path d="M5 7.5 14 4l6 6-6 5-7-1Z"/><circle cx="8" cy="16.2" r="1.8"/><path d="M8 18c0 1.6 1.5 2.8 3.5 2.8"/></svg>"##
            }
            Self::LassoMagnetic => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><ellipse cx="12" cy="7.5" rx="7" ry="4" stroke-dasharray="2.5 2"/><path d="M8 12v4.5a4 4 0 0 0 8 0V12"/><path d="M7 12h2.5M14.5 12H17"/></svg>"##
            }
            Self::LassoBezier => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M5.5 16.5C5.5 8.5 18.5 15.5 18.5 7.5"/><rect x="3.5" y="16.5" width="4" height="4" fill="#ffffff" stroke="none"/><rect x="16.5" y="3.5" width="4" height="4" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::MagicWand => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><path d="M4 20 15 9"/><path d="M15 4v3M15 11v3M10 9h3M17 9h3M11.5 5.5l2 2M18.5 12.5l-2-2"/></svg>"##
            }
            Self::QuickSelect => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><circle cx="10" cy="14" r="6" stroke-dasharray="2.8 2"/><path d="m19 3 2 2-7.5 7.5-2.5.5.5-2.5L19 3Z"/></svg>"##
            }
            Self::SimilarColor => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><circle cx="7.5" cy="16.5" r="2.1" fill="#ffffff"/><circle cx="14.5" cy="16.5" r="2.1"/><circle cx="7.5" cy="9.5" r="2.1"/><path d="M16.5 4v6M13.5 7h6M14.5 5l4 4M18.5 5l-4 4"/></svg>"##
            }
            Self::Crop => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><path d="M6 2v16h16M2 6h16v16"/></svg>"##
            }
            Self::Eyedropper => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="m14 4 6 6-2 2-1.5-1.5-7.5 7.5H5v-4l7.5-7.5L11 5l3-1Z"/></svg>"##
            }
            Self::Brush => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="m18.5 3.5 2 2-9 9-3 1 1-3 9-9Z"/><path d="M8.5 14.5C6 15 4 17 4 19.5c2.5 0 5-1 5.5-3.5"/></svg>"##
            }
            Self::Eraser => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="m7 20-4-4 10-10 7 7-7 7H7Z"/><path d="M11 8l7 7M13 20h8"/></svg>"##
            }
            Self::FillBucket => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="m11 4 8 8-7 7-8-8 7-7Z"/><path d="M19 14c1.5 1.8 2 3 2 4a2 2 0 0 1-4 0c0-1 .5-2.2 2-4Z"/></svg>"##
            }
            Self::Gradient => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="3" y="4" width="18" height="16"/><path d="M7 4v16M11 4v16M15 4v16"/></svg>"##
            }
            Self::CloneStamp => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M5 17h14v3H5v-3Z"/><path d="M9 17v-3l1-4a3 3 0 1 1 4 0l1 4v3"/></svg>"##
            }
            Self::PatternStamp => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M9.5 12v-1l.8-3a2.5 2.5 0 1 1 3.4 0l.8 3v1"/><rect x="5" y="12" width="14" height="8"/><rect x="5" y="12" width="7" height="4" fill="#ffffff" stroke="none"/><rect x="12" y="16" width="7" height="4" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::SpotHealing => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M14.5 4.5a3.6 3.6 0 0 1 5 5l-10 10a3.6 3.6 0 0 1-5-5l10-10Z"/><path d="M7.5 11.5 12.5 16.5M11.5 7.5 16.5 12.5"/><path d="M12 10.4v3.2M10.4 12h3.2"/></svg>"##
            }
            Self::BlurDrop => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M12 3.5 6.5 12a6.5 6.5 0 1 0 11 0L12 3.5Z"/></svg>"##
            }
            Self::SharpenTriangle => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="miter"><path d="M12 4 4 19h16L12 4Z"/></svg>"##
            }
            Self::SmudgeFinger => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="round"><path d="M12 8H5.5a2 2 0 0 0 0 4H10v4a2 2 0 0 0 2 2h2.5a4 4 0 0 0 4-4v-3.5A2.5 2.5 0 0 0 16 8h-4Z"/><path d="M13.5 11.5h2M13.5 14.5h2"/><path d="M3.5 17.5c2-1.8 3.5 1.8 5.5 0"/></svg>"##
            }
            Self::DodgeSun => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><circle cx="12" cy="12" r="4"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M5 19l2-2M17 7l2-2"/></svg>"##
            }
            Self::BurnMoon => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"><path d="M20 14.5A8.5 8.5 0 0 1 9.5 4a8.5 8.5 0 1 0 10.5 10.5Z"/></svg>"##
            }
            Self::Sponge => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="4" y="6" width="16" height="12" rx="2"/><circle cx="8.5" cy="9.5" r="1.1" fill="#ffffff" stroke="none"/><circle cx="14.5" cy="9.5" r="1" fill="#ffffff" stroke="none"/><circle cx="11.5" cy="12" r="1.1" fill="#ffffff" stroke="none"/><circle cx="8" cy="14.5" r="0.9" fill="#ffffff" stroke="none"/><circle cx="15.5" cy="14.5" r="1.1" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::SelectShape => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="#ffffff" stroke="#ffffff" stroke-width="0.6" stroke-linejoin="round"><path d="M3.5 2.5v17.2l4.7-4.6 3.1 6.5 3-1.4-3.1-6.4h6.7L3.5 2.5Z"/></svg>"##
            }
            Self::DirectSelect => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"><path d="M4 3v16.5l4.6-4.4 3 6.2 2.8-1.3-3-6.1h6.4L4 3Z"/></svg>"##
            }
            Self::PenTool => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M12 3 4 13l3 7h10l3-7-8-10Z"/><path d="M12 3v9"/><circle cx="12" cy="13" r="1.5"/></svg>"##
            }
            Self::TextTool => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="square"><path d="M5 6V4h14v2M12 4v16M9 20h6"/></svg>"##
            }
            Self::ShapeTool => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="4" y="4" width="11" height="11"/><circle cx="15.5" cy="15.5" r="4.5"/></svg>"##
            }
            Self::ShapeEllipse => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><circle cx="12" cy="12" r="8"/></svg>"##
            }
            Self::ShapeLine => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><path d="M5.5 18.5 18.5 5.5"/><circle cx="5.5" cy="18.5" r="2.2" fill="#ffffff" stroke="none"/><circle cx="18.5" cy="5.5" r="2.2" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::ShapePolygon => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="miter"><polygon points="12,3.5 19.4,7.8 19.4,16.2 12,20.5 4.6,16.2 4.6,7.8"/></svg>"##
            }
            Self::HandPan => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M8 12V5a1.5 1.5 0 0 1 3 0v5M11 10V4a1.5 1.5 0 0 1 3 0v6M14 10V6a1.5 1.5 0 0 1 3 0v7M17 11a1.5 1.5 0 0 1 3 0v4a6 6 0 0 1-6 6h-2a6 6 0 0 1-5-2.7L4.5 14a1.5 1.5 0 0 1 2.4-1.8L8 13.5"/></svg>"##
            }
            Self::ZoomLens => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 5 5M10.5 7.5v6M7.5 10.5h6"/></svg>"##
            }
            Self::RotateView => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><path d="M20 12a8 8 0 1 1-2.3-5.7"/><path d="M20 4v5h-5"/><circle cx="12" cy="12" r="2"/></svg>"##
            }
            Self::ZoomIn => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 5 5M10.5 7.5v6M7.5 10.5h6"/></svg>"##
            }
            Self::ZoomOut => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><circle cx="10.5" cy="10.5" r="6.5"/><path d="m15.5 15.5 5 5M7.5 10.5h6"/></svg>"##
            }
            Self::FillScreen => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><rect x="3" y="4" width="18" height="16"/><path d="M7 8h10v8H7z" fill="#ffffff" fill-opacity="0.25"/></svg>"##
            }
            Self::SwapColors => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="2" stroke-linecap="square"><path d="M7 5h12v12"/><path d="m10 2-3 3 3 3M16 14l3 3 3-3"/></svg>"##
            }
            Self::ResetColors => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="4" y="4" width="10" height="10" fill="#ffffff"/><rect x="10" y="10" width="10" height="10"/></svg>"##
            }
            Self::QuickMask => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="3" y="4" width="18" height="16"/><circle cx="12" cy="12" r="4" stroke-dasharray="2.5 2"/></svg>"##
            }
            Self::Layers => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="m12 3 9 4.5-9 4.5-9-4.5L12 3Z"/><path d="m3 12 9 4.5 9-4.5M3 16.5 12 21l9-4.5"/></svg>"##
            }
            Self::Eye => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M2 12s4-6 10-6 10 6 10 6-4 6-10 6-10-6-10-6Z"/><circle cx="12" cy="12" r="2.5"/></svg>"##
            }
            Self::EyeOff => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M3 3l18 18"/><path d="M10.6 6.2A10 10 0 0 1 22 12s-1.8 2.8-4.7 4.5M6.7 7.5C3.8 9.2 2 12 2 12s4 6 10 6c1.2 0 2.3-.2 3.3-.6"/></svg>"##
            }
            Self::Lock => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="5" y="11" width="14" height="10"/><path d="M8 11V7a4 4 0 0 1 8 0v4"/></svg>"##
            }
            Self::Unlock => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="5" y="11" width="14" height="10"/><path d="M8 11V7a4 4 0 0 1 7.6-1.7"/></svg>"##
            }
            Self::Mask => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="3" y="4" width="18" height="16"/><circle cx="12" cy="12" r="4"/></svg>"##
            }
            Self::Trash => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M4 6h16M9 6V4h6v2M6 6l1 14h10l1-14M10 10v7M14 10v7"/></svg>"##
            }
            Self::Palette => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><circle cx="12" cy="12" r="9"/><circle cx="9" cy="9" r="1.2" fill="#ffffff"/><circle cx="15" cy="9" r="1.2" fill="#ffffff"/><circle cx="8.5" cy="14" r="1.2" fill="#ffffff"/></svg>"##
            }
            Self::Sliders => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M4 6h16M4 12h16M4 18h16"/><rect x="7" y="4" width="3" height="4" fill="#ffffff"/><rect x="14" y="10" width="3" height="4" fill="#ffffff"/><rect x="9" y="16" width="3" height="4" fill="#ffffff"/></svg>"##
            }
            Self::History => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M3 12a9 9 0 1 0 3-6.7L3 8"/><path d="M3 3v5h5M12 7v5l3 2"/></svg>"##
            }
            Self::Info => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><circle cx="12" cy="12" r="9"/><path d="M12 16v-5M12 8h.01"/></svg>"##
            }
            Self::Ruler => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="3" y="7" width="18" height="10"/><path d="M7 7v4M11 7v3M15 7v4M19 7v3"/></svg>"##
            }
            Self::Grid => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="3" y="3" width="18" height="18"/><path d="M9 3v18M15 3v18M3 9h18M3 15h18"/></svg>"##
            }
            Self::Guides => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-dasharray="3 2"><path d="M8 3v18M3 10h18"/></svg>"##
            }
            Self::FitView => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="3" y="4" width="18" height="16"/><rect x="7" y="8" width="10" height="8"/></svg>"##
            }
            Self::ActualSize => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><rect x="3" y="4" width="18" height="16"/><path d="M8 9v6M12 10v1M12 13v1M16 9v6"/></svg>"##
            }
            Self::Folder => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square" stroke-linejoin="miter"><path d="M3 6h7l2 2h9v11H3z"/></svg>"##
            }
            Self::AlphaLock => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><rect x="4" y="4" width="6" height="6" fill="#ffffff"/><rect x="14" y="4" width="6" height="6"/><rect x="4" y="14" width="6" height="6"/><rect x="14" y="14" width="6" height="6" fill="#ffffff"/></svg>"##
            }
            Self::InheritAlpha => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.9" stroke-linecap="square" stroke-linejoin="miter"><path d="M16 7c-2.8-2-6.5-1.2-8.2 1.7-1.7 2.9-1.1 6.7 1.4 8.2 2.4 1.4 5.2-.2 6.8-3.5L18.5 7M16.5 13.5l2.5 4.5"/><path d="M4 19 20 5"/></svg>"##
            }
            // Transform, Flip, Rotate & Session Icons (ported from Patchy)
            Self::Transform => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><g transform="translate(-9.778 -9.778) scale(1.6111)"><rect x="8" y="8" width="16" height="16" fill="none" stroke="#ffffff" stroke-width="2" stroke-dasharray="3 2"/><path d="M8 8h5M8 8v5M24 24h-5M24 24v-5M24 8h-5M24 8v5M8 24h5M8 24v-5" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/></g></svg>"##
            }
            Self::TransformSkew => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><g transform="translate(-1.710 -1.710) scale(1.1069)"><rect x="8" y="8" width="16" height="16" fill="none" stroke="#ffffff" stroke-opacity="0.55" stroke-width="2" stroke-dasharray="3 2"/><path d="M13 8H28L19 24H4Z" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linejoin="round"/></g></svg>"##
            }
            Self::TransformDistort => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><g transform="translate(-3.174 -3.174) scale(1.1983)"><rect x="8" y="8" width="16" height="16" fill="none" stroke="#ffffff" stroke-opacity="0.55" stroke-width="2" stroke-dasharray="3 2"/><path d="M5 5L24 9L27 27L9 22Z" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linejoin="round"/></g></svg>"##
            }
            Self::TransformPerspective => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><g transform="translate(-1.710 -1.710) scale(1.1069)"><rect x="8" y="8" width="16" height="16" fill="none" stroke="#ffffff" stroke-opacity="0.55" stroke-width="2" stroke-dasharray="3 2"/><path d="M12 8H20L28 24H4Z" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linejoin="round"/></g></svg>"##
            }
            Self::TransformWarp => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><g transform="translate(-0.873 -0.873) scale(1.0545)"><rect x="8" y="8" width="16" height="16" fill="none" stroke="#ffffff" stroke-opacity="0.55" stroke-width="2" stroke-dasharray="3 2"/><path d="M4 7C11 3 21 11 28 7C26 13 30 19 28 25C21 29 11 21 4 25C6 19 2 13 4 7Z" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linejoin="round"/><path d="M4 16C11 12 21 20 28 16M16 7C14 12 18 20 16 25" fill="none" stroke="#ffffff" stroke-width="1.6"/></g></svg>"##
            }
            Self::FlipHorizontal => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><path d="M15.2 1.6v28.8" fill="none" stroke="#ffffff" stroke-width="1.6"/><path d="M11.1 5v22L1.1 16z" fill="#ffffff" stroke="#ffffff" stroke-width="1" stroke-linejoin="round"/><path d="M19.9 6.5v19l9-9.5z" fill="none" stroke="#ffffff" stroke-width="2" stroke-linejoin="round"/></svg>"##
            }
            Self::FlipVertical => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><path d="M1.6 15.2h28.8" fill="none" stroke="#ffffff" stroke-width="1.6"/><path d="M5 11.1h22L16 1.1z" fill="#ffffff" stroke="#ffffff" stroke-width="1" stroke-linejoin="round"/><path d="M6.5 19.9h19l-9.5 9z" fill="none" stroke="#ffffff" stroke-width="2" stroke-linejoin="round"/></svg>"##
            }
            Self::RotateClockwise => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><rect x="12" y="11.2" width="8" height="10.4" rx="1" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linejoin="round"/><path d="M14.2 14.6h3.6M14.2 17.6h3.6" fill="none" stroke="#ffffff" stroke-width="1.4" stroke-linecap="round"/><path d="M6.91 21.25A10.5 10.5 0 1 1 26.34 14.18" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/><path d="M26.9 17.3L29.35 12.84L23.05 13.96Z" fill="#ffffff" stroke="#ffffff" stroke-width="0.8" stroke-linejoin="round"/></svg>"##
            }
            Self::LinkChain => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><path d="M13 11h-2a5 5 0 0 0 0 10h4M19 11h2a5 5 0 0 1 0 10h-4M13 16h6" fill="none" stroke="#ffffff" stroke-width="2.2" stroke-linecap="round"/></svg>"##
            }
            Self::CancelCircle => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32"><g transform="translate(-2.560 -2.560) scale(1.1600)"><circle cx="16" cy="16" r="11" fill="none" stroke="#ffffff" stroke-width="3"/><path d="M8.2 8.2L23.8 23.8" stroke="#ffffff" stroke-width="3" stroke-linecap="round"/></g></svg>"##
            }
            Self::MoreHorizontal => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><circle cx="4" cy="9" r="1.6"/><circle cx="9" cy="9" r="1.6"/><circle cx="14" cy="9" r="1.6"/></svg>"##
            }
            // Align Icons (Patchy's exact 18x18 pixel-grid geometry)
            Self::AlignLeft => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="3" y="1" width="1" height="16"/><rect x="5" y="3" width="10" height="4"/><rect x="5" y="11" width="6" height="4"/></svg>"##
            }
            Self::AlignCenterH => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="3" y="3" width="11" height="4"/><rect x="5" y="11" width="7" height="4"/><rect x="8" y="1" width="1" height="16"/></svg>"##
            }
            Self::AlignRight => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="14" y="1" width="1" height="16"/><rect x="3" y="3" width="10" height="4"/><rect x="7" y="11" width="6" height="4"/></svg>"##
            }
            Self::AlignTop => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="1" y="3" width="16" height="1"/><rect x="3" y="5" width="4" height="10"/><rect x="11" y="5" width="4" height="6"/></svg>"##
            }
            Self::AlignCenterV => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="3" y="3" width="4" height="11"/><rect x="11" y="5" width="4" height="7"/><rect x="1" y="8" width="16" height="1"/></svg>"##
            }
            Self::AlignBottom => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="1" y="14" width="16" height="1"/><rect x="3" y="3" width="4" height="10"/><rect x="11" y="7" width="4" height="6"/></svg>"##
            }
            // Distribute Icons (Patchy's exact 18x18 pixel-grid geometry)
            Self::DistributeTop => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="1" y="2" width="16" height="1"/><rect x="3" y="4" width="12" height="4"/><rect x="1" y="10" width="16" height="1"/><rect x="5" y="12" width="8" height="4"/></svg>"##
            }
            Self::DistributeCenterV => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="3" y="2" width="12" height="5"/><rect x="1" y="4" width="16" height="1"/><rect x="5" y="11" width="8" height="5"/><rect x="1" y="13" width="16" height="1"/></svg>"##
            }
            Self::DistributeBottom => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="1" y="15" width="16" height="1"/><rect x="3" y="10" width="12" height="4"/><rect x="1" y="7" width="16" height="1"/><rect x="5" y="2" width="8" height="4"/></svg>"##
            }
            Self::DistributeLeft => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="2" y="1" width="1" height="16"/><rect x="4" y="3" width="4" height="12"/><rect x="10" y="1" width="1" height="16"/><rect x="12" y="5" width="4" height="8"/></svg>"##
            }
            Self::DistributeCenterH => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="2" y="3" width="5" height="12"/><rect x="4" y="1" width="1" height="16"/><rect x="11" y="5" width="5" height="8"/><rect x="13" y="1" width="1" height="16"/></svg>"##
            }
            Self::DistributeRight => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="15" y="1" width="1" height="16"/><rect x="10" y="3" width="4" height="12"/><rect x="7" y="1" width="1" height="16"/><rect x="2" y="5" width="4" height="8"/></svg>"##
            }
            Self::DistributeSpacingH => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="2" y="2" width="3" height="11"/><rect x="8" y="4" width="3" height="7"/><rect x="14" y="3" width="3" height="9"/><rect x="5" y="15" width="3" height="1"/><rect x="11" y="15" width="3" height="1"/></svg>"##
            }
            Self::DistributeSpacingV => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><rect x="2" y="2" width="11" height="3"/><rect x="4" y="8" width="7" height="3"/><rect x="3" y="14" width="9" height="3"/><rect x="15" y="5" width="1" height="3"/><rect x="15" y="11" width="1" height="3"/></svg>"##
            }
            Self::NodeSmooth => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round"><path d="M2 14 C2 7 16 7 16 14"/><line x1="4" y1="6" x2="14" y2="6"/><circle cx="3" cy="6" r="1.4" fill="#ffffff" stroke="none"/><circle cx="15" cy="6" r="1.4" fill="#ffffff" stroke="none"/><rect x="7.2" y="4.2" width="3.6" height="3.6" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::SegmentToLine => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.6" stroke-linecap="round"><line x1="4" y1="14" x2="14" y2="4"/><rect x="2" y="12" width="3.5" height="3.5" fill="#ffffff" stroke="none"/><rect x="12.5" y="2.5" width="3.5" height="3.5" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::SegmentToCurve => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.6" stroke-linecap="round"><path d="M3.5 14 C3.5 5 14.5 13 14.5 4"/><rect x="2" y="12.5" width="3.2" height="3.2" fill="#ffffff" stroke="none"/><rect x="12.8" y="2.3" width="3.2" height="3.2" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::SegmentSplit => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round"><path d="M2 12 Q9 5 16 12"/><rect x="7" y="6.5" width="4" height="4" fill="#ffffff" stroke="none"/><line x1="9" y1="1.5" x2="9" y2="4.5"/><line x1="7.5" y1="3" x2="10.5" y2="3"/></svg>"##
            }
            Self::SegmentBreak => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round"><line x1="2" y1="9" x2="5.5" y2="9"/><line x1="12.5" y1="9" x2="16" y2="9"/><rect x="4" y="7.2" width="3.4" height="3.4" fill="#ffffff" stroke="none"/><rect x="10.6" y="7.2" width="3.4" height="3.4" fill="#ffffff" stroke="none"/><line x1="7.5" y1="4" x2="10.5" y2="7"/><line x1="10.5" y1="4" x2="7.5" y2="7"/></svg>"##
            }
            Self::SegmentDetach => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><path d="M3 13 L3 8 L10 8" stroke-dasharray="2 2"/><path d="M7 14 L15 6"/><polyline points="11.5 6 15 6 15 9.5"/></svg>"##
            }
            Self::PathJoin => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round"><line x1="2" y1="12" x2="6" y2="12"/><line x1="12" y1="12" x2="16" y2="12"/><path d="M6 12 Q9 5 12 12"/><rect x="4.5" y="10.3" width="3.2" height="3.2" fill="#ffffff" stroke="none"/><rect x="10.3" y="10.3" width="3.2" height="3.2" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::PathClose => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linejoin="round"><polygon points="9 2.5 15.5 14 2.5 14"/><rect x="7.5" y="1.2" width="3" height="3" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::BooleanUnion => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff"><path d="M2 2 H11 V7 H16 V16 H7 V11 H2 Z"/></svg>"##
            }
            Self::BooleanSubtract => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.4"><path d="M2 2 H11 V7 H7 V11 H2 Z" fill="#ffffff" stroke="none"/><rect x="7" y="7" width="9" height="9"/></svg>"##
            }
            Self::BooleanIntersect => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.4"><rect x="2" y="2" width="9" height="9"/><rect x="7" y="7" width="9" height="9"/><rect x="7" y="7" width="4" height="4" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::BooleanExclude => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="#ffffff" fill-rule="evenodd"><path d="M2 2 H11 V11 H2 Z M7 7 H16 V16 H7 Z"/></svg>"##
            }
            Self::OrderFront => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.4"><rect x="2" y="2" width="9" height="9" fill="#ffffff" stroke="none"/><rect x="7" y="7" width="9" height="9"/></svg>"##
            }
            Self::OrderForward => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="5 10 9 6 13 10"/><line x1="9" y1="6" x2="9" y2="15"/><line x1="4" y1="3" x2="14" y2="3"/></svg>"##
            }
            Self::OrderBackward => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><polyline points="5 8 9 12 13 8"/><line x1="9" y1="3" x2="9" y2="12"/><line x1="4" y1="15" x2="14" y2="15"/></svg>"##
            }
            Self::OrderBack => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.4"><rect x="2" y="2" width="9" height="9"/><rect x="7" y="7" width="9" height="9" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::VectorBlend => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.4"><rect x="2" y="2" width="6" height="6" fill="#ffffff" stroke="none"/><rect x="6" y="6" width="6" height="6" rx="1.5"/><circle cx="13" cy="13" r="3.2"/></svg>"##
            }
            Self::NodeCorner => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="miter"><polyline points="2.5 14 9 5.5 15.5 14"/><rect x="7" y="3.5" width="4" height="4" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::NodeCusp => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.4" stroke-linecap="round"><path d="M2 14.5 Q4.5 9 9 9 Q13.5 9 16 14.5"/><line x1="9" y1="9" x2="4" y2="4"/><line x1="9" y1="9" x2="14" y2="4"/><circle cx="4" cy="4" r="1.5" fill="#ffffff" stroke="none"/><circle cx="14" cy="4" r="1.5" fill="#ffffff" stroke="none"/><rect x="7.2" y="7.2" width="3.6" height="3.6" fill="#ffffff" stroke="none"/></svg>"##
            }
            Self::NodeAdd => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round"><path d="M2 13 Q9 4 16 13"/><rect x="7.2" y="6.8" width="3.6" height="3.6" fill="#ffffff" stroke="none"/><line x1="13.5" y1="2.5" x2="13.5" y2="6.5"/><line x1="11.5" y1="4.5" x2="15.5" y2="4.5"/></svg>"##
            }
            Self::NodeDelete => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round"><path d="M2 13 Q9 4 16 13"/><rect x="7.2" y="6.8" width="3.6" height="3.6" fill="#ffffff" stroke="none"/><line x1="11.5" y1="4.5" x2="15.5" y2="4.5"/></svg>"##
            }
            Self::PathSlice => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 18 18" fill="none" stroke="#ffffff" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"><circle cx="5" cy="5.5" r="2.2"/><circle cx="5" cy="12.5" r="2.2"/><line x1="6.8" y1="6.8" x2="15.5" y2="13"/><line x1="6.8" y1="11.2" x2="15.5" y2="5"/></svg>"##
            }
        }
    }
}

#[derive(Default)]
struct SvgTextureCache {
    textures: HashMap<(PainterIcon, u32), TextureHandle>,
}

/// Rasterize an arbitrary SVG string into tightly packed RGBA8 bytes (`size x size`).
pub fn rasterize_svg_rgba(svg_source: &str, size: u32) -> Option<(Vec<u8>, u32, u32)> {
    let size = size.clamp(8, 256);
    let opts = usvg::Options::default();
    let tree = usvg::Tree::from_str(svg_source, &opts).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(size, size)?;
    let tree_size = tree.size();
    let sx = size as f32 / tree_size.width().max(1.0);
    let sy = size as f32 / tree_size.height().max(1.0);
    let scale = sx.min(sy);
    let tx = (size as f32 - tree_size.width() * scale) * 0.5;
    let ty = (size as f32 - tree_size.height() * scale) * 0.5;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(tx, ty);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    Some((pixmap.take(), size, size))
}

fn get_or_upload_svg_texture(
    ctx: &Context,
    icon: PainterIcon,
    px_size: u32,
) -> Option<TextureHandle> {
    let cache_id = Id::unique("photon_painter_svg_icon_cache");
    let cache: Arc<Mutex<SvgTextureCache>> = ctx.data_mut(|d| {
        d.get_temp_mut_or_insert_with(cache_id, || {
            Arc::new(Mutex::new(SvgTextureCache::default()))
        })
        .clone()
    });
    if let Ok(guard) = cache.lock()
        && let Some(tex) = guard.textures.get(&(icon, px_size))
    {
        return Some(tex.clone());
    }
    let (rgba, w, h) = rasterize_svg_rgba(icon.svg_source(), px_size)?;
    let color_img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    let tex = ctx.load_texture(
        format!("painter-svg-{icon:?}-{px_size}"),
        color_img,
        TextureOptions::LINEAR,
    );
    if let Ok(mut guard) = cache.lock() {
        guard.textures.insert((icon, px_size), tex.clone());
    }
    Some(tex)
}

/// Enable SVG icons globally on `comp-egui-kit` as well.
pub fn enable_svg_icons(ctx: &Context) {
    comp_egui_kit::set_use_svg_icons(ctx, true);
}

/// Paint a crisp, DPI-aware tinted SVG icon centered inside `rect`.
pub fn paint_svg_icon(painter: &Painter, rect: Rect, icon: PainterIcon, tint: Color32) {
    let ctx = painter.ctx();
    let ppp = ctx.pixels_per_point().max(1.0);
    let side_pt = rect.width().min(rect.height()).max(8.0);
    let px_size = (side_pt * ppp).round().clamp(12.0, 128.0) as u32;
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(side_pt));
    if let Some(tex) = get_or_upload_svg_texture(ctx, icon, px_size) {
        painter.image(
            tex.id(),
            icon_rect,
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            tint,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_painter_svg_icons_rasterize_cleanly() {
        let icons = [
            PainterIcon::Home,
            PainterIcon::Close,
            PainterIcon::Plus,
            PainterIcon::Minus,
            PainterIcon::Check,
            PainterIcon::Search,
            PainterIcon::Settings,
            PainterIcon::ChevronDown,
            PainterIcon::ChevronRight,
            PainterIcon::ChevronUp,
            PainterIcon::ResizeGrip,
            PainterIcon::Undo,
            PainterIcon::Redo,
            PainterIcon::Save,
            PainterIcon::OpenFile,
            PainterIcon::NewFile,
            PainterIcon::Export,
            PainterIcon::Move,
            PainterIcon::MarqueeRect,
            PainterIcon::MarqueeEllipse,
            PainterIcon::Lasso,
            PainterIcon::LassoPolygonal,
            PainterIcon::LassoMagnetic,
            PainterIcon::LassoBezier,
            PainterIcon::MagicWand,
            PainterIcon::QuickSelect,
            PainterIcon::SimilarColor,
            PainterIcon::Crop,
            PainterIcon::Eyedropper,
            PainterIcon::Brush,
            PainterIcon::Eraser,
            PainterIcon::FillBucket,
            PainterIcon::Gradient,
            PainterIcon::CloneStamp,
            PainterIcon::PatternStamp,
            PainterIcon::SpotHealing,
            PainterIcon::BlurDrop,
            PainterIcon::SharpenTriangle,
            PainterIcon::SmudgeFinger,
            PainterIcon::DodgeSun,
            PainterIcon::BurnMoon,
            PainterIcon::Sponge,
            PainterIcon::SelectShape,
            PainterIcon::DirectSelect,
            PainterIcon::PenTool,
            PainterIcon::TextTool,
            PainterIcon::ShapeTool,
            PainterIcon::ShapeEllipse,
            PainterIcon::ShapeLine,
            PainterIcon::ShapePolygon,
            PainterIcon::HandPan,
            PainterIcon::RotateView,
            PainterIcon::ZoomLens,
            PainterIcon::ZoomIn,
            PainterIcon::ZoomOut,
            PainterIcon::FillScreen,
            PainterIcon::SwapColors,
            PainterIcon::ResetColors,
            PainterIcon::QuickMask,
            PainterIcon::Layers,
            PainterIcon::Eye,
            PainterIcon::EyeOff,
            PainterIcon::Lock,
            PainterIcon::Unlock,
            PainterIcon::Mask,
            PainterIcon::Trash,
            PainterIcon::Palette,
            PainterIcon::Sliders,
            PainterIcon::History,
            PainterIcon::Info,
            PainterIcon::Ruler,
            PainterIcon::Grid,
            PainterIcon::Guides,
            PainterIcon::FitView,
            PainterIcon::ActualSize,
            PainterIcon::Folder,
            PainterIcon::AlphaLock,
            PainterIcon::InheritAlpha,
            PainterIcon::Transform,
            PainterIcon::TransformSkew,
            PainterIcon::TransformDistort,
            PainterIcon::TransformPerspective,
            PainterIcon::TransformWarp,
            PainterIcon::FlipHorizontal,
            PainterIcon::FlipVertical,
            PainterIcon::RotateClockwise,
            PainterIcon::LinkChain,
            PainterIcon::CancelCircle,
            PainterIcon::MoreHorizontal,
            PainterIcon::AlignLeft,
            PainterIcon::AlignCenterH,
            PainterIcon::AlignRight,
            PainterIcon::AlignTop,
            PainterIcon::AlignCenterV,
            PainterIcon::AlignBottom,
            PainterIcon::DistributeTop,
            PainterIcon::DistributeCenterV,
            PainterIcon::DistributeBottom,
            PainterIcon::DistributeLeft,
            PainterIcon::DistributeCenterH,
            PainterIcon::DistributeRight,
            PainterIcon::DistributeSpacingH,
            PainterIcon::DistributeSpacingV,
            PainterIcon::NodeSmooth,
            PainterIcon::NodeCorner,
            PainterIcon::NodeCusp,
            PainterIcon::NodeAdd,
            PainterIcon::NodeDelete,
            PainterIcon::PathSlice,
            PainterIcon::SegmentToLine,
            PainterIcon::SegmentToCurve,
            PainterIcon::SegmentSplit,
            PainterIcon::SegmentBreak,
            PainterIcon::SegmentDetach,
            PainterIcon::PathJoin,
            PainterIcon::PathClose,
            PainterIcon::BooleanUnion,
            PainterIcon::BooleanSubtract,
            PainterIcon::BooleanIntersect,
            PainterIcon::BooleanExclude,
            PainterIcon::OrderFront,
            PainterIcon::OrderForward,
            PainterIcon::OrderBackward,
            PainterIcon::OrderBack,
            PainterIcon::VectorBlend,
        ];
        for icon in icons {
            let res = rasterize_svg_rgba(icon.svg_source(), 24);
            assert!(res.is_some(), "SVG failed to rasterize for {icon:?}");
        }
    }
}
