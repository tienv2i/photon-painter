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
    Lasso,
    MagicWand,
    Crop,
    Eyedropper,
    Brush,
    Eraser,
    FillBucket,
    Gradient,
    CloneStamp,
    BlurDrop,
    DodgeSun,
    PenTool,
    TextTool,
    ShapeTool,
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
            Self::Lasso => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><ellipse cx="12" cy="10" rx="7" ry="5.5"/><circle cx="8" cy="15.5" r="2"/><path d="M8 17.5c0 2 1.5 3.5 3.5 3.5"/></svg>"##
            }
            Self::MagicWand => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8" stroke-linecap="square"><path d="M4 20 15 9"/><path d="M15 4v3M15 11v3M10 9h3M17 9h3M11.5 5.5l2 2M18.5 12.5l-2-2"/></svg>"##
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
            Self::BlurDrop => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><path d="M12 3.5 6.5 12a6.5 6.5 0 1 0 11 0L12 3.5Z"/></svg>"##
            }
            Self::DodgeSun => {
                r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="#ffffff" stroke-width="1.8"><circle cx="12" cy="12" r="4"/><path d="M12 2v3M12 19v3M2 12h3M19 12h3M5 5l2 2M17 17l2 2M5 19l2-2M17 7l2-2"/></svg>"##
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
            PainterIcon::Lasso,
            PainterIcon::MagicWand,
            PainterIcon::Crop,
            PainterIcon::Eyedropper,
            PainterIcon::Brush,
            PainterIcon::Eraser,
            PainterIcon::FillBucket,
            PainterIcon::Gradient,
            PainterIcon::CloneStamp,
            PainterIcon::BlurDrop,
            PainterIcon::DodgeSun,
            PainterIcon::PenTool,
            PainterIcon::TextTool,
            PainterIcon::ShapeTool,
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
        ];
        for icon in icons {
            let res = rasterize_svg_rgba(icon.svg_source(), 24);
            assert!(res.is_some(), "SVG failed to rasterize for {icon:?}");
        }
    }
}
