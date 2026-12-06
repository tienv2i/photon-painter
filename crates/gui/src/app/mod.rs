mod canvas_context_menu;
mod canvas_view;
mod channels_view;
mod compositor;
mod dialogs;
mod edit_ops;
mod filter_ops;
mod history_ops;
mod io_ops;
mod layer_ops;
mod menubar;
mod move_ops;
mod path_ops;
mod plugin_bridge;
mod right_sidebar;
mod shortcuts;
#[cfg(test)]
mod tests;
mod toolbar;
mod transform_ops;
mod vector_ops;

use canvas_context_menu::CanvasContextMenu;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use comp_egui_kit::{
    AntiAliasingMode, DpiController, FileFilterSpec, PendingDialog, ThemeMode, paint_drop_overlay,
    poll_file_drop,
};
use egui::{
    CentralPanel, Color32, ColorImage, Context, CornerRadius, Frame, Key, Margin, Pos2, Rect,
    Sense, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, Vec2,
};
use fw_observe::{GuiActionRequest, GuiDebugReceiver};
use fw_protocol::{ClientKind, Envelope, ProtocolError};
use painter_core::engine::history::{AddedLayerContent, LayerStackSnapshot};
use painter_core::engine::{
    AlignEdge, AlignmentUnit, ApplyOptions, ApplyTarget, ArtRibbonImage, AutoColorFilter,
    AutoContrastFilter, AutoLevelsFilter, BUILTIN_BRUSH_PRESETS, BezierNode, BlendOrientation,
    BlendSpacingMode, BlurBrushMode, BlurBrushParams, BlurBrushSession, BooleanPathOp,
    BrushMaskStrokeSession, BrushStrokeParams, BrushStrokeSession, CloneStampParams,
    CloneStampSession, ColorRangeParams, CustomBrushTipMask, DesaturateFilter, DistributeMode,
    DodgeBurnMode, DodgeBurnParams, DodgeBurnSession, EditBlockReason, EditFillContent,
    EditFillParams, FillParams, FilterPreviewSession, FloatingTransformSession, Histogram256,
    HistoryTransaction, InvertFilter, OperationKind, PathOrderOp, PatternStampParams,
    PatternStampSession, PatternTile, PixelFilter, PixelPatchUndo, PixelRect, QuickSelectParams,
    QuickTransformKind, RectF, SavedChannel, SelectionMask, SmartGuideKind, SmartGuideSegment,
    SnapContext, SobelEdgeMap, SpotHealingParams, SpotHealingSession, StrokeColorSource,
    StrokeDrawMode, StrokeFillMode, StrokePosition, StrokeSelectionParams,
    StrokeSelectionPreviewSession, SymmetryConfig, SymmetryMode, Transform2D, TransformEachParams,
    TransformMode, UndoDelta, VectorNodeKind, VectorShapeItem, WarpPreset, apply_edit_fill_rgba,
    apply_quick_select_dab, apply_quick_transform_to_layer, apply_rgba_patch,
    apply_transform_each_raster, apply_transform_each_vector, boolean_vector_paths,
    break_vector_segment, build_color_range_mask, builtin_patterns, canvas_anchor_offset,
    channel_mask_to_grayscale_rgba, clear_surface_pixels, closest_t_on_segment,
    combined_vector_bounds, combined_vector_obb, compute_align_deltas, compute_distribute_deltas,
    compute_histogram_mask, compute_histogram_rgba, convert_segment_to_curve,
    convert_segment_to_line, copy_region_rgba, crop_mask, crop_rgba, cut_vector_path_at_node,
    default_apply_options, detach_vector_segment, expand_vector_blend, extract_channel_mask,
    extract_rgba_patch, fill_solid_rgba, fill_vector_paths_onto_rgba, find_builtin_preset,
    flatten_bezier_path, flood_fill_rgba, item_intersects_rect, join_endpoints_with_segment,
    make_vector_blend, non_transparent_bounds, paste_rgba_onto_layer, proportional_brush_size,
    push_history_transaction, quick_transform_mask, quick_transform_rgba,
    quick_transform_vector_items, rasterize_vector_item_rgba,
    rasterize_vector_items_to_selection_mask_with_text, rasterized_text_to_vector_paths,
    release_vector_blend, render_channel_view_rgba, render_gradient_mask, render_gradient_rgba,
    render_saved_channel_overlay_rgba, render_vector_items_onto_rgba_with_text,
    render_vector_layer_rgba_with_text, reorder_vector_items, replace_blend_spine,
    resize_canvas_mask, resize_canvas_rgba, resize_image_mask, resize_image_rgba,
    resolve_apply_targets, reverse_blend_spine, reverse_blend_stack, reverse_vector_path,
    rotate_vector_item, sample_color_average, scale_vector_item, scale_vector_item_oriented,
    selection_to_vector_paths, set_vector_node_kind, set_vector_path_closed,
    set_vector_path_nodes_smooth, simplify_vector_path, slice_vector_path_at_segment,
    snap_point_2d, snap_rect_translation, split_segment_at_midpoint, split_segment_at_t,
    stroke_polyline_with_brush, stroke_vector_paths_onto_rgba, subdivide_vector_path,
    transform_selection_mask, transform_vector_item_with_session, translate_vector_item,
    union_alignment_bounds,
};
use painter_host::StartedHost;
use painter_protocol::{
    AntiAliasingPref, AppCommand, AppState, BackgroundMode, BevelEmbossStyle, BitDepth,
    BlendIfRange, BlendMode, BrushSmoothingMode, BrushStyleConfig, BrushTipShape, ColorModel,
    ColorOverlayStyle, ColorProfile, DocumentTab, DropShadowStyle, FontPreset,
    GradientOverlayStyle, GridConfig, GridStyle, GuideLine, GuideOrientation, InnerGlowStyle,
    InnerShadowStyle, LayerColorLabel, LayerItem, LayerNodeKind, LayerStyleConfig, Locale,
    MeasurementUnit, OuterGlowStyle, PreferencesState, ResampleFilter, SelectionOp, ShapeKind,
    ShortcutPreset, SnapConfig, StrokeStyle, StrokeStylePosition, ThemePref, ToolId,
};

use crate::brush_bridge::{
    apply_ui_brush_spec_command, art_ribbon_from_ui, art_ribbon_to_ui, builtin_brush_entries,
    current_ui_brush_spec, custom_tip_from_ui, custom_tip_to_ui, import_art_ribbon_from_file,
    import_brush_tip_from_file, load_active_brush_style, load_brush_presets,
    render_brush_preview_image, save_active_brush_style, save_brush_presets,
    style_config_from_ui_spec,
};
use crate::clipboard_io::AppClipboard;
use crate::crash;
use crate::debug_hooks::{GuiDebugBridge, UiTreeContext};
use crate::drawing_tools::{
    DirectSelectDragMode, DirectSelectHoverTarget, DirectSelectInspectorAction, EditPathSubMode,
    EyedropperSubMode, EyedropperToolState, FillToolState, GradientHandleDrag, GradientLiveDraft,
    GradientToolState, PathSelectMode, PenNodeDragTarget, PenToolMode, PenToolState,
    SelectShapeDragMode, SelectShapeInspectorAction, SelectShapeToolState, ShapeToolState,
    VectorDrawTarget, builtin_gradient_entries, compute_quick_brush_size, hit_test_direct_select,
    hit_test_single_vector_item, hit_test_vector_item, hit_test_vector_node_or_handle,
    is_alt_quick_sampler_host_tool, is_brush_resize_tool, is_quick_sampler_host_tool,
    move_vector_node_or_handle, paint_direct_select_overlay, paint_gradient_drag_preview,
    paint_measure_overlay, paint_pen_draft_overlay, paint_select_shape_overlay,
    paint_symmetry_overlay, paint_vector_edit_overlay, paint_vector_item_preview,
    render_eyedropper_options, render_fill_options, render_measure_options, shape_kind_label,
    snap_angle_15_deg, toggle_node_smooth,
};

use crate::filters::{
    ActiveFilterDialog, FilterDialogKind, block_reason_message, format_target_summary,
    render_filter_dialog_body, with_borrowed_layer_buffers,
};
use crate::io::{
    OraLayerExport, composite_flat_rgba8, export_raster_atomic, open_document_path, save_ora_atomic,
};
use crate::liquify_dialog::{LiquifyDialog, LiquifyOutcome};
use crate::move_tool::{
    MoveAutoSelectTarget, MoveTarget, MoveToolState, MultiLayerMoveDrag, paint_move_hover_outline,
    paint_move_marquee_overlay,
};
use crate::retouch_text_tools::{
    BlurBrushToolState, CloneToolMode, CloneToolState, DodgeToolState, TextToolState,
    paint_clone_source_overlay, paint_spot_healing_overlay, paint_text_draft_overlay,
    rasterize_vector_text_item,
};
use crate::screen_picker::PendingScreenColorPick;
use crate::selection_ui::{
    LassoToolMode, MagicWandToolMode, SelectionModifyDialog, SelectionModifyKind,
    compute_marquee_rect, paint_bezier_selection_preview, paint_ellipse_preview,
    paint_polygonal_lasso_preview, tool_display_name_full,
};
use crate::size_dialogs::{
    CanvasSizeDialog, CropAspectMode, CropHandle, CropToolState, FreeTransformState,
    ImageResizeMode, ImageSizeDialog, MoveToolDragState, SizeDialogColorTarget, TransformDragMode,
    apply_crop_handle_drag, apply_quad_transform_drag_with_pivot, apply_transform_drag,
    apply_transform_drag_with_pivot, cursor_for_crop_handle, cursor_for_transform_mode_oriented,
    hit_test_crop_handle, hit_test_transform_handle, hit_test_transform_handle_with_pivot,
    hit_test_warp_control_point, paint_canvas_size_preview, paint_image_size_preview,
    paint_warp_overlay, rect_from_new_crop_drag,
};
use painter_ui_components::{
    BottomDocInfo, BottomPanelProps, BrushManagerDialogState, BrushPresetRef,
    BrushStyleDialogState, ButtonVariant, CanvasViewState, CanvasViewTransform, ColorPanelProps,
    ColorPanelState, ColorPanelViewMode, ColorPickTarget, ColorPickerDialogState,
    ColorRangeDialogState, ColorRangeLabels, DefinePatternDialogState, DocBgMode, DocBitDepth,
    DocColorModel, DocColorProfile, DocTabItem, DocUnit, EditFillDialogState, EmbeddedFont,
    EmbeddedFontManager, GradientEditorDialogState, GradientManagerDialogState, GradientPresetRef,
    GridSnapDialogState, ICON_BTN_SIZE, LayerStyleDialogState, NewDocumentDialogState,
    NewDocumentDraft, NewDocumentPersistence, NewGuideDialogState, PainterIcon, PanelTabSpec,
    PreferencesDraft, SelectionModifyDialogState, SharpDialogSpec, SharpDialogState,
    SharpThemeController, ShortcutAction, ShortcutContext, StatusBarDocProps, StatusBarProps,
    Strings, StrokeSelectionDialogState, TOOLBAR_GAP, TabContextMenuProps, ToolRailProps,
    TransformEachDialogState, TransformRotateHud, UiAnchor3x3, UiAntiAliasingChoice,
    UiBlendIfRange, UiBlurMode, UiCloneMode, UiDodgeMode, UiEditFillContent, UiEditPathSubMode,
    UiEyedropperSubMode, UiGridConfig, UiGridStyle, UiGuideLine, UiGuideOrientation, UiIntent,
    UiLassoMode, UiLocale, UiMagicWandMode, UiPathSelectMode, UiPatternEntry, UiPrefTab,
    UiSelectionModifyKind, UiShapeKind, UiShortcutPreset, UiSmartGuideKind, UiSmartGuideSegment,
    UiSnapConfig, UiStrokeColorSource, UiStrokeDrawMode, UiStrokeFillMode, UiStrokePosition,
    UiThemeChoice, UiToolId, UiTransformMode, UserBrushPreset, UserGradientPreset,
    ZOOM_CLICK_SLOP_PX, ZOOM_DRAG_FACTOR_PER_PX, brush_preset_dropdown, compact_anchor_3x3,
    display_texture_filter, dock_panel_flex, dock_sidebar_right, document_tab_bar,
    enable_svg_icons, next_zoom_ladder_step, paint_brush_cursor_outline, paint_brush_size_hud,
    paint_compass_hud, paint_configurable_grid, paint_crop_overlay, paint_doc_quad,
    paint_dynamic_rulers, paint_eyedropper_ring, paint_full_texture_mesh, paint_pixel_grid,
    paint_selection_marching_ants, paint_smart_guides, paint_svg_icon, paint_transform_overlay,
    paint_transform_overlay_ex, paint_user_guides, render_studio_bottom_panel,
    render_studio_color_panel, render_studio_status_bar, render_studio_tool_rail, sharp_button,
    sharp_dropdown_tipped, sharp_icon_button, sharp_menu, sharp_menu_item, sharp_menu_separator,
    sharp_modal_dialog, sharp_palette, sharp_scrubber, shortcut_label, shortcut_triggered,
    show_about_dialog, show_blend_options_dialog, show_brush_manager_dialog,
    show_brush_style_dialog, show_color_picker_dialog, show_color_range_dialog,
    show_crash_log_dialog, show_define_pattern_dialog, show_edit_fill_dialog,
    show_gradient_editor_dialog, show_gradient_manager_dialog, show_grid_snap_dialog,
    show_layer_style_dialog, show_new_document_dialog, show_new_guide_dialog,
    show_preferences_dialog, show_selection_modify_dialog, show_shortcuts_dialog,
    show_stroke_selection_dialog, show_tab_context_menu, show_transform_each_dialog,
    show_unsaved_close_dialog, toolbar_divider, toolbar_strip, ui_tool_icon,
};

static REQ_SEQ: AtomicU64 = AtomicU64::new(1);

const PRESET_SWATCHES: [[u8; 3]; 16] = [
    [0x00, 0x00, 0x00],
    [0x40, 0x40, 0x40],
    [0x80, 0x80, 0x80],
    [0xc0, 0xc0, 0xc0],
    [0xff, 0xff, 0xff],
    [0xef, 0x44, 0x44],
    [0xf9, 0x73, 0x16],
    [0xf5, 0x9e, 0x0b],
    [0xea, 0xb3, 0x08],
    [0x22, 0xc5, 0x5e],
    [0x14, 0xb8, 0xa6],
    [0x06, 0xb6, 0xd4],
    [0x3b, 0x82, 0xf6],
    [0x63, 0x66, 0xf1],
    [0xa8, 0x55, 0xf7],
    [0xec, 0x48, 0x99],
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerSliderDrawer {
    None,
    Opacity,
    Fill,
}

type VectorWidthUndoSnapshot = (u64, Vec<(u64, Vec<VectorShapeItem>)>);

/// Snapshot payload for an in-flight `SelectShape` / vector `Move` drag. The enum itself only
/// records which gesture is active; everything needed to apply/commit it lives here.
#[derive(Debug, Clone)]
struct SelectShapeDragSession {
    mode: SelectShapeDragMode,
    doc_id: u64,
    start_doc: [f32; 2],
    last_doc: [f32; 2],
    before_by_layer: Vec<(u64, Vec<VectorShapeItem>)>,
    drag_origin_by_layer: Vec<(u64, Vec<VectorShapeItem>)>,
    cloned: bool,
    pending_collapse: Option<(u64, u64)>,
    start_bounds: [f32; 4],
    start_obb_angle: f32,
    pivot: [f32; 2],
    start_pivot_custom: Option<[f32; 2]>,
    start_angle: f32,
    scale_axis: (bool, bool),
    obb_handle: Option<TransformDragMode>,
    live_angle_deg: f32,
    live_snapped: bool,
    live_pointer_screen: Option<Pos2>,
    additive: bool,
    marquee: Option<[f32; 4]>,
}

/// Exclusive modal interaction currently owning canvas input.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CanvasModalSession {
    None,
    FreeTransform,
    SelectionTransform,
    Crop,
    PenDraft,
    TextEdit,
    ColorRange,
    GuideDrag,
    FloatingSelection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerDragPayload {
    Layer(u64),
    VectorItem { layer_id: u64, item_id: u64 },
}

/// How to resolve an active [`CanvasModalSession`] when switching tools, layers, tabs, or saving.
#[allow(dead_code)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionSettleMode {
    Commit,
    Cancel,
}

/// Deterministic single-cursor priority slots evaluated per frame (`NavChord` → `ActiveModal` →
/// `ActiveTool` → `GuideHover`).
#[derive(Debug, Clone, Copy, Default)]
struct CanvasCursorLayers {
    nav_chord: Option<egui::CursorIcon>,
    active_modal: Option<egui::CursorIcon>,
    active_tool: Option<egui::CursorIcon>,
    guide_hover: Option<egui::CursorIcon>,
}

fn resolve_canvas_cursor(layers: CanvasCursorLayers) -> Option<egui::CursorIcon> {
    layers
        .nav_chord
        .or(layers.active_modal)
        .or(layers.active_tool)
        .or(layers.guide_hover)
}

fn ui_shortcut_preset(state: &AppState) -> UiShortcutPreset {
    match state.preferences.shortcut_preset {
        ShortcutPreset::Photoshop => UiShortcutPreset::Photoshop,
        ShortcutPreset::Krita => UiShortcutPreset::Krita,
    }
}

/// Backdrop + dirty-rect cache accelerating live Vector edits (`SelectShape` / `DirectSelection`
/// / `CornerRadius`) by caching items below the lowest active item and uploading only the dirty
/// pixel rect to the GPU via `update_layer_texture_partial`.
struct VectorLiveEditCache {
    layer_id: u64,
    width: u32,
    height: u32,
    split_idx: usize,
    active_ids: Vec<u64>,
    below_backdrop: Vec<u8>,
    prev_dirty: Option<PixelRect>,
}

/// Snapshot session for live preview in the `Layer Style / Blending Options (fx)` dialog.
struct LayerStyleLiveSession {
    doc_id: u64,
    layer_id: u64,
    orig_opacity: u8,
    orig_fill: u8,
    orig_blend: BlendMode,
    orig_style: Option<LayerStyleConfig>,
}

/// Snapshot session for live preview in the `Transform Each & Clone` dialog (zero Undo garbage).
struct TransformEachLiveSession {
    doc_id: u64,
    layer_id: u64,
    is_vector: bool,
    orig_vector_items: Vec<VectorShapeItem>,
    orig_selected_ids: Vec<u64>,
    orig_raster_rgba: Vec<u8>,
    width: u32,
    height: u32,
}

/// Active interactive `Select → Transform Selection` session (transforms the selection mask
/// geometry without touching layer pixels).
#[derive(Debug, Clone)]
struct SelectionTransformSession {
    doc_id: u64,
    orig_mask: SelectionMask,
    xform: Transform2D,
    drag_mode: TransformDragMode,
    drag_start_doc: Pos2,
    drag_start_xform: Transform2D,
}

/// Persisted Tool Rail flyout selections so each tool group remembers its last active sub-tool
/// icon across sessions.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct ToolFlyoutPrefs {
    marquee_ellipse: bool,
    lasso_mode: u8,
    wand_mode: u8,
    clone_mode: u8,
    blur_mode: u8,
    dodge_mode: u8,
    shape_kind: u8,
    path_mode: u8,
    eyedropper_measure: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ClipboardShortcutKind {
    Cut,
    Copy,
    Paste,
}

type LayerThumbKey = (u64, u64, u64, u32, u32);

struct CachedLayerThumb {
    key: LayerThumbKey,
    dims: [u32; 2],
    texture: TextureHandle,
}

pub struct PainterGuiApp {
    plugins: plugin_bridge::PluginBridge,
    rt: tokio::runtime::Handle,
    host: StartedHost,
    is_dev: bool,
    dpi: DpiController,
    fonts: EmbeddedFontManager,
    theme: SharpThemeController,

    // Right sidebar panel UI state (Patchy 3-section stack)
    color_panel_tab: usize,
    color_panel_collapsed: bool,
    color_panel_view: ColorPanelViewMode,
    custom_swatches: Vec<[u8; 3]>,
    layers_group_tab: usize,
    layers_panel_collapsed: bool,
    layer_slider_drawer: LayerSliderDrawer,
    channel_visible: [bool; 4],
    channel_locked: [bool; 4],
    active_channel_idx: usize,
    channel_solo: Option<usize>,
    saved_channels_by_doc: HashMap<u64, Vec<SavedChannel>>,
    next_saved_channel_id: u64,
    active_saved_channel_id: Option<u64>,
    saved_channel_overlay_tex: Option<TextureHandle>,
    selection_move_drag: Option<(u64, Pos2, Vec<u8>)>,
    active_liquify_dialog: Option<LiquifyDialog>,
    bottom_panel_tab: usize,
    bottom_panel_collapsed: bool,
    layer_filter: String,
    renaming_shape: Option<(u64, u64)>,
    renaming_layer_id: Option<u64>,
    renaming_layer_buf: String,
    layers_drag_payload: Option<LayerDragPayload>,
    hex_input: String,
    bg_hex_input: String,
    last_fg_for_hex: [u8; 3],

    // Canvas interaction, live Tier 1 BrushStrokeSession, SelectionMask & Patch Undo
    views_by_doc: HashMap<u64, CanvasViewState>,
    selections_by_doc: HashMap<u64, SelectionMask>,
    last_viewport_rect: Rect,
    cursor_canvas_pos: Option<Pos2>,
    active_brush_session: Option<BrushStrokeSession>,
    active_mask_stroke: Option<BrushMaskStrokeSession>,
    last_brush_end_pt: Option<(u64, Pos2)>,
    // Brush Studio state (read-only Built-in + persisted Custom presets + Style/Manager dialogs)
    active_brush_preset: BrushPresetRef,
    brush_style: BrushStyleConfig,
    active_brush_custom_tip: Option<std::sync::Arc<CustomBrushTipMask>>,
    active_art_ribbon: Option<std::sync::Arc<ArtRibbonImage>>,
    active_ribbon_stroke: Option<(u64, u64, Vec<Pos2>)>,
    custom_brush_presets: Vec<UserBrushPreset>,
    active_brush_style_dialog: Option<BrushStyleDialogState>,
    active_brush_manager_dialog: Option<BrushManagerDialogState>,
    brush_preview_tex: Option<TextureHandle>,
    brush_ribbon_preview_tex: Option<(TextureHandle, [u32; 2])>,
    brush_preview_colors: Option<([u8; 3], [u8; 3])>,
    import_brush_tip_dialog: PendingDialog<Vec<PathBuf>>,
    import_art_ribbon_dialog: PendingDialog<Vec<PathBuf>>,
    // Grid, Guide Line, Snap & Smart Guide state
    active_guide_drag: Option<(Option<u64>, GuideOrientation, f32)>,
    active_smart_guides: Vec<SmartGuideSegment>,
    active_grid_snap_dialog: Option<GridSnapDialogState>,
    active_new_guide_dialog: Option<NewGuideDialogState>,
    // Pattern Library & Edit -> Fill / Define Pattern dialogs
    patterns: Vec<PatternTile>,
    pattern_preview_textures: HashMap<String, TextureHandle>,
    active_define_pattern_dialog:
        Option<(DefinePatternDialogState, PatternTile, Option<TextureHandle>)>,
    active_edit_fill_dialog: Option<EditFillDialogState>,
    active_stroke_selection_dialog:
        Option<(StrokeSelectionDialogState, StrokeSelectionPreviewSession)>,
    marquee_drag: Option<(Pos2, Pos2, Pos2)>,
    marquee_drag_op: SelectionOp,
    lasso_points: Vec<Pos2>,
    lasso_drag_op: SelectionOp,
    marquee_ellipse_mode: bool,
    lasso_mode: LassoToolMode,
    polygonal_lasso_points: Vec<(f32, f32)>,
    polygonal_lasso_op: SelectionOp,
    magnetic_edge_map: Option<(u64, SobelEdgeMap)>,
    magnetic_width_px: i32,
    bezier_sel_nodes: Vec<BezierNode>,
    bezier_sel_op: SelectionOp,
    bezier_sel_dragging: bool,
    magic_wand_mode: MagicWandToolMode,
    quick_select_radius: f32,
    quick_select_tolerance: f32,
    quick_select_edge_sensitivity: f32,
    quick_select_stroke_before: Option<(u64, Vec<u8>)>,
    quick_select_sample_buf: Option<(u64, Vec<u8>)>,
    selection_anti_alias: bool,
    selection_feather_px: f32,
    wand_contiguous: bool,
    wand_sample_all_layers: bool,
    show_selection_edges: bool,
    last_deselected_by_doc: HashMap<u64, Vec<u8>>,
    active_selection_modify_dialog: Option<SelectionModifyDialogState>,
    active_gradient_editor: Option<GradientEditorDialogState>,
    active_gradient_manager: Option<GradientManagerDialogState>,
    undo_stack: Vec<HistoryTransaction>,
    redo_stack: Vec<HistoryTransaction>,
    zoom_drag_start: Option<Pos2>,
    zoom_drag_current: Option<Pos2>,
    zoom_scrub_active: bool,
    krita_zoom_anchor: Option<Pos2>,
    brush_resize_anchor: Option<(Pos2, f32)>,
    rotate_drag_active: bool,
    rotate_start_pointer_angle: f64,
    rotate_start_view_angle: f64,

    // Preferences dialog state
    pref_open: bool,
    pref_tab: UiPrefTab,
    pref_draft: PreferencesState,
    pref_live_preview: bool,
    pref_dialog_state: SharpDialogState,

    // About dialog state
    about_open: bool,
    about_dialog_state: SharpDialogState,

    // New Document dialog (Patchy + Krita)
    new_doc_open: bool,
    new_doc_state: NewDocumentDialogState,
    new_doc_persistence: NewDocumentPersistence,

    // Patchy Color Picker dialog (Foreground / Background) + OS Screen Color Picker
    color_picker_open: bool,
    color_picker_target: ColorPickTarget,
    color_picker_state: ColorPickerDialogState,
    custom_color_target: Option<SizeDialogColorTarget>,
    screen_color_pick: PendingScreenColorPick,

    // Native OS File Dialogs & Layer Pixel Buffers
    open_dialog: PendingDialog<Vec<PathBuf>>,
    place_image_dialog: PendingDialog<Vec<PathBuf>>,
    import_svg_dialog: PendingDialog<Vec<PathBuf>>,
    save_ora_dialog: PendingDialog<Option<PathBuf>>,
    export_dialog: PendingDialog<Option<PathBuf>>,
    vector_export_dialog: PendingDialog<Option<PathBuf>>,
    vector_export_target: Option<(u64, u64)>,
    layer_pixels: HashMap<u64, (u32, u32, Vec<u8>)>,
    /// Krita-style unbounded sparse 64×64 tiled surfaces per Paint layer (Source of Truth for
    /// out-of-bounds pixels; `layer_pixels` acts as the `[0..doc.width, 0..doc.height]` projection).
    layer_surfaces: HashMap<u64, painter_core::engine::TiledSurface>,
    layer_textures: HashMap<u64, TextureHandle>,
    layer_texture_filters: HashMap<u64, egui::TextureFilter>,
    /// Cached miniature layer thumbnails per `layer_id`.
    layer_thumb_textures: HashMap<u64, CachedLayerThumb>,
    layer_thumb_local_revs: HashMap<u64, u64>,
    /// Bumped whenever a full-document or one-shot pixel mutation happens (excludes per-frame partial brush dabs).
    doc_thumb_full_revisions: HashMap<u64, u64>,
    /// Bumped whenever any layer buffer of a document is mutated, for cache keys.
    doc_pixel_revisions: HashMap<u64, u64>,
    quick_mask_textures: HashMap<u64, TextureHandle>,
    quick_mask_texture_filters: HashMap<u64, egui::TextureFilter>,
    canvas_tex_filter: egui::TextureFilter,
    /// Cached flattened document texture: `((doc_id, pixel revision, style, filter), texture)`.
    doc_display_composite: Option<(DisplayKey, TextureHandle)>,
    /// CPU backing buffer of `doc_display_composite` enabling dirty-rect incremental compositing.
    doc_display_composite_rgba: Option<(u64, u32, u32, Vec<u8>)>,
    /// Pending dirty-rect union per document (`Some(rect)` = incremental update possible,
    /// `None` = full recomposite required).
    doc_dirty_rects: HashMap<u64, Option<PixelRect>>,
    /// Cached downscaled display proxy for mipmap-free anti-shimmer minification at zoom < 50%.
    doc_display_proxy: Option<((u64, u64, u64, u32), TextureHandle)>,
    /// Cached Channel View texture: `((doc_id, pixel revision, style, filter, channels), texture)`.
    channel_view_cache: Option<(ChannelViewKey, TextureHandle)>,
    /// Renderer texture-size limit reported by eframe; oversized docs fall back instead of panicking.
    max_texture_side: u32,
    mask_composite_texture: Option<(u64, TextureHandle)>,
    dragging_mask_effect: Option<u64>,
    active_filter_dialog: Option<ActiveFilterDialog>,
    active_canvas_size_dialog: Option<CanvasSizeDialog>,
    active_image_size_dialog: Option<ImageSizeDialog>,
    crop_tool: CropToolState,
    free_transform: Option<FreeTransformState>,
    selection_transform: Option<SelectionTransformSession>,
    color_range_dialog: ColorRangeDialogState,
    color_range_before: Option<(u64, SelectionMask)>,
    color_range_sample_center: [f32; 2],
    brush_symmetry: SymmetryConfig,
    last_sym_brush_pt: Option<[f32; 2]>,
    vector_draw_target: VectorDrawTarget,
    move_drag: Option<MoveToolDragState>,
    move_tool: MoveToolState,
    vector_layers: HashMap<u64, Vec<VectorShapeItem>>,
    vector_live_edit_cache: Option<VectorLiveEditCache>,
    transform_each_dialog: TransformEachDialogState,
    blend_options_dialog: painter_ui_components::BlendOptionsDialogState,
    /// `(layer_id, blend_item_id, before_snapshot)` for Blend Options live preview & cancel.
    blend_options_target: Option<(u64, u64, Vec<VectorShapeItem>)>,
    transform_each_session: Option<TransformEachLiveSession>,
    last_transform_each: Option<TransformEachParams>,
    layer_style_dialog: LayerStyleDialogState,
    layer_style_session: Option<LayerStyleLiveSession>,
    pending_open_layer_style: Option<u64>,
    copied_layer_style: Option<(u8, u8, BlendMode, Option<LayerStyleConfig>)>,
    next_vector_item_id: u64,
    eyedropper_tool: EyedropperToolState,
    fill_tool: FillToolState,
    gradient_tool: GradientToolState,
    shape_tool: ShapeToolState,
    pen_tool: PenToolState,
    select_shape_tool: SelectShapeToolState,
    select_shape_drag: Option<SelectShapeDragSession>,
    /// Internal Vector clipboard (shape snapshots) shared by Ctrl+C / Ctrl+X / Ctrl+V on Vector
    /// Layers. Independent from the raster `AppClipboard`.
    vector_clipboard: Vec<VectorShapeItem>,
    last_clipboard_is_vector: bool,
    vector_paste_step: u32,
    /// Coalesces continuous Inspector Stroke Width scrubbing into one Undo transaction:
    /// `(doc_id, layer_id, before_items)`.
    vector_width_undo: Option<VectorWidthUndoSnapshot>,
    /// Right-clicked document tab `(doc_id, screen_pos)` for tab context menu popup.
    tab_context_menu: Option<(u64, Pos2)>,
    /// Unified 5-tier Canvas & Ruler right-click context menu.
    canvas_context_menu: Option<CanvasContextMenu>,
    /// Queue of document IDs pending close (prompts on dirty documents one by one).
    pending_close_queue: Vec<u64>,
    /// Dialog state for the unsaved-changes close confirmation.
    unsaved_dialog_state: SharpDialogState,
    /// Whether to quit the application once `pending_close_queue` finishes closing.
    pending_close_quit: bool,
    /// Document ID currently waiting for an async OS Save `.ora` dialog before closing.
    pending_save_then_close_doc_id: Option<u64>,
    /// Set once the user confirms quitting so `close_requested()` is not re-intercepted.
    confirmed_quit: bool,
    clone_tool: CloneToolState,
    blur_tool: BlurBrushToolState,
    dodge_tool: DodgeToolState,
    text_tool: TextToolState,
    clipboard: AppClipboard,
    /// Tracks held Cut/Copy/Paste chord to suppress `egui-winit` auto-repeat events (#21320).
    held_clipboard_shortcut: Option<ClipboardShortcutKind>,
    recent_files: Vec<PathBuf>,
    show_tool_rail: bool,
    show_toolbar: bool,
    show_right_sidebar: bool,
    show_statusbar: bool,
    canvas_only_mode: bool,
    is_fullscreen: bool,
    shortcuts_open: bool,
    shortcuts_dialog_state: SharpDialogState,
    crash_log_open: bool,
    crash_log_dialog_state: SharpDialogState,
    last_recovered_panic: Option<String>,
    nav_drag_active: bool,
    debug_bridge: GuiDebugBridge,
    status_notice: Option<String>,
    /// Files requested by the OS argv on initial GUI launch.
    pending_open_paths: Vec<std::path::PathBuf>,
    /// Last `PainterCore` render store generation synced into GPU textures & view projections.
    synced_core_generation: u64,
    synced_layer_revisions: HashMap<u64, u64>,
    synced_selection_revisions: HashMap<u64, u64>,
    synced_ui_state: Option<painter_protocol::WorkspaceUiState>,
}

/// Conservative texture side limit until the renderer reports its own.
const DEFAULT_MAX_TEXTURE_SIDE: u32 = 8192;

/// Cache key for the idle flattened document texture.
type DisplayKey = (u64, u64, u64, egui::TextureFilter);

/// Cache key for the Channel View texture.
type ChannelViewKey = (u64, u64, u64, egui::TextureFilter, [bool; 4], Option<usize>);

impl PainterGuiApp {
    /// Bump the pixel revision of `doc_id` after any mutation of its layer buffers.
    fn note_doc_pixels_changed(&mut self, doc_id: u64) {
        let entry = self.doc_pixel_revisions.entry(doc_id).or_insert(0);
        *entry = entry.wrapping_add(1);
        let thumb_full = self.doc_thumb_full_revisions.entry(doc_id).or_insert(0);
        *thumb_full = thumb_full.wrapping_add(1);
        self.doc_dirty_rects.insert(doc_id, None);
    }

    pub(super) fn bump_layer_thumb_rev(&mut self, layer_id: u64) {
        let rev = self.layer_thumb_local_revs.entry(layer_id).or_insert(0);
        *rev = rev.wrapping_add(1);
    }

    fn note_doc_pixels_changed_in_rect(&mut self, doc_id: u64, dirty: PixelRect) {
        let entry = self.doc_pixel_revisions.entry(doc_id).or_insert(0);
        *entry = entry.wrapping_add(1);
        self.doc_dirty_rects
            .entry(doc_id)
            .and_modify(|slot| {
                if let Some(prev) = slot {
                    *prev = prev.union(dirty);
                }
            })
            .or_insert(Some(dirty));
    }

    fn doc_pixel_revision(&self, doc_id: u64) -> u64 {
        self.doc_pixel_revisions.get(&doc_id).copied().unwrap_or(0)
    }

    /// Cheap style key: everything that changes CPU compositing without touching pixels.
    fn doc_style_key(doc: &DocumentTab) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hash = std::hash::DefaultHasher::new();
        for layer in &doc.layers {
            (
                layer.id,
                layer.kind as u8,
                layer.parent_id,
                layer.visible,
                layer.pass_through,
                layer.opacity_pct,
                layer.fill_pct,
                layer.blend_mode as u8,
                layer.mask_effect,
                layer.fill_rgba,
                layer.clone_source_id,
                &layer.style,
            )
                .hash(&mut hash);
        }
        hash.finish()
    }

    /// Drop every per-document cache and buffer when its tab closes.
    fn release_document_resources(&mut self, doc_id: u64) {
        self.doc_pixel_revisions.remove(&doc_id);
        self.doc_thumb_full_revisions.remove(&doc_id);
        self.views_by_doc.remove(&doc_id);
        self.selections_by_doc.remove(&doc_id);
        self.saved_channels_by_doc.remove(&doc_id);
        self.last_deselected_by_doc.remove(&doc_id);
        self.quick_mask_textures.remove(&doc_id);
        self.quick_mask_texture_filters.remove(&doc_id);
        self.undo_stack.retain(|entry| entry.doc_id != doc_id);
        self.redo_stack.retain(|entry| entry.doc_id != doc_id);
        self.eyedropper_tool.cached_composite = None;
        if self
            .doc_display_composite
            .as_ref()
            .is_some_and(|(k, _)| k.0 == doc_id)
        {
            self.doc_display_composite = None;
            self.doc_display_composite_rgba = None;
        }
        self.doc_dirty_rects.remove(&doc_id);
        if self
            .doc_display_proxy
            .as_ref()
            .is_some_and(|(k, _)| k.0 == doc_id)
        {
            self.doc_display_proxy = None;
        }
        if self
            .channel_view_cache
            .as_ref()
            .is_some_and(|(k, _)| k.0 == doc_id)
        {
            self.channel_view_cache = None;
        }
    }

    /// Delete layer CPU buffers and textures whose layer id disappeared from the document.
    fn prune_layer_resources(&mut self, state: &AppState) {
        if state.documents.is_empty() {
            self.layer_pixels.clear();
            self.layer_textures.clear();
            self.layer_texture_filters.clear();
            self.layer_thumb_textures.clear();
            self.layer_thumb_local_revs.clear();
            return;
        }
        let live: std::collections::HashSet<u64> = state
            .documents
            .iter()
            .flat_map(|doc| doc.layers.iter().map(|layer| layer.id))
            .collect();
        self.layer_pixels.retain(|id, _| live.contains(id));
        self.layer_textures.retain(|id, _| live.contains(id));
        self.layer_texture_filters.retain(|id, _| live.contains(id));
        self.layer_thumb_textures.retain(|id, _| live.contains(id));
        self.layer_thumb_local_revs
            .retain(|id, _| live.contains(id));
        self.vector_layers.retain(|id, _| live.contains(id));
    }

    pub fn new(
        cc: &eframe::CreationContext<'_>,
        rt: tokio::runtime::Handle,
        host: StartedHost,
        is_dev: bool,
        debug_rx: Option<GuiDebugReceiver>,
        startup_files: Vec<std::path::PathBuf>,
    ) -> Self {
        let mut app = Self::from_ctx_with_debug(&cc.egui_ctx, rt, host, is_dev, debug_rx);
        // `egui_glow` asserts on the GL texture limit; remember it so oversized documents
        // take the split/clipped fallback instead of panicking.
        if let Some(gl) = &cc.gl
            && let Some(side) = query_max_texture_side(gl)
        {
            app.max_texture_side = side;
        }
        for path in startup_files {
            app.pending_open_paths.push(path);
        }
        app
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn from_ctx(
        egui_ctx: &Context,
        rt: tokio::runtime::Handle,
        host: StartedHost,
        is_dev: bool,
    ) -> Self {
        Self::from_ctx_with_debug(egui_ctx, rt, host, is_dev, None)
    }

    pub fn from_ctx_with_debug(
        egui_ctx: &Context,
        rt: tokio::runtime::Handle,
        host: StartedHost,
        is_dev: bool,
        debug_rx: Option<GuiDebugReceiver>,
    ) -> Self {
        enable_svg_icons(egui_ctx);
        let initial = host.core.latest_snapshot();
        let hex_input = format!(
            "{:02X}{:02X}{:02X}",
            initial.fg_color[0], initial.fg_color[1], initial.fg_color[2]
        );
        let new_doc_persistence = load_new_doc_persistence(&host.paths.config_dir);
        let gradient_presets = load_gradient_presets(&host.paths.config_dir);
        let custom_brush_presets = load_brush_presets(&host.paths.config_dir);
        let saved_brush_style = load_active_brush_style(&host.paths.config_dir);
        let mut patterns = builtin_patterns();
        patterns.extend(load_user_patterns(&host.paths.config_dir));
        let screenshot_dir = host.paths.screenshot_dir.clone();
        let recent_files = load_recent_files(&host.paths.config_dir);
        let plugins = plugin_bridge::PluginBridge::new(host.paths.config_dir.clone());
        let mut app = Self {
            plugins,
            rt,
            host,
            is_dev,
            dpi: DpiController::detect_host(),
            fonts: EmbeddedFontManager::new(),
            theme: SharpThemeController::new(),
            color_panel_tab: 0,
            color_panel_collapsed: false,
            color_panel_view: ColorPanelViewMode::HueCube,
            custom_swatches: PRESET_SWATCHES.to_vec(),
            layers_group_tab: 0,
            layers_panel_collapsed: false,
            layer_slider_drawer: LayerSliderDrawer::None,
            channel_visible: [true; 4],
            channel_locked: [false; 4],
            active_channel_idx: 0,
            channel_solo: None,
            saved_channels_by_doc: HashMap::new(),
            next_saved_channel_id: 1,
            active_saved_channel_id: None,
            saved_channel_overlay_tex: None,
            selection_move_drag: None,
            active_liquify_dialog: None,
            bottom_panel_tab: 0,
            bottom_panel_collapsed: true,
            layer_filter: String::new(),
            renaming_shape: None,
            renaming_layer_id: None,
            renaming_layer_buf: String::new(),
            layers_drag_payload: None,
            hex_input,
            bg_hex_input: "FFFFFF".to_owned(),
            last_fg_for_hex: initial.fg_color,
            views_by_doc: HashMap::new(),
            selections_by_doc: HashMap::new(),
            last_viewport_rect: Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 650.0)),
            cursor_canvas_pos: None,
            active_brush_session: None,
            active_mask_stroke: None,
            last_brush_end_pt: None,
            active_brush_preset: BrushPresetRef::BuiltIn(0),
            brush_style: saved_brush_style,
            active_brush_custom_tip: None,
            active_art_ribbon: None,
            active_ribbon_stroke: None,
            custom_brush_presets,
            active_brush_style_dialog: None,
            active_brush_manager_dialog: None,
            brush_preview_tex: None,
            brush_ribbon_preview_tex: None,
            brush_preview_colors: None,
            import_brush_tip_dialog: PendingDialog::new(),
            import_art_ribbon_dialog: PendingDialog::new(),
            active_guide_drag: None,
            active_smart_guides: Vec::new(),
            active_grid_snap_dialog: None,
            active_new_guide_dialog: None,
            patterns,
            pattern_preview_textures: HashMap::new(),
            active_define_pattern_dialog: None,
            active_edit_fill_dialog: None,
            active_stroke_selection_dialog: None,
            marquee_drag: None,
            marquee_drag_op: SelectionOp::Replace,
            lasso_points: Vec::new(),
            lasso_drag_op: SelectionOp::Replace,
            marquee_ellipse_mode: false,
            lasso_mode: LassoToolMode::Freehand,
            polygonal_lasso_points: Vec::new(),
            polygonal_lasso_op: SelectionOp::Replace,
            magnetic_edge_map: None,
            magnetic_width_px: 12,
            bezier_sel_nodes: Vec::new(),
            bezier_sel_op: SelectionOp::Replace,
            bezier_sel_dragging: false,
            magic_wand_mode: MagicWandToolMode::MagicWand,
            quick_select_radius: 18.0,
            quick_select_tolerance: 24.0,
            quick_select_edge_sensitivity: 0.5,
            quick_select_stroke_before: None,
            quick_select_sample_buf: None,
            selection_anti_alias: true,
            selection_feather_px: 0.0,
            wand_contiguous: true,
            wand_sample_all_layers: false,
            show_selection_edges: true,
            last_deselected_by_doc: HashMap::new(),
            active_selection_modify_dialog: None,
            active_gradient_editor: None,
            active_gradient_manager: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            zoom_drag_start: None,
            zoom_drag_current: None,
            zoom_scrub_active: false,
            krita_zoom_anchor: None,
            brush_resize_anchor: None,
            rotate_drag_active: false,
            rotate_start_pointer_angle: 0.0,
            rotate_start_view_angle: 0.0,
            pref_open: false,
            pref_tab: UiPrefTab::Appearance,
            pref_draft: initial.preferences.clone(),
            pref_live_preview: initial.preferences.live_preview_default,
            pref_dialog_state: SharpDialogState::new(
                Vec2::new(560.0, 380.0),
                Vec2::new(430.0, 260.0),
            ),
            about_open: false,
            about_dialog_state: SharpDialogState::new(
                Vec2::new(440.0, 240.0),
                Vec2::new(340.0, 200.0),
            ),
            new_doc_open: false,
            new_doc_state: NewDocumentDialogState::default(),
            new_doc_persistence,
            color_picker_open: false,
            color_picker_target: ColorPickTarget::Foreground,
            color_picker_state: ColorPickerDialogState::default(),
            custom_color_target: None,
            screen_color_pick: PendingScreenColorPick::new(),
            open_dialog: PendingDialog::new(),
            place_image_dialog: PendingDialog::new(),
            import_svg_dialog: PendingDialog::new(),
            save_ora_dialog: PendingDialog::new(),
            export_dialog: PendingDialog::new(),
            vector_export_dialog: PendingDialog::new(),
            vector_export_target: None,
            layer_pixels: HashMap::new(),
            layer_surfaces: HashMap::new(),
            layer_textures: HashMap::new(),
            layer_texture_filters: HashMap::new(),
            layer_thumb_textures: HashMap::new(),
            layer_thumb_local_revs: HashMap::new(),
            doc_thumb_full_revisions: HashMap::new(),
            doc_pixel_revisions: HashMap::new(),
            quick_mask_textures: HashMap::new(),
            quick_mask_texture_filters: HashMap::new(),
            canvas_tex_filter: egui::TextureFilter::Linear,
            doc_display_composite: None,
            doc_display_composite_rgba: None,
            doc_dirty_rects: HashMap::new(),
            doc_display_proxy: None,
            channel_view_cache: None,
            max_texture_side: DEFAULT_MAX_TEXTURE_SIDE,
            mask_composite_texture: None,
            dragging_mask_effect: None,
            active_filter_dialog: None,
            active_canvas_size_dialog: None,
            active_image_size_dialog: None,
            crop_tool: CropToolState::default(),
            free_transform: None,
            selection_transform: None,
            color_range_dialog: ColorRangeDialogState::default(),
            color_range_before: None,
            color_range_sample_center: [0.0, 0.0],
            brush_symmetry: SymmetryConfig::default(),
            last_sym_brush_pt: None,
            vector_draw_target: VectorDrawTarget::VectorLayer,
            move_drag: None,
            move_tool: MoveToolState::default(),
            vector_layers: HashMap::new(),
            vector_live_edit_cache: None,
            transform_each_dialog: TransformEachDialogState::default(),
            blend_options_dialog: painter_ui_components::BlendOptionsDialogState::default(),
            blend_options_target: None,
            transform_each_session: None,
            last_transform_each: None,
            layer_style_dialog: LayerStyleDialogState::default(),
            layer_style_session: None,
            pending_open_layer_style: None,
            copied_layer_style: None,
            next_vector_item_id: 1,
            eyedropper_tool: EyedropperToolState::default(),
            fill_tool: FillToolState::default(),
            gradient_tool: GradientToolState::new(
                initial.fg_color,
                initial.bg_color,
                gradient_presets,
            ),
            shape_tool: ShapeToolState::default(),
            pen_tool: PenToolState::default(),
            select_shape_tool: SelectShapeToolState::default(),
            select_shape_drag: None,
            vector_clipboard: Vec::new(),
            last_clipboard_is_vector: false,
            vector_paste_step: 0,
            vector_width_undo: None,
            tab_context_menu: None,
            canvas_context_menu: None,
            pending_close_queue: Vec::new(),
            unsaved_dialog_state: SharpDialogState::new(
                Vec2::new(460.0, 160.0),
                Vec2::new(440.0, 140.0),
            ),
            pending_close_quit: false,
            pending_save_then_close_doc_id: None,
            confirmed_quit: false,
            clone_tool: CloneToolState::default(),
            blur_tool: BlurBrushToolState::default(),
            dodge_tool: DodgeToolState::default(),
            text_tool: TextToolState::default(),
            clipboard: AppClipboard::default(),
            held_clipboard_shortcut: None,
            recent_files,
            show_tool_rail: true,
            show_toolbar: true,
            show_right_sidebar: true,
            show_statusbar: true,
            canvas_only_mode: false,
            is_fullscreen: false,
            shortcuts_open: false,
            shortcuts_dialog_state: SharpDialogState::new(
                Vec2::new(560.0, 440.0),
                Vec2::new(420.0, 300.0),
            ),
            crash_log_open: false,
            crash_log_dialog_state: SharpDialogState::new(
                Vec2::new(680.0, 460.0),
                Vec2::new(480.0, 320.0),
            ),
            last_recovered_panic: None,
            nav_drag_active: false,
            debug_bridge: GuiDebugBridge::new(debug_rx, screenshot_dir),
            status_notice: None,
            pending_open_paths: Vec::new(),
            synced_core_generation: 0,
            synced_layer_revisions: HashMap::new(),
            synced_selection_revisions: HashMap::new(),
            synced_ui_state: None,
        };
        app.load_tool_flyouts();
        app
    }

    fn load_tool_flyouts(&mut self) {
        let path = self.host.paths.config_dir.join("tool_flyouts.json");
        let Ok(bytes) = std::fs::read(&path) else {
            return;
        };
        let Ok(prefs) = serde_json::from_slice::<ToolFlyoutPrefs>(&bytes) else {
            return;
        };
        self.marquee_ellipse_mode = prefs.marquee_ellipse;
        self.lasso_mode = match prefs.lasso_mode {
            1 => LassoToolMode::Polygonal,
            2 => LassoToolMode::Magnetic,
            3 => LassoToolMode::Bezier,
            _ => LassoToolMode::Freehand,
        };
        self.magic_wand_mode = match prefs.wand_mode {
            1 => MagicWandToolMode::SimilarColor,
            2 => MagicWandToolMode::QuickSelection,
            _ => MagicWandToolMode::MagicWand,
        };
        self.clone_tool.mode = match prefs.clone_mode {
            1 => CloneToolMode::PatternStamp,
            2 => CloneToolMode::SpotHealing,
            _ => CloneToolMode::CloneStamp,
        };
        self.blur_tool.mode = match prefs.blur_mode {
            1 => BlurBrushMode::Sharpen,
            2 => BlurBrushMode::Smudge,
            _ => BlurBrushMode::Blur,
        };
        self.dodge_tool.mode = match prefs.dodge_mode {
            1 => DodgeBurnMode::Burn,
            2 => DodgeBurnMode::SpongeSaturate,
            3 => DodgeBurnMode::SpongeDesaturate,
            _ => DodgeBurnMode::Dodge,
        };
        self.shape_tool.kind = match prefs.shape_kind {
            1 => ShapeKind::RoundedRect,
            2 => ShapeKind::Ellipse,
            3 => ShapeKind::Line,
            4 => ShapeKind::Polygon,
            5 => ShapeKind::Star,
            _ => ShapeKind::Rectangle,
        };
        self.select_shape_tool.mode = match prefs.path_mode {
            1 => PathSelectMode::DirectSelection,
            _ => PathSelectMode::PathSelection,
        };
        self.eyedropper_tool.sub_mode = if prefs.eyedropper_measure {
            EyedropperSubMode::Measure
        } else {
            EyedropperSubMode::Eyedropper
        };
    }

    fn save_tool_flyouts(&self) {
        let prefs = ToolFlyoutPrefs {
            marquee_ellipse: self.marquee_ellipse_mode,
            lasso_mode: match self.lasso_mode {
                LassoToolMode::Freehand => 0,
                LassoToolMode::Polygonal => 1,
                LassoToolMode::Magnetic => 2,
                LassoToolMode::Bezier => 3,
            },
            wand_mode: match self.magic_wand_mode {
                MagicWandToolMode::MagicWand => 0,
                MagicWandToolMode::SimilarColor => 1,
                MagicWandToolMode::QuickSelection => 2,
            },
            clone_mode: match self.clone_tool.mode {
                CloneToolMode::CloneStamp => 0,
                CloneToolMode::PatternStamp => 1,
                CloneToolMode::SpotHealing => 2,
            },
            blur_mode: match self.blur_tool.mode {
                BlurBrushMode::Blur => 0,
                BlurBrushMode::Sharpen => 1,
                BlurBrushMode::Smudge => 2,
            },
            dodge_mode: match self.dodge_tool.mode {
                DodgeBurnMode::Dodge => 0,
                DodgeBurnMode::Burn => 1,
                DodgeBurnMode::SpongeSaturate => 2,
                DodgeBurnMode::SpongeDesaturate => 3,
            },
            shape_kind: match self.shape_tool.kind {
                ShapeKind::Rectangle => 0,
                ShapeKind::RoundedRect => 1,
                ShapeKind::Ellipse => 2,
                ShapeKind::Line => 3,
                ShapeKind::Polygon => 4,
                ShapeKind::Star => 5,
            },
            path_mode: match self.select_shape_tool.mode {
                PathSelectMode::PathSelection => 0,
                PathSelectMode::DirectSelection => 1,
            },
            eyedropper_measure: self.eyedropper_tool.sub_mode == EyedropperSubMode::Measure,
        };
        let dir = &self.host.paths.config_dir;
        let path = dir.join("tool_flyouts.json");
        let tmp = dir.join(format!("tool_flyouts.{}.tmp", std::process::id()));
        if std::fs::create_dir_all(dir).is_ok()
            && let Ok(bytes) = serde_json::to_vec(&prefs)
            && std::fs::write(&tmp, bytes).is_ok()
        {
            let _ = std::fs::rename(&tmp, &path);
        }
    }

    fn dispatch_with_result(&self, cmd: AppCommand) -> Result<(), String> {
        let req_id = format!("gui-{}", REQ_SEQ.fetch_add(1, Ordering::Relaxed));
        let env = Envelope::new(req_id, ClientKind::Gui, cmd);
        let core = self.host.core.clone();
        match self.rt.block_on(core.dispatch(env.clone())) {
            Ok(resp) => {
                self.host.record_dispatch(&env, &resp);
                if resp.ok {
                    Ok(())
                } else {
                    Err(resp
                        .error
                        .map(|e| e.message)
                        .unwrap_or_else(|| "Command failed".to_owned()))
                }
            }
            Err(err) => {
                let msg = format!("dispatch_error {}: {}", err.code, err.message);
                self.host.record_error(msg.clone());
                Err(msg)
            }
        }
    }

    fn dispatch(&self, cmd: AppCommand) {
        let _ = self.dispatch_with_result(cmd);
    }

    fn build_active_brush_params(
        &self,
        state: &AppState,
        alpha_locked: bool,
        is_eraser_active: bool,
    ) -> BrushStrokeParams {
        BrushStrokeParams {
            color: state.fg_color,
            bg_color: state.bg_color,
            tip_shape: state.brush_tip_shape,
            size: state.brush_size as f32,
            hardness: state.brush_hardness as f32 / 100.0,
            opacity: state.brush_opacity as f32 / 100.0,
            flow: state.brush_flow as f32 / 100.0,
            spacing: state.brush_spacing_pct as f32 / 100.0,
            roundness: state.brush_roundness_pct as f32 / 100.0,
            angle_deg: state.brush_angle_deg as f32,
            smoothing_mode: state.brush_smoothing_mode,
            smoothing_amount: state.brush_smoothing_pct as f32 / 100.0,
            blend_mode: BlendMode::Normal,
            alpha_locked,
            eraser_mode: is_eraser_active,
            style: self.brush_style.clone(),
            custom_tip: self.active_brush_custom_tip.clone(),
            art_ribbon: self.active_art_ribbon.clone(),
        }
    }

    /// Stroke selected Vector Paths (or all paths on the active Vector layer) onto a new Paint
    /// layer using the active Brush Style (Dual Taper, Dynamics, Custom Tip, or 3-Slice Art Ribbon).
    fn stroke_vector_paths_with_brush(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let active_is_vector = doc
            .layers
            .iter()
            .find(|l| l.id == doc.active_layer_id)
            .is_some_and(|l| l.kind == LayerNodeKind::Vector);
        if !active_is_vector {
            self.status_notice =
                Some("Select a Vector layer to stroke paths with Brush".to_owned());
            return;
        }
        let all_items = self
            .vector_layers
            .get(&doc.active_layer_id)
            .cloned()
            .unwrap_or_default();
        let sel_in_layer = self
            .select_shape_tool
            .selected_ids_for_layer(doc.active_layer_id);
        let target_items: Vec<VectorShapeItem> = if sel_in_layer.is_empty() {
            all_items
        } else {
            all_items
                .into_iter()
                .filter(|it| sel_in_layer.contains(&it.id))
                .collect()
        };
        if target_items.is_empty() {
            self.status_notice = Some("No vector paths on active layer to stroke".to_owned());
            return;
        }

        let layer_name = if self.brush_style.art_ribbon.enabled && self.active_art_ribbon.is_some()
        {
            "Art Ribbon Stroke".to_owned()
        } else {
            "Brush Path Stroke".to_owned()
        };
        self.dispatch(AppCommand::AddLayer {
            name: Some(layer_name),
        });
        let updated = self.host.core.latest_snapshot();
        let Some(udoc) = updated.active_document() else {
            return;
        };
        let new_lid = udoc.active_layer_id;
        let byte_len = (udoc.width as usize) * (udoc.height as usize) * 4;
        let params = self.build_active_brush_params(state, false, false);
        let mut combined_dirty: Option<PixelRect> = None;
        let mut deltas: Vec<UndoDelta> = Vec::new();
        let mut stroked_count = 0usize;

        for item in &target_items {
            let flat = flatten_bezier_path(item, 24);
            if flat.len() < 2 {
                continue;
            }
            let pts: Vec<(f32, f32)> = flat.into_iter().map(|p| (p[0], p[1])).collect();
            let buf = &mut self
                .layer_pixels
                .entry(new_lid)
                .or_insert_with(|| (udoc.width, udoc.height, vec![0u8; byte_len]))
                .2;
            let sel_ref = self.selections_by_doc.get(&udoc.id);
            if let Some(undo) = stroke_polyline_with_brush(
                udoc.id,
                new_lid,
                udoc.width,
                udoc.height,
                buf,
                sel_ref,
                params.clone(),
                &pts,
            ) {
                combined_dirty = PixelRect::union_opt(combined_dirty, Some(undo.rect));
                deltas.push(UndoDelta::PixelPatch(undo));
                stroked_count += 1;
            }
        }
        if let Some(dirty) = combined_dirty {
            self.update_layer_texture_partial(new_lid, dirty);
        }
        if !deltas.is_empty() {
            self.push_history(HistoryTransaction {
                doc_id: udoc.id,
                label: "Stroke Path with Brush".to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: udoc.id });
            self.status_notice = Some(format!(
                "Stroked {stroked_count} path(s) with active Brush Style"
            ));
        }
    }

    fn collect_sibling_layer_rects(&self, doc: &DocumentTab, exclude_ids: &[u64]) -> Vec<RectF> {
        let mut rects = Vec::new();
        for layer in &doc.layers {
            if exclude_ids.contains(&layer.id)
                || !is_layer_effectively_visible(&doc.layers, layer)
                || layer.kind.is_group()
                || layer.kind.is_mask()
                || layer.kind == LayerNodeKind::Fill
            {
                continue;
            }
            if let Some(b) = self.layer_content_bounds(doc, layer.id) {
                rects.push(RectF::from_min_max(b[0], b[1], b[2], b[3]));
            }
        }
        rects
    }

    fn snap_doc_point(
        &mut self,
        state: &AppState,
        doc: &DocumentTab,
        zoom: f32,
        pt: Pos2,
        exclude_ids: &[u64],
    ) -> Pos2 {
        let siblings = if state.snap_config.enabled && state.snap_config.snap_to_layers {
            self.collect_sibling_layer_rects(doc, exclude_ids)
        } else {
            Vec::new()
        };
        let sctx = SnapContext {
            doc_width: doc.width as f32,
            doc_height: doc.height as f32,
            zoom,
            show_grid: state.show_grid && state.show_extras,
            show_guides: state.show_guides && state.show_extras,
            grid: state.grid_config,
            snap: state.snap_config,
            guides: &doc.guides,
            sibling_rects: &siblings,
        };
        let res = snap_point_2d(pt.x, pt.y, &sctx);
        self.active_smart_guides = res.smart_guides;
        Pos2::new(res.x, res.y)
    }

    fn hit_test_guide(
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
    ) -> Option<(u64, GuideOrientation)> {
        let hit_px = 5.0_f32;
        let mut best: Option<(f32, u64, GuideOrientation)> = None;
        for g in &doc.guides {
            let dist = match g.orientation {
                GuideOrientation::Vertical => {
                    let sp = tf.map_to_widget(Pos2::new(g.pos_px(), 0.0));
                    (pointer.x - sp.x).abs()
                }
                GuideOrientation::Horizontal => {
                    let sp = tf.map_to_widget(Pos2::new(0.0, g.pos_px()));
                    (pointer.y - sp.y).abs()
                }
            };
            if dist <= hit_px && best.is_none_or(|b| dist < b.0) {
                best = Some((dist, g.id, g.orientation));
            }
        }
        best.map(|(_, id, o)| (id, o))
    }

    /// Reset transient drag/modal interaction state after a caught UI panic so the user
    /// keeps all open documents, layers, pixel buffers, and undo history intact.
    fn recover_from_ui_panic(&mut self, summary: String) {
        self.nav_drag_active = false;
        self.rotate_drag_active = false;
        self.zoom_drag_start = None;
        self.zoom_drag_current = None;
        self.zoom_scrub_active = false;
        self.krita_zoom_anchor = None;
        self.brush_resize_anchor = None;
        self.active_brush_session = None;
        self.active_mask_stroke = None;
        self.active_ribbon_stroke = None;
        self.active_guide_drag = None;
        self.active_smart_guides.clear();
        self.clone_tool.active_session = None;
        self.clone_tool.active_pattern_session = None;
        self.clone_tool.active_healing_session = None;
        self.clone_tool.healing_stroke_points.clear();
        self.blur_tool.active_session = None;
        self.dodge_tool.active_session = None;
        self.marquee_drag = None;
        self.lasso_points.clear();
        self.polygonal_lasso_points.clear();
        self.bezier_sel_nodes.clear();
        self.bezier_sel_dragging = false;
        self.magnetic_edge_map = None;
        self.quick_select_stroke_before = None;
        self.quick_select_sample_buf = None;
        self.selection_move_drag = None;
        self.move_drag = None;
        self.move_tool.clear_transient();
        self.crop_tool.drag_handle = CropHandle::None;
        self.gradient_tool.drag_handle = GradientHandleDrag::None;
        self.gradient_tool.live_draft = None;
        self.shape_tool.drag_start = None;
        self.shape_tool.drag_end = None;
        self.pen_tool.dragging_new_node = false;
        self.pen_tool.drag_target = PenNodeDragTarget::None;
        self.text_tool.dragging_anchor = false;
        self.last_recovered_panic = Some(summary.clone());
        self.host
            .record_error(format!("ui_panic_recovered: {summary}"));
        self.status_notice = Some(format!(
            "Recovered from UI error (saved to crash.log): {summary}"
        ));
    }

    fn perform_gui_debug_action(
        &mut self,
        ctx: &Context,
        state: &AppState,
        s: &Strings,
        req: &GuiActionRequest,
    ) -> Result<bool, ProtocolError> {
        let target = req.target_id.as_str();
        let action = req.action.as_str();
        match (target, action) {
            ("dialog.preferences", "open") => self.open_preferences(state),
            ("dialog.new_document", "open") => self.open_new_document(state),
            ("dialog.liquify", "open") => self.open_liquify_dialog(state, s),
            ("dialog.image_size", "open") => self.open_image_size_dialog(state),
            ("dialog.canvas_size", "open") => self.open_canvas_size_dialog(state),
            ("dialog.shortcuts", "open") => {
                self.shortcuts_dialog_state.request_auto_fit();
                self.shortcuts_open = true;
            }
            ("dialog.crash_log", "open") => {
                self.crash_log_dialog_state.request_auto_fit();
                self.crash_log_open = true;
            }
            ("dialog.about", "open") => {
                self.about_dialog_state.request_auto_fit();
                self.about_open = true;
            }
            ("dialogs", "close") => {
                self.pref_open = false;
                self.about_open = false;
                self.shortcuts_open = false;
                self.crash_log_open = false;
                self.new_doc_open = false;
                self.color_picker_open = false;
                self.active_filter_dialog = None;
                self.active_liquify_dialog = None;
                self.active_canvas_size_dialog = None;
                self.active_image_size_dialog = None;
                self.active_selection_modify_dialog = None;
            }
            ("edit", "undo") => self.undo_active_doc(state),
            ("edit", "redo") => self.redo_active_doc(state),
            ("edit", "cut") => self.cut_active(state, s),
            ("edit", "copy") => {
                let _ = self.copy_active(state, false, s);
            }
            ("edit", "copy_merged") => {
                let _ = self.copy_active(state, true, s);
            }
            ("edit", "paste") => self.paste_from_clipboard(state, false, s),
            ("edit", "clear") => self.clear_active_layer_pixels(state, s),
            ("edit", "merge_down") => {
                if let Some(doc) = state.active_document() {
                    let id = doc.active_layer_id;
                    self.merge_layer_down_with_pixels(state, id);
                }
            }
            ("edit", "merge_visible") => self.merge_visible_layers(state),
            ("edit", "flatten") => {
                if let Some(doc) = state.active_document() {
                    self.flatten_image(doc, "Flatten Image", "Flattened");
                }
            }
            ("view", "zoom_in") => self.step_active_zoom(ctx, state, true),
            ("view", "zoom_out") => self.step_active_zoom(ctx, state, false),
            ("view", "fit") => self.fit_active_doc(ctx, state),
            ("view", "reset") => self.reset_active_view(ctx, state),
            ("view", "canvas_only") => self.canvas_only_mode = !self.canvas_only_mode,
            ("crop", "activate") => self.activate_crop_tool(state),
            ("crop", "clear") => self.crop_tool.clear(),
            ("crop", "apply") => {
                if let Some(rect) = self.crop_tool.rect {
                    self.apply_document_crop(ctx, state, rect, "Crop");
                } else {
                    return Ok(false);
                }
            }
            _ => {
                return Err(ProtocolError::new(
                    "invalid_request",
                    format!("unsupported gui_action target='{target}' action='{action}'"),
                ));
            }
        }
        Ok(true)
    }

    fn poll_debug_hooks(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let open_dialog = if self.active_liquify_dialog.is_some() {
            Some("liquify")
        } else if self.active_filter_dialog.is_some() {
            Some("filter")
        } else if self.active_image_size_dialog.is_some() {
            Some("image_size")
        } else if self.active_canvas_size_dialog.is_some() {
            Some("canvas_size")
        } else if self.new_doc_open {
            Some("new_document")
        } else if self.pref_open {
            Some("preferences")
        } else if self.color_picker_open {
            Some("color_picker")
        } else if self.shortcuts_open {
            Some("shortcuts")
        } else if self.crash_log_open {
            Some("crash_log")
        } else if self.about_open {
            Some("about")
        } else {
            None
        };
        let active_doc = state.active_document();
        let active_layer_name = active_doc.and_then(|d| {
            d.layers
                .iter()
                .find(|l| l.id == d.active_layer_id)
                .map(|l| l.name.as_str())
        });
        let has_selection = active_doc.is_some_and(|d| self.has_active_selection(d.id));
        let active_tool_str = format!("{:?}", state.active_tool);
        let channel_view = if self.is_channel_view_filtered() {
            self.channel_view_summary()
        } else {
            "RGB".to_owned()
        };
        let tree_ctx = UiTreeContext {
            rendered_revision: state.revision,
            active_tool: &active_tool_str,
            active_doc_title: active_doc.map(|d| d.title.as_str()),
            active_doc_size: active_doc.map(|d| (d.width, d.height)),
            doc_count: state.documents.len(),
            active_layer_name,
            has_selection,
            channel_view,
            canvas_only_mode: self.canvas_only_mode,
            open_dialog,
            viewport_rect: self.last_viewport_rect,
        };

        // Temporarily swap debug_bridge out so perform_gui_debug_action can borrow `&mut self`
        let mut bridge = std::mem::replace(
            &mut self.debug_bridge,
            GuiDebugBridge::new(None, self.host.paths.screenshot_dir.clone()),
        );
        bridge.poll(ctx, &tree_ctx, |req| {
            self.perform_gui_debug_action(ctx, state, s, req)
        });
        self.debug_bridge = bridge;
    }

    /// Synchronize authoritative pixel, vector, selection, and UI state mutated inside
    /// `PainterCore` (via CLI, MCP, or GUI dispatch) into the GUI's GPU texture caches.
    pub(super) fn sync_layer_buffers_from_core(&mut self, state: &AppState) -> bool {
        let mut changed = false;
        let current_gen = self.host.render_store.generation();
        if current_gen != self.synced_core_generation {
            self.synced_core_generation = current_gen;
            let snap = self.host.render_store.snapshot();
            for doc in &state.documents {
                let mut doc_touched = false;
                for layer in &doc.layers {
                    let lid = layer.id;
                    let Some(&rev) = snap.layer_revisions.get(&lid) else {
                        continue;
                    };
                    if self.synced_layer_revisions.get(&lid).copied() == Some(rev) {
                        continue;
                    }
                    self.synced_layer_revisions.insert(lid, rev);
                    if let Some((w, h, px_arc)) = snap.layer_pixels.get(&lid) {
                        self.layer_pixels.insert(lid, (*w, *h, (**px_arc).clone()));
                        self.layer_textures.remove(&lid);
                        self.bump_layer_thumb_rev(lid);
                        doc_touched = true;
                    }
                    if let Some(surf_arc) = snap.layer_surfaces.get(&lid) {
                        self.layer_surfaces.insert(lid, (**surf_arc).clone());
                    }
                    if let Some(vec_arc) = snap.vector_layers.get(&lid) {
                        let items = (**vec_arc).clone();
                        for vi in &items {
                            if vi.id >= self.next_vector_item_id {
                                self.next_vector_item_id = vi.id.saturating_add(1);
                            }
                        }
                        let has_text = items.iter().any(VectorShapeItem::is_text);
                        self.vector_layers.insert(lid, items.clone());
                        if has_text {
                            let rendered = render_vector_layer_rgba_with_text(
                                &items,
                                doc.width,
                                doc.height,
                                rasterize_vector_text_item,
                            );
                            self.layer_pixels
                                .insert(lid, (doc.width, doc.height, rendered));
                            self.layer_textures.remove(&lid);
                        }
                        self.bump_layer_thumb_rev(lid);
                        doc_touched = true;
                    } else if layer.kind != LayerNodeKind::Vector {
                        self.vector_layers.remove(&lid);
                    }
                }
                if let Some(&srev) = snap.selection_revisions.get(&doc.id)
                    && self.synced_selection_revisions.get(&doc.id).copied() != Some(srev)
                {
                    self.synced_selection_revisions.insert(doc.id, srev);
                    if let Some(mask_arc) = snap.selections_by_doc.get(&doc.id) {
                        self.selections_by_doc.insert(doc.id, (**mask_arc).clone());
                    } else {
                        self.selections_by_doc.remove(&doc.id);
                    }
                    changed = true;
                }
                if doc_touched {
                    self.note_doc_pixels_changed(doc.id);
                    changed = true;
                }
            }
        }
        changed
    }

    pub(super) fn sync_from_core_store(&mut self, ctx: &Context, state: &AppState) -> bool {
        let mut changed = self.sync_layer_buffers_from_core(state);

        if self.synced_ui_state.as_ref() != Some(&state.ui) {
            let prev = self.synced_ui_state.clone();
            let prev_dlg = prev.as_ref().and_then(|u| u.active_dialog.clone());
            self.synced_ui_state = Some(state.ui.clone());
            self.show_tool_rail = state.ui.show_tool_rail;
            self.show_toolbar = state.ui.show_toolbar;
            self.show_right_sidebar = state.ui.show_right_sidebar;
            self.show_statusbar = state.ui.show_statusbar;
            self.canvas_only_mode = state.ui.canvas_only_mode;
            if let Some(doc_id) = state.active_doc_id
                && let Some(prev_ui) = &prev
            {
                let view = self.views_by_doc.entry(doc_id).or_default();
                if (prev_ui.pan_x_px, prev_ui.pan_y_px) != (state.ui.pan_x_px, state.ui.pan_y_px) {
                    view.pan = Pos2::new(state.ui.pan_x_px as f32, state.ui.pan_y_px as f32);
                }
                if prev_ui.rotation_cdeg != state.ui.rotation_cdeg {
                    view.angle_deg = f64::from(state.ui.rotation_cdeg) / 100.0;
                }
                if prev_ui.mirror_view != state.ui.mirror_view {
                    view.mirrored_x = state.ui.mirror_view;
                }
            }
            if prev_dlg != state.ui.active_dialog {
                match state.ui.active_dialog.as_deref() {
                    None => {
                        self.pref_open = false;
                        self.about_open = false;
                        self.new_doc_open = false;
                        self.color_picker_open = false;
                        self.shortcuts_open = false;
                        self.crash_log_open = false;
                    }
                    Some("preferences") => self.open_preferences(state),
                    Some("new_document") => self.open_new_document(state),
                    Some("about") => self.about_open = true,
                    Some("shortcuts") => self.shortcuts_open = true,
                    Some("color_picker") => {
                        self.open_color_picker(ColorPickTarget::Foreground, state);
                    }
                    _ => {}
                }
            }
            changed = true;
        }
        if changed {
            ctx.request_repaint();
        }
        changed
    }

    fn render_frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if *self.host.quit_rx.borrow() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        let mut state = self.host.core.latest_snapshot();
        if !self.pending_open_paths.is_empty() {
            self.drain_pending_open_paths();
            state = self.host.core.latest_snapshot();
        }
        self.sync_from_core_store(&ctx, &state);
        self.prune_layer_resources(&state);

        // Auto-commit active Pen Tool draft whenever the user switches away from Pen or
        // switches document/closes the window so the drawn curve is never silently lost.
        if !self.pen_tool.draft_nodes.is_empty() {
            let still_pen_on_doc = state.active_tool == ToolId::Pen
                && self.pen_tool.mode == PenToolMode::DrawCurve
                && state
                    .active_document()
                    .is_some_and(|d| Some(d.id) == self.pen_tool.draft_doc_id)
                && !ctx.input(|i| i.viewport().close_requested());
            if !still_pen_on_doc {
                if self.pen_tool.draft_nodes.len() >= 2
                    && let Some(draft_doc) = state
                        .documents
                        .iter()
                        .find(|d| Some(d.id) == self.pen_tool.draft_doc_id)
                        .cloned()
                {
                    let s = Strings::for_locale(map_locale(state.preferences.locale));
                    let closed = self.pen_tool.draft_nodes.len() >= 3 && self.pen_tool.fill_enabled;
                    self.commit_pen_draft(&draft_doc, &state, closed, &s);
                    state = self.host.core.latest_snapshot();
                } else {
                    self.pen_tool.clear_draft();
                }
            }
        }

        // Auto-commit Move Tool's persistent floating selection whenever the user switches
        // tools, changes active document/layer, clears the selection, or requests window close.
        if let Some(sess) = self.move_tool.floating_selection.as_ref() {
            let still_valid = state.active_tool == ToolId::Move
                && state
                    .active_document()
                    .is_some_and(|d| d.id == sess.doc_id() && d.active_layer_id == sess.layer_id())
                && self.has_active_selection(sess.doc_id())
                && !ctx.input(|i| i.viewport().close_requested());
            if !still_valid {
                self.commit_move_floating_selection();
                state = self.host.core.latest_snapshot();
            }
        }

        if ctx.input(|i| i.viewport().close_requested()) && !self.confirmed_quit {
            if state.documents.iter().any(|d| d.dirty) {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                if self.pending_close_queue.is_empty()
                    && self.pending_save_then_close_doc_id.is_none()
                {
                    let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                    self.request_close_documents(&ctx, &state, ids, true);
                }
            } else {
                self.confirmed_quit = true;
                let _ = self.host.quit_tx.send(true);
            }
        }
        if !self.plugins.workspace_locked() {
            self.poll_io_dialogs_and_drops(ui, &state);
        }

        // Live preview applies draft immediately while Preferences is open and live_preview is ON
        let active_prefs = if self.pref_open && self.pref_live_preview {
            self.pref_draft.clone()
        } else {
            state.preferences.clone()
        };

        // 1. Unified GNOME / KDE / Windows anti-double-scale DPI + UI/Font Scale
        let ui_scale_pct = active_prefs.ui_scale_pct.unwrap_or(100);
        let font_scale_pct = active_prefs.font_scale_pct;
        let scale_state = self.dpi.sync(&ctx, ui_scale_pct, font_scale_pct);
        let desktop_label = format!("{:?}", scale_state.desktop);
        let effective_scale = scale_state.effective_pixels_per_point;
        let effective_font_scale = scale_state.effective_font_scale;

        // 2. Single-active embedded font (zero OS font scan)
        let font_family = self.fonts.sync(&ctx, map_font(active_prefs.font));

        // 3. Sharp 0-corner-radius Studio Theme (System / Dark / Light)
        self.theme.sync(
            &ctx,
            map_theme(active_prefs.theme),
            effective_font_scale,
            &font_family,
            map_aa(active_prefs.anti_aliasing),
        );

        let strings = Strings::for_locale(map_locale(active_prefs.locale));
        // Prevent Spacebar panning from activating any previously focused button in menubar/toolbar/rail
        let any_modal = self.plugins.open()
            || self.pref_open
            || self.about_open
            || self.shortcuts_open
            || self.crash_log_open
            || self.new_doc_open
            || self.color_picker_open
            || self.active_filter_dialog.is_some()
            || self.active_liquify_dialog.is_some()
            || self.active_canvas_size_dialog.is_some()
            || self.active_image_size_dialog.is_some()
            || self.active_selection_modify_dialog.is_some()
            || self.active_gradient_editor.is_some()
            || self.active_gradient_manager.is_some()
            || self.active_brush_style_dialog.is_some()
            || self.active_brush_manager_dialog.is_some();
        if !any_modal && !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_down(Key::Space)) {
            if let Some(fid) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(fid));
            }
            ctx.input_mut(|i| {
                let _ = i.consume_key(egui::Modifiers::NONE, Key::Space);
            });
        }
        self.handle_shortcuts(&ctx, &state, &strings);

        // 4. Render 7-Zone Patchy-style Seamless Layout
        ui.add_enabled_ui(!self.plugins.workspace_locked(), |ui| {
            let state = self.host.core.latest_snapshot();
            self.render_menubar(ui, &state, &strings);
            if !self.canvas_only_mode && self.show_toolbar {
                self.render_toolbar(ui, &state, &strings);
            }
            let state = self.host.core.latest_snapshot();
            if !self.canvas_only_mode && self.show_statusbar {
                self.render_status_bar(ui, &state, &strings, &desktop_label, effective_scale);
            }
            if !self.canvas_only_mode && self.show_tool_rail {
                self.render_tool_rail(ui, &state, &active_prefs, &strings);
            }
            if !self.canvas_only_mode && self.show_right_sidebar {
                self.render_right_sidebar(ui, &state, &active_prefs, &strings);
            }
            let state = self.host.core.latest_snapshot();
            self.render_central_area(ui, &state, &strings);
            // Canvas-studio plugins own the screen: hide the frozen workspace canvas underneath
            // their window instead of letting two canvas textures fight over the same area.
            if let Some(rect) = self.plugins.occlusion_rect() {
                ui.painter().rect_filled(
                    rect,
                    egui::CornerRadius::ZERO,
                    sharp_palette(ui.ctx()).bg_canvas,
                );
            }
        });

        let state = self.host.core.latest_snapshot();
        // 5. Modal Dialogs
        self.render_plugin_dialogs(&ctx, &state);
        self.render_active_filter_dialog(&ctx, &state, &strings);
        self.render_liquify_dialog(&ctx, &state, &strings);
        self.render_canvas_size_dialog(&ctx, &state, &strings);
        self.render_image_size_dialog(&ctx, &state, &strings);
        self.render_selection_modify_dialog(&ctx, &state, &strings);
        if let Some(mut dlg) = self.active_gradient_editor.take() {
            let out = show_gradient_editor_dialog(
                &ctx,
                &mut dlg,
                &mut self.gradient_tool.custom_presets,
                state.fg_color,
                state.bg_color,
                &strings,
            );
            if let Some(rgb) = out.open_color_picker {
                self.open_size_dialog_color_picker(SizeDialogColorTarget::GradientStop, rgb);
            }
            if out.presets_changed {
                save_gradient_presets(
                    &self.host.paths.config_dir,
                    &self.gradient_tool.custom_presets,
                );
            }
            if out.applied {
                self.gradient_tool.stops = dlg.stops;
                self.gradient_tool.selected_stop = dlg
                    .selected_stop
                    .min(self.gradient_tool.stops.len().saturating_sub(1));
                self.gradient_tool.reverse = dlg.reverse;
                self.gradient_tool.active_preset = if dlg.dirty_stops {
                    GradientPresetRef::Detached
                } else {
                    dlg.source_preset
                };
                if self.gradient_tool.live_draft.is_some() {
                    self.update_gradient_live_preview(&state);
                }
            } else if !out.cancelled {
                self.active_gradient_editor = Some(dlg);
            }
        }
        if let Some(mut mgr) = self.active_gradient_manager.take() {
            let builtins = builtin_gradient_entries(state.fg_color, state.bg_color, &strings);
            let out = show_gradient_manager_dialog(
                &ctx,
                &mut mgr,
                &builtins,
                &mut self.gradient_tool.custom_presets,
                &self.gradient_tool.stops,
                &strings,
            );
            if out.presets_changed {
                if let GradientPresetRef::Custom(idx) = self.gradient_tool.active_preset
                    && idx >= self.gradient_tool.custom_presets.len()
                {
                    self.gradient_tool.active_preset = GradientPresetRef::Detached;
                }
                save_gradient_presets(
                    &self.host.paths.config_dir,
                    &self.gradient_tool.custom_presets,
                );
            }
            if let Some(picked) = out.use_preset {
                match picked {
                    GradientPresetRef::BuiltIn(idx) => {
                        self.gradient_tool.apply_builtin_preset(
                            idx,
                            state.fg_color,
                            state.bg_color,
                            &strings,
                        );
                    }
                    GradientPresetRef::Custom(idx) => {
                        self.gradient_tool.apply_custom_preset(idx);
                    }
                    GradientPresetRef::Detached => {}
                }
                if self.gradient_tool.live_draft.is_some() {
                    self.update_gradient_live_preview(&state);
                }
            }
            if let Some(custom_idx) = out.edit_custom {
                let def_name = self
                    .gradient_tool
                    .custom_presets
                    .get(custom_idx)
                    .map(|p| p.name.clone())
                    .unwrap_or_default();
                self.active_gradient_editor = Some(GradientEditorDialogState::open(
                    self.gradient_tool.stops.clone(),
                    self.gradient_tool.selected_stop,
                    GradientPresetRef::Custom(custom_idx),
                    self.gradient_tool.reverse,
                    def_name,
                ));
            } else if !out.closed {
                self.active_gradient_manager = Some(mgr);
            }
        }
        if let Some(mut dlg) = self.active_brush_style_dialog.take() {
            let colors_changed =
                self.brush_preview_colors != Some((state.fg_color, state.bg_color));
            if dlg.preview_dirty || self.brush_preview_tex.is_none() || colors_changed {
                let img =
                    render_brush_preview_image(&dlg.spec, state.fg_color, state.bg_color, 480, 62);
                self.brush_preview_tex =
                    Some(ctx.load_texture("brush_style_preview", img, TextureOptions::LINEAR));
                self.brush_preview_colors = Some((state.fg_color, state.bg_color));
                dlg.preview_dirty = false;
            }
            if dlg.ribbon_tex_dirty {
                self.brush_ribbon_preview_tex = dlg.spec.art_ribbon_image.as_ref().map(|r| {
                    let img = ColorImage::from_rgba_unmultiplied(
                        [r.width as usize, r.height as usize],
                        &r.rgba,
                    );
                    (
                        ctx.load_texture("brush_ribbon_guide_tex", img, TextureOptions::LINEAR),
                        [r.width, r.height],
                    )
                });
                dlg.ribbon_tex_dirty = false;
            }
            let grad_builtins = builtin_gradient_entries(state.fg_color, state.bg_color, &strings);
            let ribbon_tex_info = self
                .brush_ribbon_preview_tex
                .as_ref()
                .map(|(t, dims)| (t.id(), *dims));
            let out = show_brush_style_dialog(
                &ctx,
                &mut dlg,
                &mut self.custom_brush_presets,
                &grad_builtins,
                &self.gradient_tool.custom_presets,
                self.brush_preview_tex.as_ref().map(|t| t.id()),
                ribbon_tex_info,
                &strings,
            );
            if out.capture_tip_from_layer
                && let Some(doc) = state.active_document()
                && let Some((w, h, buf)) = self.layer_pixels.get(&doc.active_layer_id)
            {
                let sel = self.selections_by_doc.get(&doc.id);
                if let Some(mask) = CustomBrushTipMask::from_rgba_surface(buf, *w, *h, sel, 128) {
                    dlg.spec.custom_tip = Some(custom_tip_to_ui(&mask));
                    dlg.dirty = true;
                    dlg.preview_dirty = true;
                    self.status_notice = Some(format!(
                        "Captured {}x{} custom brush tip from active layer",
                        mask.width, mask.height
                    ));
                } else {
                    self.status_notice =
                        Some("Active layer/selection is empty — cannot capture tip".to_owned());
                }
            }
            if out.import_tip_from_file {
                let filters = vec![FileFilterSpec::new(
                    "Image Files",
                    &["png", "jpg", "jpeg", "webp", "bmp", "tga"],
                )];
                self.import_brush_tip_dialog.open_files(
                    &ctx,
                    "Import Brush Tip Image",
                    None,
                    filters,
                );
            }
            if out.capture_ribbon_from_layer
                && let Some(doc) = state.active_document()
                && let Some((w, h, buf)) = self.layer_pixels.get(&doc.active_layer_id)
            {
                let sel = self.selections_by_doc.get(&doc.id);
                if let Some(ribbon) = ArtRibbonImage::from_rgba_surface(buf, *w, *h, sel, 256) {
                    dlg.spec.art_ribbon_image = Some(art_ribbon_to_ui(&ribbon));
                    dlg.spec.art_ribbon_enabled = true;
                    dlg.dirty = true;
                    dlg.preview_dirty = true;
                    dlg.ribbon_tex_dirty = true;
                    self.status_notice = Some(format!(
                        "Captured {}x{} 3-Slice Art Ribbon from active layer",
                        ribbon.width, ribbon.height
                    ));
                } else {
                    self.status_notice =
                        Some("Active layer/selection is empty — cannot capture ribbon".to_owned());
                }
            }
            if out.import_ribbon_from_file {
                let filters = vec![FileFilterSpec::new(
                    "Image Files",
                    &["png", "jpg", "jpeg", "webp", "bmp", "tga"],
                )];
                self.import_art_ribbon_dialog.open_files(
                    &ctx,
                    "Import 3-Slice Art Ribbon Image",
                    None,
                    filters,
                );
            }
            if out.presets_changed {
                save_brush_presets(&self.host.paths.config_dir, &self.custom_brush_presets);
            }
            if out.applied {
                self.brush_style = style_config_from_ui_spec(&dlg.spec);
                save_active_brush_style(&self.host.paths.config_dir, &self.brush_style);
                self.active_brush_custom_tip = custom_tip_from_ui(&dlg.spec.custom_tip);
                self.active_art_ribbon = art_ribbon_from_ui(&dlg.spec.art_ribbon_image);
                self.active_brush_preset = if dlg.dirty {
                    BrushPresetRef::Detached
                } else {
                    dlg.source_preset
                };
                let pid = match self.active_brush_preset {
                    BrushPresetRef::BuiltIn(i) => BUILTIN_BRUSH_PRESETS
                        .get(i)
                        .map(|p| p.id.to_owned())
                        .unwrap_or_else(|| "custom".to_owned()),
                    BrushPresetRef::Custom(i) => format!("custom_{i}"),
                    BrushPresetRef::Detached => "custom".to_owned(),
                };
                self.dispatch(apply_ui_brush_spec_command(pid, &dlg.spec));
            } else if !out.cancelled {
                self.active_brush_style_dialog = Some(dlg);
            }
        }
        if let Some(mut mgr) = self.active_brush_manager_dialog.take() {
            let builtins = builtin_brush_entries();
            let colors_changed =
                self.brush_preview_colors != Some((state.fg_color, state.bg_color));
            if mgr.preview_dirty || self.brush_preview_tex.is_none() || colors_changed {
                let preview_spec = match mgr.selected {
                    BrushPresetRef::BuiltIn(i) => {
                        builtins.get(i).map(|b| b.spec.clone()).unwrap_or_default()
                    }
                    BrushPresetRef::Custom(i) => self
                        .custom_brush_presets
                        .get(i)
                        .map(|c| c.spec.clone())
                        .unwrap_or_default(),
                    BrushPresetRef::Detached => current_ui_brush_spec(
                        &state,
                        &self.brush_style,
                        &self.active_brush_custom_tip,
                        &self.active_art_ribbon,
                    ),
                };
                let img = render_brush_preview_image(
                    &preview_spec,
                    state.fg_color,
                    state.bg_color,
                    220,
                    52,
                );
                self.brush_preview_tex =
                    Some(ctx.load_texture("brush_mgr_preview", img, TextureOptions::LINEAR));
                self.brush_preview_colors = Some((state.fg_color, state.bg_color));
                mgr.preview_dirty = false;
            }
            let cur_spec = current_ui_brush_spec(
                &state,
                &self.brush_style,
                &self.active_brush_custom_tip,
                &self.active_art_ribbon,
            );
            let out = show_brush_manager_dialog(
                &ctx,
                &mut mgr,
                &builtins,
                &mut self.custom_brush_presets,
                &cur_spec,
                self.brush_preview_tex.as_ref().map(|t| t.id()),
                &strings,
            );
            if out.presets_changed {
                if let BrushPresetRef::Custom(idx) = self.active_brush_preset
                    && idx >= self.custom_brush_presets.len()
                {
                    self.active_brush_preset = BrushPresetRef::Detached;
                }
                save_brush_presets(&self.host.paths.config_dir, &self.custom_brush_presets);
            }
            if let Some(picked) = out.use_preset {
                match picked {
                    BrushPresetRef::BuiltIn(idx) => {
                        if let Some(bp) = BUILTIN_BRUSH_PRESETS.get(idx) {
                            self.active_brush_preset = BrushPresetRef::BuiltIn(idx);
                            self.brush_style = bp.style_config();
                            self.active_brush_custom_tip = None;
                            self.active_art_ribbon = None;
                            self.apply_builtin_preset(bp.id);
                        }
                    }
                    BrushPresetRef::Custom(idx) => {
                        if let Some(cp) = self.custom_brush_presets.get(idx).cloned() {
                            self.active_brush_preset = BrushPresetRef::Custom(idx);
                            self.brush_style = style_config_from_ui_spec(&cp.spec);
                            self.active_brush_custom_tip = custom_tip_from_ui(&cp.spec.custom_tip);
                            self.active_art_ribbon = art_ribbon_from_ui(&cp.spec.art_ribbon_image);
                            self.dispatch(apply_ui_brush_spec_command(
                                format!("custom_{idx}"),
                                &cp.spec,
                            ));
                        }
                    }
                    BrushPresetRef::Detached => {}
                }
            }
            if let Some(custom_idx) = out.edit_custom {
                if let Some(cp) = self.custom_brush_presets.get(custom_idx).cloned() {
                    self.active_brush_style_dialog = Some(BrushStyleDialogState::open(
                        cp.spec,
                        BrushPresetRef::Custom(custom_idx),
                        cp.name,
                    ));
                }
            } else if !out.closed {
                self.active_brush_manager_dialog = Some(mgr);
            }
        }
        if let Some(mut dlg) = self.active_grid_snap_dialog.take() {
            let out = show_grid_snap_dialog(&ctx, &mut dlg, &strings);
            if out.applied {
                self.dispatch(AppCommand::UpdateGridConfig {
                    config: proto_grid_from_ui(dlg.grid),
                });
                self.dispatch(AppCommand::UpdateSnapConfig {
                    config: proto_snap_from_ui(dlg.snap),
                });
            } else if !out.cancelled {
                self.active_grid_snap_dialog = Some(dlg);
            }
        }
        if let Some(mut dlg) = self.active_new_guide_dialog.take() {
            let (dw, dh) = state
                .active_document()
                .map(|d| (d.width, d.height))
                .unwrap_or((1920, 1080));
            let out = show_new_guide_dialog(&ctx, &mut dlg, dw, dh, &strings);
            if let Some((orient, val, is_pct)) = out.add_single {
                let (proto_o, axis) = match orient {
                    UiGuideOrientation::Vertical => (GuideOrientation::Vertical, dw as f32),
                    UiGuideOrientation::Horizontal => (GuideOrientation::Horizontal, dh as f32),
                };
                let pos_px = if is_pct { val * 0.01 * axis } else { val };
                self.dispatch(AppCommand::AddGuide {
                    orientation: proto_o,
                    pos_px,
                });
            } else if let Some((cols, rows, margin_px, gutter_px, clear_existing)) =
                out.apply_layout
            {
                self.dispatch(AppCommand::ApplyGuideLayout {
                    cols,
                    rows,
                    margin_px,
                    gutter_px,
                    clear_existing,
                });
            } else if !out.cancelled {
                self.active_new_guide_dialog = Some(dlg);
            }
        }
        if let Some((mut dlg, mut tile, mut tex_opt)) = self.active_define_pattern_dialog.take() {
            if tex_opt.is_none() {
                let img = ColorImage::from_rgba_unmultiplied(
                    [tile.width as usize, tile.height as usize],
                    &tile.rgba,
                );
                tex_opt =
                    Some(ctx.load_texture("define_pattern_preview", img, TextureOptions::LINEAR));
            }
            let out = show_define_pattern_dialog(
                &ctx,
                &mut dlg,
                tex_opt.as_ref().map(|t| t.id()),
                &strings,
            );
            if let Some(name) = out.confirmed_name {
                tile.name = name.clone();
                self.patterns.push(tile);
                save_user_patterns(&self.host.paths.config_dir, &self.patterns);
                self.status_notice = Some(format!("Defined pattern \"{name}\""));
            } else if !out.cancelled {
                self.active_define_pattern_dialog = Some((dlg, tile, tex_opt));
            }
        }
        if let Some(mut dlg) = self.active_edit_fill_dialog.take() {
            // Ensure thumbnail textures exist for all patterns
            for pat in &self.patterns {
                if !self.pattern_preview_textures.contains_key(&pat.id) {
                    let img = ColorImage::from_rgba_unmultiplied(
                        [pat.width as usize, pat.height as usize],
                        &pat.rgba,
                    );
                    let tex = ctx.load_texture(
                        format!("pat_thumb_{}", pat.id),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.pattern_preview_textures.insert(pat.id.clone(), tex);
                }
            }
            let ui_patterns: Vec<UiPatternEntry> = self
                .patterns
                .iter()
                .map(|p| UiPatternEntry {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    width: p.width,
                    height: p.height,
                    builtin: p.builtin,
                    preview_tex: self.pattern_preview_textures.get(&p.id).map(|t| t.id()),
                })
                .collect();
            let has_sel = state
                .active_document()
                .is_some_and(|d| self.has_active_selection(d.id));
            let out = show_edit_fill_dialog(&ctx, &mut dlg, &ui_patterns, has_sel, &strings);
            if let Some(del_id) = out.delete_pattern_id {
                self.patterns.retain(|p| p.builtin || p.id != del_id);
                self.pattern_preview_textures.remove(&del_id);
                save_user_patterns(&self.host.paths.config_dir, &self.patterns);
            }
            if out.applied {
                self.apply_edit_fill_from_dialog(&state, &dlg, &strings);
            } else if !out.cancelled {
                self.active_edit_fill_dialog = Some(dlg);
            }
        }
        if let Some((mut dlg, mut sess)) = self.active_stroke_selection_dialog.take() {
            for pat in &self.patterns {
                if !self.pattern_preview_textures.contains_key(&pat.id) {
                    let img = ColorImage::from_rgba_unmultiplied(
                        [pat.width as usize, pat.height as usize],
                        &pat.rgba,
                    );
                    let tex = ctx.load_texture(
                        format!("pat_thumb_{}", pat.id),
                        img,
                        TextureOptions::LINEAR,
                    );
                    self.pattern_preview_textures.insert(pat.id.clone(), tex);
                }
            }
            let ui_patterns: Vec<UiPatternEntry> = self
                .patterns
                .iter()
                .map(|p| UiPatternEntry {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    width: p.width,
                    height: p.height,
                    builtin: p.builtin,
                    preview_tex: self.pattern_preview_textures.get(&p.id).map(|t| t.id()),
                })
                .collect();
            let blend_labels: Vec<&str> = BlendMode::ALL.iter().map(|m| m.label()).collect();
            let out = show_stroke_selection_dialog(&ctx, &mut dlg, &ui_patterns, &blend_labels);
            let doc_id = sess.doc_id();
            let lid = sess.layer_id();
            if out.apply {
                if !dlg.preview {
                    dlg.preview = true;
                    self.refresh_stroke_selection_preview(&state, &dlg, &mut sess);
                }
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && let Some(tx) = sess.commit("Stroke Selection", buf)
                {
                    self.push_history(tx);
                    self.dispatch(AppCommand::MarkDirty { id: doc_id });
                    self.status_notice = Some("Stroke Selection applied".to_owned());
                }
            } else if out.cancel {
                let dirty = if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
                    sess.restore(buf)
                } else {
                    None
                };
                if let Some(d) = dirty {
                    self.update_layer_texture_partial(lid, d);
                }
            } else {
                if out.reset {
                    dlg.reset(state.fg_color, state.bg_color);
                    self.refresh_stroke_selection_preview(&state, &dlg, &mut sess);
                } else if out.changed {
                    self.refresh_stroke_selection_preview(&state, &dlg, &mut sess);
                }
                self.active_stroke_selection_dialog = Some((dlg, sess));
            }
        }
        if self.color_range_dialog.open {
            let labels = ColorRangeLabels {
                title: strings.color_range_title,
                fuzziness: strings.color_range_fuzziness,
                localized: strings.color_range_localized,
                range: strings.color_range_range,
                invert: strings.color_range_invert,
                sample_hint: strings.color_range_sample_hint,
                preview: "Preview",
                reset: strings.dialog_reset,
                cancel: strings.dialog_cancel,
                apply: strings.apply_action,
            };
            let out = show_color_range_dialog(&ctx, &mut self.color_range_dialog, &labels);
            if out.apply {
                if !self.color_range_dialog.preview {
                    self.color_range_dialog.preview = true;
                    self.refresh_color_range_preview(&state);
                }
                if let Some((did, before_mask)) = self.color_range_before.take()
                    && let Some(doc) = state.documents.iter().find(|d| d.id == did)
                {
                    let before = (!before_mask.is_empty()).then(|| before_mask.raw_mask().to_vec());
                    let after = self
                        .selections_by_doc
                        .get(&did)
                        .filter(|m| !m.is_empty())
                        .map(|m| m.raw_mask().to_vec());
                    if before != after {
                        self.push_selection_undo(
                            did,
                            "Color Range",
                            doc.width,
                            doc.height,
                            before,
                            after,
                        );
                    }
                    self.status_notice = Some("Color Range applied".to_owned());
                }
            } else if out.cancel {
                if let Some((did, before_mask)) = self.color_range_before.take() {
                    self.selections_by_doc.insert(did, before_mask);
                }
            } else if out.reset || out.changed {
                self.refresh_color_range_preview(&state);
            }
        }
        self.render_new_document_dialog(&ctx, &strings);
        self.render_color_picker_dialog(&ctx, &strings);
        self.render_preferences_dialog(&ctx, &strings);
        self.render_layer_style_dialog(&ctx, &state, &strings);
        self.render_transform_each_dialog(&ctx, &state, &strings);
        self.render_blend_options_dialog(&ctx, &state);
        self.render_shortcuts_dialog(&ctx, &state, &strings);
        self.render_crash_log_dialog(&ctx, &strings);
        self.render_about_dialog(&ctx, &strings);
        self.render_tab_context_menu(&ctx, &state, &strings);
        self.render_unsaved_close_dialog(&ctx, &state, &strings);

        // 6. Poll photon-framework automation & debug hooks (screenshot, ui_tree, window, gui_action)
        let latest = self.host.core.latest_snapshot();
        self.poll_debug_hooks(&ctx, &latest, &strings);

        self.host.milestones.mark_gui_frame_ready();
    }
}

impl Drop for PainterGuiApp {
    fn drop(&mut self) {
        self.host.debug_router.mark_shutting_down();
    }
}

impl eframe::App for PainterGuiApp {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            self.render_frame(ui);
        }));
        if res.is_err() {
            let summary =
                crash::last_crash_summary().unwrap_or_else(|| "Unexpected UI panic".to_owned());
            self.recover_from_ui_panic(summary);
            ui.ctx().request_repaint();
        }
    }
}

fn map_theme(t: ThemePref) -> ThemeMode {
    match t {
        ThemePref::System => ThemeMode::System,
        ThemePref::Dark => ThemeMode::Dark,
        ThemePref::Light => ThemeMode::Light,
    }
}

fn map_font(f: FontPreset) -> EmbeddedFont {
    match f {
        FontPreset::NotoSans => EmbeddedFont::NotoSans,
        FontPreset::Roboto => EmbeddedFont::Roboto,
        FontPreset::RobotoCondensed => EmbeddedFont::RobotoCondensed,
        FontPreset::NotoSerif => EmbeddedFont::NotoSerif,
        FontPreset::NotoSerifDisplay => EmbeddedFont::NotoSerifDisplay,
        FontPreset::LiberationSerif => EmbeddedFont::LiberationSerif,
        FontPreset::NotoSansMono => EmbeddedFont::NotoSansMono,
    }
}

fn map_locale(l: Locale) -> UiLocale {
    match l {
        Locale::En => UiLocale::En,
        Locale::Vi => UiLocale::Vi,
    }
}

fn map_aa(a: AntiAliasingPref) -> AntiAliasingMode {
    match a {
        AntiAliasingPref::Off => AntiAliasingMode::Off,
        AntiAliasingPref::Smooth => AntiAliasingMode::Smooth,
        AntiAliasingPref::HighQuality => AntiAliasingMode::HighQuality,
    }
}

const fn proto_to_ui_tool(tool: ToolId) -> UiToolId {
    match tool {
        ToolId::Move => UiToolId::Move,
        ToolId::MarqueeRect => UiToolId::MarqueeRect,
        ToolId::Lasso => UiToolId::Lasso,
        ToolId::MagicWand => UiToolId::MagicWand,
        ToolId::Crop => UiToolId::Crop,
        ToolId::Eyedropper => UiToolId::Eyedropper,
        ToolId::Brush => UiToolId::Brush,
        ToolId::Eraser => UiToolId::Eraser,
        ToolId::Fill => UiToolId::Fill,
        ToolId::Gradient => UiToolId::Gradient,
        ToolId::Clone => UiToolId::Clone,
        ToolId::Blur => UiToolId::Blur,
        ToolId::Dodge => UiToolId::Dodge,
        ToolId::SelectShape => UiToolId::SelectShape,
        ToolId::Pen => UiToolId::Pen,
        ToolId::Text => UiToolId::Text,
        ToolId::Shape => UiToolId::Shape,
        ToolId::Hand => UiToolId::Hand,
        ToolId::RotateView => UiToolId::RotateView,
        ToolId::Zoom => UiToolId::Zoom,
    }
}

const fn ui_to_proto_tool(tool: UiToolId) -> ToolId {
    match tool {
        UiToolId::Move => ToolId::Move,
        UiToolId::MarqueeRect => ToolId::MarqueeRect,
        UiToolId::Lasso => ToolId::Lasso,
        UiToolId::MagicWand => ToolId::MagicWand,
        UiToolId::Crop => ToolId::Crop,
        UiToolId::Eyedropper => ToolId::Eyedropper,
        UiToolId::Brush => ToolId::Brush,
        UiToolId::Eraser => ToolId::Eraser,
        UiToolId::Fill => ToolId::Fill,
        UiToolId::Gradient => ToolId::Gradient,
        UiToolId::Clone => ToolId::Clone,
        UiToolId::Blur => ToolId::Blur,
        UiToolId::Dodge => ToolId::Dodge,
        UiToolId::SelectShape => ToolId::SelectShape,
        UiToolId::Pen => ToolId::Pen,
        UiToolId::Text => ToolId::Text,
        UiToolId::Shape => ToolId::Shape,
        UiToolId::Hand => ToolId::Hand,
        UiToolId::RotateView => ToolId::RotateView,
        UiToolId::Zoom => ToolId::Zoom,
    }
}

fn map_tool_icon(tool: ToolId) -> PainterIcon {
    ui_tool_icon(proto_to_ui_tool(tool))
}

/// Ask the GL driver for its maximum 2D texture side, mirroring what `egui_glow` asserts on.
fn query_max_texture_side(gl: &std::sync::Arc<eframe::glow::Context>) -> Option<u32> {
    use eframe::glow::HasContext;
    let side = unsafe { gl.get_parameter_i32(eframe::glow::MAX_TEXTURE_SIZE) };
    (side > 0).then_some(side as u32)
}

/// Centered notice drawn on canvas when a document exceeds the GPU texture limit.
fn paint_oversized_document_notice(
    painter: &egui::Painter,
    rect: Rect,
    doc_w: u32,
    doc_h: u32,
    limit: u32,
) {
    if rect.width() < 40.0 || rect.height() < 20.0 {
        return;
    }
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        format!("{doc_w} × {doc_h} px exceeds the {limit} px GPU limit"),
        egui::FontId::proportional(12.0),
        Color32::from_rgb(235, 235, 235),
    );
}

fn load_recent_files(config_dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read(config_dir.join("recent_files.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    let mut seen = std::collections::HashSet::new();
    paths.retain(|path| path.is_absolute() && seen.insert(path.clone()));
    paths.truncate(10);
    paths
}

fn load_new_doc_persistence(config_dir: &std::path::Path) -> NewDocumentPersistence {
    let path = config_dir.join("new_document.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_new_doc_persistence(config_dir: &std::path::Path, data: &NewDocumentPersistence) {
    let _ = std::fs::create_dir_all(config_dir);
    let path = config_dir.join("new_document.json");
    if let Ok(json) = serde_json::to_string_pretty(data) {
        let _ = std::fs::write(path, json);
    }
}

fn load_gradient_presets(config_dir: &std::path::Path) -> Vec<UserGradientPreset> {
    let path = config_dir.join("gradient_presets.json");
    std::fs::read_to_string(&path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_gradient_presets(config_dir: &std::path::Path, presets: &[UserGradientPreset]) {
    let _ = std::fs::create_dir_all(config_dir);
    let path = config_dir.join("gradient_presets.json");
    if let Ok(json) = serde_json::to_string_pretty(presets) {
        let _ = std::fs::write(path, json);
    }
}

fn map_doc_unit(u: DocUnit) -> MeasurementUnit {
    match u {
        DocUnit::Pixels => MeasurementUnit::Pixels,
        DocUnit::Millimeters => MeasurementUnit::Millimeters,
        DocUnit::Centimeters => MeasurementUnit::Centimeters,
        DocUnit::Inches => MeasurementUnit::Inches,
    }
}

fn map_color_model(m: DocColorModel) -> ColorModel {
    match m {
        DocColorModel::Rgba => ColorModel::Rgba,
        DocColorModel::GrayscaleA => ColorModel::GrayscaleA,
        DocColorModel::CmykProof => ColorModel::CmykProof,
    }
}

fn map_bit_depth(b: DocBitDepth) -> BitDepth {
    match b {
        DocBitDepth::UInt8 => BitDepth::UInt8,
        DocBitDepth::UInt16 => BitDepth::UInt16,
        DocBitDepth::Float16 => BitDepth::Float16,
        DocBitDepth::Float32 => BitDepth::Float32,
    }
}

fn map_color_profile(p: DocColorProfile) -> ColorProfile {
    match p {
        DocColorProfile::Srgb => ColorProfile::Srgb,
        DocColorProfile::SrgbLinear => ColorProfile::SrgbLinear,
        DocColorProfile::DisplayP3 => ColorProfile::DisplayP3,
        DocColorProfile::Rec2020 => ColorProfile::Rec2020,
    }
}

fn map_bg_mode(m: DocBgMode) -> BackgroundMode {
    match m {
        DocBgMode::AsFirstLayer => BackgroundMode::AsFirstLayer,
        DocBgMode::AsCanvasColor => BackgroundMode::AsCanvasColor,
    }
}

/// Layer kinds whose content the effect compositor can rasterize into a merged layer.
fn is_merge_raster_kind(kind: LayerNodeKind) -> bool {
    matches!(
        kind,
        LayerNodeKind::Paint
            | LayerNodeKind::Vector
            | LayerNodeKind::Group
            | LayerNodeKind::Fill
            | LayerNodeKind::Clone
    )
}

fn is_layer_effectively_visible(layers: &[LayerItem], layer: &LayerItem) -> bool {
    if !layer.visible {
        return false;
    }
    let mut cur_parent = layer.parent_id;
    let mut guard = 0;
    while let Some(pid) = cur_parent {
        if guard > 16 {
            break;
        }
        guard += 1;
        if let Some(p) = layers.iter().find(|l| l.id == pid) {
            if !p.visible {
                return false;
            }
            cur_parent = p.parent_id;
        } else {
            break;
        }
    }
    true
}

fn compute_visible_layer_tree(layers: &[LayerItem]) -> Vec<(usize, usize)> {
    let mut out = Vec::with_capacity(layers.len());
    for (idx, layer) in layers.iter().enumerate() {
        let mut depth = 0usize;
        let mut hidden_by_collapsed = false;
        let mut cur_parent = layer.parent_id;
        while let Some(pid) = cur_parent {
            if depth >= 8 {
                break;
            }
            if let Some(p) = layers.iter().find(|l| l.id == pid) {
                if p.kind.is_group() && !p.expanded {
                    hidden_by_collapsed = true;
                    break;
                }
                depth += 1;
                cur_parent = p.parent_id;
            } else {
                break;
            }
        }
        if !hidden_by_collapsed {
            out.push((idx, depth));
        }
    }
    out
}

fn ui_grid_from_proto(cfg: GridConfig) -> UiGridConfig {
    UiGridConfig {
        spacing_px: cfg.spacing_px,
        subdivisions: cfg.subdivisions,
        style: match cfg.style {
            GridStyle::Lines => UiGridStyle::Lines,
            GridStyle::Dashed => UiGridStyle::Dashed,
            GridStyle::Dots => UiGridStyle::Dots,
        },
        color_rgba: cfg.color_rgba,
        sub_color_rgba: cfg.sub_color_rgba,
    }
}

fn proto_grid_from_ui(cfg: UiGridConfig) -> GridConfig {
    GridConfig {
        spacing_px: cfg.spacing_px,
        subdivisions: cfg.subdivisions,
        style: match cfg.style {
            UiGridStyle::Lines => GridStyle::Lines,
            UiGridStyle::Dashed => GridStyle::Dashed,
            UiGridStyle::Dots => GridStyle::Dots,
        },
        color_rgba: cfg.color_rgba,
        sub_color_rgba: cfg.sub_color_rgba,
    }
}

fn ui_snap_from_proto(cfg: SnapConfig) -> UiSnapConfig {
    UiSnapConfig {
        enabled: cfg.enabled,
        snap_to_grid: cfg.snap_to_grid,
        snap_to_guides: cfg.snap_to_guides,
        snap_to_document_bounds: cfg.snap_to_document_bounds,
        snap_to_layers: cfg.snap_to_layers,
        show_smart_guides: cfg.show_smart_guides,
        threshold_px: cfg.threshold_px,
    }
}

fn proto_snap_from_ui(cfg: UiSnapConfig) -> SnapConfig {
    SnapConfig {
        enabled: cfg.enabled,
        snap_to_grid: cfg.snap_to_grid,
        snap_to_guides: cfg.snap_to_guides,
        snap_to_document_bounds: cfg.snap_to_document_bounds,
        snap_to_layers: cfg.snap_to_layers,
        show_smart_guides: cfg.show_smart_guides,
        threshold_px: cfg.threshold_px,
    }
}

fn ui_guide_from_proto(g: GuideLine) -> UiGuideLine {
    UiGuideLine {
        id: g.id,
        orientation: match g.orientation {
            GuideOrientation::Horizontal => UiGuideOrientation::Horizontal,
            GuideOrientation::Vertical => UiGuideOrientation::Vertical,
        },
        pos_px: g.pos_px(),
    }
}

fn ui_smart_guide_from_core(s: &SmartGuideSegment) -> UiSmartGuideSegment {
    UiSmartGuideSegment {
        x0: s.x0,
        y0: s.y0,
        x1: s.x1,
        y1: s.y1,
        kind: match s.kind {
            SmartGuideKind::AlignmentEdge => UiSmartGuideKind::AlignmentEdge,
            SmartGuideKind::AlignmentCenter => UiSmartGuideKind::AlignmentCenter,
            SmartGuideKind::DistanceSpan => UiSmartGuideKind::DistanceSpan,
        },
        label: s.label.clone(),
    }
}

fn load_user_patterns(config_dir: &Path) -> Vec<PatternTile> {
    let index_path = config_dir.join("patterns.json");
    let Ok(json) = std::fs::read_to_string(&index_path) else {
        return Vec::new();
    };
    let Ok(serde_json::Value::Array(items)) = serde_json::from_str::<serde_json::Value>(&json)
    else {
        return Vec::new();
    };
    let pat_dir = config_dir.join("patterns");
    let mut out = Vec::new();
    for item in items {
        let Some(id) = item.get("id").and_then(|v| v.as_str()) else {
            continue;
        };
        let name = item
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("Pattern");
        let png_path = pat_dir.join(format!("{id}.png"));
        if let Ok(dyn_img) = image::open(&png_path) {
            let rgba = dyn_img.to_rgba8();
            let (w, h) = rgba.dimensions();
            out.push(PatternTile {
                id: id.to_owned(),
                name: name.to_owned(),
                width: w,
                height: h,
                rgba: rgba.into_raw(),
                builtin: false,
            });
        }
    }
    out
}

fn save_user_patterns(config_dir: &Path, patterns: &[PatternTile]) {
    let pat_dir = config_dir.join("patterns");
    let _ = std::fs::create_dir_all(&pat_dir);
    let mut metas = Vec::new();
    for p in patterns.iter().filter(|p| !p.builtin) {
        if let Some(img) = image::RgbaImage::from_raw(p.width, p.height, p.rgba.clone()) {
            let png_path = pat_dir.join(format!("{}.png", p.id));
            if img.save(&png_path).is_ok() {
                metas.push(serde_json::json!({
                    "id": p.id,
                    "name": p.name,
                    "width": p.width,
                    "height": p.height,
                }));
            }
        }
    }
    let index_path = config_dir.join("patterns.json");
    if let Ok(json) = serde_json::to_string_pretty(&metas) {
        let _ = std::fs::write(index_path, json);
    }
}

use painter_core::engine::composite_layers_below_with_source;

/// Premultiplied-safe 2x2 box-filter downscale for anti-shimmer display proxy textures.
fn downsample_rgba_box2x(src: &[u8], w: u32, h: u32) -> (Vec<u8>, u32, u32) {
    let nw = (w / 2).max(1);
    let nh = (h / 2).max(1);
    let mut out = vec![0u8; (nw as usize) * (nh as usize) * 4];
    let stride = w as usize;
    for y in 0..nh as usize {
        let sy0 = (y * 2).min(h as usize - 1);
        let sy1 = (y * 2 + 1).min(h as usize - 1);
        for x in 0..nw as usize {
            let sx0 = (x * 2).min(w as usize - 1);
            let sx1 = (x * 2 + 1).min(w as usize - 1);
            let idxs = [
                (sy0 * stride + sx0) * 4,
                (sy0 * stride + sx1) * 4,
                (sy1 * stride + sx0) * 4,
                (sy1 * stride + sx1) * 4,
            ];
            let mut sum_a: u32 = 0;
            let mut sum_r: u32 = 0;
            let mut sum_g: u32 = 0;
            let mut sum_b: u32 = 0;
            for &i in &idxs {
                let a = u32::from(src[i + 3]);
                sum_a += a;
                sum_r += u32::from(src[i]) * a;
                sum_g += u32::from(src[i + 1]) * a;
                sum_b += u32::from(src[i + 2]) * a;
            }
            let dst = (y * nw as usize + x) * 4;
            if let Some(denom) = std::num::NonZeroU32::new(sum_a) {
                let half = denom.get() / 2;
                out[dst] = ((sum_r + half) / denom).min(255) as u8;
                out[dst + 1] = ((sum_g + half) / denom).min(255) as u8;
                out[dst + 2] = ((sum_b + half) / denom).min(255) as u8;
                out[dst + 3] = ((denom.get() + 2) / 4).min(255) as u8;
            } else {
                out[dst..dst + 4].copy_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    (out, nw, nh)
}
