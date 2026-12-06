//! Pure Tier 2 UI Intent & Navigation Contracts (`0% painter-core`, `0% fw-*`).
//!
//! Every pure UI component (`MenuBar`, `ToolRail`, `OptionsToolbar`, `SidebarPanels`, `Dialogs`)
//! receives immutable `Props` and emits `Vec<UiIntent>`. The thin Tier 3 shell maps each
//! `UiIntent` 1:1 onto `AppCommand` (or OS file picker triggers that immediately dispatch
//! `AppCommand`).

use std::path::PathBuf;

use crate::i18n::UiLocale;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiToolId {
    Move,
    MarqueeRect,
    Lasso,
    MagicWand,
    Crop,
    Eyedropper,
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

impl UiToolId {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiTransformMode {
    Free,
    Skew,
    Distort,
    Perspective,
    Warp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiLassoMode {
    Freehand,
    Polygonal,
    Magnetic,
    Bezier,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiMagicWandMode {
    MagicWand,
    SimilarColor,
    QuickSelection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiCloneMode {
    CloneStamp,
    PatternStamp,
    SpotHealing,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiBlurMode {
    Blur,
    Sharpen,
    Smudge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiDodgeMode {
    Dodge,
    Burn,
    Sponge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiShapeKind {
    Rectangle,
    RoundedRect,
    Ellipse,
    Polygon,
    Star,
    Line,
}

impl UiShapeKind {
    pub const ALL: [Self; 6] = [
        Self::Rectangle,
        Self::RoundedRect,
        Self::Ellipse,
        Self::Polygon,
        Self::Star,
        Self::Line,
    ];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiPathSelectMode {
    PathSelection,
    DirectSelection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiEditPathSubMode {
    Select,
    AddNode,
    DeleteNode,
    SlicePath,
    ConvertPoint,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiEyedropperSubMode {
    Eyedropper,
    Measure,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiDocTransform {
    Rotate90Cw,
    Rotate90Ccw,
    Rotate180,
    FlipHorizontal,
    FlipVertical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiMaskKind {
    Transparency,
    Filter,
    Transform,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiSelectionModifyKind {
    Feather,
    Expand,
    Contract,
    Border,
    Smooth,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiOneClickFilter {
    AutoContrast,
    AutoLevels,
    AutoColor,
    Invert,
    Desaturate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiFilterKind {
    BrightnessContrast,
    Hsl,
    Levels,
    Curves,
    ColorBalance,
    Threshold,
    Posterize,
    GradientMap,
    GaussianBlur,
    MotionBlur,
    BoxBlur,
    SurfaceBlur,
    Sharpen,
    UnsharpMask,
    HighPass,
    AddNoise,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiPathMutation {
    Close,
    Open,
    Reverse,
    Simplify,
    Subdivide,
    SmoothNodes,
    CornerNodes,
    ExpandStroke,
    OffsetOut,
    OffsetIn,
    Join,
    CutAtNode,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiPathBooleanOp {
    Union,
    Subtract,
    Intersect,
    Exclude,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiPathOrderOp {
    BringToFront,
    BringForward,
    SendBackward,
    SendToBack,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiBlendPathOp {
    Make,
    OpenOptions,
    ReplaceSpine,
    ReverseSpine,
    ReverseStack,
    Expand,
    Release,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiPanelKind {
    ToolRail,
    Toolbar,
    RightSidebar,
    Statusbar,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiThemeChoice {
    System,
    Dark,
    Light,
}

/// Pure user intent emitted by Tier 2 components.
#[derive(Debug, Clone, PartialEq)]
pub enum UiIntent {
    // File
    OpenNewDocumentDialog,
    NewDocumentFromClipboard,
    TriggerOpenFileDialog,
    TriggerPlaceImageDialog,
    TriggerImportSvgDialog,
    OpenRecentFile(PathBuf),
    ClearRecentFiles,
    RevertActiveDocument,
    RequestCloseDocument(u64),
    RequestCloseAllDocuments,
    SaveActiveDocument,
    TriggerSaveAsDialog,
    OverwriteImportedRaster,
    TriggerExportDialog,
    RequestQuit,

    // Edit
    Undo,
    Redo,
    Cut,
    Copy,
    CopyMerged,
    Paste,
    PasteInPlace,
    PasteIntoSelection,
    ClearActiveLayer,
    OpenEditFillDialog,
    OpenStrokeSelectionDialog,
    FillWithForeground,
    FillWithBackground,
    OpenDefinePatternDialog,
    BeginFreeTransform,
    OpenTransformEachDialog,
    ApplyTransformAgain,
    OpenPreferencesDialog,

    // Image
    OpenImageSizeDialog,
    OpenCanvasSizeDialog,
    CropToSelection,
    TrimTransparentPixels,
    DuplicateActiveDocument,
    TransformDocument(UiDocTransform),

    // Layer
    AddPaintLayer,
    AddVectorLayer,
    AddFillLayer,
    GroupSelectedLayer,
    AddMaskToActiveLayer(UiMaskKind),
    MoveActiveLayerOrder {
        up: bool,
    },
    OpenActiveLayerStyleDialog,
    DuplicateActiveLayer,
    PromptRenameActiveLayer,
    RemoveActiveLayer,
    MergeSelectedLayers,
    MergeDownActiveLayer,
    MergeVisibleLayers,
    FlattenImage,
    RasterizeActiveLayer,
    CropActiveLayerToCanvas,
    RasterizeSelectedText,
    ToggleActiveLayerVisibility,
    ToggleActiveLayerLock,
    ToggleActiveLayerAlphaLock,
    TransformActiveLayer(UiDocTransform),

    // Select
    SelectAll,
    Deselect,
    Reselect,
    InvertSelection,
    SelectFromActiveLayerAlpha,
    SelectionToNewLayer,
    SaveSelectionAsChannel,
    LoadActiveChannelAsSelection,
    OpenSelectionModifyDialog(UiSelectionModifyKind),
    OpenColorRangeDialog,
    BeginSelectionTransform,
    ToggleShowSelectionEdges,
    ToggleQuickMask,

    // Path
    PathToSelection,
    SelectionToPath,
    FillActivePath,
    StrokeActivePath {
        use_brush: bool,
        simulate_pressure: bool,
    },
    MutateActivePath(UiPathMutation),
    BlendPathOp(UiBlendPathOp),
    BooleanActivePaths(UiPathBooleanOp),
    ConvertTextToPath,
    ReorderActivePaths(UiPathOrderOp),
    DuplicateActivePaths,
    DeleteActivePaths,

    // Filter
    ApplyOneClickFilter(UiOneClickFilter),
    OpenFilterDialog(UiFilterKind),
    OpenLiquifyDialog,

    // View
    ZoomIn,
    ZoomOut,
    ZoomActual,
    ZoomFit,
    ZoomFill,
    ResetView,
    RotateViewByDeg(f32),
    ResetViewRotation,
    ToggleMirrorView,
    ToggleFullscreen,
    ToggleExtras,
    ToggleRulers,
    ToggleGrid,
    ToggleGuides,
    TogglePixelGrid,
    ToggleSnap,
    ToggleSmartGuides,
    ToggleLockGuides,
    OpenNewGuideDialog,
    ClearGuides,
    OpenGridSnapDialog,
    SetTheme(UiThemeChoice),
    SetLocale(UiLocale),

    // Window & Workspace
    ToggleCanvasOnly,
    TogglePanel(UiPanelKind),
    ToggleToolRailTwoColumns,
    ToggleShowPanelTitles,
    ResetWorkspace,
    SelectDocument(u64),

    // Plugins
    OpenPluginManager,
    TriggerPluginAction {
        plugin_id: String,
        action_id: String,
    },

    // Help
    OpenShortcutsDialog,
    OpenCrashLogDialog,
    OpenAboutDialog,

    // Tool & Colors & Status
    SelectTool(UiToolId),
    DoubleClickTool(UiToolId),
    BeginTransformInMode(UiTransformMode),
    SetMarqueeEllipseMode(bool),
    SetLassoMode(UiLassoMode),
    SetMagicWandMode(UiMagicWandMode),
    SetCloneMode(UiCloneMode),
    SetBlurMode(UiBlurMode),
    SetDodgeMode(UiDodgeMode),
    SetShapeKind(UiShapeKind),
    SetPathSelectMode(UiPathSelectMode),
    SetEditPathSubMode(UiEditPathSubMode),
    SetEyedropperSubMode(UiEyedropperSubMode),
    OpenColorPickerTarget {
        foreground: bool,
    },
    SetZoomPct(f64),
    ResetChannelView,
    SetFgColor([u8; 3]),
    SetBgColor([u8; 3]),
    AddFgToSwatches,
    SwapColors,
    ResetColors,
}
