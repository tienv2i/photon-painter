#[path = "plugin_bridge.rs"]
mod plugin_bridge;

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
    AutoContrastFilter, AutoLevelsFilter, BUILTIN_BRUSH_PRESETS, BezierNode, BlurBrushParams,
    BlurBrushSession, BrushMaskStrokeSession, BrushStrokeParams, BrushStrokeSession,
    CloneStampParams, CloneStampSession, CustomBrushTipMask, DesaturateFilter, DistributeMode,
    DodgeBurnParams, DodgeBurnSession, EditBlockReason, EditFillContent, EditFillParams,
    FillParams, FilterPreviewSession, FloatingTransformSession, Histogram256, HistoryTransaction,
    InvertFilter, OperationKind, PatternTile, PixelFilter, PixelPatchUndo, PixelRect,
    QuickTransformKind, RectF, SavedChannel, SelectionMask, SmartGuideKind, SmartGuideSegment,
    SnapContext, TransformMode, UndoDelta, VectorShapeItem, WarpPreset, apply_edit_fill_rgba,
    apply_quick_transform_to_layer, apply_rgba_patch, builtin_patterns, canvas_anchor_offset,
    channel_mask_to_grayscale_rgba, clear_surface_pixels, combined_vector_bounds,
    compute_align_deltas, compute_distribute_deltas, compute_histogram_mask,
    compute_histogram_rgba, copy_region_rgba, crop_mask, crop_rgba, default_apply_options,
    extract_channel_mask, extract_rgba_patch, fill_solid_rgba, find_builtin_preset,
    flatten_bezier_path, flood_fill_rgba, item_intersects_rect, non_transparent_bounds,
    paste_rgba_onto_layer, proportional_brush_size, push_history_transaction, quick_transform_mask,
    quick_transform_rgba, rasterize_vector_item_rgba,
    rasterize_vector_items_to_selection_mask_with_text, render_channel_view_rgba,
    render_gradient_mask, render_gradient_rgba, render_saved_channel_overlay_rgba,
    render_vector_layer_rgba_with_text, resize_canvas_mask, resize_canvas_rgba, resize_image_mask,
    resize_image_rgba, resolve_apply_targets, rotate_vector_item, sample_color_average,
    scale_vector_item, snap_point_2d, snap_rect_translation, split_segment_at_midpoint,
    stroke_polyline_with_brush, translate_vector_item, union_alignment_bounds,
};
use painter_host::StartedHost;
use painter_protocol::{
    AntiAliasingPref, AppCommand, AppState, BackgroundMode, BitDepth, BlendMode,
    BrushSmoothingMode, BrushStyleConfig, BrushTipShape, ColorModel, ColorProfile, DocumentTab,
    FontPreset, GridConfig, GridStyle, GuideLine, GuideOrientation, LayerColorLabel, LayerItem,
    LayerNodeKind, Locale, MeasurementUnit, PreferencesState, ResampleFilter, SelectionOp,
    ShapeKind, SnapConfig, ThemePref, ToolId,
};

use crate::brush_bridge::{
    apply_ui_brush_spec_command, art_ribbon_from_ui, art_ribbon_to_ui, builtin_brush_entries,
    current_ui_brush_spec, custom_tip_from_ui, custom_tip_to_ui, import_art_ribbon_from_file,
    import_brush_tip_from_file, load_brush_presets, render_brush_preview_image, save_brush_presets,
    style_config_from_ui_spec,
};
use crate::clipboard_io::AppClipboard;
use crate::crash;
use crate::debug_hooks::{GuiDebugBridge, UiTreeContext};
use crate::drawing_tools::{
    DirectSelectDragMode, DirectSelectHoverTarget, DirectSelectInspectorAction,
    EyedropperToolState, FillToolState, GradientHandleDrag, GradientLiveDraft, GradientToolState,
    PathSelectMode, PenNodeDragTarget, PenToolMode, PenToolState, ScaleHandle, SelectShapeDragMode,
    SelectShapeInspectorAction, SelectShapeToolState, ShapeToolState, TransformHandle,
    builtin_gradient_entries, compute_quick_brush_size, cursor_for_transform_handle,
    hit_test_direct_select, hit_test_selection_handles, hit_test_single_vector_item,
    hit_test_vector_item, hit_test_vector_node_or_handle, is_alt_quick_sampler_host_tool,
    is_brush_resize_tool, is_quick_sampler_host_tool, move_vector_node_or_handle,
    paint_direct_select_overlay, paint_gradient_drag_preview, paint_pen_draft_overlay,
    paint_select_shape_overlay, paint_vector_edit_overlay, paint_vector_item_preview,
    render_direct_select_options, render_eyedropper_options, render_fill_options,
    render_gradient_options, render_pen_options, render_select_shape_options, render_shape_options,
    shape_kind_label, snap_angle_15_deg, toggle_node_smooth,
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
    MoveAutoSelectTarget, MoveTarget, MoveToolState, MoveToolbarAction, MultiLayerMoveDrag,
    paint_move_hover_outline, paint_move_marquee_overlay, paint_passive_transform_controls,
    passive_transform_screen_corners, render_move_toolbar,
};
use crate::retouch_text_tools::{
    BlurBrushToolState, CloneToolState, DodgeToolState, TextToolState, paint_clone_source_overlay,
    paint_text_draft_overlay, rasterize_vector_text_item, render_blur_brush_toolbar,
    render_clone_toolbar, render_dodge_toolbar, render_text_toolbar,
};
use crate::screen_picker::PendingScreenColorPick;
use crate::selection_ui::{
    SelectionModifyDialog, SelectionModifyKind, TOOL_RAIL_GROUPS, compute_marquee_rect,
    paint_ellipse_preview, paint_polygonal_lasso_preview, tool_display_name,
};
use crate::size_dialogs::{
    CanvasSizeDialog, CropAspectMode, CropHandle, CropToolState, FreeTransformState,
    ImageResizeMode, ImageSizeDialog, MoveToolDragState, SizeDialogColorTarget, TransformDragMode,
    apply_crop_handle_drag, apply_quad_transform_drag, apply_transform_drag,
    cursor_for_crop_handle, cursor_for_transform_mode, hit_test_crop_handle,
    hit_test_passive_transform_handle, hit_test_transform_handle, hit_test_warp_control_point,
    paint_canvas_size_preview, paint_image_size_preview, paint_warp_overlay,
    rect_from_new_crop_drag,
};
use painter_ui_components::{
    BrushManagerDialogState, BrushPresetRef, BrushStyleDialogState, ButtonVariant, CanvasViewState,
    CanvasViewTransform, ColorPickTarget, ColorPickerDialogState, DefinePatternDialogState,
    DocBgMode, DocBitDepth, DocColorModel, DocColorProfile, DocTabItem, DocUnit,
    EditFillDialogState, EmbeddedFont, EmbeddedFontManager, GradientEditorDialogState,
    GradientManagerDialogState, GradientPresetRef, GridSnapDialogState, KritaLayerRowSpec,
    NewDocumentDialogState, NewDocumentDraft, NewDocumentPersistence, NewGuideDialogState,
    PainterIcon, PanelTabSpec, SharpDialogSpec, SharpDialogState, SharpThemeController, Strings,
    UiAnchor3x3, UiEditFillContent, UiGridConfig, UiGridStyle, UiGuideLine, UiGuideOrientation,
    UiLocale, UiPatternEntry, UiSmartGuideKind, UiSmartGuideSegment, UiSnapConfig, UserBrushPreset,
    UserGradientPreset, ZOOM_CLICK_SLOP_PX, ZOOM_DRAG_FACTOR_PER_PX, background_layer_row,
    brush_preset_dropdown, color_channel_slider, color_cube_picker, display_texture_filter,
    dock_panel, dock_panel_flex, dock_panel_with_header_action, dock_sidebar_right,
    dock_tool_rail_left_with_toggle, document_tab_bar, enable_svg_icons, fg_bg_swatch_pair,
    format_bytes_human, hsv_to_rgb, krita_layer_row, layer_row_tinted, menubar_strip,
    next_zoom_ladder_step, paint_brush_cursor_outline, paint_brush_size_hud, paint_compass_hud,
    paint_configurable_grid, paint_crop_overlay, paint_doc_quad, paint_dynamic_rulers,
    paint_eyedropper_ring, paint_pixel_grid, paint_selection_marching_ants, paint_smart_guides,
    paint_svg_icon, paint_transform_overlay, paint_user_guides, rgb_to_hsv, setting_row,
    sharp_button, sharp_checkbox, sharp_dropdown, sharp_dropdown_tipped, sharp_icon_button,
    sharp_inline_slider_row, sharp_menu, sharp_menu_item, sharp_menu_selectable_item,
    sharp_menu_selectable_item_shortcut, sharp_menu_separator, sharp_modal_dialog, sharp_palette,
    sharp_popup_frame, sharp_scrubber, sharp_segmented_control, sharp_text_input,
    sharp_tool_button_flyout, sharp_value_toggle_button, show_about_dialog,
    show_brush_manager_dialog, show_brush_style_dialog, show_color_picker_dialog,
    show_crash_log_dialog, show_define_pattern_dialog, show_edit_fill_dialog,
    show_gradient_editor_dialog, show_gradient_manager_dialog, show_grid_snap_dialog,
    show_new_document_dialog, show_new_guide_dialog, show_shortcuts_dialog,
    show_unsaved_close_dialog, status_bar_strip, status_zoom_control, tool_rail_group_divider,
    toolbar_divider, toolbar_strip, vertical_spring_reserved,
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
enum PrefTab {
    Appearance,
    Workspace,
}

struct PathItem {
    id: u64,
    name: String,
    visible: bool,
    locked: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LayerSliderDrawer {
    None,
    Opacity,
    Fill,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ColorPanelView {
    HueCube,
    RgbSliders,
    HsbSliders,
    CmykSliders,
}

/// Snapshot payload for an in-flight `SelectShape` / vector `Move` drag. The enum itself only
/// records which gesture is active; everything needed to apply/commit it lives here.
#[derive(Debug, Clone)]
struct SelectShapeDragSession {
    mode: SelectShapeDragMode,
    doc_id: u64,
    layer_id: u64,
    start_doc: [f32; 2],
    before_items: Vec<VectorShapeItem>,
    start_bounds: [f32; 4],
    pivot: [f32; 2],
    start_angle: f32,
    scale_axis: (bool, bool),
    handle: Option<TransformHandle>,
    additive: bool,
    marquee: Option<[f32; 4]>,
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
    color_panel_view: ColorPanelView,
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
    channel_view_texture: Option<TextureHandle>,
    saved_channel_overlay_tex: Option<TextureHandle>,
    selection_move_drag: Option<(u64, Pos2, Vec<u8>)>,
    active_liquify_dialog: Option<LiquifyDialog>,
    paths_list: Vec<PathItem>,
    next_path_id: u64,
    active_path_idx: usize,
    bottom_panel_tab: usize,
    bottom_panel_collapsed: bool,
    layer_filter: String,
    renaming_shape: Option<(u64, u64)>,
    renaming_layer_id: Option<u64>,
    renaming_layer_buf: String,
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
    marquee_drag: Option<(Pos2, Pos2, Pos2)>,
    marquee_drag_op: SelectionOp,
    lasso_points: Vec<Pos2>,
    lasso_drag_op: SelectionOp,
    marquee_ellipse_mode: bool,
    lasso_polygonal_mode: bool,
    polygonal_lasso_points: Vec<(f32, f32)>,
    polygonal_lasso_op: SelectionOp,
    selection_anti_alias: bool,
    selection_feather_px: f32,
    wand_contiguous: bool,
    wand_sample_all_layers: bool,
    show_selection_edges: bool,
    last_deselected_by_doc: HashMap<u64, Vec<u8>>,
    active_selection_modify_dialog: Option<SelectionModifyDialog>,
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
    pref_tab: PrefTab,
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
    save_ora_dialog: PendingDialog<Option<PathBuf>>,
    export_dialog: PendingDialog<Option<PathBuf>>,
    vector_export_dialog: PendingDialog<Option<PathBuf>>,
    vector_export_target: Option<(u64, u64)>,
    layer_pixels: HashMap<u64, (u32, u32, Vec<u8>)>,
    layer_textures: HashMap<u64, TextureHandle>,
    layer_texture_filters: HashMap<u64, egui::TextureFilter>,
    quick_mask_textures: HashMap<u64, TextureHandle>,
    quick_mask_texture_filters: HashMap<u64, egui::TextureFilter>,
    canvas_tex_filter: egui::TextureFilter,
    mask_composite_texture: Option<(u64, TextureHandle)>,
    dragging_mask_effect: Option<u64>,
    active_filter_dialog: Option<ActiveFilterDialog>,
    active_canvas_size_dialog: Option<CanvasSizeDialog>,
    active_image_size_dialog: Option<ImageSizeDialog>,
    crop_tool: CropToolState,
    free_transform: Option<FreeTransformState>,
    move_drag: Option<MoveToolDragState>,
    move_tool: MoveToolState,
    vector_layers: HashMap<u64, Vec<VectorShapeItem>>,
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
    vector_width_undo: Option<(u64, u64, Vec<VectorShapeItem>)>,
    /// Right-clicked document tab `(doc_id, screen_pos)` for tab context menu popup.
    tab_context_menu: Option<(u64, Pos2)>,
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
}

impl PainterGuiApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        rt: tokio::runtime::Handle,
        host: StartedHost,
        is_dev: bool,
        debug_rx: Option<GuiDebugReceiver>,
    ) -> Self {
        Self::from_ctx_with_debug(&cc.egui_ctx, rt, host, is_dev, debug_rx)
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
        let mut patterns = builtin_patterns();
        patterns.extend(load_user_patterns(&host.paths.config_dir));
        let screenshot_dir = host.paths.screenshot_dir.clone();
        let recent_files = load_recent_files(&host.paths.config_dir);
        let plugins = plugin_bridge::PluginBridge::new(host.paths.config_dir.clone());
        Self {
            plugins,
            rt,
            host,
            is_dev,
            dpi: DpiController::detect_host(),
            fonts: EmbeddedFontManager::new(),
            theme: SharpThemeController::new(),
            color_panel_tab: 0,
            color_panel_collapsed: false,
            color_panel_view: ColorPanelView::HueCube,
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
            channel_view_texture: None,
            saved_channel_overlay_tex: None,
            selection_move_drag: None,
            active_liquify_dialog: None,
            paths_list: vec![PathItem {
                id: 1,
                name: "Work Path".to_owned(),
                visible: true,
                locked: false,
            }],
            next_path_id: 2,
            active_path_idx: 0,
            bottom_panel_tab: 0,
            bottom_panel_collapsed: true,
            layer_filter: String::new(),
            renaming_shape: None,
            renaming_layer_id: None,
            renaming_layer_buf: String::new(),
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
            brush_style: BrushStyleConfig::default(),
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
            marquee_drag: None,
            marquee_drag_op: SelectionOp::Replace,
            lasso_points: Vec::new(),
            lasso_drag_op: SelectionOp::Replace,
            marquee_ellipse_mode: false,
            lasso_polygonal_mode: false,
            polygonal_lasso_points: Vec::new(),
            polygonal_lasso_op: SelectionOp::Replace,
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
            pref_tab: PrefTab::Appearance,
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
            save_ora_dialog: PendingDialog::new(),
            export_dialog: PendingDialog::new(),
            vector_export_dialog: PendingDialog::new(),
            vector_export_target: None,
            layer_pixels: HashMap::new(),
            layer_textures: HashMap::new(),
            layer_texture_filters: HashMap::new(),
            quick_mask_textures: HashMap::new(),
            quick_mask_texture_filters: HashMap::new(),
            canvas_tex_filter: egui::TextureFilter::Linear,
            mask_composite_texture: None,
            dragging_mask_effect: None,
            active_filter_dialog: None,
            active_canvas_size_dialog: None,
            active_image_size_dialog: None,
            crop_tool: CropToolState::default(),
            free_transform: None,
            move_drag: None,
            move_tool: MoveToolState::default(),
            vector_layers: HashMap::new(),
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
        }
    }

    fn dispatch(&self, cmd: AppCommand) {
        let req_id = format!("gui-{}", REQ_SEQ.fetch_add(1, Ordering::Relaxed));
        let env = Envelope::new(req_id, ClientKind::Gui, cmd);
        let core = self.host.core.clone();
        match self.rt.block_on(core.dispatch(env.clone())) {
            Ok(resp) => self.host.record_dispatch(&env, &resp),
            Err(err) => self
                .host
                .record_error(format!("dispatch_error {}: {}", err.code, err.message)),
        }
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
        let target_items: Vec<VectorShapeItem> = if self.select_shape_tool.selected_ids.is_empty() {
            all_items
        } else {
            all_items
                .into_iter()
                .filter(|it| self.select_shape_tool.selected_ids.contains(&it.id))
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

    fn open_preferences(&mut self, state: &AppState) {
        self.pref_draft = state.preferences.clone();
        self.pref_live_preview = state.preferences.live_preview_default;
        self.pref_dialog_state.request_auto_fit();
        self.pref_open = true;
    }

    fn open_new_document(&mut self, state: &AppState) {
        let next_n = state.documents.len() + 1;
        self.new_doc_state
            .open(format!("Untitled-{next_n}"), &self.new_doc_persistence);
        self.new_doc_open = true;
    }

    fn open_color_picker(&mut self, target: ColorPickTarget, state: &AppState) {
        let initial = match target {
            ColorPickTarget::Foreground => state.fg_color,
            ColorPickTarget::Background => state.bg_color,
        };
        self.custom_color_target = None;
        self.color_picker_target = target;
        self.color_picker_state
            .open(initial, target == ColorPickTarget::Foreground);
        self.color_picker_open = true;
    }

    fn open_size_dialog_color_picker(
        &mut self,
        target: SizeDialogColorTarget,
        initial_rgb: [u8; 3],
    ) {
        self.custom_color_target = Some(target);
        self.color_picker_state.open(initial_rgb, true);
        self.color_picker_open = true;
    }

    fn dispatch_new_document_draft(&self, draft: &NewDocumentDraft) {
        self.dispatch(AppCommand::NewDocument {
            title: Some(draft.name.clone()),
            width: Some(draft.width_px),
            height: Some(draft.height_px),
            dpi: Some(draft.ppi),
            unit: Some(map_doc_unit(draft.unit)),
            color_model: Some(map_color_model(draft.color_model)),
            bit_depth: Some(map_bit_depth(draft.bit_depth)),
            color_profile: Some(map_color_profile(draft.color_profile)),
            background_mode: Some(map_bg_mode(draft.bg_mode)),
            background_rgba: Some(draft.bg_preset.rgba()),
            add_empty_layer: Some(draft.add_empty_layer),
        });
    }

    fn trigger_open_dialog(&self, ctx: &Context) {
        let filters = vec![
            FileFilterSpec::new(
                "All Supported Images & OpenRaster",
                &[
                    "ora", "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "qoi", "tga",
                    "ico", "psd", "jxl", "avif", "heic", "heif", "svg",
                ],
            ),
            FileFilterSpec::new("OpenRaster Project (.ora)", &["ora"]),
            FileFilterSpec::new(
                "Raster Images",
                &[
                    "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "qoi",
                ],
            ),
        ];
        self.open_dialog
            .open_files(ctx, "Open Image / OpenRaster", None, filters);
    }

    fn trigger_save_ora_dialog(&self, ctx: &Context, doc: &DocumentTab) {
        let default_name = format!("{}.ora", doc.title);
        let starting_dir = doc
            .file_path
            .as_deref()
            .or(doc.import_path.as_deref())
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        let filters = vec![FileFilterSpec::new("OpenRaster Project (.ora)", &["ora"])];
        self.save_ora_dialog.save_file(
            ctx,
            "Save As OpenRaster (.ora)",
            starting_dir,
            Some(default_name),
            filters,
        );
    }

    fn trigger_export_dialog(&self, ctx: &Context, doc: &DocumentTab) {
        let default_name = format!("{}.png", doc.title);
        let starting_dir = doc
            .import_path
            .as_deref()
            .or(doc.file_path.as_deref())
            .and_then(|p| Path::new(p).parent().map(Path::to_path_buf));
        let filters = vec![
            FileFilterSpec::new("PNG Image (.png)", &["png"]),
            FileFilterSpec::new("JPEG Image (.jpg, .jpeg)", &["jpg", "jpeg"]),
            FileFilterSpec::new("WebP Image (.webp)", &["webp"]),
            FileFilterSpec::new("TIFF Image (.tiff)", &["tiff", "tif"]),
            FileFilterSpec::new("BMP Image (.bmp)", &["bmp"]),
            FileFilterSpec::new("QOI Image (.qoi)", &["qoi"]),
        ];
        self.export_dialog.save_file(
            ctx,
            "Export Image",
            starting_dir,
            Some(default_name),
            filters,
        );
    }

    fn open_path_into_workspace(&mut self, path: &Path) {
        match open_document_path(path) {
            Ok(loaded) => {
                self.record_recent_file(&loaded.source_path);
                let path_str = loaded.source_path.to_string_lossy().into_owned();
                let (file_path, import_path) = if loaded.is_ora {
                    (Some(path_str.clone()), None)
                } else {
                    (None, Some(path_str.clone()))
                };
                let layer_items: Vec<LayerItem> = loaded
                    .layers
                    .iter()
                    .map(|l| {
                        if let Some(metadata) = &l.metadata {
                            return metadata.clone();
                        }
                        let kind = if l.is_vector {
                            LayerNodeKind::Vector
                        } else {
                            LayerNodeKind::Paint
                        };
                        let mut item = LayerItem::new_of_kind(0, kind, l.name.clone(), None);
                        item.visible = l.visible;
                        item.opacity_pct = l.opacity_pct;
                        item.blend_mode = l.blend_mode;
                        item
                    })
                    .collect();
                self.dispatch(AppCommand::OpenDocument {
                    title: loaded.title.clone(),
                    width: loaded.width,
                    height: loaded.height,
                    dpi: loaded.dpi,
                    file_path,
                    import_path,
                    background_rgba: Some(loaded.background_rgba),
                    layers: layer_items,
                });
                // Associate decoded RGBA8 pixel buffers + Vector/Text objects with newly assigned IDs
                let next_state = self.host.core.latest_snapshot();
                if let Some(doc) = next_state.active_document() {
                    for (item, pix) in doc.layers.iter().zip(loaded.layers) {
                        if pix.is_vector
                            && let Some(vjson) = pix.vector_json.as_deref()
                            && let Ok(mut vec_items) =
                                serde_json::from_str::<Vec<VectorShapeItem>>(vjson)
                        {
                            for vi in &mut vec_items {
                                if vi.id >= self.next_vector_item_id {
                                    self.next_vector_item_id = vi.id.saturating_add(1);
                                }
                                if vi.is_text() {
                                    vi.sync_text_nodes();
                                }
                            }
                            self.restore_vector_layer_snapshot(
                                item.id, pix.width, pix.height, vec_items,
                            );
                            continue;
                        }
                        if !pix.rgba8.is_empty() {
                            self.layer_pixels
                                .insert(item.id, (pix.width, pix.height, pix.rgba8));
                        }
                        self.layer_textures.remove(&item.id);
                    }
                }
                self.status_notice = Some(format!("Opened {}", loaded.title));
            }
            Err(err) => {
                self.status_notice = Some(format!("Open failed: {err}"));
            }
        }
    }

    fn layer_effect_composite(&self, doc: &DocumentTab) -> Vec<u8> {
        painter_core::engine::layer_effects::composite_with_layer_effects(
            doc.width,
            doc.height,
            &doc.layers,
            |id| {
                self.layer_pixels
                    .get(&id)
                    .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                    .map(|(_, _, pixels)| pixels.as_slice())
            },
        )
    }

    fn layer_effect_texture(&mut self, ctx: &Context, doc: &DocumentTab) -> TextureHandle {
        use std::hash::{Hash, Hasher};

        let mut hash = std::hash::DefaultHasher::new();
        (doc.id, doc.width, doc.height, self.canvas_tex_filter).hash(&mut hash);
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
            )
                .hash(&mut hash);
            self.layer_pixels.get(&layer.id).hash(&mut hash);
        }
        let preview = self.plugins.preview(doc);
        preview.hash(&mut hash);
        let revision = hash.finish();
        if let Some((current, texture)) = &self.mask_composite_texture
            && *current == revision
        {
            return texture.clone();
        }
        let pixels = if let Some((parent, rgba)) = preview {
            let mut layers = doc.layers.clone();
            let index = layers
                .iter()
                .position(|layer| layer.id == parent)
                .unwrap_or(0);
            layers.insert(
                index + 1,
                LayerItem::new_of_kind(u64::MAX, LayerNodeKind::TransparencyMask, "", Some(parent)),
            );
            painter_core::engine::layer_effects::composite_with_layer_effects(
                doc.width,
                doc.height,
                &layers,
                |id| {
                    if id == u64::MAX {
                        Some(rgba)
                    } else {
                        self.layer_pixels
                            .get(&id)
                            .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                            .map(|(_, _, data)| data.as_slice())
                    }
                },
            )
        } else {
            self.layer_effect_composite(doc)
        };
        let image =
            ColorImage::from_rgba_unmultiplied([doc.width as usize, doc.height as usize], &pixels);
        let options = Self::canvas_texture_options(self.canvas_tex_filter);
        if let Some((current, texture)) = &mut self.mask_composite_texture {
            texture.set(image, options);
            *current = revision;
            texture.clone()
        } else {
            let texture = ctx.load_texture("live-layer-effects", image, options);
            self.mask_composite_texture = Some((revision, texture.clone()));
            texture
        }
    }

    #[allow(clippy::type_complexity)]
    fn build_doc_layer_buffers(
        &self,
        doc: &DocumentTab,
    ) -> Vec<(String, bool, u8, BlendMode, Vec<u8>, Option<String>)> {
        if painter_core::engine::layer_effects::has_live_layer_effects(&doc.layers) {
            return vec![(
                doc.title.clone(),
                true,
                100,
                BlendMode::Normal,
                self.layer_effect_composite(doc),
                None,
            )];
        }
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let mut result = Vec::with_capacity(doc.layers.len());
        for layer in &doc.layers {
            if layer.kind.is_group() || layer.kind.is_mask() {
                continue;
            }
            let pixel_src_id = if layer.kind == LayerNodeKind::Clone {
                layer.clone_source_id.unwrap_or(layer.id)
            } else {
                layer.id
            };
            let buf = if layer.kind == LayerNodeKind::Fill
                && let Some(fill) = layer.fill_rgba
            {
                let mut b = vec![0u8; byte_len];
                for px in b.as_chunks_mut::<4>().0 {
                    *px = fill;
                }
                b
            } else if let Some((w, h, pixels)) = self.layer_pixels.get(&pixel_src_id)
                && *w == doc.width
                && *h == doc.height
            {
                pixels.clone()
            } else {
                vec![0u8; byte_len]
            };

            let vector_json = if layer.kind == LayerNodeKind::Vector {
                let items = self
                    .vector_layers
                    .get(&layer.id)
                    .map(Vec::as_slice)
                    .unwrap_or(&[]);
                serde_json::to_string(items).ok()
            } else {
                None
            };

            result.push((
                layer.name.clone(),
                is_layer_effectively_visible(&doc.layers, layer),
                layer.opacity_pct,
                layer.blend_mode,
                buf,
                vector_json,
            ));
        }
        result
    }

    fn alloc_vector_item_id(&mut self) -> u64 {
        let id = self.next_vector_item_id;
        self.next_vector_item_id = self.next_vector_item_id.saturating_add(1);
        id
    }

    fn composite_doc_buffer(&self, doc: &DocumentTab) -> Vec<u8> {
        let owned_layers = self.build_doc_layer_buffers(doc);
        let exports: Vec<OraLayerExport<'_>> = owned_layers
            .iter()
            .map(|(name, vis, op, bm, buf, vjson)| OraLayerExport {
                name,
                visible: *vis,
                opacity_pct: *op,
                blend_mode: *bm,
                rgba8: buf,
                vector_json: vjson.as_deref(),
            })
            .collect();
        composite_flat_rgba8(doc.width, doc.height, doc.background_rgba, &exports)
    }

    fn sample_canvas_color(
        &mut self,
        doc: &DocumentTab,
        doc_pt: Pos2,
        use_cache: bool,
    ) -> Option<[u8; 3]> {
        let sx = doc_pt.x.floor() as i32;
        let sy = doc_pt.y.floor() as i32;
        if sx < 0 || sy < 0 || (sx as u32) >= doc.width || (sy as u32) >= doc.height {
            return None;
        }
        let radius = self.eyedropper_tool.sample_radius;
        if self.eyedropper_tool.sample_all_layers {
            if use_cache {
                let needs_build = self
                    .eyedropper_tool
                    .cached_composite
                    .as_ref()
                    .is_none_or(|(did, _)| *did != doc.id);
                if needs_build {
                    let comp = self.composite_doc_buffer(doc);
                    self.eyedropper_tool.cached_composite = Some((doc.id, comp));
                }
                if let Some((_, comp)) = self.eyedropper_tool.cached_composite.as_ref() {
                    return Some(sample_color_average(
                        comp, doc.width, doc.height, sx as u32, sy as u32, radius,
                    ));
                }
            }
            let comp = self.composite_doc_buffer(doc);
            return Some(sample_color_average(
                &comp, doc.width, doc.height, sx as u32, sy as u32, radius,
            ));
        }

        let active_is_paint = doc
            .layers
            .iter()
            .find(|l| l.id == doc.active_layer_id)
            .is_some_and(|l| l.kind == LayerNodeKind::Paint);
        if active_is_paint
            && let Some((w, h, pixels)) = self.layer_pixels.get(&doc.active_layer_id)
            && *w == doc.width
            && *h == doc.height
        {
            let off = ((sy as usize) * (doc.width as usize) + (sx as usize)) * 4;
            if pixels.get(off + 3).copied().unwrap_or(0) > 0 {
                return Some(sample_color_average(
                    pixels, doc.width, doc.height, sx as u32, sy as u32, radius,
                ));
            }
        }
        let [br, bg, bb, _] = doc.background_rgba;
        Some([br, bg, bb])
    }

    fn check_shape_or_pen_target(
        &self,
        doc: &DocumentTab,
    ) -> Result<LayerNodeKind, EditBlockReason> {
        let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id) else {
            return Err(EditBlockReason::NoActiveLayer);
        };
        if !is_layer_effectively_visible(&doc.layers, layer) {
            return Err(EditBlockReason::LayerHidden);
        }
        if layer.locked {
            return Err(EditBlockReason::LayerLocked);
        }
        match layer.kind {
            LayerNodeKind::Paint | LayerNodeKind::Vector => Ok(layer.kind),
            kind if kind.is_group() => Err(EditBlockReason::GroupNotPaintable),
            _ => Err(EditBlockReason::NonRasterLayer),
        }
    }

    fn check_vector_edit_target(&self, doc: &DocumentTab) -> Result<u64, EditBlockReason> {
        let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id) else {
            return Err(EditBlockReason::NoActiveLayer);
        };
        if !is_layer_effectively_visible(&doc.layers, layer) {
            return Err(EditBlockReason::LayerHidden);
        }
        if layer.locked {
            return Err(EditBlockReason::LayerLocked);
        }
        if layer.kind == LayerNodeKind::Vector {
            Ok(layer.id)
        } else if layer.kind.is_group() {
            Err(EditBlockReason::GroupNotPaintable)
        } else {
            Err(EditBlockReason::NonRasterLayer)
        }
    }

    fn snapshot_layer_pixels(&self, doc: &DocumentTab, layer_id: u64) -> Vec<u8> {
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        self.layer_pixels
            .get(&layer_id)
            .filter(|(w, h, _)| *w == doc.width && *h == doc.height)
            .map(|(_, _, p)| p.clone())
            .unwrap_or_else(|| vec![0u8; byte_len])
    }

    /// Re-render a Vector Layer after its `VectorShapeItem`s changed and commit a
    /// `UndoDelta::VectorLayerPatch` so Undo/Redo restores the geometry itself (not just pixels).
    fn rerender_vector_layer(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        before_items: Option<Vec<VectorShapeItem>>,
        undo_label: Option<&str>,
    ) {
        let after_items = self
            .vector_layers
            .get(&layer_id)
            .cloned()
            .unwrap_or_default();
        let editing_hidden_id = self
            .text_tool
            .editing_target
            .and_then(|(lid, iid)| (lid == layer_id).then_some(iid));
        let rendered = if let Some(hidden_id) = editing_hidden_id {
            let visible_items: Vec<VectorShapeItem> = after_items
                .iter()
                .filter(|it| it.id != hidden_id)
                .cloned()
                .collect();
            render_vector_layer_rgba_with_text(
                &visible_items,
                doc.width,
                doc.height,
                rasterize_vector_text_item,
            )
        } else {
            render_vector_layer_rgba_with_text(
                &after_items,
                doc.width,
                doc.height,
                rasterize_vector_text_item,
            )
        };
        self.layer_pixels
            .insert(layer_id, (doc.width, doc.height, rendered));
        self.reupload_layer_texture_full(layer_id);

        if let (Some(before), Some(label)) = (before_items, undo_label)
            && before != after_items
        {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.into(),
                deltas: vec![UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id,
                    before,
                    after: after_items,
                }],
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    fn snapshot_vector_items(&self, layer_id: u64) -> Vec<VectorShapeItem> {
        self.vector_layers
            .get(&layer_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Restore a Vector Layer from an `UndoDelta::VectorLayerPatch` snapshot: swap the
    /// authoritative geometry, re-render the RGBA layer, reupload the GPU texture, and drop any
    /// Pen node-edit selection that no longer references a valid shape/node.
    fn restore_vector_layer_snapshot(
        &mut self,
        layer_id: u64,
        w: u32,
        h: u32,
        items: Vec<VectorShapeItem>,
    ) {
        self.vector_layers.insert(layer_id, items.clone());
        let rendered = render_vector_layer_rgba_with_text(&items, w, h, rasterize_vector_text_item);
        self.layer_pixels.insert(layer_id, (w, h, rendered));
        self.reupload_layer_texture_full(layer_id);

        // Drop stale Pen node-edit selections against the restored snapshot.
        if self
            .pen_tool
            .selected_item_idx
            .is_some_and(|idx| idx >= items.len())
        {
            self.pen_tool.selected_item_idx = None;
            self.pen_tool.selected_node_idx = None;
            self.pen_tool.node_menu = None;
            self.pen_tool.drag_target = PenNodeDragTarget::None;
            self.pen_tool.drag_before_items = None;
        } else if let (Some(idx), Some(node_idx)) = (
            self.pen_tool.selected_item_idx,
            self.pen_tool.selected_node_idx,
        ) && items
            .get(idx)
            .is_some_and(|item| node_idx >= item.nodes.len())
        {
            self.pen_tool.selected_node_idx = None;
        }

        // Drop stale object-level (SelectShape) selections against the restored snapshot.
        if self.select_shape_tool.active_layer_id == Some(layer_id) {
            let live_ids: Vec<u64> = items.iter().map(|item| item.id).collect();
            self.select_shape_tool.prune(&live_ids);
        }
    }

    /// Keep the object-level selection scoped to the active document/layer; switching either
    /// clears the selection so ids never leak across documents or layers.
    fn pick_vector_on_canvas(
        &self,
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
    ) -> Option<(u64, usize)> {
        for layer in &doc.layers {
            if layer.kind == LayerNodeKind::Vector
                && layer.opacity_pct > 0
                && !Self::is_layer_effectively_locked_in(&doc.layers, layer)
                && is_layer_effectively_visible(&doc.layers, layer)
                && let Some(items) = self.vector_layers.get(&layer.id)
                && let Some(index) = hit_test_vector_item(tf, items, pointer, 9.0)
            {
                return Some((layer.id, index));
            }
        }
        None
    }

    fn reveal_vector_layer(&self, doc: &DocumentTab, layer_id: u64) {
        let mut next = Some(layer_id);
        for _ in 0..doc.layers.len() {
            let Some(layer) = doc.layers.iter().find(|layer| Some(layer.id) == next) else {
                break;
            };
            if !layer.expanded && (layer.kind.is_group() || layer.kind == LayerNodeKind::Vector) {
                self.dispatch(AppCommand::ToggleGroupExpanded { id: layer.id });
            }
            next = layer.parent_id;
        }
    }

    fn activate_canvas_vector_layer(&mut self, doc: &DocumentTab, layer_id: u64) {
        if doc.active_layer_id != layer_id {
            self.dispatch(AppCommand::SelectLayer { id: layer_id });
            self.select_shape_tool.clear();
            self.select_shape_tool.active_layer_id = Some(layer_id);
            self.select_shape_drag = None;
        }
        self.reveal_vector_layer(doc, layer_id);
    }

    fn selected_shape_ids_in_layer(&self, layer_id: u64, tool: ToolId) -> Vec<u64> {
        if tool == ToolId::Move {
            self.move_tool
                .selected_targets
                .iter()
                .filter_map(|target| match *target {
                    MoveTarget::VectorObject {
                        layer_id: lid,
                        item_id,
                    } if lid == layer_id => Some(item_id),
                    _ => None,
                })
                .collect()
        } else if self.select_shape_tool.active_layer_id == Some(layer_id) {
            let mut ids = self.select_shape_tool.selected_ids.clone();
            if self.select_shape_tool.mode == PathSelectMode::DirectSelection {
                for &(id, _) in &self.select_shape_tool.selected_nodes {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
            ids
        } else {
            Vec::new()
        }
    }

    fn promote_vector_shape(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        index: usize,
        raster: bool,
    ) {
        use painter_core::engine::history::AddedLayerContent;

        let before = self.snapshot_vector_items(layer_id);
        let Some(item) = before.get(index).cloned().filter(|item| item.is_editable()) else {
            return;
        };
        self.dispatch(AppCommand::SelectLayer { id: layer_id });
        self.dispatch(AppCommand::AddLayerOfKind {
            kind: if raster {
                LayerNodeKind::Paint
            } else {
                LayerNodeKind::Vector
            },
            name: Some(item.display_name()),
            parent_id: None,
        });
        let state = self.host.core.latest_snapshot();
        let Some(next) = state.active_document() else {
            return;
        };
        let root_id = next.active_layer_id;
        let Some(layer_index) = next
            .layers
            .iter()
            .position(|layer| layer.id == root_id && layer.id != layer_id)
        else {
            return;
        };
        let mut after = before.clone();
        after.remove(index);
        let (pixels, vector_items) = if raster {
            let pixels = render_vector_layer_rgba_with_text(
                std::slice::from_ref(&item),
                doc.width,
                doc.height,
                rasterize_vector_text_item,
            );
            let pixels = (doc.width, doc.height, pixels);
            self.layer_pixels.insert(root_id, pixels.clone());
            (Some(pixels), None)
        } else {
            self.restore_vector_layer_snapshot(root_id, doc.width, doc.height, vec![item.clone()]);
            (None, Some(vec![item]))
        };
        self.commit_vector_items(doc, layer_id, after.clone(), None, None);
        let mut deltas = vec![UndoDelta::AddedLayerSubtree {
            doc_id: doc.id,
            index: layer_index,
            root_id,
            previous_active_id: doc.active_layer_id,
            content: vec![AddedLayerContent {
                layer: next.layers[layer_index].clone(),
                pixels,
                vector_items,
            }],
        }];
        if before != after {
            deltas.push(UndoDelta::VectorLayerPatch {
                doc_id: doc.id,
                layer_id,
                before,
                after,
            });
        }
        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: if raster {
                "Convert to Paint Layer"
            } else {
                "Extract to Vector Layer"
            }
            .into(),
            deltas,
        });
        self.select_shape_tool.clear();
        self.move_tool.set_single_layer(root_id);
    }

    fn render_selected_shape_controls(
        &mut self,
        ui: &mut egui::Ui,
        tool: ToolId,
        doc: &DocumentTab,
        layer: &LayerItem,
        s: &Strings,
    ) -> bool {
        let selected = self.selected_shape_ids_in_layer(layer.id, tool);
        if selected.is_empty() {
            return false;
        }
        let Some(shape) = self.vector_layers.get(&layer.id).and_then(|items| {
            items
                .iter()
                .find(|item| selected.contains(&item.id) && item.is_editable())
        }) else {
            return false;
        };
        let modes = BlendMode::ALL.map(|mode| (mode, mode.label()));
        let (mut blend, mut opacity) = (shape.blend_mode, f32::from(shape.opacity_pct));
        let (blend_changed, opacity_changed) = ui
            .add_enabled_ui(
                !Self::is_layer_effectively_locked_in(&doc.layers, layer)
                    && is_layer_effectively_visible(&doc.layers, layer),
                |ui| {
                    let width = (ui.available_width() - 4.0).max(0.0) * 0.5;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let b = sharp_dropdown_tipped(
                            ui,
                            ("shape_blend", shape.id),
                            &mut blend,
                            &modes,
                            width,
                            s.layer_blend_mode,
                        );
                        let o = sharp_scrubber(
                            ui,
                            s.layer_opacity,
                            &mut opacity,
                            0.0..=100.0,
                            "%",
                            width,
                        );
                        (b, o)
                    })
                    .inner
                },
            )
            .inner;
        if blend_changed || opacity_changed {
            let before = self.snapshot_vector_items(layer.id);
            let mut after = before.clone();
            for item in after
                .iter_mut()
                .filter(|item| selected.contains(&item.id) && item.is_editable())
            {
                if blend_changed {
                    item.blend_mode = blend;
                }
                if opacity_changed {
                    item.opacity_pct = opacity.round() as u8;
                }
            }
            self.commit_vector_items(
                doc,
                layer.id,
                after,
                Some(before),
                Some("Edit Vector Shape"),
            );
        }
        true
    }

    #[allow(clippy::too_many_arguments)]
    fn render_vector_layer_children(
        &mut self,
        ui: &mut egui::Ui,
        state: &AppState,
        doc: &DocumentTab,
        layer: &LayerItem,
        depth: usize,
        s: &Strings,
    ) {
        let before = self.snapshot_vector_items(layer.id);
        let mut after = before.clone();
        let selected = self.selected_shape_ids_in_layer(layer.id, state.active_tool);
        let editable_layer = !Self::is_layer_effectively_locked_in(&doc.layers, layer)
            && is_layer_effectively_visible(&doc.layers, layer);
        for (index, item) in before.iter().enumerate().rev() {
            let name = item.display_name();
            let spec = KritaLayerRowSpec {
                id: item.id,
                name: &name,
                kind_icon: if item.is_text() {
                    PainterIcon::TextTool
                } else if item.shape_kind.is_some() {
                    PainterIcon::ShapeTool
                } else {
                    PainterIcon::PenTool
                },
                depth: depth + 1,
                can_expand: false,
                vector_child: true,
                expanded: false,
                visible: item.visible,
                locked: item.locked,
                alpha_locked: false,
                inherit_alpha: false,
                selected: selected.contains(&item.id),
                color_label: None,
                thumb_fill: None,
                alpha_lock_tip: "",
                inherit_alpha_tip: "",
            };
            let key = (layer.id, item.id);
            let (out, row, rename) = ui
                .push_id(key, |ui| {
                    ui.add_enabled_ui(editable_layer, |ui| {
                        krita_layer_row(
                            ui,
                            &spec,
                            (self.renaming_shape == Some(key))
                                .then_some(&mut self.renaming_layer_buf),
                        )
                    })
                    .inner
                })
                .inner;
            if rename {
                let new_name = self.renaming_layer_buf.trim();
                if !item.locked && !new_name.is_empty() {
                    after[index].name = new_name.to_owned();
                }
                self.renaming_shape = None;
            }
            if out.double_clicked && !item.locked {
                self.renaming_shape = Some(key);
                self.renaming_layer_buf = name.clone();
            }
            if out.toggle_visible {
                after[index].visible = !item.visible;
            }
            if out.toggle_lock {
                after[index].locked = !item.locked;
            }
            if out.selected && item.is_editable() {
                let mods = ui.input(|input| input.modifiers);
                let mut ids = selected.clone();
                if mods.shift {
                    let anchor = selected
                        .last()
                        .and_then(|id| before.iter().position(|item| item.id == *id))
                        .unwrap_or(index);
                    ids = before[index.min(anchor)..=index.max(anchor)]
                        .iter()
                        .filter(|item| item.is_editable())
                        .map(|item| item.id)
                        .collect();
                } else if mods.command || mods.ctrl {
                    if ids.contains(&item.id) {
                        ids.retain(|id| *id != item.id);
                    } else {
                        ids.push(item.id);
                    }
                } else {
                    ids = vec![item.id];
                }
                self.dispatch(AppCommand::SelectLayer { id: layer.id });
                if !matches!(state.active_tool, ToolId::SelectShape | ToolId::Move) {
                    self.dispatch(AppCommand::SelectTool { tool: ToolId::Move });
                }
                self.select_shape_tool.selected_nodes.clear();
                self.select_shape_tool.active_doc_id = Some(doc.id);
                self.select_shape_tool.active_layer_id = Some(layer.id);
                self.select_shape_tool.selected_ids = ids.clone();
                self.move_tool.set_targets(
                    ids.into_iter()
                        .map(|item_id| MoveTarget::VectorObject {
                            layer_id: layer.id,
                            item_id,
                        })
                        .collect(),
                );
            }
            if editable_layer {
                use painter_ui_components::chrome::{VectorRowAction, vector_shape_row_menu};
                if let Some(action) = vector_shape_row_menu(&row, s, item.is_editable()) {
                    match action {
                        VectorRowAction::Rename => {
                            self.renaming_shape = Some(key);
                            self.renaming_layer_buf = name.clone();
                        }
                        VectorRowAction::Duplicate => {
                            let mut copy = item.clone();
                            copy.id = self.alloc_vector_item_id();
                            copy.name = format!("{name} Copy");
                            after.insert(index + 1, copy);
                        }
                        VectorRowAction::Delete => {
                            after.remove(index);
                        }
                        VectorRowAction::Front => {
                            let item = after.remove(index);
                            after.push(item);
                        }
                        VectorRowAction::Back => {
                            let item = after.remove(index);
                            after.insert(0, item);
                        }
                        VectorRowAction::Up => {
                            let next = (index + 1).min(after.len() - 1);
                            after.swap(index, next);
                        }
                        VectorRowAction::Down => after.swap(index, index.saturating_sub(1)),
                        VectorRowAction::Extract | VectorRowAction::Rasterize => {
                            self.promote_vector_shape(
                                doc,
                                layer.id,
                                index,
                                action == VectorRowAction::Rasterize,
                            );
                            return;
                        }
                        VectorRowAction::Copy => {
                            self.store_copied_vector_objects(vec![item.clone()])
                        }
                    }
                    break;
                }
            }
        }
        if before != after {
            let editable: Vec<_> = after
                .iter()
                .filter(|item| item.is_editable())
                .map(|item| item.id)
                .collect();
            if self.select_shape_tool.active_layer_id == Some(layer.id) {
                self.select_shape_tool.prune(&editable);
            }
            self.move_tool.selected_targets.retain(|target| !matches!(*target, MoveTarget::VectorObject { layer_id, item_id } if layer_id == layer.id && !editable.contains(&item_id)));
            self.move_tool.sync_layer_ids_from_targets();
            self.commit_vector_items(
                doc,
                layer.id,
                after,
                Some(before),
                Some("Edit Vector Shape"),
            );
        }
    }

    fn sync_select_shape_scope(&mut self, doc: &DocumentTab) {
        if self.select_shape_tool.active_doc_id != Some(doc.id)
            || self.select_shape_tool.active_layer_id != Some(doc.active_layer_id)
        {
            self.select_shape_tool.active_doc_id = Some(doc.id);
            self.select_shape_tool.active_layer_id = Some(doc.active_layer_id);
            self.select_shape_tool.clear();
            self.select_shape_drag = None;
        }
    }

    /// Apply a rebuilt `Vec<VectorShapeItem>` to `layer_id` with a live re-render and a single
    /// `UndoDelta::VectorLayerPatch` transaction when `before` is supplied and differs.
    fn commit_vector_items(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        after_items: Vec<VectorShapeItem>,
        before_items: Option<Vec<VectorShapeItem>>,
        undo_label: Option<&str>,
    ) {
        self.vector_layers.insert(layer_id, after_items);
        self.rerender_vector_layer(doc, layer_id, before_items, undo_label);
    }

    /// Live preview during a SelectShape drag: re-render without touching history.
    fn preview_vector_items(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        items: Vec<VectorShapeItem>,
    ) {
        self.commit_vector_items(doc, layer_id, items, None, None);
    }

    /// Delete every shape in `selected_ids` on the active Vector Layer as one Undo transaction.
    fn delete_selected_vector_shapes(&mut self, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.sync_select_shape_scope(doc);
        if self.select_shape_tool.selected_ids.is_empty() {
            return;
        }
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NonRasterLayer).to_owned());
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let selected = self.select_shape_tool.selected_ids.clone();
        let after: Vec<VectorShapeItem> = before
            .iter()
            .filter(|item| !selected.contains(&item.id) || !item.is_editable())
            .cloned()
            .collect();
        self.select_shape_tool.selected_ids.clear();
        self.select_shape_tool.drag_mode = SelectShapeDragMode::None;
        self.select_shape_drag = None;
        self.pen_tool.selected_item_idx = None;
        self.pen_tool.selected_node_idx = None;
        self.commit_vector_items(doc, lid, after, Some(before), Some("Delete Vector Shapes"));
    }

    /// Ctrl+A on a Vector Layer with SelectShape active: select every shape.
    fn select_all_vector_shapes(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.sync_select_shape_scope(doc);
        if self.check_vector_edit_target(doc).is_err() {
            return;
        }
        let lid = doc.active_layer_id;
        let ids: Vec<u64> = self
            .vector_layers
            .get(&lid)
            .map(|items| {
                items
                    .iter()
                    .filter(|item| item.is_editable())
                    .map(|item| item.id)
                    .collect()
            })
            .unwrap_or_default();
        self.select_shape_tool.selected_ids = ids;
    }

    /// Ctrl+D: duplicate the selected shapes (+12, +12), select the copies, one Undo transaction.
    fn duplicate_selected_vector_shapes(&mut self, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.sync_select_shape_scope(doc);
        if self.select_shape_tool.selected_ids.is_empty() {
            return;
        }
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NonRasterLayer).to_owned());
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let selected = self.select_shape_tool.selected_ids.clone();
        let mut copies: Vec<VectorShapeItem> = Vec::new();
        let mut new_ids: Vec<u64> = Vec::new();
        for item in before
            .iter()
            .filter(|item| item.is_editable() && selected.contains(&item.id))
        {
            let id = self.alloc_vector_item_id();
            let mut dup = item.clone();
            dup.id = id;
            translate_vector_item(&mut dup, 12.0, 12.0);
            new_ids.push(id);
            copies.push(dup);
        }
        let mut after = before.clone();
        after.extend(copies);
        self.select_shape_tool.selected_ids = new_ids;
        self.commit_vector_items(
            doc,
            lid,
            after,
            Some(before),
            Some("Duplicate Vector Shapes"),
        );
    }

    /// Arrow-key nudge (1 px, or 10 px with Shift) of every selected shape, one Undo transaction.
    fn nudge_selected_vector_shapes(&mut self, state: &AppState, dx: f32, dy: f32) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.sync_select_shape_scope(doc);
        if self.select_shape_tool.selected_ids.is_empty() {
            return;
        }
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            return;
        };
        let before = self.snapshot_vector_items(lid);
        let selected = self.select_shape_tool.selected_ids.clone();
        let mut after = before.clone();
        for item in after
            .iter_mut()
            .filter(|item| item.is_editable() && selected.contains(&item.id))
        {
            translate_vector_item(item, dx, dy);
        }
        self.commit_vector_items(doc, lid, after, Some(before), Some("Nudge Vector Shapes"));
    }

    /// Apply an Inspector action (Fill / Stroke / Width / Arrange / Duplicate / Delete /
    /// To Selection) to every selected shape as one undoable Vector Layer patch.
    fn apply_direct_select_inspector_action(
        &mut self,
        state: &AppState,
        action: DirectSelectInspectorAction,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            return;
        };
        if self.select_shape_tool.selected_nodes.is_empty() {
            return;
        }
        let before = self.snapshot_vector_items(lid);
        let mut items = before.clone();
        let selected = self.select_shape_tool.selected_nodes.clone();
        let mut changed = false;
        let label = match action {
            DirectSelectInspectorAction::ToggleSmooth => {
                for (iid, nidx) in &selected {
                    if let Some(item) = items.iter_mut().find(|it| it.id == *iid) {
                        toggle_node_smooth(item, *nidx);
                        changed = true;
                    }
                }
                "Toggle Node Smooth"
            }
            DirectSelectInspectorAction::SplitSegment => {
                if let Some(&(iid, nidx)) = selected.first()
                    && let Some(item) = items.iter_mut().find(|it| it.id == iid)
                {
                    let seg_count = if item.closed {
                        item.nodes.len()
                    } else {
                        item.nodes.len().saturating_sub(1)
                    };
                    if nidx < seg_count {
                        split_segment_at_midpoint(item, nidx);
                        self.select_shape_tool.selected_nodes = vec![(iid, nidx + 1)];
                        changed = true;
                    }
                }
                "Split Path Segment"
            }
            DirectSelectInspectorAction::ToggleClosed => {
                let mut touched_ids = Vec::new();
                for &(iid, _) in &selected {
                    if !touched_ids.contains(&iid) {
                        touched_ids.push(iid);
                    }
                }
                for iid in touched_ids {
                    if let Some(item) = items.iter_mut().find(|it| it.id == iid)
                        && item.nodes.len() >= 3
                    {
                        item.closed = !item.closed;
                        changed = true;
                    }
                }
                "Toggle Path Closed"
            }
            DirectSelectInspectorAction::DeleteNodes => {
                let mut sorted = selected.clone();
                // Remove highest node index first within each item so indices stay valid
                sorted.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| b.1.cmp(&a.1)));
                for (iid, nidx) in sorted {
                    if let Some(item) = items.iter_mut().find(|it| it.id == iid)
                        && nidx < item.nodes.len()
                    {
                        item.nodes.remove(nidx);
                        changed = true;
                    }
                }
                items.retain(|it| it.is_text() || it.nodes.len() >= 2);
                self.select_shape_tool.selected_nodes.clear();
                "Delete Anchor Node(s)"
            }
        };
        if changed {
            self.vector_layers.insert(lid, items);
            self.rerender_vector_layer(doc, lid, Some(before), Some(label));
        }
    }

    fn nudge_selected_direct_nodes(&mut self, state: &AppState, dx: f32, dy: f32) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            return;
        };
        if self.select_shape_tool.selected_nodes.is_empty() {
            return;
        }
        let before = self.snapshot_vector_items(lid);
        let mut items = before.clone();
        let mut moved = false;
        for &(iid, nidx) in &self.select_shape_tool.selected_nodes {
            if let Some(item) = items.iter_mut().find(|it| it.id == iid)
                && let Some(node) = item.nodes.get_mut(nidx)
            {
                node.pos[0] += dx;
                node.pos[1] += dy;
                node.handle_in[0] += dx;
                node.handle_in[1] += dy;
                node.handle_out[0] += dx;
                node.handle_out[1] += dy;
                moved = true;
            }
        }
        if moved {
            self.vector_layers.insert(lid, items);
            self.rerender_vector_layer(doc, lid, Some(before), Some("Nudge Anchor Node(s)"));
        }
    }

    fn finish_direct_select_drag(&mut self, doc: &DocumentTab) {
        let mode = self.select_shape_tool.direct_drag_mode;
        let before_opt = self.select_shape_tool.direct_drag_before.take();
        let marquee_opt = self.select_shape_tool.direct_marquee.take();
        let additive = self.select_shape_tool.direct_marquee_additive;
        self.select_shape_tool.clear_direct_drag();

        match mode {
            DirectSelectDragMode::MarqueeNodes => {
                if let Some([x0, y0, x1, y1]) = marquee_opt
                    && ((x1 - x0).abs() >= 3.0 || (y1 - y0).abs() >= 3.0)
                    && let Ok(lid) = self.check_vector_edit_target(doc)
                    && let Some(items) = self.vector_layers.get(&lid)
                {
                    let (min_x, max_x) = (x0.min(x1), x0.max(x1));
                    let (min_y, max_y) = (y0.min(y1), y0.max(y1));
                    if !additive {
                        self.select_shape_tool.selected_nodes.clear();
                    }
                    for item in items {
                        if item.is_text() {
                            continue;
                        }
                        for (nidx, node) in item.nodes.iter().enumerate() {
                            if node.pos[0] >= min_x
                                && node.pos[0] <= max_x
                                && node.pos[1] >= min_y
                                && node.pos[1] <= max_y
                            {
                                let key = (item.id, nidx);
                                if !self.select_shape_tool.selected_nodes.contains(&key) {
                                    self.select_shape_tool.selected_nodes.push(key);
                                }
                            }
                        }
                    }
                }
            }
            DirectSelectDragMode::MoveNodes
            | DirectSelectDragMode::HandleIn
            | DirectSelectDragMode::HandleOut => {
                if let Some(before) = before_opt
                    && let Ok(lid) = self.check_vector_edit_target(doc)
                {
                    let after = self.snapshot_vector_items(lid);
                    if before != after {
                        self.rerender_vector_layer(doc, lid, Some(before), Some("Edit Path Nodes"));
                    }
                }
            }
            DirectSelectDragMode::None => {}
        }
    }

    fn apply_select_shape_inspector_action(
        &mut self,
        state: &AppState,
        s: &Strings,
        action: SelectShapeInspectorAction,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        self.sync_select_shape_scope(doc);
        if self.select_shape_tool.selected_ids.is_empty() {
            return;
        }
        let lid = match self.check_vector_edit_target(doc) {
            Ok(lid) => lid,
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
                return;
            }
        };
        if !matches!(action, SelectShapeInspectorAction::SetStrokeWidth(_)) {
            // Commit any in-flight Stroke Width scrub first so it cannot be folded into a
            // different undo transaction (e.g. a delete committed in the same interaction).
            self.flush_vector_width_undo(state);
        }
        match action {
            SelectShapeInspectorAction::Duplicate => {
                self.duplicate_selected_vector_shapes(state, s)
            }
            SelectShapeInspectorAction::Delete => self.delete_selected_vector_shapes(state, s),
            SelectShapeInspectorAction::ToSelection => self.vector_shapes_to_selection(state),
            SelectShapeInspectorAction::SetStrokeWidth(width) => {
                self.apply_selected_vector_stroke_width(doc, lid, width);
            }
            SelectShapeInspectorAction::SetFill(fill) => {
                self.apply_selected_vector_style(doc, lid, "Vector Fill", |item| item.fill = fill);
            }
            SelectShapeInspectorAction::SetStroke(stroke) => {
                self.apply_selected_vector_style(doc, lid, "Vector Stroke", |item| {
                    item.stroke = stroke;
                });
            }
            SelectShapeInspectorAction::BringToFront
            | SelectShapeInspectorAction::Raise
            | SelectShapeInspectorAction::Lower
            | SelectShapeInspectorAction::SendToBack => {
                self.arrange_selected_vector_shapes(doc, lid, action);
            }
        }
    }

    /// Rebuild the selected shapes with `apply` and commit one `VectorLayerPatch` transaction.
    fn apply_selected_vector_style(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        label: &str,
        mut apply: impl FnMut(&mut VectorShapeItem),
    ) {
        let before = self.snapshot_vector_items(layer_id);
        let selected = self.select_shape_tool.selected_ids.clone();
        let mut after = before.clone();
        for item in after
            .iter_mut()
            .filter(|item| item.is_editable() && selected.contains(&item.id))
        {
            apply(item);
        }
        self.commit_vector_items(doc, layer_id, after, Some(before), Some(label));
    }

    /// Inspector Z-order reordering; the relative order inside the selected group is preserved.
    fn arrange_selected_vector_shapes(
        &mut self,
        doc: &DocumentTab,
        layer_id: u64,
        action: SelectShapeInspectorAction,
    ) {
        let before = self.snapshot_vector_items(layer_id);
        let selected = self.select_shape_tool.selected_ids.clone();
        let mut after = before.clone();
        match action {
            SelectShapeInspectorAction::BringToFront => {
                let (chosen, rest): (Vec<VectorShapeItem>, Vec<VectorShapeItem>) = after
                    .into_iter()
                    .partition(|item| selected.contains(&item.id));
                after = rest;
                after.extend(chosen);
            }
            SelectShapeInspectorAction::SendToBack => {
                let (chosen, rest): (Vec<VectorShapeItem>, Vec<VectorShapeItem>) = after
                    .into_iter()
                    .partition(|item| selected.contains(&item.id));
                after = chosen;
                after.extend(rest);
            }
            SelectShapeInspectorAction::Raise => {
                for i in (0..after.len().saturating_sub(1)).rev() {
                    if selected.contains(&after[i].id) && !selected.contains(&after[i + 1].id) {
                        after.swap(i, i + 1);
                    }
                }
            }
            SelectShapeInspectorAction::Lower => {
                for i in 1..after.len() {
                    if selected.contains(&after[i].id) && !selected.contains(&after[i - 1].id) {
                        after.swap(i - 1, i);
                    }
                }
            }
            _ => {}
        }
        self.commit_vector_items(
            doc,
            layer_id,
            after,
            Some(before),
            Some("Arrange Vector Shapes"),
        );
    }

    /// Live Stroke Width edit; coalesced into one undo entry via [`Self::flush_vector_width_undo`].
    fn apply_selected_vector_stroke_width(&mut self, doc: &DocumentTab, layer_id: u64, width: f32) {
        let width = width.clamp(1.0, 64.0);
        if self
            .vector_width_undo
            .as_ref()
            .is_none_or(|(doc_id, lid, _)| *doc_id != doc.id || *lid != layer_id)
        {
            let before = self.snapshot_vector_items(layer_id);
            self.vector_width_undo = Some((doc.id, layer_id, before));
        }
        let selected = self.select_shape_tool.selected_ids.clone();
        let mut after = self.snapshot_vector_items(layer_id);
        for item in after
            .iter_mut()
            .filter(|item| item.is_editable() && selected.contains(&item.id))
        {
            item.stroke_width = width;
        }
        self.preview_vector_items(doc, layer_id, after);
    }

    /// Commit an in-flight Stroke Width scrub as a single Undo transaction once the pointer is up.
    fn flush_vector_width_undo(&mut self, state: &AppState) {
        let Some((doc_id, layer_id, before)) = self.vector_width_undo.take() else {
            return;
        };
        let Some(doc) = state.active_document().filter(|doc| doc.id == doc_id) else {
            return;
        };
        let after = self.snapshot_vector_items(layer_id);
        self.commit_vector_items(
            doc,
            layer_id,
            after,
            Some(before),
            Some("Vector Stroke Width"),
        );
    }

    /// "To Selection": rasterize the selected shapes into the pixel `SelectionMask` (undoable).
    fn vector_shapes_to_selection(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            return;
        };
        let selected = self.select_shape_tool.selected_ids.clone();
        let picked: Vec<VectorShapeItem> = self
            .snapshot_vector_items(lid)
            .into_iter()
            .filter(|item| item.is_editable() && selected.contains(&item.id))
            .collect();
        if picked.is_empty() {
            return;
        }
        let mask = rasterize_vector_items_to_selection_mask_with_text(
            &picked,
            doc.width,
            doc.height,
            rasterize_vector_text_item,
        );
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|mask| mask.raw_mask().to_vec());
        let after = Some(mask.raw_mask().to_vec());
        self.selections_by_doc.insert(doc.id, mask);
        self.last_deselected_by_doc.remove(&doc.id);
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Vector Shapes to Selection",
            doc.width,
            doc.height,
            before,
            after,
        );
    }

    /// Ctrl+C on a Vector Layer: snapshot the selected shapes into the internal clipboards.
    /// Copy selected vector paths/objects from Path Selection, Direct Selection, or Move Tool
    /// (including cross-layer `MoveTarget::VectorObject` selections) into the internal vector clipboard.
    /// Returns `true` if vector objects were copied.
    fn copy_selected_vector_objects(&mut self, state: &AppState) -> bool {
        let Some(doc) = state.active_document() else {
            return false;
        };
        let mut collected: Vec<VectorShapeItem> = Vec::new();
        match state.active_tool {
            ToolId::SelectShape => {
                self.sync_select_shape_scope(doc);
                if let Ok(lid) = self.check_vector_edit_target(doc) {
                    let ids = self.selected_shape_ids_in_layer(lid, ToolId::SelectShape);
                    if !ids.is_empty() {
                        collected = self
                            .snapshot_vector_items(lid)
                            .into_iter()
                            .filter(|it| it.is_editable() && ids.contains(&it.id))
                            .collect();
                    }
                }
            }
            ToolId::Move => {
                for &t in &self.move_tool.selected_targets {
                    match t {
                        MoveTarget::VectorObject { layer_id, item_id } => {
                            if let Some(it) = self
                                .vector_layers
                                .get(&layer_id)
                                .and_then(|list| list.iter().find(|i| i.id == item_id))
                            {
                                collected.push(it.clone());
                            }
                        }
                        MoveTarget::Layer(layer_id) => {
                            if doc
                                .layers
                                .iter()
                                .find(|l| l.id == layer_id)
                                .is_some_and(|l| l.kind == LayerNodeKind::Vector)
                                && let Some(list) = self.vector_layers.get(&layer_id)
                            {
                                collected.extend(list.iter().cloned());
                            }
                        }
                    }
                }
            }
            _ => {}
        }
        if collected.is_empty() {
            return false;
        }
        self.store_copied_vector_objects(collected);
        true
    }

    fn store_copied_vector_objects(&mut self, collected: Vec<VectorShapeItem>) {
        let count = collected.len();
        // Also publish a tightly-cropped raster preview of the copied vector objects to the OS
        // clipboard: (1) guarantees egui-winit emits Event::PasteImage on Ctrl+V even if OS
        // clipboard was empty, and (2) lets users paste copied vector shapes into external apps.
        let ids: Vec<u64> = collected.iter().map(|it| it.id).collect();
        if let Some([min_x, min_y, max_x, max_y]) = combined_vector_bounds(&collected, &ids) {
            let ox = min_x.floor() as i32;
            let oy = min_y.floor() as i32;
            let pw = ((max_x.ceil() as i32) - ox).clamp(1, 4096) as u32;
            let ph = ((max_y.ceil() as i32) - oy).clamp(1, 4096) as u32;
            let shifted: Vec<VectorShapeItem> = collected
                .iter()
                .map(|it| {
                    let mut c = it.clone();
                    translate_vector_item(&mut c, -(ox as f32), -(oy as f32));
                    c
                })
                .collect();
            let rgba =
                render_vector_layer_rgba_with_text(&shifted, pw, ph, rasterize_vector_text_item);
            self.clipboard
                .set_image(painter_core::engine::ClipboardImage {
                    width: pw,
                    height: ph,
                    origin_x: ox,
                    origin_y: oy,
                    rgba,
                });
        }
        self.vector_clipboard = collected;
        self.last_clipboard_is_vector = true;
        self.vector_paste_step = 0;
        self.status_notice = Some(format!("Copied {count} vector object(s)"));
    }

    /// Cut selected vector objects/paths (supports both `SelectShape` and cross-layer `MoveTool`
    /// `MoveTarget::VectorObject` selections) as a single Undo transaction.
    fn cut_selected_vector_objects(&mut self, state: &AppState, s: &Strings) -> bool {
        let Some(doc) = state.active_document() else {
            return false;
        };
        if !self.copy_selected_vector_objects(state) {
            return false;
        }
        if state.active_tool == ToolId::SelectShape {
            if self.select_shape_tool.mode == PathSelectMode::DirectSelection {
                self.select_shape_tool.selected_ids =
                    self.selected_shape_ids_in_layer(doc.active_layer_id, ToolId::SelectShape);
                self.select_shape_tool.selected_nodes.clear();
            }
            self.delete_selected_vector_shapes(state, s);
            return true;
        }
        if state.active_tool == ToolId::Move {
            let mut by_layer: HashMap<u64, Vec<u64>> = HashMap::new();
            for &t in &self.move_tool.selected_targets {
                match t {
                    MoveTarget::VectorObject { layer_id, item_id } => {
                        by_layer.entry(layer_id).or_default().push(item_id);
                    }
                    MoveTarget::Layer(layer_id) => {
                        if doc
                            .layers
                            .iter()
                            .find(|l| l.id == layer_id)
                            .is_some_and(|l| l.kind == LayerNodeKind::Vector)
                            && let Some(list) = self.vector_layers.get(&layer_id)
                        {
                            by_layer
                                .entry(layer_id)
                                .or_default()
                                .extend(list.iter().map(|i| i.id));
                        }
                    }
                }
            }
            if by_layer.is_empty() {
                return false;
            }
            let mut deltas = Vec::new();
            for (lid, rem_ids) in by_layer {
                if doc
                    .layers
                    .iter()
                    .find(|layer| layer.id == lid)
                    .is_some_and(|layer| Self::is_layer_effectively_locked_in(&doc.layers, layer))
                {
                    continue;
                }
                let before = self.snapshot_vector_items(lid);
                let after: Vec<VectorShapeItem> = before
                    .iter()
                    .filter(|it| !it.is_editable() || !rem_ids.contains(&it.id))
                    .cloned()
                    .collect();
                if before != after {
                    self.vector_layers.insert(lid, after.clone());
                    let rendered = render_vector_layer_rgba_with_text(
                        &after,
                        doc.width,
                        doc.height,
                        rasterize_vector_text_item,
                    );
                    self.layer_pixels
                        .insert(lid, (doc.width, doc.height, rendered));
                    self.reupload_layer_texture_full(lid);
                    deltas.push(UndoDelta::VectorLayerPatch {
                        doc_id: doc.id,
                        layer_id: lid,
                        before,
                        after,
                    });
                }
            }
            self.move_tool
                .selected_targets
                .retain(|t| !matches!(t, MoveTarget::VectorObject { .. }));
            self.move_tool.sync_layer_ids_from_targets();
            if !deltas.is_empty() {
                self.push_history(HistoryTransaction {
                    doc_id: doc.id,
                    label: "Cut Vector Object(s)".to_owned(),
                    deltas,
                });
                self.dispatch(AppCommand::MarkDirty { id: doc.id });
            }
            return true;
        }
        false
    }

    /// Paste internal vector clipboard onto a newly created Vector layer, centered on the document
    /// for `Ctrl+V` (or preserving exact coordinates for `Ctrl+Shift+V` Paste in Place), and
    /// immediately select the pasted objects.
    fn paste_vector_shapes_ex(&mut self, state: &AppState, paste_in_place: bool) -> bool {
        if state.active_document().is_none() || self.vector_clipboard.is_empty() {
            return false;
        }
        let (work_doc, lid) = {
            self.dispatch(AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Vector,
                name: Some("Pasted Vector".to_owned()),
                parent_id: None,
            });
            let snap = self.host.core.latest_snapshot();
            let Some(udoc) = snap.active_document().cloned() else {
                return false;
            };
            let new_lid = udoc.active_layer_id;
            (udoc, new_lid)
        };

        let before = self.snapshot_vector_items(lid);
        let clipboard = self.vector_clipboard.clone();
        let (dx, dy) = if paste_in_place {
            (0.0, 0.0)
        } else {
            let clip_ids: Vec<u64> = clipboard.iter().map(|it| it.id).collect();
            if let Some([min_x, min_y, max_x, max_y]) =
                combined_vector_bounds(&clipboard, &clip_ids)
            {
                let cx = (min_x + max_x) * 0.5;
                let cy = (min_y + max_y) * 0.5;
                (
                    work_doc.width as f32 * 0.5 - cx,
                    work_doc.height as f32 * 0.5 - cy,
                )
            } else {
                (0.0, 0.0)
            }
        };

        let mut after = before.clone();
        let mut new_ids = Vec::with_capacity(clipboard.len());
        for source in clipboard {
            let id = self.alloc_vector_item_id();
            let mut copy = source;
            copy.id = id;
            if dx.abs() > 0.01 || dy.abs() > 0.01 {
                translate_vector_item(&mut copy, dx, dy);
            }
            new_ids.push(id);
            after.push(copy);
        }
        self.select_shape_tool.selected_ids = new_ids.clone();
        self.select_shape_tool.selected_nodes.clear();
        self.move_tool.set_targets(
            new_ids
                .iter()
                .map(|&item_id| MoveTarget::VectorObject {
                    layer_id: lid,
                    item_id,
                })
                .collect(),
        );
        self.commit_vector_items(
            &work_doc,
            lid,
            after,
            Some(before),
            Some("Paste Vector Object(s)"),
        );
        self.status_notice = Some(format!("Pasted {} vector object(s)", new_ids.len()));
        true
    }

    /// Live marquee selection during a rubber-band drag (updates the selection optimistically).
    fn apply_select_shape_marquee(&mut self, doc: &DocumentTab, rect: [f32; 4], additive: bool) {
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            return;
        };
        let Some(items) = self.vector_layers.get(&lid) else {
            return;
        };
        let hits: Vec<u64> = items
            .iter()
            .filter(|item| item_intersects_rect(item, rect))
            .map(|item| item.id)
            .collect();
        if additive {
            for id in hits {
                if !self.select_shape_tool.selected_ids.contains(&id) {
                    self.select_shape_tool.selected_ids.push(id);
                }
            }
        } else {
            self.select_shape_tool.selected_ids = hits;
        }
    }

    /// Commit (or cancel) the in-flight SelectShape/vector-Move drag at mouse-up.
    fn finish_select_shape_drag(&mut self, state: &AppState, s: &Strings) {
        let Some(sess) = self.select_shape_drag.take() else {
            self.select_shape_tool.drag_mode = SelectShapeDragMode::None;
            return;
        };
        self.select_shape_tool.drag_mode = SelectShapeDragMode::None;
        let Some(doc) = state.active_document().filter(|doc| doc.id == sess.doc_id) else {
            return;
        };
        match sess.mode {
            SelectShapeDragMode::MarqueeSelect => {
                // Rubber-band selection is applied live; re-apply once with the final
                // pointer position so the drop-frame movement is not lost.
                if let Some(cur) = self.cursor_canvas_pos {
                    let rect = [
                        sess.start_doc[0].min(cur.x),
                        sess.start_doc[1].min(cur.y),
                        sess.start_doc[0].max(cur.x),
                        sess.start_doc[1].max(cur.y),
                    ];
                    self.apply_select_shape_marquee(doc, rect, sess.additive);
                }
            }
            SelectShapeDragMode::Move
            | SelectShapeDragMode::Scale
            | SelectShapeDragMode::Rotate => {
                let after_items = self
                    .vector_layers
                    .get(&sess.layer_id)
                    .cloned()
                    .unwrap_or_default();
                if after_items != sess.before_items {
                    let label = match sess.mode {
                        SelectShapeDragMode::Move => "Move Vector Shapes",
                        SelectShapeDragMode::Scale => "Scale Vector Shapes",
                        SelectShapeDragMode::Rotate => "Rotate Vector Shapes",
                        _ => "Transform Vector Shapes",
                    };
                    self.commit_vector_items(
                        doc,
                        sess.layer_id,
                        after_items,
                        Some(sess.before_items),
                        Some(label),
                    );
                }
            }
            SelectShapeDragMode::None => {}
        }
        let _ = s;
    }

    /// Hover cursor for the SelectShape tool over a Vector Layer.
    fn select_shape_hover_cursor(
        &self,
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
        dragging: bool,
    ) -> egui::CursorIcon {
        use egui::CursorIcon;
        if self.check_vector_edit_target(doc).is_err() {
            return CursorIcon::NotAllowed;
        }
        if let Some(sess) = self.select_shape_drag.as_ref() {
            if let Some(handle) = sess.handle {
                return cursor_for_transform_handle(handle);
            }
            return CursorIcon::Grabbing;
        }
        let lid = doc.active_layer_id;
        let selected = &self.select_shape_tool.selected_ids;
        if !selected.is_empty()
            && let Some(items) = self.vector_layers.get(&lid)
            && let Some(bounds) = combined_vector_bounds(items, selected)
            && let Some(handle) = hit_test_selection_handles(tf, bounds, pointer, 9.0)
        {
            return cursor_for_transform_handle(handle);
        }
        if let Some(items) = self.vector_layers.get(&lid)
            && hit_test_vector_item(tf, items, pointer, 9.0).is_some()
        {
            return if dragging {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            };
        }
        CursorIcon::Default
    }

    /// Begin a SelectShape drag (scale / rotate / move / marquee) on mouse-down.
    #[allow(clippy::too_many_arguments)]
    fn begin_select_shape_drag(
        &mut self,
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
        doc_pt: [f32; 2],
        shift_down: bool,
        alt_down: bool,
        s: &Strings,
    ) {
        self.sync_select_shape_scope(doc);
        let Ok(lid) = self.check_vector_edit_target(doc) else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NonRasterLayer).to_owned());
            return;
        };
        let selected = self.select_shape_tool.selected_ids.clone();
        let items_snapshot = self.snapshot_vector_items(lid);

        // 1. Transform handles of the shared bounding box win over shape bodies.
        if !selected.is_empty()
            && let Some(bounds) = combined_vector_bounds(&items_snapshot, &selected)
            && let Some(handle) = hit_test_selection_handles(tf, bounds, pointer, 9.0)
        {
            let (min_x, min_y, max_x, max_y) = (bounds[0], bounds[1], bounds[2], bounds[3]);
            let center: [f32; 2] = [(min_x + max_x) * 0.5, (min_y + max_y) * 0.5];
            let (mode, pivot, scale_axis) = match handle {
                TransformHandle::Rotate => {
                    self.select_shape_tool.drag_mode = SelectShapeDragMode::Rotate;
                    (SelectShapeDragMode::Rotate, center, (true, true))
                }
                TransformHandle::Scale(scale_handle) => {
                    // Alt scales from the bounds center, otherwise from the opposite handle.
                    let pivot = if alt_down {
                        center
                    } else {
                        let opposite = match scale_handle {
                            ScaleHandle::N => ScaleHandle::S,
                            ScaleHandle::NE => ScaleHandle::SW,
                            ScaleHandle::E => ScaleHandle::W,
                            ScaleHandle::SE => ScaleHandle::NW,
                            ScaleHandle::S => ScaleHandle::N,
                            ScaleHandle::SW => ScaleHandle::NE,
                            ScaleHandle::W => ScaleHandle::E,
                            ScaleHandle::NW => ScaleHandle::SE,
                        };
                        opposite.point(bounds)
                    };
                    self.select_shape_tool.drag_mode = SelectShapeDragMode::Scale;
                    (SelectShapeDragMode::Scale, pivot, scale_handle.axis())
                }
            };
            self.select_shape_drag = Some(SelectShapeDragSession {
                mode,
                doc_id: doc.id,
                layer_id: lid,
                start_doc: doc_pt,
                before_items: items_snapshot,
                start_bounds: bounds,
                pivot,
                start_angle: (doc_pt[1] - pivot[1]).atan2(doc_pt[0] - pivot[0]),
                scale_axis,
                handle: Some(handle),
                additive: shift_down,
                marquee: None,
            });
            return;
        }

        // 2. Shape body: select (Shift toggles) and start a Move drag.
        if let Some(idx) = hit_test_vector_item(tf, &items_snapshot, pointer, 9.0) {
            let Some(hit_item) = items_snapshot.get(idx) else {
                return;
            };
            let hit_id = hit_item.id;
            if shift_down {
                if let Some(pos) = selected.iter().position(|&id| id == hit_id) {
                    self.select_shape_tool.selected_ids.remove(pos);
                    return;
                }
                self.select_shape_tool.selected_ids.push(hit_id);
            } else if !selected.contains(&hit_id) {
                self.select_shape_tool.selected_ids = vec![hit_id];
            }
            self.select_shape_tool.drag_mode = SelectShapeDragMode::Move;
            self.select_shape_drag = Some(SelectShapeDragSession {
                mode: SelectShapeDragMode::Move,
                doc_id: doc.id,
                layer_id: lid,
                start_doc: doc_pt,
                before_items: items_snapshot,
                start_bounds: [0.0; 4],
                pivot: [0.0, 0.0],
                start_angle: 0.0,
                scale_axis: (true, true),
                handle: None,
                additive: false,
                marquee: None,
            });
            return;
        }

        // 3. Empty canvas: rubber-band marquee select.
        if !shift_down {
            self.select_shape_tool.selected_ids.clear();
        }
        self.select_shape_tool.drag_mode = SelectShapeDragMode::MarqueeSelect;
        self.select_shape_drag = Some(SelectShapeDragSession {
            mode: SelectShapeDragMode::MarqueeSelect,
            doc_id: doc.id,
            layer_id: lid,
            start_doc: doc_pt,
            before_items: items_snapshot,
            start_bounds: [0.0; 4],
            pivot: [0.0, 0.0],
            start_angle: 0.0,
            scale_axis: (true, true),
            handle: None,
            additive: shift_down,
            marquee: Some([doc_pt[0], doc_pt[1], doc_pt[0], doc_pt[1]]),
        });
    }

    /// Apply one frame of an in-flight SelectShape drag (scale / rotate / move / marquee).
    fn update_select_shape_drag(
        &mut self,
        state: &AppState,
        doc: &DocumentTab,
        zoom: f32,
        doc_pt: [f32; 2],
        shift_down: bool,
    ) {
        let Some(sess) = self.select_shape_drag.as_ref() else {
            return;
        };
        let mode = sess.mode;
        let layer_id = sess.layer_id;
        let pivot = sess.pivot;
        let start_doc = sess.start_doc;
        let start_bounds = sess.start_bounds;
        let start_angle = sess.start_angle;
        let scale_axis = sess.scale_axis;
        let additive = sess.additive;
        let before = sess.before_items.clone();
        let selected = self.select_shape_tool.selected_ids.clone();

        if mode == SelectShapeDragMode::MarqueeSelect {
            let rect = [
                start_doc[0].min(doc_pt[0]),
                start_doc[1].min(doc_pt[1]),
                start_doc[0].max(doc_pt[0]),
                start_doc[1].max(doc_pt[1]),
            ];
            if let Some(sess_mut) = self.select_shape_drag.as_mut() {
                sess_mut.marquee = Some(rect);
            }
            self.apply_select_shape_marquee(doc, rect, additive);
            return;
        }
        if mode == SelectShapeDragMode::None {
            return;
        }

        // Compute snapped translation once for all selected vector items (with Smart Guides!)
        let (snapped_move_dx, snapped_move_dy) = if mode == SelectShapeDragMode::Move {
            let mut raw_dx = doc_pt[0] - start_doc[0];
            let mut raw_dy = doc_pt[1] - start_doc[1];
            if shift_down {
                if raw_dx.abs() >= raw_dy.abs() {
                    raw_dy = 0.0;
                } else {
                    raw_dx = 0.0;
                }
            }
            let moving_rect = RectF::from_min_max(
                start_bounds[0],
                start_bounds[1],
                start_bounds[2],
                start_bounds[3],
            );
            let mut siblings: Vec<RectF> = before
                .iter()
                .filter(|it| !selected.contains(&it.id))
                .filter_map(|it| it.bounds())
                .map(|b| RectF::from_min_max(b[0], b[1], b[2], b[3]))
                .collect();
            siblings.extend(self.collect_sibling_layer_rects(doc, &[layer_id]));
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
            let res = snap_rect_translation(moving_rect, raw_dx, raw_dy, &sctx);
            self.active_smart_guides = res.smart_guides;
            (res.dx, res.dy)
        } else {
            self.active_smart_guides.clear();
            (0.0, 0.0)
        };

        // Derive the transformed item set from the drag-start snapshot (idempotent per frame).
        let mut computed = before.clone();
        for item in computed.iter_mut() {
            if !selected.contains(&item.id) {
                continue;
            }
            match mode {
                SelectShapeDragMode::Move => {
                    translate_vector_item(item, snapped_move_dx, snapped_move_dy);
                }
                SelectShapeDragMode::Scale => {
                    let mut sx = (doc_pt[0] - pivot[0]) / (start_doc[0] - pivot[0]);
                    let mut sy = (doc_pt[1] - pivot[1]) / (start_doc[1] - pivot[1]);
                    if !sx.is_finite() || sx.abs() < 0.01 {
                        sx = 0.01;
                    }
                    if !sy.is_finite() || sy.abs() < 0.01 {
                        sy = 0.01;
                    }
                    // Shift keeps the original aspect ratio (uniform scale).
                    if shift_down {
                        let w = (start_bounds[2] - start_bounds[0]).abs();
                        let h = (start_bounds[3] - start_bounds[1]).abs();
                        let uniform = if !scale_axis.0 {
                            sy
                        } else if !scale_axis.1 || w >= h {
                            sx
                        } else {
                            sy
                        };
                        sx = uniform;
                        sy = uniform;
                    } else {
                        // Edge handles only resize their own axis.
                        if !scale_axis.0 {
                            sx = 1.0;
                        }
                        if !scale_axis.1 {
                            sy = 1.0;
                        }
                    }
                    scale_vector_item(item, pivot, sx, sy);
                }
                SelectShapeDragMode::Rotate => {
                    let mut angle =
                        (doc_pt[1] - pivot[1]).atan2(doc_pt[0] - pivot[0]) - start_angle;
                    if shift_down {
                        let step = std::f32::consts::PI / 12.0; // 15°
                        angle = (angle / step).round() * step;
                    }
                    rotate_vector_item(item, pivot, angle);
                }
                SelectShapeDragMode::MarqueeSelect | SelectShapeDragMode::None => {}
            }
        }

        // Live preview (no history entry); the drag-stop handler commits the Undo patch.
        self.preview_vector_items(doc, layer_id, computed);
    }

    fn commit_vector_or_paint_item(
        &mut self,
        doc: &DocumentTab,
        item: VectorShapeItem,
        label: &str,
        s: &Strings,
    ) {
        match self.check_shape_or_pen_target(doc) {
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
            }
            Ok(LayerNodeKind::Vector) => {
                let lid = doc.active_layer_id;
                let before = self.snapshot_vector_items(lid);
                let items = self.vector_layers.entry(lid).or_default();
                items.push(item);
                let new_idx = items.len().saturating_sub(1);
                let new_id = items[new_idx].id;
                self.pen_tool.selected_item_idx = Some(new_idx);
                self.pen_tool.selected_node_idx = None;
                // Keep the object-level selection in sync with the freshly committed shape.
                self.select_shape_tool.active_doc_id = Some(doc.id);
                self.select_shape_tool.active_layer_id = Some(lid);
                self.select_shape_tool.selected_ids = vec![new_id];
                self.select_shape_tool.drag_mode = SelectShapeDragMode::None;
                self.rerender_vector_layer(doc, lid, Some(before), Some(label));
            }
            Ok(LayerNodeKind::Paint) => {
                let lid = doc.active_layer_id;
                let alpha_locked = doc
                    .layers
                    .iter()
                    .find(|l| l.id == lid)
                    .is_some_and(|l| l.alpha_locked);
                let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                let buf = &mut self
                    .layer_pixels
                    .entry(lid)
                    .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                    .2;
                let sel_ref = self.selections_by_doc.get(&doc.id);
                if let Some(undo) = rasterize_vector_item_rgba(
                    doc.id,
                    lid,
                    &item,
                    buf,
                    doc.width,
                    doc.height,
                    sel_ref,
                    alpha_locked,
                ) {
                    let dirty = undo.rect;
                    self.update_layer_texture_partial(lid, dirty);
                    self.push_pixel_undo(label, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            Ok(_) => {}
        }
    }

    fn commit_pen_draft(&mut self, doc: &DocumentTab, state: &AppState, closed: bool, s: &Strings) {
        let id = self.alloc_vector_item_id();
        if let Some(item) =
            self.pen_tool
                .build_draft_item(id, closed, state.fg_color, state.bg_color)
        {
            self.pen_tool.clear_draft();
            self.commit_vector_or_paint_item(doc, item, "Pen Path", s);
        } else {
            self.pen_tool.clear_draft();
        }
    }

    fn record_recent_file(&mut self, path: &Path) {
        let pb = path.canonicalize().unwrap_or_else(|_| path.to_path_buf());
        self.recent_files.retain(|p| p != &pb);
        self.recent_files.insert(0, pb);
        self.recent_files.truncate(10);
        self.persist_recent_files();
    }

    fn persist_recent_files(&self) {
        let directory = &self.host.paths.config_dir;
        let path = directory.join("recent_files.json");
        let temporary = directory.join(format!("recent_files.{}.tmp", std::process::id()));
        let result = (|| -> std::io::Result<()> {
            std::fs::create_dir_all(directory)?;
            std::fs::write(&temporary, serde_json::to_vec(&self.recent_files)?)?;
            std::fs::rename(&temporary, path)
        })();
        if let Err(error) = result {
            let _ = std::fs::remove_file(&temporary);
            eprintln!("Could not save recent files: {error}");
        }
    }

    fn open_recent_file(&mut self, path: &Path, strings: &Strings) {
        let state = self.host.core.latest_snapshot();
        let already_open = state.documents.iter().rev().find(|doc| {
            doc.file_path
                .as_deref()
                .or(doc.import_path.as_deref())
                .is_some_and(|source| {
                    Path::new(source) == path
                        || std::fs::canonicalize(source).is_ok_and(|source| source == path)
                })
        });
        if let Some(doc) = already_open {
            self.dispatch(AppCommand::SelectDocument { id: Some(doc.id) });
            self.record_recent_file(path);
        } else if matches!(path.try_exists(), Ok(false)) {
            self.recent_files.retain(|entry| entry != path);
            self.persist_recent_files();
            self.status_notice = Some(format!("{}: {}", strings.recent_missing, path.display()));
        } else {
            self.open_path_into_workspace(path);
        }
    }

    fn copy_active(&mut self, state: &AppState, merged: bool, s: &Strings) -> bool {
        if !merged && self.copy_selected_vector_objects(state) {
            return true;
        }
        let Some(doc) = state.active_document() else {
            return false;
        };
        let sel = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty());
        let target_lid = if state.active_tool == ToolId::Move {
            self.move_tool
                .selected_targets
                .iter()
                .find_map(|t| match *t {
                    MoveTarget::Layer(lid) => Some(lid),
                    MoveTarget::VectorObject { .. } => None,
                })
                .unwrap_or(doc.active_layer_id)
        } else {
            doc.active_layer_id
        };
        let src_buf = if merged {
            self.composite_doc_buffer(doc)
        } else {
            self.snapshot_layer_pixels(doc, target_lid)
        };
        if let Some(clip) = copy_region_rgba(&src_buf, doc.width, doc.height, sel) {
            self.clipboard.set_image(clip);
            self.last_clipboard_is_vector = false;
            self.status_notice = Some(if merged {
                s.menu_copy_merged.to_owned()
            } else {
                s.menu_copy.to_owned()
            });
            true
        } else {
            self.status_notice = Some("Nothing to copy in selected area".to_owned());
            false
        }
    }

    fn cut_active(&mut self, state: &AppState, s: &Strings) {
        if self.cut_selected_vector_objects(state, s) {
            return;
        }
        if self.copy_active(state, false, s) {
            self.clear_active_layer_pixels(state, s);
        }
    }

    fn paste_from_clipboard(&mut self, state: &AppState, into_selection: bool, s: &Strings) {
        // If a Floating Paste / Free Transform is already active, commit it first so repeated
        // Ctrl+V acts as a smooth "stamp & place next" workflow without losing prior placement.
        if self.free_transform.is_some() {
            self.commit_free_transform();
        }
        if self.last_clipboard_is_vector && self.clipboard.has_external_image_update() {
            self.last_clipboard_is_vector = false;
        }
        if self.last_clipboard_is_vector
            && !self.vector_clipboard.is_empty()
            && self.paste_vector_shapes_ex(state, into_selection)
        {
            if !into_selection
                && let Some(doc) = state.active_document()
                && self.selections_by_doc.remove(&doc.id).is_some()
            {
                self.invalidate_quick_mask_texture(doc.id);
            }
            self.move_tool.show_transform_controls = true;
            if state.active_tool != ToolId::Move {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Move });
            }
            return;
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(clip) = self.clipboard.get_image() else {
            self.status_notice = Some(s.clipboard_empty.to_owned());
            return;
        };

        let has_sel = self.has_active_selection(doc.id);
        let can_paint_active = resolve_apply_targets(
            doc,
            default_apply_options(has_sel, false),
            OperationKind::PixelPaint,
            has_sel,
            false,
        );

        let (work_doc, target_lid) = match can_paint_active {
            Ok(_) => (doc.clone(), doc.active_layer_id),
            Err(reason) if into_selection => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
                return;
            }
            Err(_) => {
                // Active layer is non-raster (Vector/Group) or locked: auto-create a Paint layer
                // so Ctrl+V still opens an interactive Floating Paste frame smoothly.
                self.dispatch(AppCommand::AddLayer {
                    name: Some("Pasted Layer".to_owned()),
                });
                let updated = self.host.core.latest_snapshot();
                let Some(udoc) = updated.active_document().cloned() else {
                    return;
                };
                let new_lid = udoc.active_layer_id;
                (udoc, new_lid)
            }
        };

        let byte_len = (work_doc.width as usize) * (work_doc.height as usize) * 4;
        let buf = &self
            .layer_pixels
            .entry(target_lid)
            .or_insert_with(|| (work_doc.width, work_doc.height, vec![0u8; byte_len]))
            .2;
        let sel_ref = self.selections_by_doc.get(&work_doc.id);
        let (ox, oy) = if into_selection {
            if let Some(b) = sel_ref.and_then(|m| m.bounds()) {
                (
                    b.x0 as i32 + (b.width() as i32 - clip.width as i32) / 2,
                    b.y0 as i32 + (b.height() as i32 - clip.height as i32) / 2,
                )
            } else {
                (clip.origin_x, clip.origin_y)
            }
        } else {
            // Standard Paste (Ctrl+V): always center on the image
            (
                (work_doc.width as i32 - clip.width as i32) / 2,
                (work_doc.height as i32 - clip.height as i32) / 2,
            )
        };

        let clip_mask = if into_selection { sel_ref } else { None };
        let label = if into_selection {
            s.menu_paste_into_selection
        } else {
            s.menu_paste
        };
        if let Some(sess) = FloatingTransformSession::from_pasted_rgba(
            work_doc.id,
            target_lid,
            work_doc.width,
            work_doc.height,
            buf,
            &clip.rgba,
            clip.width,
            clip.height,
            ox,
            oy,
            clip_mask,
        ) {
            // Release any prior selection and switch to Move tool so focus shifts cleanly to the
            // newly pasted floating object (except Paste Into Selection, which keeps its clip mask).
            if !into_selection && self.selections_by_doc.remove(&work_doc.id).is_some() {
                self.invalidate_quick_mask_texture(work_doc.id);
            }
            self.select_shape_tool.selected_ids.clear();
            self.select_shape_tool.selected_nodes.clear();
            self.move_tool
                .set_targets(vec![MoveTarget::Layer(target_lid)]);
            if state.active_tool != ToolId::Move {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Move });
            }
            self.free_transform = Some(FreeTransformState::new_pasted(sess, label));
            self.update_free_transform_preview();
            self.status_notice = Some(if into_selection {
                "Floating Paste Into Selection — drag/scale/rotate, Enter to apply, Esc to cancel"
                    .to_owned()
            } else {
                "Floating Paste — drag/scale/rotate, Enter to apply, To Layer to promote, Esc to cancel"
                    .to_owned()
            });
        }
    }

    fn new_document_from_clipboard(&mut self, ctx: &Context, s: &Strings) {
        let Some(clip) = self.clipboard.get_image() else {
            self.status_notice = Some(s.clipboard_empty.to_owned());
            return;
        };
        let layer = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Clipboard", None);
        self.dispatch(AppCommand::OpenDocument {
            title: "Clipboard".to_owned(),
            width: clip.width,
            height: clip.height,
            dpi: 72,
            file_path: None,
            import_path: None,
            background_rgba: Some([0, 0, 0, 0]),
            layers: vec![layer],
        });
        let updated = self.host.core.latest_snapshot();
        if let Some(doc) = updated.active_document() {
            let lid = doc.active_layer_id;
            self.layer_pixels
                .insert(lid, (clip.width, clip.height, clip.rgba));
            self.reupload_layer_texture_full(lid);
            self.fit_doc_to_size(ctx, doc.id, clip.width, clip.height);
        }
    }

    fn open_define_pattern_dialog(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let composite = self.composite_doc_buffer(doc);
        let sel = self.selections_by_doc.get(&doc.id);
        let id = format!(
            "user_pat_{}",
            REQ_SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        );
        let next_idx = self.patterns.iter().filter(|p| !p.builtin).count() + 1;
        let default_name = format!("Pattern {next_idx}");
        if let Some(tile) = PatternTile::define_from_rgba(
            id,
            default_name.clone(),
            &composite,
            doc.width,
            doc.height,
            sel,
            256,
        ) {
            let dlg = DefinePatternDialogState::open(default_name, tile.width, tile.height);
            self.active_define_pattern_dialog = Some((dlg, tile, None));
        } else {
            self.status_notice = Some("Cannot define pattern from an empty region".to_owned());
        }
    }

    fn open_edit_fill_dialog(&mut self, state: &AppState) {
        if state.active_document().is_none() {
            return;
        }
        let default_pat_id = self
            .patterns
            .first()
            .map(|p| p.id.clone())
            .unwrap_or_default();
        self.active_edit_fill_dialog =
            Some(EditFillDialogState::open(state.fg_color, default_pat_id));
    }

    fn apply_edit_fill_from_dialog(
        &mut self,
        state: &AppState,
        dlg: &EditFillDialogState,
        s: &Strings,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        if let Err(reason) = resolve_apply_targets(
            doc,
            default_apply_options(has_sel, state.quick_mask),
            OperationKind::PixelPaint,
            has_sel,
            state.quick_mask,
        ) {
            self.status_notice = Some(block_reason_message(s, reason).to_owned());
            return;
        }

        let content = match dlg.content {
            UiEditFillContent::Foreground => EditFillContent::Foreground,
            UiEditFillContent::Background => EditFillContent::Background,
            UiEditFillContent::Color => EditFillContent::Color(dlg.custom_color),
            UiEditFillContent::ContentAware => {
                if !has_sel {
                    self.status_notice =
                        Some("Content-Aware Fill requires an active selection".to_owned());
                    return;
                }
                EditFillContent::ContentAware
            }
            UiEditFillContent::Pattern => EditFillContent::Pattern,
            UiEditFillContent::Black => EditFillContent::Black,
            UiEditFillContent::Gray50 => EditFillContent::Gray50,
            UiEditFillContent::White => EditFillContent::White,
        };
        let pattern = if content == EditFillContent::Pattern {
            self.patterns
                .iter()
                .find(|p| p.id == dlg.selected_pattern_id)
                .cloned()
        } else {
            None
        };
        let lid = doc.active_layer_id;
        let alpha_locked = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .is_some_and(|l| l.alpha_locked);
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let buf = &mut self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
            .2;
        let sel_ref = self.selections_by_doc.get(&doc.id);
        let params = EditFillParams {
            content,
            fg_color: state.fg_color,
            bg_color: state.bg_color,
            blend_mode: crate::brush_bridge::to_proto_blend(dlg.blend_mode),
            opacity: dlg.opacity_pct as f32 / 100.0,
            preserve_transparency: dlg.preserve_transparency || alpha_locked,
            pattern_scale_pct: dlg.pattern_scale_pct,
            pattern_offset_x: dlg.pattern_offset_x,
            pattern_offset_y: dlg.pattern_offset_y,
        };
        if let Some(undo) = apply_edit_fill_rgba(
            doc.id,
            lid,
            buf,
            doc.width,
            doc.height,
            sel_ref,
            pattern.as_ref(),
            params,
        ) {
            let dirty = undo.rect;
            self.update_layer_texture_partial(lid, dirty);
            let label = match content {
                EditFillContent::Pattern => "Pattern Fill",
                EditFillContent::ContentAware => "Content-Aware Fill",
                _ => "Fill",
            };
            self.push_pixel_undo(label, undo);
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    fn fill_active_with_color(&mut self, state: &AppState, rgb: [u8; 3], label: &str, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        match resolve_apply_targets(
            doc,
            default_apply_options(has_sel, state.quick_mask),
            OperationKind::PixelPaint,
            has_sel,
            state.quick_mask,
        ) {
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
            }
            Ok(_) => {
                let lid = doc.active_layer_id;
                let alpha_locked = doc
                    .layers
                    .iter()
                    .find(|l| l.id == lid)
                    .is_some_and(|l| l.alpha_locked);
                let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                let buf = &mut self
                    .layer_pixels
                    .entry(lid)
                    .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                    .2;
                let sel_ref = self.selections_by_doc.get(&doc.id);
                if let Some(undo) = fill_solid_rgba(
                    doc.id,
                    lid,
                    buf,
                    doc.width,
                    doc.height,
                    [rgb[0], rgb[1], rgb[2], 255],
                    sel_ref,
                    alpha_locked,
                ) {
                    let dirty = undo.rect;
                    self.update_layer_texture_partial(lid, dirty);
                    self.push_pixel_undo(label, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
        }
    }

    fn selection_to_new_layer(&mut self, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let sel = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty());
        let src_buf = self.snapshot_layer_pixels(doc, doc.active_layer_id);
        let Some(clip) = copy_region_rgba(&src_buf, doc.width, doc.height, sel) else {
            return;
        };
        self.dispatch(AppCommand::AddLayer {
            name: Some("Layer via Copy".to_owned()),
        });
        let updated = self.host.core.latest_snapshot();
        if let Some(udoc) = updated.active_document() {
            let new_lid = udoc.active_layer_id;
            let byte_len = (udoc.width as usize) * (udoc.height as usize) * 4;
            let buf = &mut self
                .layer_pixels
                .entry(new_lid)
                .or_insert_with(|| (udoc.width, udoc.height, vec![0u8; byte_len]))
                .2;
            if let Some(undo) = paste_rgba_onto_layer(
                udoc.id,
                new_lid,
                buf,
                udoc.width,
                udoc.height,
                &clip,
                clip.origin_x,
                clip.origin_y,
                None,
                false,
            ) {
                let dirty = undo.rect;
                self.update_layer_texture_partial(new_lid, dirty);
                self.push_pixel_undo(s.menu_sel_to_new_layer, undo);
                self.dispatch(AppCommand::MarkDirty { id: udoc.id });
            }
        }
    }

    fn trim_transparent_pixels(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let comp = self.composite_doc_buffer(doc);
        if let Some(bounds) = non_transparent_bounds(&comp, doc.width, doc.height) {
            if bounds.x0 == 0 && bounds.y0 == 0 && bounds.x1 == doc.width && bounds.y1 == doc.height
            {
                return;
            }
            self.apply_document_crop(ctx, state, bounds, s.menu_trim_transparent);
        }
    }

    fn duplicate_active_document(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let old_buffers: Vec<(u64, Vec<u8>)> = doc
            .layers
            .iter()
            .map(|l| (l.id, self.snapshot_layer_pixels(doc, l.id)))
            .collect();
        let new_layers = doc.layers.clone();
        self.dispatch(AppCommand::OpenDocument {
            title: format!("{} Copy", doc.title),
            width: doc.width,
            height: doc.height,
            dpi: doc.dpi,
            file_path: None,
            import_path: None,
            background_rgba: Some(doc.background_rgba),
            layers: new_layers,
        });
        let updated = self.host.core.latest_snapshot();
        if let Some(new_doc) = updated.active_document() {
            for (new_l, (_, buf)) in new_doc.layers.iter().zip(old_buffers) {
                self.layer_pixels
                    .insert(new_l.id, (new_doc.width, new_doc.height, buf));
                self.reupload_layer_texture_full(new_l.id);
            }
        }
    }

    fn revert_active_document(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(path_str) = doc
            .file_path
            .as_deref()
            .or(doc.import_path.as_deref())
            .map(str::to_owned)
        else {
            return;
        };
        let doc_id = doc.id;
        self.dispatch(AppCommand::CloseDocument { id: doc_id });
        self.open_path_into_workspace(Path::new(&path_str));
    }

    fn merge_visible_layers(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        // Hidden and zero-opacity top-level subtrees contribute nothing to the composite, so keep
        // them instead of silently discarding content the user cannot currently see.
        let is_visible_root = |layer: &LayerItem| {
            layer.parent_id.is_none()
                && is_merge_raster_kind(layer.kind)
                && layer.visible
                && layer.opacity_pct > 0
        };
        let Some(top_visible_id) = doc
            .layers
            .iter()
            .find(|layer| is_visible_root(layer))
            .map(|layer| layer.id)
        else {
            return;
        };
        let pixels = self.layer_effect_composite(doc);
        let mut merged_layers: Vec<LayerItem> = Vec::with_capacity(doc.layers.len());
        let mut merged_inserted = false;
        for root in doc
            .layers
            .iter()
            .filter(|layer| layer.parent_id.is_none() && !layer.kind.is_mask())
        {
            if is_visible_root(root) {
                if !merged_inserted {
                    // Reuse the topmost visible root id; its subtree is removed below, so no
                    // surviving layer can collide with it.
                    merged_layers.push(LayerItem::new_of_kind(
                        top_visible_id,
                        LayerNodeKind::Paint,
                        "Merged Visible",
                        None,
                    ));
                    merged_inserted = true;
                }
                continue;
            }
            let ids = painter_protocol::layer_subtree_ids(&doc.layers, root.id);
            merged_layers.extend(
                doc.layers
                    .iter()
                    .filter(|layer| ids.contains(&layer.id))
                    .cloned(),
            );
        }
        let layer = merged_layers
            .iter()
            .find(|layer| layer.id == top_visible_id)
            .cloned()
            .expect("merged visible layer inserted");
        let before = self.snapshot_layer_stack(doc);
        let after = LayerStackSnapshot {
            layers: merged_layers,
            active_layer_id: layer.id,
            content: vec![AddedLayerContent {
                layer,
                pixels: Some((doc.width, doc.height, pixels)),
                vector_items: None,
            }],
        };
        if self.restore_layer_stack(doc, &after) {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: "Merge Visible".into(),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            });
        }
    }

    fn snapshot_layer_stack(&self, doc: &DocumentTab) -> LayerStackSnapshot {
        LayerStackSnapshot {
            layers: doc.layers.clone(),
            active_layer_id: doc.active_layer_id,
            content: doc
                .layers
                .iter()
                .map(|layer| AddedLayerContent {
                    layer: layer.clone(),
                    pixels: self.layer_pixels.get(&layer.id).cloned(),
                    vector_items: self.vector_layers.get(&layer.id).cloned(),
                })
                .collect(),
        }
    }

    fn replace_layers(
        &mut self,
        doc: &DocumentTab,
        layers: Vec<LayerItem>,
        active_layer_id: u64,
        content: &[AddedLayerContent],
    ) -> bool {
        self.dispatch(AppCommand::ReplaceLayerStack {
            doc_id: doc.id,
            layers: layers.clone(),
            active_layer_id,
        });
        let current = self.host.core.latest_snapshot();
        if !current.active_document().is_some_and(|active| {
            active.id == doc.id
                && active.layers == layers
                && active.active_layer_id == active_layer_id
        }) {
            return false;
        }
        for layer in &doc.layers {
            if !layers.iter().any(|existing| existing.id == layer.id) {
                self.layer_pixels.remove(&layer.id);
                self.vector_layers.remove(&layer.id);
                self.layer_textures.remove(&layer.id);
                self.layer_texture_filters.remove(&layer.id);
            }
        }
        for entry in content {
            let id = entry.layer.id;
            self.layer_pixels.remove(&id);
            self.layer_textures.remove(&id);
            self.layer_texture_filters.remove(&id);
            self.vector_layers.remove(&id);
            if let Some(items) = &entry.vector_items {
                self.restore_vector_layer_snapshot(id, doc.width, doc.height, items.clone());
            } else if let Some(pixels) = &entry.pixels {
                self.layer_pixels.insert(id, pixels.clone());
                self.reupload_layer_texture_full(id);
            }
        }
        self.select_shape_tool.clear();
        self.pen_tool.clear_draft();
        self.text_tool.clear_draft();
        self.move_tool.set_single_layer(active_layer_id);
        self.eyedropper_tool.cached_composite = None;
        true
    }

    fn restore_layer_stack(&mut self, doc: &DocumentTab, stack: &LayerStackSnapshot) -> bool {
        self.replace_layers(
            doc,
            stack.layers.clone(),
            stack.active_layer_id,
            &stack.content,
        )
    }

    fn restore_rasterized_layer(&mut self, doc: &DocumentTab, content: &AddedLayerContent) -> bool {
        let id = content.layer.id;
        let mut layers = doc.layers.clone();
        let Some(layer) = layers.iter_mut().find(|layer| layer.id == id) else {
            return false;
        };
        layer.kind = content.layer.kind;
        self.replace_layers(doc, layers, id, std::slice::from_ref(content))
    }

    fn flatten_image(&mut self, doc: &DocumentTab, label: &str, layer_name: &str) {
        let pixels = self.layer_effect_composite(doc);
        let id = doc.active_layer_id;
        let mut layer = LayerItem::new_of_kind(id, LayerNodeKind::Paint, layer_name, None);
        // The flattened result is opaque raster; refresh mask/effect badges from the new stack.
        layer.has_mask = false;
        layer.mask_effect = None;
        layer.clone_source_id = None;
        layer.fill_rgba = None;
        layer.inherit_alpha = false;
        let before = self.snapshot_layer_stack(doc);
        let after = LayerStackSnapshot {
            layers: vec![layer.clone()],
            active_layer_id: id,
            content: vec![AddedLayerContent {
                layer,
                pixels: Some((doc.width, doc.height, pixels)),
                vector_items: None,
            }],
        };
        if self.restore_layer_stack(doc, &after) {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.into(),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            });
        }
    }

    fn rasterizable_layer(doc: &DocumentTab) -> Option<&LayerItem> {
        doc.layers.iter().find(|layer| {
            layer.id == doc.active_layer_id
                && layer.kind == LayerNodeKind::Vector
                && is_layer_effectively_visible(&doc.layers, layer)
                && !Self::is_layer_effectively_locked_in(&doc.layers, layer)
        })
    }

    fn rasterize_layer(&mut self, doc: &DocumentTab, label: &str) {
        let Some(layer) = Self::rasterizable_layer(doc) else {
            return;
        };
        let id = layer.id;
        let items = self.snapshot_vector_items(id);
        let pixels = render_vector_layer_rgba_with_text(
            &items,
            doc.width,
            doc.height,
            rasterize_vector_text_item,
        );
        let before = AddedLayerContent {
            layer: layer.clone(),
            pixels: None,
            vector_items: Some(items),
        };
        let mut paint = layer.clone();
        paint.kind = LayerNodeKind::Paint;
        let after = AddedLayerContent {
            layer: paint,
            pixels: Some((doc.width, doc.height, pixels)),
            vector_items: None,
        };
        if self.restore_rasterized_layer(doc, &after) {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: label.into(),
                deltas: vec![UndoDelta::RasterizedLayer {
                    before: Box::new(before),
                    after: Box::new(after),
                }],
            });
        }
    }

    fn cancel_text_draft(&mut self, doc: &DocumentTab) {
        let prev_edit = self.text_tool.editing_target;
        self.text_tool.clear_draft();
        if let Some((lid, _)) = prev_edit {
            self.rerender_vector_layer(doc, lid, None, None);
        }
    }

    fn commit_text_draft(&mut self, doc: &DocumentTab, state: &AppState, s: &Strings) {
        if self.text_tool.anchor_doc.is_none() {
            self.cancel_text_draft(doc);
            return;
        }

        // Case 1: Updating an existing live Text Object on a Vector Layer in place.
        if let Some((lid, item_id)) = self.text_tool.editing_target {
            let updated =
                self.text_tool
                    .build_vector_text_item(item_id, state.fg_color, state.bg_color);
            let before = self.snapshot_vector_items(lid);
            let mut after = before.clone();
            if let Some(mut new_item) = updated {
                if let Some(slot) = after.iter_mut().find(|it| it.id == item_id) {
                    new_item.name.clone_from(&slot.name);
                    new_item.visible = slot.visible;
                    new_item.locked = slot.locked;
                    new_item.opacity_pct = slot.opacity_pct;
                    new_item.blend_mode = slot.blend_mode;
                    *slot = new_item;
                } else {
                    after.push(new_item);
                }
                self.select_shape_tool.selected_ids = vec![item_id];
            } else {
                // Empty text deletes the Text Object cleanly (undoable).
                after.retain(|it| it.id != item_id);
                self.select_shape_tool
                    .selected_ids
                    .retain(|&id| id != item_id);
            }
            self.text_tool.clear_draft();
            self.commit_vector_items(doc, lid, after, Some(before), Some(s.tool_text));
            return;
        }

        // Case 2: Creating a brand-new live Text Object on a Vector Layer.
        let new_id = self.alloc_vector_item_id();
        let Some(new_item) =
            self.text_tool
                .build_vector_text_item(new_id, state.fg_color, state.bg_color)
        else {
            self.text_tool.clear_draft();
            return;
        };

        // Reuse the active Vector Layer if editable; otherwise auto-create a new Vector Layer
        // named after the text snippet (Krita-style unified Vector Layer workflow).
        let (target_doc, target_lid) = if let Ok(lid) = self.check_vector_edit_target(doc) {
            (doc.clone(), lid)
        } else {
            let first_line = self
                .text_tool
                .content
                .lines()
                .next()
                .unwrap_or("Text")
                .trim();
            let snippet: String = first_line.chars().take(24).collect();
            let layer_name = if snippet.is_empty() {
                "Text".to_owned()
            } else {
                format!("Text: {snippet}")
            };
            self.dispatch(AppCommand::AddLayerOfKind {
                kind: LayerNodeKind::Vector,
                name: Some(layer_name),
                parent_id: None,
            });
            let next_state = self.host.core.latest_snapshot();
            let Some(next_doc) = next_state.active_document().cloned() else {
                self.text_tool.clear_draft();
                return;
            };
            let lid = next_doc.active_layer_id;
            (next_doc, lid)
        };

        let before = self.snapshot_vector_items(target_lid);
        let mut after = before.clone();
        after.push(new_item);
        self.text_tool.clear_draft();
        self.commit_vector_items(
            &target_doc,
            target_lid,
            after,
            Some(before),
            Some(s.tool_text),
        );
        self.select_shape_tool.active_doc_id = Some(target_doc.id);
        self.select_shape_tool.active_layer_id = Some(target_lid);
        self.select_shape_tool.selected_ids = vec![new_id];
    }

    // -----------------------------------------------------------------------
    // Unified Move Tool (`V`): Auto-Select, Marquee, Passive Transform Controls,
    // Multi-Layer Drag, Alt-Duplicate, Nudge, Right-Click Layer Stack, Align & Distribute.
    // -----------------------------------------------------------------------

    fn sync_move_tool_scope(&mut self, doc: &DocumentTab) {
        let valid_ids: Vec<u64> = doc.layers.iter().map(|l| l.id).collect();
        self.move_tool
            .selected_targets
            .retain(|target| match *target {
                MoveTarget::VectorObject { layer_id, item_id } => {
                    self.vector_layers.get(&layer_id).is_some_and(|items| {
                        items
                            .iter()
                            .any(|item| item.id == item_id && item.is_editable())
                    })
                }
                MoveTarget::Layer(_) => true,
            });
        self.move_tool
            .sync_doc(doc.id, doc.active_layer_id, &valid_ids);
    }

    fn is_layer_effectively_locked_in(layers: &[LayerItem], layer: &LayerItem) -> bool {
        if layer.locked {
            return true;
        }
        let mut parent = layer.parent_id;
        for _ in 0..layers.len() {
            let Some(pid) = parent else {
                return false;
            };
            let Some(p) = layers.iter().find(|l| l.id == pid) else {
                break;
            };
            if p.locked {
                return true;
            }
            parent = p.parent_id;
        }
        parent.is_some()
    }

    fn layer_content_bounds(&self, doc: &DocumentTab, layer_id: u64) -> Option<[f32; 4]> {
        let layer = doc.layers.iter().find(|l| l.id == layer_id)?;
        if !is_layer_effectively_visible(&doc.layers, layer) {
            return None;
        }
        match layer.kind {
            LayerNodeKind::Group => {
                let mut acc: Option<[f32; 4]> = None;
                for child in doc
                    .layers
                    .iter()
                    .filter(|l| l.parent_id == Some(layer_id) && !l.kind.is_mask())
                {
                    if let Some(b) = self.layer_content_bounds(doc, child.id) {
                        acc = Some(match acc {
                            None => b,
                            Some(a) => [
                                a[0].min(b[0]),
                                a[1].min(b[1]),
                                a[2].max(b[2]),
                                a[3].max(b[3]),
                            ],
                        });
                    }
                }
                acc
            }
            LayerNodeKind::Vector => {
                let items = self.vector_layers.get(&layer_id)?;
                let mut acc: Option<[f32; 4]> = None;
                for item in items.iter().filter(|item| item.visible) {
                    if let Some(b) = item.bounds() {
                        acc = Some(match acc {
                            None => b,
                            Some(a) => [
                                a[0].min(b[0]),
                                a[1].min(b[1]),
                                a[2].max(b[2]),
                                a[3].max(b[3]),
                            ],
                        });
                    }
                }
                acc
            }
            LayerNodeKind::Paint => {
                let (w, h, buf) = self.layer_pixels.get(&layer_id)?;
                let r = non_transparent_bounds(buf, *w, *h)?;
                Some([r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32])
            }
            _ => None,
        }
    }

    fn move_target_leaf_ids(&self, doc: &DocumentTab, root_ids: &[u64]) -> Vec<u64> {
        let mut leaves = Vec::new();
        let mut stack: Vec<u64> = root_ids.to_vec();
        while let Some(id) = stack.pop() {
            let Some(layer) = doc.layers.iter().find(|l| l.id == id) else {
                continue;
            };
            if Self::is_layer_effectively_locked_in(&doc.layers, layer)
                || !is_layer_effectively_visible(&doc.layers, layer)
            {
                continue;
            }
            match layer.kind {
                LayerNodeKind::Group => {
                    for child in doc
                        .layers
                        .iter()
                        .filter(|l| l.parent_id == Some(id) && !l.kind.is_mask())
                    {
                        stack.push(child.id);
                    }
                }
                LayerNodeKind::Paint | LayerNodeKind::Vector if !leaves.contains(&id) => {
                    leaves.push(id);
                }
                _ => {}
            }
        }
        leaves
    }

    fn layer_hierarchy_path(layers: &[LayerItem], layer: &LayerItem) -> String {
        let mut parts = vec![layer.name.clone()];
        let mut parent = layer.parent_id;
        while let Some(pid) = parent {
            let Some(p) = layers.iter().find(|l| l.id == pid) else {
                break;
            };
            parts.push(p.name.clone());
            parent = p.parent_id;
        }
        parts.reverse();
        parts.join(" / ")
    }

    /// Top-to-bottom list of visible layers whose artwork lies under `doc_pt`.
    fn move_target_bounds(&self, doc: &DocumentTab, target: MoveTarget) -> Option<[f32; 4]> {
        match target {
            MoveTarget::Layer(lid) => self.layer_content_bounds(doc, lid),
            MoveTarget::VectorObject { layer_id, item_id } => self
                .vector_layers
                .get(&layer_id)?
                .iter()
                .find(|it| it.id == item_id)
                .and_then(|it| it.bounds()),
        }
    }

    /// True alpha- & geometry-aware cross-layer hit-test top-to-bottom:
    /// - Vector layers: tests each `VectorShapeItem` top-to-bottom by real fill/stroke geometry
    ///   (hollow interiors pass straight through to objects/layers below).
    /// - Paint/Raster layers: tests actual pixel alpha (`alpha >= 8`); transparent pixels pass
    ///   straight through to layers below!
    fn hit_test_move_targets_at(
        &self,
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
        doc_pt: Pos2,
    ) -> Vec<(MoveTarget, String)> {
        let mut hits = Vec::new();
        let px = doc_pt.x.floor() as i32;
        let py = doc_pt.y.floor() as i32;
        for layer in &doc.layers {
            if layer.kind.is_group()
                || layer.kind.is_mask()
                || layer.opacity_pct == 0
                || !is_layer_effectively_visible(&doc.layers, layer)
            {
                continue;
            }
            let layer_path = Self::layer_hierarchy_path(&doc.layers, layer);
            match layer.kind {
                LayerNodeKind::Vector => {
                    if let Some(items) = self.vector_layers.get(&layer.id) {
                        for it in items.iter().rev() {
                            if hit_test_single_vector_item(tf, it, pointer, 5.0) {
                                let item_lbl = format!("{layer_path} / {}", it.display_name());
                                hits.push((
                                    MoveTarget::VectorObject {
                                        layer_id: layer.id,
                                        item_id: it.id,
                                    },
                                    item_lbl,
                                ));
                            }
                        }
                    }
                }
                LayerNodeKind::Paint if px >= 0 && py >= 0 => {
                    let hit = self.layer_pixels.get(&layer.id).is_some_and(|(w, h, buf)| {
                        let (ux, uy) = (px as u32, py as u32);
                        if ux < *w && uy < *h {
                            let off = ((uy as usize) * (*w as usize) + (ux as usize)) * 4;
                            buf.get(off + 3).copied().unwrap_or(0) >= 8
                        } else {
                            false
                        }
                    });
                    if hit {
                        hits.push((MoveTarget::Layer(layer.id), layer_path));
                    }
                }
                _ => {}
            }
        }
        hits
    }

    /// Strict alpha/geometry-aware topmost Move target under pointer (transparent regions
    /// always pass straight through to objects/layers underneath!).
    fn topmost_move_target_at(
        &self,
        doc: &DocumentTab,
        tf: &CanvasViewTransform,
        pointer: Pos2,
        doc_pt: Pos2,
    ) -> Option<MoveTarget> {
        self.hit_test_move_targets_at(doc, tf, pointer, doc_pt)
            .into_iter()
            .find(|(t, _)| {
                doc.layers
                    .iter()
                    .find(|l| l.id == t.layer_id())
                    .is_some_and(|l| !Self::is_layer_effectively_locked_in(&doc.layers, l))
            })
            .map(|(t, _)| t)
    }

    /// Resolve a clicked `MoveTarget` under `Object` / `Layer` / `Group` auto-select modes.
    fn resolve_move_target(
        &self,
        doc: &DocumentTab,
        raw: MoveTarget,
        favor_selected: bool,
    ) -> MoveTarget {
        match self.move_tool.auto_select_target {
            MoveAutoSelectTarget::Object => raw,
            MoveAutoSelectTarget::Layer => MoveTarget::Layer(raw.layer_id()),
            MoveAutoSelectTarget::Group => {
                if favor_selected && self.move_tool.selected_targets.contains(&raw) {
                    return raw;
                }
                let mut outermost = raw.layer_id();
                let mut cur = doc.layers.iter().find(|l| l.id == outermost);
                while let Some(layer) = cur {
                    let Some(pid) = layer.parent_id else {
                        break;
                    };
                    let Some(parent) = doc.layers.iter().find(|l| l.id == pid) else {
                        break;
                    };
                    if parent.kind == LayerNodeKind::Group {
                        outermost = parent.id;
                    }
                    cur = Some(parent);
                }
                MoveTarget::Layer(outermost)
            }
        }
    }

    fn collect_move_marquee_matches(
        &self,
        doc: &DocumentTab,
        a: Pos2,
        b: Pos2,
    ) -> Vec<(MoveTarget, [f32; 4])> {
        let min_x = a.x.min(b.x);
        let min_y = a.y.min(b.y);
        let max_x = a.x.max(b.x);
        let max_y = a.y.max(b.y);
        if max_x - min_x < 1.0 || max_y - min_y < 1.0 {
            return Vec::new();
        }
        let mut seen = Vec::new();
        let mut out = Vec::new();
        for layer in &doc.layers {
            if layer.kind.is_group()
                || layer.kind.is_mask()
                || layer.opacity_pct == 0
                || !is_layer_effectively_visible(&doc.layers, layer)
                || Self::is_layer_effectively_locked_in(&doc.layers, layer)
            {
                continue;
            }
            if layer.kind == LayerNodeKind::Vector
                && self.move_tool.auto_select_target == MoveAutoSelectTarget::Object
            {
                if let Some(items) = self.vector_layers.get(&layer.id) {
                    for it in items.iter().rev() {
                        if let Some(bounds) = it.bounds()
                            && bounds[2] >= min_x
                            && bounds[0] <= max_x
                            && bounds[3] >= min_y
                            && bounds[1] <= max_y
                        {
                            let target = MoveTarget::VectorObject {
                                layer_id: layer.id,
                                item_id: it.id,
                            };
                            if !seen.contains(&target) {
                                seen.push(target);
                                out.push((target, bounds));
                            }
                        }
                    }
                }
                continue;
            }
            let target = self.resolve_move_target(doc, MoveTarget::Layer(layer.id), false);
            if seen.contains(&target) {
                continue;
            }
            if let Some(bounds) = self.move_target_bounds(doc, target)
                && bounds[2] >= min_x
                && bounds[0] <= max_x
                && bounds[3] >= min_y
                && bounds[1] <= max_y
            {
                seen.push(target);
                out.push((target, bounds));
            }
        }
        out
    }

    fn move_passive_transform_bounds(&self, doc: &DocumentTab) -> Option<[f32; 4]> {
        let targets: Vec<MoveTarget> = if self.move_tool.selected_targets.is_empty() {
            vec![MoveTarget::Layer(doc.active_layer_id)]
        } else {
            self.move_tool.selected_targets.clone()
        };
        let mut acc: Option<[f32; 4]> = None;
        for target in targets {
            if let Some(b) = self.move_target_bounds(doc, target) {
                acc = Some(match acc {
                    None => b,
                    Some(a) => [
                        a[0].min(b[0]),
                        a[1].min(b[1]),
                        a[2].max(b[2]),
                        a[3].max(b[3]),
                    ],
                });
            }
        }
        acc
    }

    fn move_alignment_units(&self, doc: &DocumentTab) -> Vec<AlignmentUnit> {
        // If a single Vector Layer is active and >= 2 shapes are selected on it, align/distribute
        // those vector/text objects directly; otherwise align/distribute selected root layers.
        if self.move_tool.selected_layer_ids.len() <= 1
            && self.select_shape_tool.selected_ids.len() >= 2
            && let Some(active) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
            && active.kind == LayerNodeKind::Vector
            && let Some(items) = self.vector_layers.get(&active.id)
        {
            return items
                .iter()
                .filter(|it| self.select_shape_tool.selected_ids.contains(&it.id))
                .filter_map(|it| {
                    it.bounds()
                        .map(|bounds| AlignmentUnit { id: it.id, bounds })
                })
                .collect();
        }
        let roots: Vec<u64> = if self.move_tool.selected_layer_ids.is_empty() {
            vec![doc.active_layer_id]
        } else {
            self.move_tool.selected_layer_ids.clone()
        };
        roots
            .into_iter()
            .filter_map(|id| {
                let layer = doc.layers.iter().find(|l| l.id == id)?;
                if Self::is_layer_effectively_locked_in(&doc.layers, layer) {
                    return None;
                }
                self.layer_content_bounds(doc, id)
                    .map(|bounds| AlignmentUnit { id, bounds })
            })
            .collect()
    }

    /// Translate multiple root layers (Paint + Vector/Text) by per-root `(dx, dy)` in ONE Undo
    /// transaction. Used by Align, Distribute, and Arrow-Key Nudge.
    fn offset_root_layers_with_undo(
        &mut self,
        doc: &DocumentTab,
        root_offsets: &[(u64, f32, f32)],
        undo_label: &str,
    ) {
        let mut deltas: Vec<UndoDelta> = Vec::new();
        for &(root_id, dx, dy) in root_offsets {
            if dx.abs() < 1e-4 && dy.abs() < 1e-4 {
                continue;
            }
            for lid in self.move_target_leaf_ids(doc, &[root_id]) {
                let Some(layer) = doc.layers.iter().find(|l| l.id == lid) else {
                    continue;
                };
                match layer.kind {
                    LayerNodeKind::Vector => {
                        let before = self.snapshot_vector_items(lid);
                        if before.is_empty() {
                            continue;
                        }
                        let mut after = before.clone();
                        for it in after.iter_mut().filter(|item| item.is_editable()) {
                            translate_vector_item(it, dx, dy);
                        }
                        self.vector_layers.insert(lid, after.clone());
                        let rendered = render_vector_layer_rgba_with_text(
                            &after,
                            doc.width,
                            doc.height,
                            rasterize_vector_text_item,
                        );
                        self.layer_pixels
                            .insert(lid, (doc.width, doc.height, rendered));
                        self.reupload_layer_texture_full(lid);
                        deltas.push(UndoDelta::VectorLayerPatch {
                            doc_id: doc.id,
                            layer_id: lid,
                            before,
                            after,
                        });
                    }
                    LayerNodeKind::Paint => {
                        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                        let buf = &mut self
                            .layer_pixels
                            .entry(lid)
                            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                            .2;
                        if let Some(mut sess) = FloatingTransformSession::begin(
                            doc.id, lid, doc.width, doc.height, buf, None,
                        ) {
                            sess.transform.center_x += dx.round();
                            sess.transform.center_y += dy.round();
                            let _ = sess.render_preview(buf, None);
                            let tx = sess.commit_transaction(undo_label, buf, None);
                            deltas.extend(tx.deltas);
                            self.reupload_layer_texture_full(lid);
                        }
                    }
                    _ => {}
                }
            }
        }
        if !deltas.is_empty() {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: undo_label.to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    fn apply_move_align(&mut self, doc: &DocumentTab, edge: AlignEdge) {
        let units = self.move_alignment_units(doc);
        if units.is_empty() {
            return;
        }
        let sel_bounds = self
            .selections_by_doc
            .get(&doc.id)
            .and_then(|m| m.bounds())
            .map(|r| [r.x0 as f32, r.y0 as f32, r.x1 as f32, r.y1 as f32]);
        let reference = if !self.move_tool.align_to_canvas
            && let Some(sb) = sel_bounds
        {
            sb
        } else if self.move_tool.align_to_canvas || units.len() == 1 {
            [0.0, 0.0, doc.width as f32, doc.height as f32]
        } else {
            union_alignment_bounds(&units).unwrap_or([
                0.0,
                0.0,
                doc.width as f32,
                doc.height as f32,
            ])
        };
        let offsets = compute_align_deltas(&units, reference, edge);
        if offsets.is_empty() {
            return;
        }
        // Check if we aligned vector shapes inside a single Vector Layer
        if self.move_tool.selected_layer_ids.len() <= 1
            && self.select_shape_tool.selected_ids.len() >= 2
            && let Some(active) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
            && active.kind == LayerNodeKind::Vector
        {
            let before = self.snapshot_vector_items(active.id);
            let mut after = before.clone();
            for off in offsets {
                if let Some(it) = after.iter_mut().find(|it| it.id == off.id) {
                    translate_vector_item(it, off.dx, off.dy);
                }
            }
            self.commit_vector_items(doc, active.id, after, Some(before), Some("Align Objects"));
            return;
        }
        let pairs: Vec<(u64, f32, f32)> = offsets.into_iter().map(|o| (o.id, o.dx, o.dy)).collect();
        self.offset_root_layers_with_undo(doc, &pairs, "Align Layers");
    }

    fn apply_move_distribute(&mut self, doc: &DocumentTab, mode: DistributeMode) {
        let units = self.move_alignment_units(doc);
        let offsets = compute_distribute_deltas(&units, mode);
        if offsets.is_empty() {
            return;
        }
        if self.move_tool.selected_layer_ids.len() <= 1
            && self.select_shape_tool.selected_ids.len() >= 3
            && let Some(active) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
            && active.kind == LayerNodeKind::Vector
        {
            let before = self.snapshot_vector_items(active.id);
            let mut after = before.clone();
            for off in offsets {
                if let Some(it) = after.iter_mut().find(|it| it.id == off.id) {
                    translate_vector_item(it, off.dx, off.dy);
                }
            }
            self.commit_vector_items(
                doc,
                active.id,
                after,
                Some(before),
                Some("Distribute Objects"),
            );
            return;
        }
        let pairs: Vec<(u64, f32, f32)> = offsets.into_iter().map(|o| (o.id, o.dx, o.dy)).collect();
        self.offset_root_layers_with_undo(doc, &pairs, "Distribute Layers");
    }

    fn duplicate_layers_for_alt_drag(
        &mut self,
        doc: &DocumentTab,
        root_ids: &[u64],
    ) -> (DocumentTab, Vec<u64>) {
        let mut new_ids = Vec::new();
        for &src_id in root_ids {
            if root_ids.iter().any(|&other| {
                other != src_id
                    && painter_protocol::layer_subtree_ids(&doc.layers, other).contains(&src_id)
            }) {
                continue;
            }
            if let Some(id) = self.duplicate_layer_with_pixels(src_id) {
                new_ids.push(id);
            }
        }
        let final_snap = self.host.core.latest_snapshot();
        let next_doc = final_snap
            .active_document()
            .cloned()
            .unwrap_or_else(|| doc.clone());
        if new_ids.is_empty() {
            (next_doc, root_ids.to_vec())
        } else {
            self.move_tool
                .set_targets(new_ids.iter().copied().map(MoveTarget::Layer).collect());
            (next_doc, new_ids)
        }
    }

    fn begin_multi_target_move_drag(
        &mut self,
        doc: &DocumentTab,
        targets: &[MoveTarget],
        start_doc: Pos2,
        clip_to_selection: bool,
    ) {
        let mut paint_ids: Vec<u64> = Vec::new();
        // map layer_id -> Option<Vec<u64>> (None = move all items on vector layer; Some(ids) = move specific items)
        let mut vector_item_map: HashMap<u64, Option<Vec<u64>>> = HashMap::new();
        for &target in targets {
            match target {
                MoveTarget::VectorObject { layer_id, item_id } => {
                    if let Some(layer) = doc.layers.iter().find(|l| l.id == layer_id)
                        && !Self::is_layer_effectively_locked_in(&doc.layers, layer)
                    {
                        match vector_item_map.entry(layer_id) {
                            std::collections::hash_map::Entry::Occupied(mut e) => {
                                if let Some(list) = e.get_mut()
                                    && !list.contains(&item_id)
                                {
                                    list.push(item_id);
                                }
                            }
                            std::collections::hash_map::Entry::Vacant(e) => {
                                e.insert(Some(vec![item_id]));
                            }
                        }
                    }
                }
                MoveTarget::Layer(root_id) => {
                    for lid in self.move_target_leaf_ids(doc, &[root_id]) {
                        let Some(layer) = doc.layers.iter().find(|l| l.id == lid) else {
                            continue;
                        };
                        match layer.kind {
                            LayerNodeKind::Paint => {
                                if !paint_ids.contains(&lid) {
                                    paint_ids.push(lid);
                                }
                            }
                            LayerNodeKind::Vector => {
                                vector_item_map.insert(lid, None);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        let mut paint_sessions = Vec::new();
        for lid in paint_ids {
            let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
            let buf = &mut self
                .layer_pixels
                .entry(lid)
                .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                .2;
            let sel_ref = if clip_to_selection {
                self.selections_by_doc.get(&doc.id)
            } else {
                None
            };
            if let Some(sess) =
                FloatingTransformSession::begin(doc.id, lid, doc.width, doc.height, buf, sel_ref)
            {
                let start_center = (sess.transform.center_x, sess.transform.center_y);
                paint_sessions.push((sess, start_center));
            }
        }
        let mut vector_layers = Vec::new();
        for (lid, item_ids_opt) in vector_item_map {
            let before = self.snapshot_vector_items(lid);
            if !before.is_empty() {
                vector_layers.push((lid, before, item_ids_opt.unwrap_or_default()));
            }
        }
        if !paint_sessions.is_empty() || !vector_layers.is_empty() {
            self.move_tool.multi_drag = Some(MultiLayerMoveDrag {
                doc_id: doc.id,
                start_doc,
                paint_sessions,
                vector_layers,
                moved: false,
            });
        }
    }

    fn update_multi_layer_move_drag(
        &mut self,
        state: &AppState,
        doc: &DocumentTab,
        zoom: f32,
        doc_pt: Pos2,
        shift_down: bool,
    ) {
        let Some(mut drag) = self.move_tool.multi_drag.take() else {
            return;
        };
        if drag.doc_id != doc.id {
            self.move_tool.multi_drag = Some(drag);
            return;
        }
        let mut dx = doc_pt.x - drag.start_doc.x;
        let mut dy = doc_pt.y - drag.start_doc.y;
        if shift_down {
            if dx.abs() >= dy.abs() {
                dy = 0.0;
            } else {
                dx = 0.0;
            }
        }
        // Compute combined base bounds of dragged targets & collect non-moved sibling rects for Smart Guides
        let mut moving_min_x = f32::INFINITY;
        let mut moving_min_y = f32::INFINITY;
        let mut moving_max_x = f32::NEG_INFINITY;
        let mut moving_max_y = f32::NEG_INFINITY;
        let mut exclude_ids = Vec::new();
        let mut extra_siblings: Vec<RectF> = Vec::new();
        for (sess, _) in &drag.paint_sessions {
            exclude_ids.push(sess.layer_id());
            let br = sess.base_rect();
            moving_min_x = moving_min_x.min(br.x0 as f32);
            moving_min_y = moving_min_y.min(br.y0 as f32);
            moving_max_x = moving_max_x.max(br.x1 as f32);
            moving_max_y = moving_max_y.max(br.y1 as f32);
        }
        for (lid, before, sel_items) in &drag.vector_layers {
            exclude_ids.push(*lid);
            for it in before {
                let is_moving =
                    it.is_editable() && (sel_items.is_empty() || sel_items.contains(&it.id));
                if let Some(b) = it.bounds().filter(|_| it.visible) {
                    if is_moving {
                        moving_min_x = moving_min_x.min(b[0]);
                        moving_min_y = moving_min_y.min(b[1]);
                        moving_max_x = moving_max_x.max(b[2]);
                        moving_max_y = moving_max_y.max(b[3]);
                    } else {
                        extra_siblings.push(RectF::from_min_max(b[0], b[1], b[2], b[3]));
                    }
                }
            }
        }
        if moving_min_x < moving_max_x && moving_min_y < moving_max_y {
            let base_rect =
                RectF::from_min_max(moving_min_x, moving_min_y, moving_max_x, moving_max_y);
            let mut siblings = self.collect_sibling_layer_rects(doc, &exclude_ids);
            siblings.extend(extra_siblings);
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
            let res = snap_rect_translation(base_rect, dx, dy, &sctx);
            dx = res.dx;
            dy = res.dy;
            self.active_smart_guides = res.smart_guides;
        } else {
            self.active_smart_guides.clear();
        }
        if dx.abs() >= 0.5 || dy.abs() >= 0.5 {
            drag.moved = true;
            self.move_tool.pending_collapse_target = None;
        }
        for (sess, start_center) in &mut drag.paint_sessions {
            sess.transform.center_x = start_center.0 + dx;
            sess.transform.center_y = start_center.1 + dy;
            let lid = sess.layer_id();
            let has_sel = sess.has_selection();
            if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
                let sel = if has_sel {
                    self.selections_by_doc.get_mut(&doc.id)
                } else {
                    None
                };
                let _ = sess.render_preview(buf, sel);
            }
            self.reupload_layer_texture_full(lid);
            if has_sel {
                self.invalidate_quick_mask_texture(doc.id);
            }
        }
        for (lid, before, sel_items) in &drag.vector_layers {
            let mut preview = before.clone();
            for it in &mut preview {
                if it.is_editable() && (sel_items.is_empty() || sel_items.contains(&it.id)) {
                    translate_vector_item(it, dx, dy);
                }
            }
            self.vector_layers.insert(*lid, preview.clone());
            let rendered = render_vector_layer_rgba_with_text(
                &preview,
                doc.width,
                doc.height,
                rasterize_vector_text_item,
            );
            self.layer_pixels
                .insert(*lid, (doc.width, doc.height, rendered));
            self.reupload_layer_texture_full(*lid);
        }
        self.move_tool.multi_drag = Some(drag);
    }

    fn commit_multi_layer_move_drag(&mut self) {
        let Some(drag) = self.move_tool.multi_drag.take() else {
            return;
        };
        let doc_id = drag.doc_id;
        let mut deltas: Vec<UndoDelta> = Vec::new();
        for (sess, _) in drag.paint_sessions {
            let lid = sess.layer_id();
            if let Some((_, _, buf)) = self.layer_pixels.get(&lid) {
                let sel_ref = if sess.has_selection() {
                    self.selections_by_doc.get(&doc_id)
                } else {
                    None
                };
                let tx = sess.commit_transaction("Move", buf, sel_ref);
                deltas.extend(tx.deltas);
            }
        }
        for (lid, before, _) in drag.vector_layers {
            let after = self.snapshot_vector_items(lid);
            if before != after {
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id,
                    layer_id: lid,
                    before,
                    after,
                });
            }
        }
        if drag.moved && !deltas.is_empty() {
            let label = if deltas.len() >= 2 {
                "Move Layers"
            } else {
                "Move"
            };
            self.push_history(HistoryTransaction {
                doc_id,
                label: label.to_owned(),
                deltas,
            });
            self.dispatch(AppCommand::MarkDirty { id: doc_id });
        }
    }

    fn reset_active_view(&mut self, ctx: &Context, state: &AppState) {
        self.set_active_rotation(state, 0.0);
        if let Some(id) = state.active_doc_id
            && let Some(v) = self.views_by_doc.get_mut(&id)
        {
            v.mirrored_x = false;
        }
        self.fit_active_doc(ctx, state);
    }

    fn toggle_fullscreen(&mut self, ctx: &Context) {
        self.is_fullscreen = !self.is_fullscreen;
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.is_fullscreen));
    }

    fn activate_crop_tool(&mut self, state: &AppState) {
        if let Some(doc) = state.active_document() {
            self.crop_tool.doc_id = Some(doc.id);
            let sel_bounds = self.selections_by_doc.get(&doc.id).and_then(|m| m.bounds());
            self.crop_tool.rect = sel_bounds;
            self.crop_tool.drag_handle = CropHandle::None;
        }
        self.dispatch(AppCommand::SelectTool { tool: ToolId::Crop });
    }

    fn open_liquify_dialog(&mut self, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        match resolve_apply_targets(
            doc,
            default_apply_options(has_sel, false),
            OperationKind::PixelPaint,
            has_sel,
            false,
        ) {
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
            }
            Ok(_) => {
                let lid = doc.active_layer_id;
                let alpha_locked = doc
                    .layers
                    .iter()
                    .find(|l| l.id == lid)
                    .is_some_and(|l| l.alpha_locked);
                let src = self.snapshot_layer_pixels(doc, lid);
                let sel_ref = self.selections_by_doc.get(&doc.id);
                self.active_liquify_dialog = Some(LiquifyDialog::open(
                    doc.id,
                    lid,
                    alpha_locked,
                    &src,
                    doc.width,
                    doc.height,
                    sel_ref,
                ));
            }
        }
    }

    fn render_liquify_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(mut dlg) = self.active_liquify_dialog.take() else {
            return;
        };
        match dlg.show(ctx, s) {
            LiquifyOutcome::Open => {
                self.active_liquify_dialog = Some(dlg);
            }
            LiquifyOutcome::Cancel => {}
            LiquifyOutcome::Apply => {
                if let Some(doc) = state.documents.iter().find(|d| d.id == dlg.doc_id) {
                    let lid = dlg.layer_id;
                    let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                    let buf = &mut self
                        .layer_pixels
                        .entry(lid)
                        .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                        .2;
                    let sel_ref = self.selections_by_doc.get(&doc.id);
                    if let Some(undo) = dlg.apply_to_full_layer(buf, sel_ref) {
                        self.reupload_layer_texture_full(lid);
                        self.push_pixel_undo(s.menu_liquify, undo);
                        self.dispatch(AppCommand::MarkDirty { id: doc.id });
                    }
                }
            }
        }
    }

    fn is_channel_view_filtered(&self) -> bool {
        self.channel_solo.is_some() || !self.channel_visible.iter().all(|&v| v)
    }

    fn channel_view_summary(&self) -> String {
        if let Some(ch) = self.channel_solo {
            return match ch {
                0 => "Red",
                1 => "Green",
                2 => "Blue",
                _ => "Alpha",
            }
            .to_owned();
        }
        let mut names = Vec::new();
        for (i, n) in ["R", "G", "B", "A"].iter().enumerate() {
            if self.channel_visible[i] {
                names.push(*n);
            }
        }
        if names.is_empty() {
            "None".to_owned()
        } else {
            names.join("+")
        }
    }

    fn reset_channel_view(&mut self) {
        self.channel_solo = None;
        self.channel_visible = [true; 4];
        self.active_channel_idx = 0;
        self.active_saved_channel_id = None;
    }

    fn load_channel_as_selection(
        &mut self,
        state: &AppState,
        channel_opt: Option<usize>,
        saved_id: Option<u64>,
        op: SelectionOp,
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let incoming = if let Some(sid) = saved_id {
            let Some(ch) = self
                .saved_channels_by_doc
                .get(&doc.id)
                .and_then(|v| v.iter().find(|c| c.id == sid))
            else {
                return;
            };
            ch.mask.clone()
        } else {
            let comp = self.composite_doc_buffer(doc);
            extract_channel_mask(&comp, channel_opt)
        };
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.combine_mask(&incoming, op);
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Load Channel as Selection",
            doc.width,
            doc.height,
            before,
            after,
        );
    }

    fn save_selection_as_channel(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let mask = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec())
            .unwrap_or_else(|| vec![0u8; (doc.width as usize) * (doc.height as usize)]);
        let id = self.next_saved_channel_id;
        self.next_saved_channel_id += 1;
        let list = self.saved_channels_by_doc.entry(doc.id).or_default();
        let name = format!("Alpha {}", list.len() + 1);
        list.push(SavedChannel::new(id, name, doc.width, doc.height, mask));
        self.active_saved_channel_id = Some(id);
    }

    fn new_empty_alpha_channel(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let id = self.next_saved_channel_id;
        self.next_saved_channel_id += 1;
        let list = self.saved_channels_by_doc.entry(doc.id).or_default();
        let name = format!("Alpha {}", list.len() + 1);
        list.push(SavedChannel::new(
            id,
            name,
            doc.width,
            doc.height,
            vec![0u8; (doc.width as usize) * (doc.height as usize)],
        ));
        self.active_saved_channel_id = Some(id);
    }

    fn new_layer_from_active_channel(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let (name, mask) = if let Some(sid) = self.active_saved_channel_id
            && let Some(ch) = self
                .saved_channels_by_doc
                .get(&doc.id)
                .and_then(|v| v.iter().find(|c| c.id == sid))
        {
            (format!("{} Channel", ch.name), ch.mask.clone())
        } else {
            let (lbl, ch_opt) = match self.active_channel_idx {
                1 => ("Red", Some(0)),
                2 => ("Green", Some(1)),
                3 => ("Blue", Some(2)),
                4 => ("Alpha", Some(3)),
                _ => ("RGB", None),
            };
            let comp = self.composite_doc_buffer(doc);
            (
                format!("{lbl} Channel"),
                extract_channel_mask(&comp, ch_opt),
            )
        };
        let rgba = channel_mask_to_grayscale_rgba(&mask);
        self.dispatch(AppCommand::AddLayer { name: Some(name) });
        let updated = self.host.core.latest_snapshot();
        if let Some(udoc) = updated.active_document() {
            let new_lid = udoc.active_layer_id;
            self.layer_pixels
                .insert(new_lid, (udoc.width, udoc.height, rgba));
            self.reupload_layer_texture_full(new_lid);
            self.reset_channel_view();
            self.dispatch(AppCommand::MarkDirty { id: udoc.id });
        }
    }

    fn delete_active_saved_channel(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(sid) = self.active_saved_channel_id.take() else {
            return;
        };
        if let Some(list) = self.saved_channels_by_doc.get_mut(&doc.id) {
            list.retain(|c| c.id != sid);
        }
    }

    fn nudge_selection(&mut self, state: &AppState, dx: i32, dy: i32) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if !self.has_active_selection(doc.id) {
            return;
        }
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
            sel.translate(dx, dy);
            let after = Some(sel.raw_mask().to_vec());
            self.invalidate_quick_mask_texture(doc.id);
            self.push_selection_undo(
                doc.id,
                "Move Selection",
                doc.width,
                doc.height,
                before,
                after,
            );
        }
    }

    fn save_document_to_ora(&mut self, doc: &DocumentTab, target: &Path) {
        let mut path = target.to_path_buf();
        if path.extension().is_none() {
            path.set_extension("ora");
        }
        let owned_layers = self.build_doc_layer_buffers(doc);
        let exports: Vec<OraLayerExport<'_>> = owned_layers
            .iter()
            .map(|(name, vis, op, bm, buf, vjson)| OraLayerExport {
                name,
                visible: *vis,
                opacity_pct: *op,
                blend_mode: *bm,
                rgba8: buf,
                vector_json: vjson.as_deref(),
            })
            .collect();
        let native: Vec<_> = doc
            .layers
            .iter()
            .map(|layer| {
                let (pixels, vector_json) = if layer.kind == LayerNodeKind::Vector {
                    (
                        None,
                        serde_json::to_string(&self.snapshot_vector_items(layer.id)).ok(),
                    )
                } else {
                    (
                        self.layer_pixels
                            .get(&layer.id)
                            .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                            .map(|(_, _, pixels)| pixels.as_slice()),
                        None,
                    )
                };
                crate::io::NativeLayerExport {
                    metadata: layer,
                    pixels,
                    vector_json,
                }
            })
            .collect();
        match save_ora_atomic(
            &path,
            doc.width,
            doc.height,
            doc.dpi,
            doc.background_rgba,
            crate::io::OraSaveLayers {
                stack: &exports,
                native: &native,
            },
        ) {
            Ok(()) => {
                self.record_recent_file(&path);
                let title = path.file_stem().and_then(|s| s.to_str()).map(str::to_owned);
                self.dispatch(AppCommand::MarkSaved {
                    id: doc.id,
                    file_path: Some(path.to_string_lossy().into_owned()),
                    title,
                });
                self.status_notice = Some(format!(
                    "Saved {}",
                    path.file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("document.ora")
                ));
            }
            Err(err) => {
                self.status_notice = Some(format!("Save failed: {err}"));
            }
        }
    }

    fn export_document_to_raster(&mut self, doc: &DocumentTab, target: &Path, mark_saved: bool) {
        let owned_layers = self.build_doc_layer_buffers(doc);
        let exports: Vec<OraLayerExport<'_>> = owned_layers
            .iter()
            .map(|(name, vis, op, bm, buf, vjson)| OraLayerExport {
                name,
                visible: *vis,
                opacity_pct: *op,
                blend_mode: *bm,
                rgba8: buf,
                vector_json: vjson.as_deref(),
            })
            .collect();
        let flat = composite_flat_rgba8(doc.width, doc.height, doc.background_rgba, &exports);
        match export_raster_atomic(target, doc.width, doc.height, &flat) {
            Ok(()) => {
                if mark_saved {
                    self.dispatch(AppCommand::MarkSaved {
                        id: doc.id,
                        file_path: None,
                        title: None,
                    });
                }
                let action = if mark_saved { "Overwrote" } else { "Exported" };
                self.status_notice = Some(format!(
                    "{action} {}",
                    target
                        .file_name()
                        .and_then(|s| s.to_str())
                        .unwrap_or("image")
                ));
            }
            Err(err) => {
                self.status_notice = Some(format!("Export failed: {err}"));
            }
        }
    }

    fn poll_io_dialogs_and_drops(&mut self, ui: &Ui, state: &AppState) {
        let ctx = ui.ctx();
        if let Some(paths) = self.import_brush_tip_dialog.poll()
            && let Some(path) = paths.into_iter().next()
        {
            if let Some(mask) = import_brush_tip_from_file(&path) {
                if let Some(dlg) = self.active_brush_style_dialog.as_mut() {
                    dlg.spec.custom_tip = Some(custom_tip_to_ui(&mask));
                    dlg.dirty = true;
                    dlg.preview_dirty = true;
                } else {
                    self.active_brush_custom_tip = Some(std::sync::Arc::new(mask.clone()));
                }
                self.status_notice = Some(format!(
                    "Imported {}x{} custom brush tip",
                    mask.width, mask.height
                ));
            } else {
                self.status_notice = Some(format!(
                    "Could not import brush tip from {}",
                    path.display()
                ));
            }
        }
        if let Some(paths) = self.import_art_ribbon_dialog.poll()
            && let Some(path) = paths.into_iter().next()
        {
            if let Some(ribbon) = import_art_ribbon_from_file(&path) {
                if let Some(dlg) = self.active_brush_style_dialog.as_mut() {
                    dlg.spec.art_ribbon_image = Some(art_ribbon_to_ui(&ribbon));
                    dlg.spec.art_ribbon_enabled = true;
                    dlg.dirty = true;
                    dlg.preview_dirty = true;
                    dlg.ribbon_tex_dirty = true;
                } else {
                    self.active_art_ribbon = Some(std::sync::Arc::new(ribbon.clone()));
                    self.brush_style.art_ribbon.enabled = true;
                }
                self.status_notice = Some(format!(
                    "Imported {}x{} 3-Slice Art Ribbon artwork",
                    ribbon.width, ribbon.height
                ));
            } else {
                self.status_notice = Some(format!(
                    "Could not import Art Ribbon from {}",
                    path.display()
                ));
            }
        }
        if let Some(paths) = self.open_dialog.poll() {
            for p in paths {
                self.open_path_into_workspace(&p);
            }
        }
        if let Some(path_opt) = self.save_ora_dialog.poll() {
            let pending_close_id = self.pending_save_then_close_doc_id.take();
            if let Some(path) = path_opt {
                let target_doc = pending_close_id
                    .and_then(|id| state.documents.iter().find(|d| d.id == id))
                    .or_else(|| state.active_document());
                if let Some(doc) = target_doc {
                    self.save_document_to_ora(doc, &path);
                }
                if let Some(closed_id) = pending_close_id {
                    self.pending_close_queue.retain(|&id| id != closed_id);
                    self.dispatch(AppCommand::CloseDocument { id: closed_id });
                    self.advance_pending_close_queue(ctx, state);
                }
            } else if pending_close_id.is_some() {
                // User cancelled the Save dialog — abort closing the remaining queue.
                self.pending_close_queue.clear();
                self.pending_close_quit = false;
            }
        }
        if let Some(path) = self.vector_export_dialog.poll() {
            let target = self.vector_export_target.take();
            if let (Some(path), Some((doc_id, layer_id))) = (path, target)
                && let Some(doc) = state.documents.iter().find(|doc| doc.id == doc_id)
                && let Some(layer) = doc.layers.iter().find(|layer| layer.id == layer_id)
            {
                let path = path.with_extension("svg");
                let items = self.snapshot_vector_items(layer_id);
                self.status_notice = Some(
                    match crate::io::export_vector_svg_atomic(
                        &path,
                        doc.width,
                        doc.height,
                        layer.opacity_pct,
                        &items,
                    ) {
                        Ok(()) => format!("Exported {}", path.display()),
                        Err(err) => format!("Export failed: {err}"),
                    },
                );
            }
        }
        if let Some(Some(path)) = self.export_dialog.poll()
            && let Some(doc) = state.active_document()
        {
            self.export_document_to_raster(doc, &path, false);
        }
        let drop = poll_file_drop(ctx);
        if drop.hovering_count > 0 {
            paint_drop_overlay(
                ui,
                ctx.content_rect(),
                &format!(
                    "Drop {} file(s) to open in Photon Painter",
                    drop.hovering_count
                ),
            );
        }
        for p in drop.dropped_paths {
            self.open_path_into_workspace(&p);
        }
    }

    fn active_doc_size(state: &AppState) -> Option<(u64, Vec2)> {
        state
            .active_document()
            .map(|d| (d.id, Vec2::new(d.width as f32, d.height as f32)))
    }

    fn sync_core_zoom_pct(&self, view_pct: f64) {
        self.dispatch(AppCommand::SetZoom {
            zoom_pct: view_pct.round().clamp(1.0, 12800.0) as u32,
        });
    }

    fn step_active_zoom(&mut self, ctx: &Context, state: &AppState, zoom_in: bool) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let ppp = ctx.pixels_per_point();
            let vp = self.last_viewport_rect;
            let pct = {
                let view = self.views_by_doc.entry(id).or_default();
                let next = next_zoom_ladder_step(view.view_zoom_pct(ppp), zoom_in);
                view.set_view_zoom_centered(next, ppp, vp, doc_size);
                view.view_zoom_pct(ppp)
            };
            self.sync_core_zoom_pct(pct);
        }
    }

    fn set_active_zoom_pct(&mut self, ctx: &Context, state: &AppState, pct: f64) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let ppp = ctx.pixels_per_point();
            let vp = self.last_viewport_rect;
            let out_pct = {
                let view = self.views_by_doc.entry(id).or_default();
                view.set_view_zoom_centered(pct, ppp, vp, doc_size);
                view.view_zoom_pct(ppp)
            };
            self.sync_core_zoom_pct(out_pct);
        }
    }

    fn fit_active_doc(&mut self, ctx: &Context, state: &AppState) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            self.fit_doc_to_size(ctx, id, doc_size.x as u32, doc_size.y as u32);
        }
    }

    fn fit_doc_to_size(&mut self, ctx: &Context, doc_id: u64, width: u32, height: u32) {
        let ppp = ctx.pixels_per_point();
        let vp = self.last_viewport_rect;
        let doc_size = Vec2::new(width.max(1) as f32, height.max(1) as f32);
        let pct = {
            let view = self.views_by_doc.entry(doc_id).or_default();
            view.fit_to_view(vp, doc_size, ppp);
            view.view_zoom_pct(ppp)
        };
        self.sync_core_zoom_pct(pct);
    }

    fn fill_active_doc(&mut self, ctx: &Context, state: &AppState) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let ppp = ctx.pixels_per_point();
            let vp = self.last_viewport_rect;
            let pct = {
                let view = self.views_by_doc.entry(id).or_default();
                view.fill_to_view(vp, doc_size, ppp);
                view.view_zoom_pct(ppp)
            };
            self.sync_core_zoom_pct(pct);
        }
    }

    fn set_active_rotation(&mut self, state: &AppState, angle_deg: f64) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.set_rotation_about_center(angle_deg, vp, doc_size);
        }
    }

    fn rotate_active_by(&mut self, state: &AppState, delta_deg: f64) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            let next = view.angle_deg + delta_deg;
            view.set_rotation_about_center(next, vp, doc_size);
        }
    }

    fn scroll_active_page(&mut self, state: &AppState, dx: f32, dy: f32) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.scroll_page(dx, dy, vp, doc_size);
        }
    }

    fn toggle_active_mirror_x(&mut self, state: &AppState) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.toggle_mirror_x(vp, doc_size);
        }
    }

    fn pan_active_by(&mut self, state: &AppState, dx: f32, dy: f32) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.pan.x += dx;
            view.pan.y += dy;
            view.constrain_pan(vp, doc_size);
        }
    }

    fn scroll_active_corner(&mut self, state: &AppState, top_left: bool) {
        if let Some((id, doc_size)) = Self::active_doc_size(state) {
            let vp = self.last_viewport_rect;
            let view = self.views_by_doc.entry(id).or_default();
            view.scroll_to_corner(top_left, vp, doc_size);
        }
    }

    fn push_history(&mut self, tx: HistoryTransaction) {
        push_history_transaction(&mut self.undo_stack, &mut self.redo_stack, tx);
    }

    fn push_pixel_undo(&mut self, label: impl Into<String>, entry: PixelPatchUndo) {
        let doc_id = entry.doc_id;
        self.push_history(HistoryTransaction {
            doc_id,
            label: label.into(),
            deltas: vec![UndoDelta::PixelPatch(entry)],
        });
    }

    fn push_selection_undo(
        &mut self,
        doc_id: u64,
        label: impl Into<String>,
        width: u32,
        height: u32,
        before: Option<Vec<u8>>,
        after: Option<Vec<u8>>,
    ) {
        if before == after {
            return;
        }
        self.push_history(HistoryTransaction {
            doc_id,
            label: label.into(),
            deltas: vec![UndoDelta::SelectionPatch {
                doc_id,
                before,
                after,
                width,
                height,
            }],
        });
    }

    fn has_active_selection(&self, doc_id: u64) -> bool {
        self.selections_by_doc
            .get(&doc_id)
            .is_some_and(|s| !s.is_empty())
    }

    fn canvas_texture_options(filter: egui::TextureFilter) -> TextureOptions {
        TextureOptions {
            magnification: filter,
            minification: egui::TextureFilter::Linear,
            ..Default::default()
        }
    }

    fn invalidate_quick_mask_texture(&mut self, doc_id: u64) {
        self.quick_mask_textures.remove(&doc_id);
        self.quick_mask_texture_filters.remove(&doc_id);
    }

    fn update_quick_mask_texture_partial(&mut self, doc_id: u64, dirty: PixelRect) {
        if let Some(tex) = self.quick_mask_textures.get_mut(&doc_id)
            && let Some(sel) = self.selections_by_doc.get(&doc_id)
        {
            let w = sel.width() as usize;
            let raw = sel.raw_mask();
            let pw = dirty.width() as usize;
            let ph = dirty.height() as usize;
            let mut rgba = vec![0u8; pw * ph * 4];
            for ly in 0..ph {
                let sy = (dirty.y0 as usize) + ly;
                for lx in 0..pw {
                    let sx = (dirty.x0 as usize) + lx;
                    let m = raw[sy * w + sx];
                    let alpha = (((255u16 - m as u16) * 110) / 255) as u8;
                    let off = (ly * pw + lx) * 4;
                    rgba[off] = 220;
                    rgba[off + 1] = 40;
                    rgba[off + 2] = 40;
                    rgba[off + 3] = alpha;
                }
            }
            let img = ColorImage::from_rgba_unmultiplied([pw, ph], &rgba);
            let filter = self.canvas_tex_filter;
            tex.set_partial(
                [dirty.x0 as usize, dirty.y0 as usize],
                img,
                Self::canvas_texture_options(filter),
            );
            self.quick_mask_texture_filters.insert(doc_id, filter);
        } else {
            self.quick_mask_textures.remove(&doc_id);
            self.quick_mask_texture_filters.remove(&doc_id);
        }
    }

    fn apply_selection_snapshot(
        &mut self,
        doc_id: u64,
        width: u32,
        height: u32,
        raw: Option<&[u8]>,
    ) {
        match raw {
            Some(bytes) if bytes.len() == (width as usize) * (height as usize) => {
                let sel = self
                    .selections_by_doc
                    .entry(doc_id)
                    .or_insert_with(|| SelectionMask::new_empty(width, height));
                if sel.width() != width || sel.height() != height {
                    *sel = SelectionMask::new_empty(width, height);
                }
                sel.raw_mask_mut().copy_from_slice(bytes);
                sel.rebuild_cache();
            }
            _ => {
                self.selections_by_doc.remove(&doc_id);
            }
        }
        self.invalidate_quick_mask_texture(doc_id);
    }

    fn update_layer_texture_partial(&mut self, layer_id: u64, dirty: PixelRect) {
        if let Some(tex) = self.layer_textures.get_mut(&layer_id)
            && let Some((w, _h, rgba)) = self.layer_pixels.get(&layer_id)
        {
            let patch = extract_rgba_patch(rgba, *w, dirty);
            let img = ColorImage::from_rgba_unmultiplied(
                [dirty.width() as usize, dirty.height() as usize],
                &patch,
            );
            let filter = self.canvas_tex_filter;
            tex.set_partial(
                [dirty.x0 as usize, dirty.y0 as usize],
                img,
                Self::canvas_texture_options(filter),
            );
            self.layer_texture_filters.insert(layer_id, filter);
        }
    }

    fn reupload_layer_texture_full(&mut self, layer_id: u64) {
        if let Some((w, h, rgba)) = self.layer_pixels.get(&layer_id) {
            let dims = [*w as usize, *h as usize];
            if let Some(tex) = self.layer_textures.get_mut(&layer_id) {
                if tex.size() == dims {
                    let img = ColorImage::from_rgba_unmultiplied(dims, rgba);
                    let filter = self.canvas_tex_filter;
                    tex.set(img, Self::canvas_texture_options(filter));
                    self.layer_texture_filters.insert(layer_id, filter);
                } else {
                    self.layer_textures.remove(&layer_id);
                    self.layer_texture_filters.remove(&layer_id);
                }
            }
        }
    }

    fn undo_active_doc(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        if let Some(pos) = self.undo_stack.iter().rposition(|e| e.doc_id == doc.id) {
            let tx = self.undo_stack.remove(pos);
            let mut dirty_layers: Vec<(u64, PixelRect)> = Vec::new();
            let mut sel_restores: Vec<(u64, u32, u32, Option<Vec<u8>>)> = Vec::new();
            let mut vector_restores: Vec<(u64, Vec<VectorShapeItem>)> = Vec::new();
            for delta in tx.deltas.iter().rev() {
                match delta {
                    UndoDelta::LayerStack { before, .. } => {
                        self.restore_layer_stack(doc, before);
                    }
                    UndoDelta::RasterizedLayer { before, .. } => {
                        self.restore_rasterized_layer(doc, before);
                    }
                    UndoDelta::LayerMaskEffect {
                        layer_id, before, ..
                    } => {
                        self.dispatch(AppCommand::SetLayerMaskEffect {
                            id: *layer_id,
                            effect: *before,
                        });
                    }
                    UndoDelta::AddedLayerSubtree {
                        root_id,
                        previous_active_id,
                        content,
                        ..
                    } => {
                        self.dispatch(AppCommand::RemoveLayer { id: *root_id });
                        self.dispatch(AppCommand::SelectLayer {
                            id: *previous_active_id,
                        });
                        for entry in content {
                            self.layer_pixels.remove(&entry.layer.id);
                            self.vector_layers.remove(&entry.layer.id);
                            self.layer_textures.remove(&entry.layer.id);
                        }
                    }
                    UndoDelta::PixelPatch(entry) => {
                        if let Some((w, _h, rgba)) = self.layer_pixels.get_mut(&entry.layer_id) {
                            apply_rgba_patch(rgba, *w, entry.rect, &entry.before);
                            dirty_layers.push((entry.layer_id, entry.rect));
                        }
                    }
                    UndoDelta::SelectionPatch {
                        doc_id,
                        before,
                        width,
                        height,
                        ..
                    } => {
                        sel_restores.push((*doc_id, *width, *height, before.clone()));
                    }
                    UndoDelta::DocumentGeometry {
                        doc_id,
                        before_width,
                        before_height,
                        before_bg_rgba,
                        layers,
                        selection_before,
                        ..
                    } => {
                        self.dispatch(AppCommand::ResizeDocument {
                            width: *before_width,
                            height: *before_height,
                            background_rgba: Some(*before_bg_rgba),
                        });
                        for (lid, before_rgba, _) in layers {
                            self.layer_pixels
                                .insert(*lid, (*before_width, *before_height, before_rgba.clone()));
                            self.layer_textures.remove(lid);
                        }
                        sel_restores.push((
                            *doc_id,
                            *before_width,
                            *before_height,
                            selection_before.clone(),
                        ));
                    }
                    UndoDelta::VectorLayerPatch {
                        layer_id, before, ..
                    } => {
                        vector_restores.push((*layer_id, before.clone()));
                    }
                }
            }
            let label = tx.label.clone();
            self.redo_stack.push(tx);
            for (lid, rect) in dirty_layers {
                self.update_layer_texture_partial(lid, rect);
            }
            for (lid, snapshot) in vector_restores {
                if let Some(current) = self.host.core.latest_snapshot().active_document() {
                    self.restore_vector_layer_snapshot(
                        lid,
                        current.width,
                        current.height,
                        snapshot,
                    );
                }
            }
            for (did, w, h, snap) in sel_restores {
                self.apply_selection_snapshot(did, w, h, snap.as_deref());
            }
            self.status_notice = Some(format!("Undo: {label}"));
        }
    }

    fn redo_active_doc(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        if let Some(pos) = self.redo_stack.iter().rposition(|e| e.doc_id == doc.id) {
            let tx = self.redo_stack.remove(pos);
            let mut dirty_layers: Vec<(u64, PixelRect)> = Vec::new();
            let mut sel_restores: Vec<(u64, u32, u32, Option<Vec<u8>>)> = Vec::new();
            let mut vector_restores: Vec<(u64, Vec<VectorShapeItem>)> = Vec::new();
            for delta in &tx.deltas {
                match delta {
                    UndoDelta::LayerStack { after, .. } => {
                        self.restore_layer_stack(doc, after);
                    }
                    UndoDelta::RasterizedLayer { after, .. } => {
                        self.restore_rasterized_layer(doc, after);
                    }
                    UndoDelta::LayerMaskEffect {
                        layer_id, after, ..
                    } => {
                        self.dispatch(AppCommand::SetLayerMaskEffect {
                            id: *layer_id,
                            effect: *after,
                        });
                    }
                    UndoDelta::AddedLayerSubtree {
                        doc_id,
                        index,
                        root_id,
                        content,
                        ..
                    } => {
                        self.dispatch(AppCommand::RestoreLayerSubtree {
                            doc_id: *doc_id,
                            index: *index,
                            active_layer_id: *root_id,
                            layers: content.iter().map(|entry| entry.layer.clone()).collect(),
                        });
                        for entry in content {
                            if let Some(items) = &entry.vector_items {
                                self.restore_vector_layer_snapshot(
                                    entry.layer.id,
                                    doc.width,
                                    doc.height,
                                    items.clone(),
                                );
                            } else if let Some(pixels) = &entry.pixels {
                                self.layer_pixels.insert(entry.layer.id, pixels.clone());
                            }
                        }
                    }
                    UndoDelta::PixelPatch(entry) => {
                        if let Some((w, _h, rgba)) = self.layer_pixels.get_mut(&entry.layer_id) {
                            apply_rgba_patch(rgba, *w, entry.rect, &entry.after);
                            dirty_layers.push((entry.layer_id, entry.rect));
                        }
                    }
                    UndoDelta::SelectionPatch {
                        doc_id,
                        after,
                        width,
                        height,
                        ..
                    } => {
                        sel_restores.push((*doc_id, *width, *height, after.clone()));
                    }
                    UndoDelta::DocumentGeometry {
                        doc_id,
                        after_width,
                        after_height,
                        after_bg_rgba,
                        layers,
                        selection_after,
                        ..
                    } => {
                        self.dispatch(AppCommand::ResizeDocument {
                            width: *after_width,
                            height: *after_height,
                            background_rgba: Some(*after_bg_rgba),
                        });
                        for (lid, _, after_rgba) in layers {
                            self.layer_pixels
                                .insert(*lid, (*after_width, *after_height, after_rgba.clone()));
                            self.layer_textures.remove(lid);
                        }
                        sel_restores.push((
                            *doc_id,
                            *after_width,
                            *after_height,
                            selection_after.clone(),
                        ));
                    }
                    UndoDelta::VectorLayerPatch {
                        layer_id, after, ..
                    } => {
                        vector_restores.push((*layer_id, after.clone()));
                    }
                }
            }
            let label = tx.label.clone();
            self.undo_stack.push(tx);
            for (lid, rect) in dirty_layers {
                self.update_layer_texture_partial(lid, rect);
            }
            for (lid, snapshot) in vector_restores {
                if let Some(current) = self.host.core.latest_snapshot().active_document() {
                    self.restore_vector_layer_snapshot(
                        lid,
                        current.width,
                        current.height,
                        snapshot,
                    );
                }
            }
            for (did, w, h, snap) in sel_restores {
                self.apply_selection_snapshot(did, w, h, snap.as_deref());
            }
            self.status_notice = Some(format!("Redo: {label}"));
        }
    }

    // =========================================================================
    // Wave 1: Image Size, Canvas Size, Crop, Quick Transforms & Free Transform
    // =========================================================================

    fn open_canvas_size_dialog(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        self.active_image_size_dialog = None;
        let Some(doc) = state.active_document() else {
            return;
        };
        self.active_canvas_size_dialog = Some(CanvasSizeDialog::new(
            doc.id,
            doc.width,
            doc.height,
            doc.dpi,
            doc.background_rgba,
            state.preferences.live_preview_default,
        ));
    }

    fn open_image_size_dialog(&mut self, state: &AppState) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        self.active_canvas_size_dialog = None;
        let Some(doc) = state.active_document() else {
            return;
        };
        self.active_image_size_dialog = Some(ImageSizeDialog::new(
            doc.id,
            doc.width,
            doc.height,
            doc.dpi,
            doc.background_rgba,
            state.preferences.live_preview_default,
        ));
    }

    fn read_or_zero_layer_buf(&self, layer_id: u64, w: u32, h: u32) -> Vec<u8> {
        let expected = (w as usize) * (h as usize) * 4;
        if let Some((lw, lh, buf)) = self.layer_pixels.get(&layer_id)
            && *lw == w
            && *lh == h
            && buf.len() == expected
        {
            buf.clone()
        } else {
            vec![0u8; expected]
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_document_geometry_change(
        &mut self,
        ctx: &Context,
        doc: &DocumentTab,
        label: impl Into<String>,
        after_width: u32,
        after_height: u32,
        after_bg_rgba: [u8; 4],
        layers: Vec<(u64, Vec<u8>, Vec<u8>)>,
        selection_before: Option<Vec<u8>>,
        selection_after: Option<Vec<u8>>,
        transform_vector: Option<impl Fn(&mut VectorShapeItem)>,
    ) {
        self.dispatch(AppCommand::ResizeDocument {
            width: after_width,
            height: after_height,
            background_rgba: Some(after_bg_rgba),
        });
        for (lid, _, after_rgba) in &layers {
            self.layer_pixels
                .insert(*lid, (after_width, after_height, after_rgba.clone()));
            self.layer_textures.remove(lid);
        }
        self.apply_selection_snapshot(
            doc.id,
            after_width,
            after_height,
            selection_after.as_deref(),
        );
        self.crop_tool.clear();
        let lbl = label.into();
        let mut deltas = vec![UndoDelta::DocumentGeometry {
            doc_id: doc.id,
            before_width: doc.width,
            before_height: doc.height,
            before_bg_rgba: doc.background_rgba,
            after_width,
            after_height,
            after_bg_rgba,
            layers,
            selection_before,
            selection_after,
        }];
        if let Some(transform_vector) = transform_vector {
            for layer in doc
                .layers
                .iter()
                .filter(|layer| layer.kind == LayerNodeKind::Vector)
            {
                let before = self.snapshot_vector_items(layer.id);
                let mut after = before.clone();
                after.iter_mut().for_each(&transform_vector);
                self.restore_vector_layer_snapshot(
                    layer.id,
                    after_width,
                    after_height,
                    after.clone(),
                );
                deltas.push(UndoDelta::VectorLayerPatch {
                    doc_id: doc.id,
                    layer_id: layer.id,
                    before,
                    after,
                });
            }
        }
        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: lbl.clone(),
            deltas,
        });
        self.fit_doc_to_size(ctx, doc.id, after_width, after_height);
        self.status_notice = Some(format!("{lbl} ({after_width}×{after_height})"));
    }

    fn apply_canvas_size(
        &mut self,
        ctx: &Context,
        state: &AppState,
        dst_w: u32,
        dst_h: u32,
        anchor: UiAnchor3x3,
        after_bg: [u8; 4],
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if dst_w == doc.width && dst_h == doc.height && after_bg == doc.background_rgba {
            return;
        }
        let (ax, ay) = anchor.factors();
        let (ox, oy) = canvas_anchor_offset(doc.width, doc.height, dst_w, dst_h, ax, ay);
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint
                && !(layer.kind.is_mask() && self.layer_pixels.contains_key(&layer.id))
            {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let after = resize_canvas_rgba(
                &before,
                doc.width,
                doc.height,
                dst_w,
                dst_h,
                ox,
                oy,
                [0, 0, 0, 0],
            );
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| resize_canvas_mask(raw, doc.width, doc.height, dst_w, dst_h, ox, oy));

        self.commit_document_geometry_change(
            ctx,
            doc,
            "Canvas Size",
            dst_w,
            dst_h,
            after_bg,
            layers_undo,
            sel_before,
            sel_after,
            Some(|item: &mut VectorShapeItem| translate_vector_item(item, ox as f32, oy as f32)),
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_image_size(
        &mut self,
        ctx: &Context,
        state: &AppState,
        dst_w: u32,
        dst_h: u32,
        filter: ResampleFilter,
        mode: ImageResizeMode,
        pad_bg: [u8; 4],
    ) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let is_pad = mode == ImageResizeMode::PadFill;
        let after_bg = if is_pad { pad_bg } else { doc.background_rgba };
        if dst_w == doc.width && dst_h == doc.height && after_bg == doc.background_rgba {
            return;
        }
        let layer_pad = if is_pad { Some([0, 0, 0, 0]) } else { None };
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint
                && !(layer.kind.is_mask() && self.layer_pixels.contains_key(&layer.id))
            {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let after = resize_image_rgba(
                &before, doc.width, doc.height, dst_w, dst_h, filter, layer_pad,
            );
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| resize_image_mask(raw, doc.width, doc.height, dst_w, dst_h, filter, is_pad));

        let (fit_w, fit_h) = if is_pad {
            painter_core::engine::transform::fit_dimensions(doc.width, doc.height, dst_w, dst_h)
        } else {
            (dst_w, dst_h)
        };
        self.commit_document_geometry_change(
            ctx,
            doc,
            "Image Size",
            dst_w,
            dst_h,
            after_bg,
            layers_undo,
            sel_before,
            sel_after,
            Some(|item: &mut VectorShapeItem| {
                let sx = fit_w as f32 / doc.width as f32;
                let sy = fit_h as f32 / doc.height as f32;
                scale_vector_item(item, [0.0, 0.0], sx, sy);
                item.stroke_width *= (sx + sy) * 0.5;
                translate_vector_item(
                    item,
                    ((dst_w - fit_w) / 2) as f32,
                    ((dst_h - fit_h) / 2) as f32,
                );
            }),
        );
    }

    fn apply_document_crop(
        &mut self,
        ctx: &Context,
        state: &AppState,
        rect: PixelRect,
        label: &str,
    ) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(clamped) = PixelRect::from_clamped(
            rect.x0 as i32,
            rect.y0 as i32,
            rect.x1 as i32,
            rect.y1 as i32,
            doc.width,
            doc.height,
        ) else {
            return;
        };
        let new_w = clamped.width();
        let new_h = clamped.height();
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint
                && !(layer.kind.is_mask() && self.layer_pixels.contains_key(&layer.id))
            {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let (_, _, after) = crop_rgba(&before, doc.width, doc.height, clamped);
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| crop_mask(raw, doc.width, doc.height, clamped).2);

        self.commit_document_geometry_change(
            ctx,
            doc,
            label,
            new_w,
            new_h,
            doc.background_rgba,
            layers_undo,
            sel_before,
            sel_after,
            Some(|item: &mut VectorShapeItem| {
                translate_vector_item(item, -(clamped.x0 as f32), -(clamped.y0 as f32))
            }),
        );
    }

    fn crop_to_selection(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(bounds) = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .and_then(|m| m.bounds())
        else {
            self.status_notice = Some(s.block_no_active_selection.to_owned());
            return;
        };
        self.apply_document_crop(ctx, state, bounds, s.menu_crop_to_selection);
    }

    fn apply_document_quick_transform(
        &mut self,
        ctx: &Context,
        state: &AppState,
        kind: QuickTransformKind,
    ) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let (new_w, new_h) = match kind {
            QuickTransformKind::Rotate90Cw | QuickTransformKind::Rotate90Ccw => {
                (doc.height, doc.width)
            }
            QuickTransformKind::Rotate180
            | QuickTransformKind::FlipHorizontal
            | QuickTransformKind::FlipVertical => (doc.width, doc.height),
        };
        let mut layers_undo = Vec::new();
        for layer in &doc.layers {
            if layer.kind != LayerNodeKind::Paint
                && !(layer.kind.is_mask() && self.layer_pixels.contains_key(&layer.id))
            {
                continue;
            }
            let before = self.read_or_zero_layer_buf(layer.id, doc.width, doc.height);
            let (_, _, after) = quick_transform_rgba(&before, doc.width, doc.height, kind);
            layers_undo.push((layer.id, before, after));
        }
        let sel_before = self
            .selections_by_doc
            .get(&doc.id)
            .filter(|m| !m.is_empty())
            .map(|m| m.raw_mask().to_vec());
        let sel_after = sel_before
            .as_deref()
            .map(|raw| quick_transform_mask(raw, doc.width, doc.height, kind).2);

        self.commit_document_geometry_change(
            ctx,
            doc,
            format!("Image {}", kind.label()),
            new_w,
            new_h,
            doc.background_rgba,
            layers_undo,
            sel_before,
            sel_after,
            None::<fn(&mut VectorShapeItem)>,
        );
    }

    fn apply_layer_quick_transform(
        &mut self,
        state: &AppState,
        s: &Strings,
        kind: QuickTransformKind,
    ) {
        if self.free_transform.is_some() {
            self.cancel_free_transform();
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let opts = ApplyOptions {
            target: ApplyTarget::ActiveLayer,
            clip_to_selection: has_sel,
        };
        if let Err(reason) =
            resolve_apply_targets(doc, opts, OperationKind::PixelPaint, has_sel, false)
        {
            self.status_notice = Some(block_reason_message(s, reason).to_owned());
            return;
        }
        let lid = doc.active_layer_id;
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let buf = &mut self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
            .2;
        let sel_opt = self.selections_by_doc.get_mut(&doc.id);
        let tx =
            apply_quick_transform_to_layer(doc.id, lid, doc.width, doc.height, buf, sel_opt, kind);
        if let Some(tx) = tx {
            self.reupload_layer_texture_full(lid);
            self.invalidate_quick_mask_texture(doc.id);
            let lbl = tx.label.clone();
            self.push_history(tx);
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
            self.status_notice = Some(lbl);
        } else {
            self.status_notice = Some("Nothing to transform on active layer".to_owned());
        }
    }

    fn begin_free_transform(&mut self, state: &AppState, s: &Strings) {
        self.begin_free_transform_in_mode(state, s, TransformMode::Free);
    }

    fn begin_free_transform_in_mode(&mut self, state: &AppState, s: &Strings, mode: TransformMode) {
        if let Some(ft) = self.free_transform.as_mut() {
            ft.set_mode(mode);
            self.update_free_transform_preview();
            return;
        }
        let Some(doc) = state.active_document() else {
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let opts = ApplyOptions {
            target: ApplyTarget::ActiveLayer,
            clip_to_selection: has_sel,
        };
        if let Err(reason) =
            resolve_apply_targets(doc, opts, OperationKind::PixelPaint, has_sel, false)
        {
            self.status_notice = Some(block_reason_message(s, reason).to_owned());
            return;
        }
        let lid = doc.active_layer_id;
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let buf = &self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
            .2;
        let sel_ref = self.selections_by_doc.get(&doc.id);
        if let Some(sess) =
            FloatingTransformSession::begin(doc.id, lid, doc.width, doc.height, buf, sel_ref)
        {
            let mut ft = FreeTransformState::new(sess);
            if mode != TransformMode::Free {
                ft.set_mode(mode);
            }
            self.free_transform = Some(ft);
            self.status_notice = Some(s.menu_free_transform.to_owned());
        } else {
            self.status_notice = Some("Active layer has no pixels to transform".to_owned());
        }
    }

    fn update_free_transform_preview(&mut self) {
        let Some(ft) = self.free_transform.as_ref() else {
            return;
        };
        let doc_id = ft.session.doc_id();
        let lid = ft.session.layer_id();
        let has_sel = ft.session.has_selection();
        if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            let _ = ft.session.render_preview(buf, sel);
        }
        self.reupload_layer_texture_full(lid);
        if has_sel {
            self.invalidate_quick_mask_texture(doc_id);
        }
    }

    fn commit_free_transform(&mut self) {
        let Some(ft) = self.free_transform.take() else {
            return;
        };
        let doc_id = ft.session.doc_id();
        let lid = ft.session.layer_id();
        if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            let _ = ft.session.render_preview(buf, sel);
            let sel_ref = self.selections_by_doc.get(&doc_id);
            let tx = ft
                .session
                .commit_transaction(&ft.commit_label, buf, sel_ref);
            if !tx.is_empty() {
                self.push_history(tx);
                self.dispatch(AppCommand::MarkDirty { id: doc_id });
            }
        }
        self.reupload_layer_texture_full(lid);
        if ft.session.has_selection() {
            self.invalidate_quick_mask_texture(doc_id);
        }
        self.status_notice = Some(format!("{} applied", ft.commit_label));
    }

    fn promote_free_transform_to_new_layer(&mut self) {
        let Some(ft) = self.free_transform.take() else {
            return;
        };
        let doc_id = ft.session.doc_id();
        let orig_lid = ft.session.layer_id();
        let cw = ft.session.canvas_w();
        let ch = ft.session.canvas_h();

        // Render the transformed floating content onto an isolated transparent buffer first,
        // then restore the original layer untouched.
        let isolated = ft.session.render_transformed_isolated();
        if let Some((_, _, orig_buf)) = self.layer_pixels.get_mut(&orig_lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            ft.session.restore(orig_buf, sel);
        }
        self.reupload_layer_texture_full(orig_lid);
        if ft.session.has_selection() {
            self.invalidate_quick_mask_texture(doc_id);
        }

        let layer_name = if ft.is_pasted {
            "Pasted Layer"
        } else {
            "Transformed Layer"
        };
        self.dispatch(AppCommand::AddLayer {
            name: Some(layer_name.to_owned()),
        });
        let updated = self.host.core.latest_snapshot();
        if let Some(udoc) = updated.active_document() {
            let new_lid = udoc.active_layer_id;
            let empty = vec![0u8; (cw as usize) * (ch as usize) * 4];
            if let Some(rect) = painter_core::engine::non_transparent_bounds(&isolated, cw, ch) {
                let before = extract_rgba_patch(&empty, cw, rect);
                let after = extract_rgba_patch(&isolated, cw, rect);
                self.push_pixel_undo(
                    format!("{} to New Layer", ft.commit_label),
                    PixelPatchUndo {
                        doc_id,
                        layer_id: new_lid,
                        rect,
                        before,
                        after,
                    },
                );
            }
            self.layer_pixels.insert(new_lid, (cw, ch, isolated));
            self.reupload_layer_texture_full(new_lid);
            self.dispatch(AppCommand::MarkDirty { id: doc_id });
        }
        self.status_notice = Some(format!("{} promoted to new layer", ft.commit_label));
    }

    fn cancel_free_transform(&mut self) {
        let Some(ft) = self.free_transform.take() else {
            return;
        };
        let doc_id = ft.session.doc_id();
        let lid = ft.session.layer_id();
        if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid) {
            let sel = self.selections_by_doc.get_mut(&doc_id);
            ft.session.restore(buf, sel);
        }
        self.reupload_layer_texture_full(lid);
        if ft.session.has_selection() {
            self.invalidate_quick_mask_texture(doc_id);
        }
        self.status_notice = Some(format!("{} cancelled", ft.commit_label));
    }

    fn update_gradient_live_preview(&mut self, state: &AppState) {
        let Some((doc_id, lid, quick_mask, start, end)) = self
            .gradient_tool
            .live_draft
            .as_ref()
            .map(|d| (d.doc_id, d.layer_id, d.quick_mask, d.start, d.end))
        else {
            return;
        };
        let Some(doc) = state.documents.iter().find(|d| d.id == doc_id) else {
            return;
        };
        let params = self.gradient_tool.to_gradient_params(start, end);
        let has_span = (end[0] - start[0]).hypot(end[1] - start[1]) >= 0.5;
        if quick_mask {
            let sel = self
                .selections_by_doc
                .entry(doc_id)
                .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
            if let Some(d) = self.gradient_tool.live_draft.as_ref()
                && sel.raw_mask().len() == d.before_buf.len()
            {
                sel.raw_mask_mut().copy_from_slice(&d.before_buf);
                sel.rebuild_cache();
            }
            if has_span {
                render_gradient_mask(sel, &params);
            }
            self.invalidate_quick_mask_texture(doc_id);
        } else {
            let alpha_locked = doc
                .layers
                .iter()
                .find(|l| l.id == lid)
                .is_some_and(|l| l.alpha_locked);
            if let Some((w, h, buf)) = self.layer_pixels.get_mut(&lid) {
                if let Some(d) = self.gradient_tool.live_draft.as_ref()
                    && buf.len() == d.before_buf.len()
                {
                    buf.copy_from_slice(&d.before_buf);
                }
                if has_span {
                    let sel_ref = self.selections_by_doc.get(&doc_id);
                    let _ = render_gradient_rgba(
                        doc_id,
                        lid,
                        buf,
                        *w,
                        *h,
                        sel_ref,
                        alpha_locked,
                        &params,
                    );
                }
            }
            self.reupload_layer_texture_full(lid);
        }
    }

    fn commit_gradient_live_draft(&mut self, state: &AppState) {
        self.gradient_tool.drag_handle = GradientHandleDrag::None;
        let Some(draft) = self.gradient_tool.live_draft.take() else {
            return;
        };
        let Some(doc) = state.documents.iter().find(|d| d.id == draft.doc_id) else {
            return;
        };
        let has_span = (draft.end[0] - draft.start[0]).hypot(draft.end[1] - draft.start[1]) >= 0.5;
        let params = self
            .gradient_tool
            .to_gradient_params(draft.start, draft.end);
        if draft.quick_mask {
            let before = if draft.before_sel_present {
                Some(draft.before_buf.clone())
            } else {
                None
            };
            if !has_span {
                if draft.before_sel_present {
                    if let Some(sel) = self.selections_by_doc.get_mut(&draft.doc_id)
                        && sel.raw_mask().len() == draft.before_buf.len()
                    {
                        sel.raw_mask_mut().copy_from_slice(&draft.before_buf);
                        sel.rebuild_cache();
                    }
                } else {
                    self.selections_by_doc.remove(&draft.doc_id);
                }
                self.invalidate_quick_mask_texture(draft.doc_id);
                return;
            }
            let sel = self
                .selections_by_doc
                .entry(draft.doc_id)
                .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
            if sel.raw_mask().len() == draft.before_buf.len() {
                sel.raw_mask_mut().copy_from_slice(&draft.before_buf);
                sel.rebuild_cache();
            }
            render_gradient_mask(sel, &params);
            let after = Some(sel.raw_mask().to_vec());
            self.invalidate_quick_mask_texture(draft.doc_id);
            self.push_selection_undo(
                draft.doc_id,
                "Gradient Quick Mask",
                doc.width,
                doc.height,
                before,
                after,
            );
        } else {
            let alpha_locked = doc
                .layers
                .iter()
                .find(|l| l.id == draft.layer_id)
                .is_some_and(|l| l.alpha_locked);
            let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
            let buf = &mut self
                .layer_pixels
                .entry(draft.layer_id)
                .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                .2;
            if buf.len() == draft.before_buf.len() {
                buf.copy_from_slice(&draft.before_buf);
            }
            if !has_span {
                self.reupload_layer_texture_full(draft.layer_id);
                return;
            }
            let sel_ref = self.selections_by_doc.get(&draft.doc_id);
            if let Some(undo) = render_gradient_rgba(
                draft.doc_id,
                draft.layer_id,
                buf,
                doc.width,
                doc.height,
                sel_ref,
                alpha_locked,
                &params,
            ) {
                let dirty = undo.rect;
                self.update_layer_texture_partial(draft.layer_id, dirty);
                self.push_pixel_undo("Gradient", undo);
                self.dispatch(AppCommand::MarkDirty { id: draft.doc_id });
            } else {
                self.reupload_layer_texture_full(draft.layer_id);
            }
        }
    }

    fn cancel_gradient_live_draft(&mut self) {
        self.gradient_tool.drag_handle = GradientHandleDrag::None;
        let Some(draft) = self.gradient_tool.live_draft.take() else {
            return;
        };
        if draft.quick_mask {
            if draft.before_sel_present {
                if let Some(sel) = self.selections_by_doc.get_mut(&draft.doc_id)
                    && sel.raw_mask().len() == draft.before_buf.len()
                {
                    sel.raw_mask_mut().copy_from_slice(&draft.before_buf);
                    sel.rebuild_cache();
                }
            } else {
                self.selections_by_doc.remove(&draft.doc_id);
            }
            self.invalidate_quick_mask_texture(draft.doc_id);
        } else {
            if let Some((_, _, buf)) = self.layer_pixels.get_mut(&draft.layer_id)
                && buf.len() == draft.before_buf.len()
            {
                buf.copy_from_slice(&draft.before_buf);
            }
            self.reupload_layer_texture_full(draft.layer_id);
        }
        self.status_notice = Some("Gradient cancelled".to_owned());
    }

    fn render_canvas_size_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(mut dlg) = self.active_canvas_size_dialog.take() else {
            return;
        };
        let spec = SharpDialogSpec {
            id: "canvas_size_dialog",
            title: s.menu_canvas_size,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: false,
        };
        let mut open_picker = false;
        let mut dialog_state = std::mem::replace(
            &mut dlg.dialog_state,
            SharpDialogState::new(Vec2::ZERO, Vec2::ZERO),
        );
        let mut live_preview = dlg.live_preview;
        let out = sharp_modal_dialog(
            ctx,
            &mut dialog_state,
            &spec,
            Some(&mut live_preview),
            |ui| {
                open_picker = dlg.render_body(ui, s);
            },
        );
        dlg.dialog_state = dialog_state;
        dlg.live_preview = live_preview;
        if open_picker {
            let rgb = dlg.custom_rgb;
            self.active_canvas_size_dialog = Some(dlg);
            self.open_size_dialog_color_picker(SizeDialogColorTarget::CanvasSize, rgb);
            return;
        }
        if out.reset {
            dlg.reset();
            self.active_canvas_size_dialog = Some(dlg);
            return;
        }
        if out.ok {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            let anchor = dlg.anchor;
            let bg = dlg.target_bg_rgba();
            self.apply_canvas_size(ctx, state, dst_w, dst_h, anchor, bg);
            return;
        }
        if out.cancel {
            return;
        }
        self.active_canvas_size_dialog = Some(dlg);
    }

    fn render_image_size_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(mut dlg) = self.active_image_size_dialog.take() else {
            return;
        };
        let spec = SharpDialogSpec {
            id: "image_size_dialog",
            title: s.menu_image_size,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: false,
        };
        let mut open_picker = false;
        let mut dialog_state = std::mem::replace(
            &mut dlg.dialog_state,
            SharpDialogState::new(Vec2::ZERO, Vec2::ZERO),
        );
        let mut live_preview = dlg.live_preview;
        let out = sharp_modal_dialog(
            ctx,
            &mut dialog_state,
            &spec,
            Some(&mut live_preview),
            |ui| {
                open_picker = dlg.render_body(ui, s);
            },
        );
        dlg.dialog_state = dialog_state;
        dlg.live_preview = live_preview;
        if open_picker {
            let rgb = dlg.custom_rgb;
            self.active_image_size_dialog = Some(dlg);
            self.open_size_dialog_color_picker(SizeDialogColorTarget::ImageSize, rgb);
            return;
        }
        if out.reset {
            dlg.reset();
            self.active_image_size_dialog = Some(dlg);
            return;
        }
        if out.ok {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            let filter = dlg.filter;
            let mode = dlg.mode;
            let bg = dlg.target_bg_rgba();
            self.apply_image_size(ctx, state, dst_w, dst_h, filter, mode, bg);
            return;
        }
        if out.cancel {
            return;
        }
        self.active_image_size_dialog = Some(dlg);
    }

    fn select_all_active(&mut self, state: &AppState) {
        if let Some(doc) = state.active_document() {
            let before = self
                .selections_by_doc
                .get(&doc.id)
                .map(|s| s.raw_mask().to_vec());
            let sel = self
                .selections_by_doc
                .entry(doc.id)
                .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
            sel.select_all();
            let after = Some(sel.raw_mask().to_vec());
            self.invalidate_quick_mask_texture(doc.id);
            self.push_selection_undo(doc.id, "Select All", doc.width, doc.height, before, after);
        }
    }

    fn deselect_active(&mut self, state: &AppState) {
        if let Some(doc) = state.active_document() {
            let before = self
                .selections_by_doc
                .get(&doc.id)
                .filter(|s| !s.is_empty())
                .map(|s| s.raw_mask().to_vec());
            if let Some(ref bytes) = before {
                self.last_deselected_by_doc.insert(doc.id, bytes.clone());
            }
            if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                sel.deselect();
                let after = Some(sel.raw_mask().to_vec());
                self.invalidate_quick_mask_texture(doc.id);
                self.push_selection_undo(doc.id, "Deselect", doc.width, doc.height, before, after);
            }
        }
    }

    fn reselect_active(&mut self, state: &AppState) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let expected_len = (doc.width as usize) * (doc.height as usize);
        let Some(saved) = self
            .last_deselected_by_doc
            .get(&doc.id)
            .filter(|v| v.len() == expected_len)
            .cloned()
        else {
            return;
        };
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|s| s.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.raw_mask_mut().copy_from_slice(&saved);
        sel.rebuild_cache();
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(doc.id, "Reselect", doc.width, doc.height, before, after);
    }

    fn select_from_layer_alpha(&mut self, state: &AppState, layer_id: u64, op: SelectionOp) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let is_paint = doc
            .layers
            .iter()
            .find(|l| l.id == layer_id)
            .is_some_and(|l| l.kind == LayerNodeKind::Paint);
        if !is_paint {
            return;
        }
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let sample_buf = self
            .layer_pixels
            .get(&layer_id)
            .filter(|(w, h, _)| *w == doc.width && *h == doc.height)
            .map(|(_, _, p)| p.clone())
            .unwrap_or_else(|| vec![0u8; byte_len]);
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.apply_layer_alpha(&sample_buf, op);
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Select from Layer Alpha",
            doc.width,
            doc.height,
            before,
            after,
        );
    }

    fn commit_polygonal_lasso(&mut self, state: &AppState) {
        if self.polygonal_lasso_points.len() < 3 {
            self.polygonal_lasso_points.clear();
            return;
        }
        let Some(doc) = state.active_document() else {
            self.polygonal_lasso_points.clear();
            return;
        };
        let pts: Vec<(f32, f32)> = std::mem::take(&mut self.polygonal_lasso_points);
        let before = self
            .selections_by_doc
            .get(&doc.id)
            .map(|m| m.raw_mask().to_vec());
        let sel = self
            .selections_by_doc
            .entry(doc.id)
            .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
        sel.apply_polygon_ex(&pts, self.selection_anti_alias, self.polygonal_lasso_op);
        if self.selection_feather_px > 0.1 {
            sel.feather(self.selection_feather_px);
        }
        let after = Some(sel.raw_mask().to_vec());
        self.invalidate_quick_mask_texture(doc.id);
        self.push_selection_undo(
            doc.id,
            "Polygonal Lasso Selection",
            doc.width,
            doc.height,
            before,
            after,
        );
    }

    fn open_selection_modify_dialog(&mut self, state: &AppState, kind: SelectionModifyKind) {
        let Some(doc) = state.active_document() else {
            return;
        };
        if !self.has_active_selection(doc.id) {
            return;
        }
        self.active_selection_modify_dialog = Some(SelectionModifyDialog::new(kind));
    }

    fn render_selection_modify_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(mut dlg) = self.active_selection_modify_dialog.take() else {
            return;
        };
        let spec = SharpDialogSpec {
            id: "selection_modify_dialog",
            title: dlg.title(s),
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: None,
            live_preview_label: None,
            dim_backdrop: false,
        };
        let mut dialog_state = std::mem::replace(
            &mut dlg.dialog_state,
            SharpDialogState::new(Vec2::ZERO, Vec2::ZERO),
        );
        let out = sharp_modal_dialog(ctx, &mut dialog_state, &spec, None, |ui| {
            dlg.render_body(ui, s);
        });
        dlg.dialog_state = dialog_state;
        if out.ok {
            if let Some(doc) = state.active_document() {
                let before = self
                    .selections_by_doc
                    .get(&doc.id)
                    .map(|m| m.raw_mask().to_vec());
                if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                    dlg.apply_to_mask(sel);
                    let after = Some(sel.raw_mask().to_vec());
                    self.invalidate_quick_mask_texture(doc.id);
                    self.push_selection_undo(
                        doc.id,
                        dlg.undo_label(),
                        doc.width,
                        doc.height,
                        before,
                        after,
                    );
                }
            }
            return;
        }
        if out.cancel {
            return;
        }
        self.active_selection_modify_dialog = Some(dlg);
    }

    fn invert_selection_active(&mut self, state: &AppState) {
        if let Some(doc) = state.active_document() {
            let before = self
                .selections_by_doc
                .get(&doc.id)
                .map(|s| s.raw_mask().to_vec());
            let sel = self
                .selections_by_doc
                .entry(doc.id)
                .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
            sel.invert();
            let after = Some(sel.raw_mask().to_vec());
            self.invalidate_quick_mask_texture(doc.id);
            self.push_selection_undo(
                doc.id,
                "Invert Selection",
                doc.width,
                doc.height,
                before,
                after,
            );
        }
    }

    fn apply_builtin_preset(&self, preset_id: &str) {
        if let Some(p) = find_builtin_preset(preset_id) {
            self.dispatch(AppCommand::ApplyBrushPreset {
                preset_id: p.id.to_owned(),
                tip_shape: p.tip_shape,
                size: p.size,
                hardness: p.hardness,
                opacity: p.opacity,
                flow: p.flow,
                spacing_pct: p.spacing_pct,
                roundness_pct: p.roundness_pct,
                angle_deg: p.angle_deg,
                smoothing_mode: p.smoothing_mode,
                smoothing_pct: p.smoothing_pct,
                eraser_mode: p.eraser_mode,
            });
        }
    }

    fn clear_active_layer_pixels(&mut self, state: &AppState, s: &Strings) {
        let Some(doc) = state.active_document() else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NoDocument).to_owned());
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let opts = default_apply_options(has_sel, state.quick_mask);
        let resolved = match resolve_apply_targets(
            doc,
            opts,
            OperationKind::PixelPaint,
            has_sel,
            state.quick_mask,
        ) {
            Ok(r) => r,
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
                return;
            }
        };
        if resolved.target_selection_mask {
            self.deselect_active(state);
            return;
        }
        let Some(&lid) = resolved.layer_ids.first() else {
            return;
        };
        let alpha_locked = doc
            .layers
            .iter()
            .find(|l| l.id == lid)
            .is_some_and(|l| l.alpha_locked);
        let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
        let entry = self
            .layer_pixels
            .entry(lid)
            .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]));
        let before_full = entry.2.clone();
        let sel_ref = if resolved.effective_clip {
            self.selections_by_doc.get(&doc.id)
        } else {
            None
        };
        if let Some(dirty) =
            clear_surface_pixels(&mut entry.2, doc.width, doc.height, sel_ref, alpha_locked)
        {
            let before = extract_rgba_patch(&before_full, doc.width, dirty);
            let after = extract_rgba_patch(&entry.2, doc.width, dirty);
            self.update_layer_texture_partial(lid, dirty);
            self.push_pixel_undo(
                "Clear",
                PixelPatchUndo {
                    doc_id: doc.id,
                    layer_id: lid,
                    rect: dirty,
                    before,
                    after,
                },
            );
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
    }

    fn apply_one_click_filter(
        &mut self,
        state: &AppState,
        s: &Strings,
        label: &str,
        filter: &dyn PixelFilter,
    ) {
        let Some(doc) = state.active_document() else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NoDocument).to_owned());
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let mut opts = default_apply_options(has_sel, state.quick_mask);
        if opts.target == ApplyTarget::SelectionMask && !filter.supports_mask() {
            opts.target = ApplyTarget::ActiveLayer;
        }
        let resolved = match resolve_apply_targets(
            doc,
            opts,
            OperationKind::PixelFilter,
            has_sel,
            state.quick_mask,
        ) {
            Ok(r) => r,
            Err(reason) => {
                self.status_notice = Some(block_reason_message(s, reason).to_owned());
                return;
            }
        };
        let full_rect = PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        };
        let roi = if resolved.effective_clip {
            self.selections_by_doc
                .get(&doc.id)
                .and_then(|m| m.bounds())
                .unwrap_or(full_rect)
        } else {
            full_rect
        };

        if resolved.target_selection_mask {
            if !filter.supports_mask() {
                return;
            }
            let Some(sel) = self.selections_by_doc.get_mut(&doc.id) else {
                self.status_notice =
                    Some(block_reason_message(s, EditBlockReason::NoActiveSelection).to_owned());
                return;
            };
            let sess =
                FilterPreviewSession::begin_selection(doc.id, doc.width, doc.height, roi, sel);
            let mut empty_layers = HashMap::new();
            let _ = sess.apply_preview(filter, &mut empty_layers, Some(sel));
            let tx = sess.commit_transaction(label, &empty_layers, Some(sel));
            self.invalidate_quick_mask_texture(doc.id);
            if !tx.is_empty() {
                self.push_history(tx);
                self.dispatch(AppCommand::MarkDirty { id: doc.id });
            }
            self.status_notice = Some(label.to_owned());
            return;
        }

        let targets: Vec<(u64, bool)> = resolved
            .layer_ids
            .iter()
            .map(|&lid| {
                let alpha_locked = doc
                    .layers
                    .iter()
                    .find(|l| l.id == lid)
                    .is_some_and(|l| l.alpha_locked);
                (lid, alpha_locked)
            })
            .collect();
        let sel_opt = self.selections_by_doc.get_mut(&doc.id);
        let (dirty, tx) = with_borrowed_layer_buffers(
            &mut self.layer_pixels,
            &resolved.layer_ids,
            doc.width,
            doc.height,
            |bufs| {
                let sess = FilterPreviewSession::begin_layers(
                    doc.id,
                    doc.width,
                    doc.height,
                    roi,
                    resolved.effective_clip,
                    &targets,
                    bufs,
                );
                let dirty = sess.apply_preview(filter, bufs, sel_opt);
                let tx = sess.commit_transaction(label, bufs, None);
                (dirty, tx)
            },
        );
        for (lid, rect) in dirty {
            self.update_layer_texture_partial(lid, rect);
        }
        if !tx.is_empty() {
            self.push_history(tx);
            self.dispatch(AppCommand::MarkDirty { id: doc.id });
        }
        self.status_notice = Some(label.to_owned());
    }

    fn restore_filter_dialog_session(
        &mut self,
        dialog: &mut ActiveFilterDialog,
        doc_w: u32,
        doc_h: u32,
    ) {
        let Some(sess) = dialog.session.as_ref() else {
            return;
        };
        if sess.is_targeting_selection() {
            let mut empty = HashMap::new();
            let sel = self.selections_by_doc.get_mut(&dialog.doc_id);
            let _ = sess.restore_all(&mut empty, sel);
            self.invalidate_quick_mask_texture(dialog.doc_id);
        } else {
            let dirty = with_borrowed_layer_buffers(
                &mut self.layer_pixels,
                &dialog.target_layer_ids,
                doc_w,
                doc_h,
                |bufs| sess.restore_all(bufs, None),
            );
            for (lid, rect) in dirty {
                self.update_layer_texture_partial(lid, rect);
            }
        }
    }

    fn apply_filter_dialog_preview(&mut self, dialog: &ActiveFilterDialog, doc_w: u32, doc_h: u32) {
        let Some(sess) = dialog.session.as_ref() else {
            return;
        };
        let filter = dialog.params.as_filter();
        if sess.is_targeting_selection() {
            let mut empty = HashMap::new();
            let sel = self.selections_by_doc.get_mut(&dialog.doc_id);
            let _ = sess.apply_preview(filter, &mut empty, sel);
            self.invalidate_quick_mask_texture(dialog.doc_id);
        } else {
            let sel = self.selections_by_doc.get_mut(&dialog.doc_id);
            let dirty = with_borrowed_layer_buffers(
                &mut self.layer_pixels,
                &dialog.target_layer_ids,
                doc_w,
                doc_h,
                |bufs| sess.apply_preview(filter, bufs, sel),
            );
            for (lid, rect) in dirty {
                self.update_layer_texture_partial(lid, rect);
            }
        }
    }

    fn rebuild_filter_dialog_session(
        &mut self,
        dialog: &mut ActiveFilterDialog,
        doc: &DocumentTab,
        quick_mask: bool,
        s: &Strings,
    ) {
        self.restore_filter_dialog_session(dialog, doc.width, doc.height);
        dialog.session = None;
        dialog.target_layer_ids.clear();

        let has_sel = self.has_active_selection(doc.id);
        if !dialog.kind.supports_selection_mask()
            && dialog.apply_options.target == ApplyTarget::SelectionMask
        {
            dialog.apply_options.target = ApplyTarget::ActiveLayer;
        }
        let resolved = match resolve_apply_targets(
            doc,
            dialog.apply_options,
            OperationKind::PixelFilter,
            has_sel,
            quick_mask,
        ) {
            Ok(r) => r,
            Err(reason) => {
                dialog.block_reason = Some(reason);
                dialog.target_summary = block_reason_message(s, reason).to_owned();
                dialog.histogram = Histogram256::default();
                return;
            }
        };

        dialog.block_reason = None;
        dialog.target_summary = format_target_summary(doc, &resolved, s);

        let full_rect = PixelRect {
            x0: 0,
            y0: 0,
            x1: doc.width,
            y1: doc.height,
        };
        let roi = if resolved.effective_clip {
            self.selections_by_doc
                .get(&doc.id)
                .and_then(|m| m.bounds())
                .unwrap_or(full_rect)
        } else {
            full_rect
        };

        if resolved.target_selection_mask {
            if let Some(sel) = self.selections_by_doc.get(&doc.id) {
                dialog.histogram = compute_histogram_mask(sel, roi);
                dialog.session = Some(FilterPreviewSession::begin_selection(
                    doc.id, doc.width, doc.height, roi, sel,
                ));
            }
        } else {
            dialog.target_layer_ids = resolved.layer_ids.clone();
            let targets: Vec<(u64, bool)> = resolved
                .layer_ids
                .iter()
                .map(|&lid| {
                    let alpha_locked = doc
                        .layers
                        .iter()
                        .find(|l| l.id == lid)
                        .is_some_and(|l| l.alpha_locked);
                    (lid, alpha_locked)
                })
                .collect();
            let primary_lid = resolved.layer_ids.first().copied();
            let sel_ref = if resolved.effective_clip {
                self.selections_by_doc.get(&doc.id)
            } else {
                None
            };
            let (sess, hist) = with_borrowed_layer_buffers(
                &mut self.layer_pixels,
                &dialog.target_layer_ids,
                doc.width,
                doc.height,
                |bufs| {
                    let hist = primary_lid
                        .and_then(|lid| bufs.get(&lid))
                        .map(|rgba| {
                            compute_histogram_rgba(rgba, doc.width, doc.height, roi, sel_ref)
                        })
                        .unwrap_or_default();
                    let sess = FilterPreviewSession::begin_layers(
                        doc.id,
                        doc.width,
                        doc.height,
                        roi,
                        resolved.effective_clip,
                        &targets,
                        bufs,
                    );
                    (sess, hist)
                },
            );
            dialog.histogram = hist;
            dialog.session = Some(sess);
        }

        if dialog.live_preview {
            self.apply_filter_dialog_preview(dialog, doc.width, doc.height);
        }
    }

    fn open_filter_dialog(&mut self, state: &AppState, s: &Strings, kind: FilterDialogKind) {
        if let Some(mut prev) = self.active_filter_dialog.take()
            && let Some(prev_doc) = state.documents.iter().find(|d| d.id == prev.doc_id)
        {
            self.restore_filter_dialog_session(&mut prev, prev_doc.width, prev_doc.height);
        }
        let Some(doc) = state.active_document() else {
            self.status_notice =
                Some(block_reason_message(s, EditBlockReason::NoDocument).to_owned());
            return;
        };
        let has_sel = self.has_active_selection(doc.id);
        let opts = default_apply_options(has_sel, state.quick_mask);
        let mut dialog =
            ActiveFilterDialog::new(doc.id, kind, opts, state.preferences.live_preview_default);
        self.rebuild_filter_dialog_session(&mut dialog, doc, state.quick_mask, s);
        self.active_filter_dialog = Some(dialog);
    }

    fn render_active_filter_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some(mut dialog) = self.active_filter_dialog.take() else {
            return;
        };
        let Some(doc) = state.active_document() else {
            if let Some(prev_doc) = state.documents.iter().find(|d| d.id == dialog.doc_id) {
                self.restore_filter_dialog_session(&mut dialog, prev_doc.width, prev_doc.height);
            }
            return;
        };
        if doc.id != dialog.doc_id {
            if let Some(prev_doc) = state.documents.iter().find(|d| d.id == dialog.doc_id) {
                self.restore_filter_dialog_session(&mut dialog, prev_doc.width, prev_doc.height);
            }
            return;
        }

        let has_sel = self.has_active_selection(doc.id);
        let spec = SharpDialogSpec {
            id: dialog.kind.dialog_id(),
            title: dialog.kind.title(s),
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: false,
        };

        let mut target_changed = false;
        let mut params_changed = false;
        let out = {
            let ActiveFilterDialog {
                kind,
                params,
                dialog_state,
                live_preview,
                apply_options,
                histogram,
                block_reason,
                target_summary,
                ..
            } = &mut dialog;
            sharp_modal_dialog(ctx, dialog_state, &spec, Some(live_preview), |ui| {
                let (tc, pc) = render_filter_dialog_body(
                    ui,
                    *kind,
                    apply_options,
                    params,
                    histogram,
                    block_reason.is_some(),
                    target_summary,
                    has_sel,
                    s,
                );
                target_changed = tc;
                params_changed = pc;
            })
        };

        if out.cancel {
            self.restore_filter_dialog_session(&mut dialog, doc.width, doc.height);
            return;
        }

        if out.ok {
            if dialog.block_reason.is_none() {
                if !dialog.live_preview {
                    self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
                }
                if let Some(sess) = dialog.session.as_ref() {
                    let label = dialog.kind.title(s);
                    let tx = if sess.is_targeting_selection() {
                        let empty = HashMap::new();
                        let sel = self.selections_by_doc.get(&doc.id);
                        sess.commit_transaction(label, &empty, sel)
                    } else {
                        with_borrowed_layer_buffers(
                            &mut self.layer_pixels,
                            &dialog.target_layer_ids,
                            doc.width,
                            doc.height,
                            |bufs| sess.commit_transaction(label, bufs, None),
                        )
                    };
                    if !tx.is_empty() {
                        self.push_history(tx);
                        self.dispatch(AppCommand::MarkDirty { id: doc.id });
                    }
                    self.status_notice = Some(label.to_owned());
                }
            }
            return;
        }

        if target_changed {
            self.rebuild_filter_dialog_session(&mut dialog, doc, state.quick_mask, s);
        } else if out.reset {
            dialog.params.reset_to_identity();
            if dialog.live_preview {
                self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
            }
        } else if out.live_preview_toggled {
            if dialog.live_preview {
                self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
            } else {
                self.restore_filter_dialog_session(&mut dialog, doc.width, doc.height);
            }
        } else if params_changed && dialog.live_preview {
            self.apply_filter_dialog_preview(&dialog, doc.width, doc.height);
        }

        self.active_filter_dialog = Some(dialog);
    }

    fn duplicate_layer_with_pixels(&mut self, layer_id: u64) -> Option<u64> {
        use painter_core::engine::history::AddedLayerContent;

        let state = self.host.core.latest_snapshot();
        let doc = state.active_document()?;
        let index = doc.layers.iter().position(|layer| layer.id == layer_id)?;
        let sources = painter_protocol::layer_subtree_ids(&doc.layers, layer_id);
        self.dispatch(AppCommand::DuplicateLayer { id: layer_id });
        let state = self.host.core.latest_snapshot();
        let next = state.active_document()?;
        let root_id = next.active_layer_id;
        if next.layers.len() != doc.layers.len() + sources.len() {
            return None;
        }
        let mut content = Vec::with_capacity(sources.len());
        let end = index + sources.len();
        for (source, copy) in sources.into_iter().zip(&next.layers[index..end]) {
            let pixels = self.layer_pixels.get(&source).cloned();
            let mut vector_items = self.vector_layers.get(&source).cloned();
            if let Some(items) = &mut vector_items {
                for item in items {
                    item.id = self.alloc_vector_item_id();
                }
            }
            if let Some(items) = &vector_items {
                self.restore_vector_layer_snapshot(copy.id, next.width, next.height, items.clone());
            } else if let Some(pixels) = &pixels {
                self.layer_pixels.insert(copy.id, pixels.clone());
            }
            content.push(AddedLayerContent {
                layer: copy.clone(),
                pixels,
                vector_items,
            });
        }
        self.push_history(HistoryTransaction {
            doc_id: doc.id,
            label: "Duplicate Layer".into(),
            deltas: vec![UndoDelta::AddedLayerSubtree {
                doc_id: doc.id,
                index,
                root_id,
                previous_active_id: doc.active_layer_id,
                content,
            }],
        });
        self.select_shape_tool.clear();
        self.move_tool.set_single_layer(root_id);
        Some(root_id)
    }

    /// Merge the source layer into the layer directly below it in the same parent.
    ///
    /// The target's masks/effects are baked into its pixels (so they do not mask or blur the
    /// incoming source), while its opacity/fill/blend stay on the merged layer to preserve how it
    /// interacts with the layers below. The source subtree is rasterized with its own opacity,
    /// masks and effects, then blended into the target using the source blend mode. The result is
    /// a plain Paint layer and the whole operation is a single undo step.
    fn merge_layer_down_with_pixels(&mut self, state: &AppState, layer_id: u64) {
        let Some(doc) = state.active_document() else {
            return;
        };
        let Some(pos) = doc.layers.iter().position(|l| l.id == layer_id) else {
            return;
        };
        let source = &doc.layers[pos];
        if source.kind.is_mask() {
            return;
        }
        let parent = source.parent_id;
        let Some(below_pos) = ((pos + 1)..doc.layers.len())
            .find(|&idx| doc.layers[idx].parent_id == parent && !doc.layers[idx].kind.is_mask())
        else {
            return;
        };
        let target = &doc.layers[below_pos];
        if !is_merge_raster_kind(source.kind) || !is_merge_raster_kind(target.kind) {
            return;
        }
        if Self::is_layer_effectively_locked_in(&doc.layers, source)
            || Self::is_layer_effectively_locked_in(&doc.layers, target)
        {
            return;
        }
        let source_ids = painter_protocol::layer_subtree_ids(&doc.layers, layer_id);
        let target_ids = painter_protocol::layer_subtree_ids(&doc.layers, target.id);

        let before = self.snapshot_layer_stack(doc);

        // Bake the target subtree's masks/effects at neutral opacity/blend; the merged layer keeps
        // the target's opacity/blend metadata.
        let target_pixels = self.render_isolated_subtree(doc, target.id, &target_ids, true);
        // Render the source subtree isolated with its own opacity, masks and effects. Its blend
        // mode is applied against the target rather than against transparency.
        let source_pixels = self.render_isolated_subtree(doc, layer_id, &source_ids, false);

        let clip_alpha = source.inherit_alpha.then_some(target_pixels.as_slice());
        let merged_pixels = composite_layers_below_with_source(
            &target_pixels,
            &source_pixels,
            clip_alpha,
            source.blend_mode,
        );

        let insert_at = doc.layers[..below_pos]
            .iter()
            .filter(|layer| !source_ids.contains(&layer.id) && !target_ids.contains(&layer.id))
            .count();
        let mut merged_layers: Vec<LayerItem> = doc
            .layers
            .iter()
            .filter(|layer| !source_ids.contains(&layer.id) && !target_ids.contains(&layer.id))
            .cloned()
            .collect();
        let merged_layer = LayerItem {
            kind: LayerNodeKind::Paint,
            mask_effect: None,
            clone_source_id: None,
            fill_rgba: None,
            has_mask: false,
            ..target.clone()
        };
        let merged_id = merged_layer.id;
        merged_layers.insert(insert_at.min(merged_layers.len()), merged_layer.clone());
        let after = LayerStackSnapshot {
            layers: merged_layers,
            active_layer_id: merged_id,
            content: vec![AddedLayerContent {
                layer: merged_layer,
                pixels: Some((doc.width, doc.height, merged_pixels)),
                vector_items: None,
            }],
        };
        if self.restore_layer_stack(doc, &after) {
            self.push_history(HistoryTransaction {
                doc_id: doc.id,
                label: format!("Merge Down: {}", source.name),
                deltas: vec![UndoDelta::LayerStack { before, after }],
            });
        }
    }

    /// Composite a layer subtree in isolation, lifting its root to the top level and optionally
    /// neutralizing the root's opacity/fill/blend so callers can bake only masks/effects.
    fn render_isolated_subtree(
        &self,
        doc: &DocumentTab,
        root_id: u64,
        ids: &[u64],
        neutralize_root: bool,
    ) -> Vec<u8> {
        let mut stack: Vec<LayerItem> = doc
            .layers
            .iter()
            .filter(|layer| ids.contains(&layer.id))
            .cloned()
            .collect();
        for layer in &mut stack {
            if layer.parent_id.is_some_and(|pid| !ids.contains(&pid)) {
                layer.parent_id = None;
            }
            if neutralize_root && layer.id == root_id {
                layer.opacity_pct = 100;
                layer.fill_pct = 100;
                layer.blend_mode = BlendMode::Normal;
                layer.inherit_alpha = false;
            }
        }
        painter_core::engine::layer_effects::composite_with_layer_effects(
            doc.width,
            doc.height,
            &stack,
            |id| {
                self.layer_pixels
                    .get(&id)
                    .filter(|(w, h, _)| (*w, *h) == (doc.width, doc.height))
                    .map(|(_, _, pixels)| pixels.as_slice())
            },
        )
    }

    fn handle_shortcuts(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        if self.plugins.open()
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
            || self.active_brush_manager_dialog.is_some()
            || ctx.egui_wants_keyboard_input()
        {
            return;
        }
        let input = ctx.input(|i| i.clone());
        let i = &input;
        if self.vector_width_undo.is_some() && !i.pointer.any_down() {
            self.flush_vector_width_undo(state);
        }
        {
            // Active Free Transform modal shortcuts (Enter = Apply, Esc = Cancel)
            if self.free_transform.is_some() {
                if i.key_pressed(Key::Enter) {
                    self.commit_free_transform();
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.cancel_free_transform();
                    return;
                }
                if !i.modifiers.command
                    && !i.modifiers.alt
                    && (i.key_pressed(Key::ArrowLeft)
                        || i.key_pressed(Key::ArrowRight)
                        || i.key_pressed(Key::ArrowUp)
                        || i.key_pressed(Key::ArrowDown))
                {
                    let step = if i.modifiers.shift { 10.0 } else { 1.0 };
                    let (dx, dy) = if i.key_pressed(Key::ArrowLeft) {
                        (-step, 0.0)
                    } else if i.key_pressed(Key::ArrowRight) {
                        (step, 0.0)
                    } else if i.key_pressed(Key::ArrowUp) {
                        (0.0, -step)
                    } else {
                        (0.0, step)
                    };
                    if let Some(ft) = self.free_transform.as_mut() {
                        ft.session.transform.center_x += dx;
                        ft.session.transform.center_y += dy;
                    }
                    self.update_free_transform_preview();
                    return;
                }
                if !i.modifiers.command && !i.modifiers.alt && !i.modifiers.shift {
                    let next_mode = if i.key_pressed(Key::Num1) {
                        Some(TransformMode::Free)
                    } else if i.key_pressed(Key::Num2) {
                        Some(TransformMode::Skew)
                    } else if i.key_pressed(Key::Num3) {
                        Some(TransformMode::Distort)
                    } else if i.key_pressed(Key::Num4) {
                        Some(TransformMode::Perspective)
                    } else if i.key_pressed(Key::Num5) {
                        Some(TransformMode::Warp)
                    } else {
                        None
                    };
                    if let Some(m) = next_mode
                        && let Some(ft) = self.free_transform.as_mut()
                    {
                        ft.set_mode(m);
                        self.update_free_transform_preview();
                        return;
                    }
                }
                if i.modifiers.alt && !i.modifiers.command {
                    let mut changed = false;
                    if let Some(ft) = self.free_transform.as_mut() {
                        if i.key_pressed(Key::H) {
                            ft.session.transform.flip_h = !ft.session.transform.flip_h;
                            changed = true;
                        } else if i.key_pressed(Key::V) {
                            ft.session.transform.flip_v = !ft.session.transform.flip_v;
                            changed = true;
                        } else if i.key_pressed(Key::R) {
                            ft.session.transform.angle_rad += std::f32::consts::FRAC_PI_2;
                            ft.session.custom_quad = None;
                            changed = true;
                        }
                    }
                    if changed {
                        self.update_free_transform_preview();
                        return;
                    }
                }
            }
            // Active Crop Tool shortcuts (Enter = Apply, Esc = Clear crop rect)
            if state.active_tool == ToolId::Crop && self.crop_tool.rect.is_some() {
                if i.key_pressed(Key::Enter) {
                    if let Some(rect) = self.crop_tool.rect {
                        self.apply_document_crop(ctx, state, rect, "Crop");
                    }
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.crop_tool.clear();
                    return;
                }
            }
            // Active Gradient Live Preview shortcuts (Enter = Apply, Esc = Cancel)
            if state.active_tool == ToolId::Gradient && self.gradient_tool.live_draft.is_some() {
                if i.key_pressed(Key::Enter) {
                    self.commit_gradient_live_draft(state);
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.cancel_gradient_live_draft();
                    return;
                }
            }

            // Active Pen Tool Draw Curve shortcuts (Enter = Commit, Backspace = Pop node, Esc = Cancel)
            if state.active_tool == ToolId::Pen
                && self.pen_tool.mode == PenToolMode::DrawCurve
                && !self.pen_tool.draft_nodes.is_empty()
            {
                if i.key_pressed(Key::Enter) {
                    if let Some(doc) = state.active_document() {
                        let closed =
                            self.pen_tool.draft_nodes.len() >= 3 && self.pen_tool.fill_enabled;
                        self.commit_pen_draft(doc, state, closed, s);
                    }
                    return;
                }
                if i.key_pressed(Key::Backspace) {
                    self.pen_tool.draft_nodes.pop();
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.pen_tool.clear_draft();
                    return;
                }
            }

            // Active Polygonal Lasso shortcuts (Enter = Commit, Backspace = Undo vertex, Esc = Cancel)
            if state.active_tool == ToolId::Lasso
                && self.lasso_polygonal_mode
                && !self.polygonal_lasso_points.is_empty()
            {
                if i.key_pressed(Key::Enter) {
                    self.commit_polygonal_lasso(state);
                    return;
                }
                if i.key_pressed(Key::Backspace) {
                    self.polygonal_lasso_points.pop();
                    return;
                }
                if i.key_pressed(Key::Escape) {
                    self.polygonal_lasso_points.clear();
                    return;
                }
            }

            let ctrl = i.modifiers.command || i.modifiers.ctrl;

            // SelectShape (`A`) object-level shortcuts while the active layer is a Vector Layer.
            if state.active_tool == ToolId::SelectShape
                && let Some(doc) = state.active_document()
                && self.check_vector_edit_target(doc).is_ok()
            {
                self.sync_select_shape_scope(doc);
                if self.select_shape_tool.mode == PathSelectMode::DirectSelection {
                    if i.key_pressed(Key::Escape) {
                        if !self.select_shape_tool.selected_nodes.is_empty() {
                            self.select_shape_tool.selected_nodes.clear();
                            return;
                        }
                        if !self.select_shape_tool.selected_ids.is_empty() {
                            self.delete_selected_vector_shapes(state, s);
                            return;
                        }
                    } else if !ctrl
                        && !i.modifiers.alt
                        && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace))
                    {
                        if !self.select_shape_tool.selected_nodes.is_empty() {
                            self.apply_direct_select_inspector_action(
                                state,
                                DirectSelectInspectorAction::DeleteNodes,
                            );
                            return;
                        }
                    } else if !ctrl
                        && !i.modifiers.alt
                        && (i.key_pressed(Key::ArrowLeft)
                            || i.key_pressed(Key::ArrowRight)
                            || i.key_pressed(Key::ArrowUp)
                            || i.key_pressed(Key::ArrowDown))
                        && !self.select_shape_tool.selected_nodes.is_empty()
                    {
                        let step = if i.modifiers.shift { 10.0 } else { 1.0 };
                        let (dx, dy) = if i.key_pressed(Key::ArrowLeft) {
                            (-step, 0.0)
                        } else if i.key_pressed(Key::ArrowRight) {
                            (step, 0.0)
                        } else if i.key_pressed(Key::ArrowUp) {
                            (0.0, -step)
                        } else {
                            (0.0, step)
                        };
                        self.nudge_selected_direct_nodes(state, dx, dy);
                        return;
                    }
                } else if i.key_pressed(Key::Escape) {
                    if !self.select_shape_tool.selected_ids.is_empty() {
                        self.select_shape_tool.selected_ids.clear();
                        return;
                    }
                } else if ctrl && !i.modifiers.shift && i.key_pressed(Key::A) {
                    self.select_all_vector_shapes(state);
                    return;
                } else if ctrl && !i.modifiers.shift && i.key_pressed(Key::D) {
                    self.duplicate_selected_vector_shapes(state, s);
                    return;
                } else if !ctrl
                    && !i.modifiers.alt
                    && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace))
                {
                    if !self.select_shape_tool.selected_ids.is_empty() {
                        self.delete_selected_vector_shapes(state, s);
                        return;
                    }
                } else if !ctrl
                    && !i.modifiers.alt
                    && (i.key_pressed(Key::ArrowLeft)
                        || i.key_pressed(Key::ArrowRight)
                        || i.key_pressed(Key::ArrowUp)
                        || i.key_pressed(Key::ArrowDown))
                    && !self.select_shape_tool.selected_ids.is_empty()
                {
                    let step = if i.modifiers.shift { 10.0 } else { 1.0 };
                    let (dx, dy) = if i.key_pressed(Key::ArrowLeft) {
                        (-step, 0.0)
                    } else if i.key_pressed(Key::ArrowRight) {
                        (step, 0.0)
                    } else if i.key_pressed(Key::ArrowUp) {
                        (0.0, -step)
                    } else {
                        (0.0, step)
                    };
                    self.nudge_selected_vector_shapes(state, dx, dy);
                    return;
                }
            }

            // Move Tool (`V`): Arrow-key nudge (1 px, Shift = 10 px) across all selected layers.
            if state.active_tool == ToolId::Move
                && self.free_transform.is_none()
                && !ctrl
                && !i.modifiers.alt
                && (i.key_pressed(Key::ArrowLeft)
                    || i.key_pressed(Key::ArrowRight)
                    || i.key_pressed(Key::ArrowUp)
                    || i.key_pressed(Key::ArrowDown))
                && let Some(doc) = state.active_document()
            {
                let step = if i.modifiers.shift { 10.0 } else { 1.0 };
                let (dx, dy) = if i.key_pressed(Key::ArrowLeft) {
                    (-step, 0.0)
                } else if i.key_pressed(Key::ArrowRight) {
                    (step, 0.0)
                } else if i.key_pressed(Key::ArrowUp) {
                    (0.0, -step)
                } else {
                    (0.0, step)
                };
                self.sync_move_tool_scope(doc);
                let roots: Vec<u64> = if self.move_tool.selected_layer_ids.is_empty() {
                    vec![doc.active_layer_id]
                } else {
                    self.move_tool.selected_layer_ids.clone()
                };
                let pairs: Vec<(u64, f32, f32)> =
                    roots.into_iter().map(|id| (id, dx, dy)).collect();
                let label = if pairs.len() >= 2 {
                    "Nudge Layers"
                } else {
                    "Nudge Layer"
                };
                self.offset_root_layers_with_undo(doc, &pairs, label);
                return;
            }

            if i.key_pressed(Key::F11) {
                self.toggle_fullscreen(ctx);
                return;
            }
            if i.key_pressed(Key::F1) {
                self.shortcuts_dialog_state.request_auto_fit();
                self.shortcuts_open = true;
                return;
            }
            if !ctrl && !i.modifiers.alt && i.key_pressed(Key::Tab) {
                self.canvas_only_mode = !self.canvas_only_mode;
                return;
            }
            if i.modifiers.shift && !ctrl && !i.modifiers.alt && i.key_pressed(Key::F5) {
                self.open_edit_fill_dialog(state);
                return;
            }
            if i.modifiers.alt && !ctrl && i.key_pressed(Key::Backspace) {
                self.fill_active_with_color(state, state.fg_color, s.menu_fill_fg, s);
                return;
            }
            if ctrl && !i.modifiers.alt && i.key_pressed(Key::Backspace) {
                self.fill_active_with_color(state, state.bg_color, s.menu_fill_bg, s);
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::N) {
                self.new_document_from_clipboard(ctx, s);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::N) {
                self.dispatch(AppCommand::AddLayer { name: None });
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::J) {
                self.selection_to_new_layer(state, s);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::X) {
                self.open_liquify_dialog(state, s);
                return;
            }
            if ctrl && i.key_pressed(Key::Num2) {
                self.reset_channel_view();
                return;
            }
            if ctrl && i.key_pressed(Key::Num3) {
                self.channel_solo = Some(0);
                self.active_channel_idx = 1;
                self.active_saved_channel_id = None;
                return;
            }
            if ctrl && i.key_pressed(Key::Num4) {
                self.channel_solo = Some(1);
                self.active_channel_idx = 2;
                self.active_saved_channel_id = None;
                return;
            }
            if ctrl && i.key_pressed(Key::Num5) {
                self.channel_solo = Some(2);
                self.active_channel_idx = 3;
                self.active_saved_channel_id = None;
                return;
            }
            // egui-winit translates Ctrl+C / Ctrl+X / Ctrl+V into Event::Copy / Cut / Paste /
            // PasteImage (and returns early without emitting Event::Key for C/X/V), so listen to ALL!
            let ev_copy = i.events.iter().any(|e| matches!(e, egui::Event::Copy));
            let ev_cut = i.events.iter().any(|e| matches!(e, egui::Event::Cut));
            let ev_paste = i
                .events
                .iter()
                .any(|e| matches!(e, egui::Event::Paste(_) | egui::Event::PasteImage(_)));

            if ev_cut || (ctrl && !i.modifiers.shift && !i.modifiers.alt && i.key_pressed(Key::X)) {
                self.cut_active(state, s);
                return;
            }
            if ctrl && i.modifiers.shift && (ev_copy || i.key_pressed(Key::C)) {
                self.copy_active(state, true, s);
                return;
            }
            if ev_copy || (ctrl && !i.modifiers.alt && i.key_pressed(Key::C)) {
                self.copy_active(state, false, s);
                return;
            }
            if ctrl && i.modifiers.shift && (ev_paste || i.key_pressed(Key::V)) {
                self.paste_from_clipboard(state, true, s);
                return;
            }
            if ev_paste || (ctrl && !i.modifiers.alt && i.key_pressed(Key::V)) {
                self.paste_from_clipboard(state, false, s);
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::I) {
                self.open_image_size_dialog(state);
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::C) {
                self.open_canvas_size_dialog(state);
                return;
            }
            if ctrl && i.key_pressed(Key::T) {
                self.begin_free_transform(state, s);
                return;
            }
            if ctrl && (i.key_pressed(Key::K) || i.key_pressed(Key::Comma)) {
                self.open_preferences(state);
                return;
            }
            if ctrl && i.key_pressed(Key::N) {
                self.open_new_document(state);
                return;
            }
            if ctrl && i.key_pressed(Key::O) {
                self.trigger_open_dialog(ctx);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::S) {
                if let Some(doc) = state.active_document() {
                    self.trigger_save_ora_dialog(ctx, doc);
                }
                return;
            }
            if ctrl && i.key_pressed(Key::S) {
                if let Some(doc) = state.active_document() {
                    if let Some(p) = doc.file_path.as_deref() {
                        self.save_document_to_ora(doc, Path::new(p));
                    } else {
                        self.trigger_save_ora_dialog(ctx, doc);
                    }
                }
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::Z) || ctrl && i.key_pressed(Key::Y) {
                self.redo_active_doc(state);
                return;
            }
            if ctrl && i.key_pressed(Key::Z) {
                self.undo_active_doc(state);
                return;
            }
            if ctrl && i.key_pressed(Key::J) {
                if let Some(doc) = state.active_document() {
                    self.duplicate_layer_with_pixels(doc.active_layer_id);
                }
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::E) {
                self.merge_visible_layers(state);
                return;
            }
            if ctrl && i.key_pressed(Key::E) && !i.modifiers.shift {
                if let Some(doc) = state.active_document() {
                    self.merge_layer_down_with_pixels(state, doc.active_layer_id);
                }
                return;
            }
            if ctrl && i.key_pressed(Key::G) {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::GroupSelectedLayer {
                        id: doc.active_layer_id,
                        clipping: i.modifiers.shift,
                    });
                }
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::E) {
                if let Some(doc) = state.active_document() {
                    self.trigger_export_dialog(ctx, doc);
                }
                return;
            }
            if ctrl && !i.modifiers.shift && !i.modifiers.alt && i.key_pressed(Key::Q) {
                let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                self.request_close_documents(ctx, state, ids, true);
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::W) {
                let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                self.request_close_documents(ctx, state, ids, false);
                return;
            }
            if ctrl
                && i.key_pressed(Key::W)
                && let Some(id) = state.active_doc_id
            {
                self.request_close_documents(ctx, state, vec![id], false);
                return;
            }
            // Krita + universal Ctrl zoom / rotation / selection shortcuts
            if ctrl && (i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals)) {
                self.step_active_zoom(ctx, state, true);
                return;
            }
            if ctrl && i.key_pressed(Key::Minus) {
                self.step_active_zoom(ctx, state, false);
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::Num0) {
                self.reset_active_view(ctx, state);
                return;
            }
            if ctrl && i.key_pressed(Key::Num0) {
                self.fit_active_doc(ctx, state);
                return;
            }
            if ctrl && i.key_pressed(Key::Num1) {
                self.set_active_zoom_pct(ctx, state, 100.0);
                return;
            }
            if ctrl && i.key_pressed(Key::OpenBracket) {
                self.rotate_active_by(state, -15.0);
                return;
            }
            if ctrl && i.key_pressed(Key::CloseBracket) {
                self.rotate_active_by(state, 15.0);
                return;
            }
            if ctrl && i.key_pressed(Key::A) {
                if i.modifiers.shift {
                    self.deselect_active(state);
                } else {
                    self.select_all_active(state);
                }
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::D) {
                self.reselect_active(state);
                return;
            }
            if ctrl && i.key_pressed(Key::D) {
                self.deselect_active(state);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::I) {
                self.invert_selection_active(state);
                return;
            }
            if ctrl && i.key_pressed(Key::I) {
                self.apply_one_click_filter(state, s, s.menu_invert, &InvertFilter);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::U) {
                self.apply_one_click_filter(state, s, s.menu_desaturate, &DesaturateFilter);
                return;
            }
            if ctrl && i.key_pressed(Key::U) {
                self.open_filter_dialog(state, s, FilterDialogKind::Hsl);
                return;
            }
            if ctrl && i.key_pressed(Key::L) {
                self.open_filter_dialog(state, s, FilterDialogKind::Levels);
                return;
            }
            if ctrl && i.key_pressed(Key::M) {
                self.open_filter_dialog(state, s, FilterDialogKind::Curves);
                return;
            }
            if ctrl && i.key_pressed(Key::R) {
                self.dispatch(AppCommand::ToggleRulers);
                return;
            }
            if ctrl && i.key_pressed(Key::Quote) {
                self.dispatch(AppCommand::ToggleGrid);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::Semicolon) {
                self.dispatch(AppCommand::ToggleSnap);
                return;
            }
            if ctrl && i.modifiers.alt && i.key_pressed(Key::Semicolon) {
                self.dispatch(AppCommand::ToggleLockGuides);
                return;
            }
            if ctrl && i.key_pressed(Key::Semicolon) {
                self.dispatch(AppCommand::ToggleGuides);
                return;
            }
            if ctrl && i.modifiers.shift && i.key_pressed(Key::H) {
                self.dispatch(AppCommand::ToggleExtras);
                return;
            }
            if ctrl && i.key_pressed(Key::H) {
                self.show_selection_edges = !self.show_selection_edges;
                return;
            }
            if ctrl {
                return;
            }

            if i.modifiers.shift && i.key_pressed(Key::F6) {
                self.open_selection_modify_dialog(state, SelectionModifyKind::Feather);
                return;
            }

            if i.key_pressed(Key::F2) {
                if let Some(doc) = state.active_document()
                    && let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
                {
                    if let Some(item) = self.vector_layers.get(&layer.id).and_then(|items| {
                        let ids = self.selected_shape_ids_in_layer(layer.id, state.active_tool);
                        items
                            .iter()
                            .find(|item| ids.contains(&item.id) && item.is_editable())
                    }) {
                        self.renaming_shape = Some((layer.id, item.id));
                        self.renaming_layer_buf = item.display_name();
                        if !layer.expanded {
                            self.dispatch(AppCommand::ToggleGroupExpanded { id: layer.id });
                        }
                        return;
                    }
                    self.renaming_layer_id = Some(layer.id);
                    self.renaming_layer_buf = layer.name.clone();
                }
                return;
            }
            if i.key_pressed(Key::Delete) {
                if state.active_tool == ToolId::Move
                    && let Some(doc) = state.active_document()
                {
                    let mut deltas = Vec::new();
                    for layer in &doc.layers {
                        let selected = self.selected_shape_ids_in_layer(layer.id, ToolId::Move);
                        if selected.is_empty()
                            || Self::is_layer_effectively_locked_in(&doc.layers, layer)
                        {
                            continue;
                        }
                        let before = self.snapshot_vector_items(layer.id);
                        let mut after = before.clone();
                        after.retain(|item| !item.is_editable() || !selected.contains(&item.id));
                        if before != after {
                            self.commit_vector_items(doc, layer.id, after.clone(), None, None);
                            deltas.push(UndoDelta::VectorLayerPatch {
                                doc_id: doc.id,
                                layer_id: layer.id,
                                before,
                                after,
                            });
                        }
                    }
                    if !deltas.is_empty() {
                        self.push_history(HistoryTransaction {
                            doc_id: doc.id,
                            label: "Delete Vector Shapes".into(),
                            deltas,
                        });
                        self.dispatch(AppCommand::MarkDirty { id: doc.id });
                        self.move_tool.set_single_layer(doc.active_layer_id);
                        return;
                    }
                }
                if state.active_tool == ToolId::Pen
                    && self.pen_tool.mode == PenToolMode::EditNodes
                    && let Some(doc) = state.active_document()
                    && let Ok(lid) = self.check_vector_edit_target(doc)
                    && let Some(node_idx) = self.pen_tool.selected_node_idx
                {
                    let item_idx = self
                        .pen_tool
                        .selected_item_idx
                        .filter(|&idx| self.vector_layers.get(&lid).is_some_and(|v| idx < v.len()))
                        .or_else(|| {
                            self.vector_layers
                                .get(&lid)
                                .and_then(|v| v.len().checked_sub(1))
                        });
                    if let Some(i_idx) = item_idx
                        && self
                            .vector_layers
                            .get(&lid)
                            .and_then(|v| v.get(i_idx))
                            .is_some_and(|it| {
                                it.is_editable() && it.nodes.len() > 2 && node_idx < it.nodes.len()
                            })
                    {
                        let before = self.snapshot_vector_items(lid);
                        if let Some(items) = self.vector_layers.get_mut(&lid)
                            && let Some(item) = items.get_mut(i_idx)
                        {
                            item.nodes.remove(node_idx);
                            let next_sel = node_idx.min(item.nodes.len().saturating_sub(1));
                            self.pen_tool.selected_node_idx = Some(next_sel);
                        }
                        self.pen_tool.node_menu = None;
                        self.rerender_vector_layer(
                            doc,
                            lid,
                            Some(before),
                            Some("Delete Vector Node"),
                        );
                        return;
                    }
                }
                self.clear_active_layer_pixels(state, s);
                return;
            }
            // Krita single-key canvas navigation:
            // + / = (Zoom In), - (Zoom Out), 1 (100%), 2 (Fit), 3 (Fill)
            if i.key_pressed(Key::Plus) || i.key_pressed(Key::Equals) {
                self.step_active_zoom(ctx, state, true);
                return;
            }
            if i.key_pressed(Key::Minus) {
                self.step_active_zoom(ctx, state, false);
                return;
            }
            if i.key_pressed(Key::Num1) {
                self.set_active_zoom_pct(ctx, state, 100.0);
                return;
            }
            if i.key_pressed(Key::Num2) {
                self.fit_active_doc(ctx, state);
                return;
            }
            if i.key_pressed(Key::Num3) {
                self.fill_active_doc(ctx, state);
                return;
            }
            // Krita canvas rotation: 4 (-15°), 5 / Esc (reset 0°), 6 (+15°), M (Mirror View)
            if i.key_pressed(Key::Num4) {
                self.rotate_active_by(state, -15.0);
                return;
            }
            if i.key_pressed(Key::Num5) || i.key_pressed(Key::Escape) {
                self.set_active_rotation(state, 0.0);
                return;
            }
            if i.key_pressed(Key::Num6) {
                self.rotate_active_by(state, 15.0);
                return;
            }
            if i.modifiers.shift && i.key_pressed(Key::M) {
                self.marquee_ellipse_mode = !self.marquee_ellipse_mode;
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::MarqueeRect,
                });
                return;
            }
            if i.key_pressed(Key::M) {
                self.toggle_active_mirror_x(state);
                return;
            }

            // Selection nudge (Arrow = 1px, Shift+Arrow = 10px) when a selection tool & selection are active
            let nudge_sel = matches!(
                state.active_tool,
                ToolId::MarqueeRect | ToolId::Lasso | ToolId::MagicWand
            ) && state
                .active_doc_id
                .is_some_and(|id| self.has_active_selection(id));
            if nudge_sel {
                let step = if i.modifiers.shift { 10 } else { 1 };
                if i.key_pressed(Key::ArrowLeft) {
                    self.nudge_selection(state, -step, 0);
                    return;
                }
                if i.key_pressed(Key::ArrowRight) {
                    self.nudge_selection(state, step, 0);
                    return;
                }
                if i.key_pressed(Key::ArrowUp) {
                    self.nudge_selection(state, 0, -step);
                    return;
                }
                if i.key_pressed(Key::ArrowDown) {
                    self.nudge_selection(state, 0, step);
                    return;
                }
            }

            // Krita keyboard panning (Arrows, Home/End, PageUp/PageDown)
            let pan_step = if i.modifiers.shift { 192.0 } else { 64.0 };
            if i.key_pressed(Key::ArrowLeft) {
                self.pan_active_by(state, pan_step, 0.0);
                return;
            }
            if i.key_pressed(Key::ArrowRight) {
                self.pan_active_by(state, -pan_step, 0.0);
                return;
            }
            if i.key_pressed(Key::ArrowUp) {
                self.pan_active_by(state, 0.0, pan_step);
                return;
            }
            if i.key_pressed(Key::ArrowDown) {
                self.pan_active_by(state, 0.0, -pan_step);
                return;
            }
            if i.key_pressed(Key::Home) {
                self.scroll_active_corner(state, true);
                return;
            }
            if i.key_pressed(Key::End) {
                self.scroll_active_corner(state, false);
                return;
            }
            if i.key_pressed(Key::PageUp) {
                if i.modifiers.shift {
                    self.scroll_active_page(state, -1.0, 0.0);
                } else {
                    self.scroll_active_page(state, 0.0, -1.0);
                }
                return;
            }
            if i.key_pressed(Key::PageDown) {
                if i.modifiers.shift {
                    self.scroll_active_page(state, 1.0, 0.0);
                } else {
                    self.scroll_active_page(state, 0.0, 1.0);
                }
                return;
            }

            // Layer navigation & alpha lock (Alt+[ / Alt+] select layer below/above, / toggle alpha lock)
            if i.modifiers.alt && i.key_pressed(Key::OpenBracket) {
                if let Some(doc) = state.active_document()
                    && let Some(idx) = doc.layers.iter().position(|l| l.id == doc.active_layer_id)
                    && idx > 0
                {
                    let target_id = doc.layers[idx - 1].id;
                    self.dispatch(AppCommand::SelectLayer { id: target_id });
                }
                return;
            }
            if i.modifiers.alt && i.key_pressed(Key::CloseBracket) {
                if let Some(doc) = state.active_document()
                    && let Some(idx) = doc.layers.iter().position(|l| l.id == doc.active_layer_id)
                    && idx + 1 < doc.layers.len()
                {
                    let target_id = doc.layers[idx + 1].id;
                    self.dispatch(AppCommand::SelectLayer { id: target_id });
                }
                return;
            }
            if !i.modifiers.alt && !i.modifiers.shift && i.key_pressed(Key::Slash) {
                if let Some(doc) = state.active_document() {
                    self.dispatch(AppCommand::ToggleLayerAlphaLock {
                        id: doc.active_layer_id,
                    });
                }
                return;
            }

            // Krita / Patchy proportional brush size ([ / ]) & hardness (Shift+[ / Shift+])
            if i.key_pressed(Key::OpenBracket) {
                if i.modifiers.shift {
                    let next = state.brush_hardness.saturating_sub(10);
                    self.dispatch(AppCommand::SetBrushOptions {
                        size: None,
                        hardness: Some(next),
                        opacity: None,
                        flow: None,
                    });
                } else {
                    let next = proportional_brush_size(state.brush_size, false);
                    self.dispatch(AppCommand::SetBrushOptions {
                        size: Some(next),
                        hardness: None,
                        opacity: None,
                        flow: None,
                    });
                }
                return;
            }
            if i.key_pressed(Key::CloseBracket) {
                if i.modifiers.shift {
                    let next = (state.brush_hardness + 10).min(100);
                    self.dispatch(AppCommand::SetBrushOptions {
                        size: None,
                        hardness: Some(next),
                        opacity: None,
                        flow: None,
                    });
                } else {
                    let next = proportional_brush_size(state.brush_size, true);
                    self.dispatch(AppCommand::SetBrushOptions {
                        size: Some(next),
                        hardness: None,
                        opacity: None,
                        flow: None,
                    });
                }
                return;
            }
            if i.key_pressed(Key::I) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Eyedropper,
                });
                return;
            }
            if i.key_pressed(Key::O) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Dodge,
                });
                return;
            }

            // Krita tool & color shortcuts
            if i.key_pressed(Key::X) {
                self.dispatch(AppCommand::SwapColors);
            } else if i.key_pressed(Key::D) {
                self.dispatch(AppCommand::ResetColors);
            } else if i.key_pressed(Key::B) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Brush,
                });
            } else if i.key_pressed(Key::E) {
                // Krita signature: `E` toggles Eraser Mode while keeping the active brush tip!
                self.dispatch(AppCommand::ToggleEraserMode);
            } else if i.key_pressed(Key::Q) {
                self.dispatch(AppCommand::ToggleQuickMask);
            } else if i.key_pressed(Key::F) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Fill });
            } else if i.key_pressed(Key::G) {
                self.dispatch(AppCommand::SelectTool {
                    tool: if i.modifiers.shift {
                        ToolId::Gradient
                    } else {
                        ToolId::Fill
                    },
                });
            } else if i.key_pressed(Key::P) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Pen });
            } else if i.key_pressed(Key::A) {
                if i.modifiers.shift {
                    self.select_shape_tool.mode = match self.select_shape_tool.mode {
                        PathSelectMode::PathSelection => PathSelectMode::DirectSelection,
                        PathSelectMode::DirectSelection => PathSelectMode::PathSelection,
                    };
                }
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::SelectShape,
                });
            } else if i.key_pressed(Key::T) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Text });
            } else if i.key_pressed(Key::V) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Move });
            } else if i.key_pressed(Key::C) {
                self.activate_crop_tool(state);
            } else if i.key_pressed(Key::L) {
                if i.modifiers.shift {
                    self.lasso_polygonal_mode = !self.lasso_polygonal_mode;
                    self.polygonal_lasso_points.clear();
                }
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Lasso,
                });
            } else if i.key_pressed(Key::W) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::MagicWand,
                });
            } else if i.key_pressed(Key::S) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Clone,
                });
            } else if i.key_pressed(Key::R) {
                self.dispatch(AppCommand::SelectTool {
                    tool: if i.modifiers.shift {
                        ToolId::Blur
                    } else {
                        ToolId::RotateView
                    },
                });
            } else if i.key_pressed(Key::U) {
                self.dispatch(AppCommand::SelectTool {
                    tool: ToolId::Shape,
                });
            } else if i.key_pressed(Key::H) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Hand });
            } else if i.key_pressed(Key::Z) {
                self.dispatch(AppCommand::SelectTool { tool: ToolId::Zoom });
            }
        }
    }

    fn render_menubar(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let ctx = ui.ctx().clone();
        menubar_strip(ui, |ui| {
            sharp_menu(ui, s.menu_file, |ui| {
                if sharp_menu_item(ui, s.new_document, Some("Ctrl+N")) {
                    self.open_new_document(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_new_from_clipboard, Some("Ctrl+Alt+N")) {
                    self.new_document_from_clipboard(&ctx, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.open_file, Some("Ctrl+O")) {
                    self.trigger_open_dialog(&ctx);
                    ui.close();
                }
                sharp_menu(ui, s.menu_open_recent, |ui| {
                    if self.recent_files.is_empty() {
                        ui.add_enabled_ui(false, |ui| {
                            let _ = sharp_menu_item(ui, s.recent_empty, None);
                        });
                    } else {
                        let recents = self.recent_files.clone();
                        for path in recents {
                            let name = path
                                .file_name()
                                .unwrap_or(path.as_os_str())
                                .to_string_lossy();
                            if painter_ui_components::chrome::sharp_menu_item_response(
                                ui, &name, None,
                            )
                            .on_hover_text(path.to_string_lossy())
                            .clicked()
                            {
                                self.open_recent_file(&path, s);
                                ui.close();
                            }
                        }
                        sharp_menu_separator(ui);
                        if sharp_menu_item(ui, s.menu_clear_recent, None) {
                            self.recent_files.clear();
                            self.persist_recent_files();
                            ui.close();
                        }
                    }
                });
                sharp_menu_separator(ui);
                let has_disk_path = state
                    .active_document()
                    .is_some_and(|d| d.file_path.is_some() || d.import_path.is_some());
                ui.add_enabled_ui(has_disk_path, |ui| {
                    if sharp_menu_item(ui, s.menu_revert, None) {
                        self.revert_active_document(state);
                        ui.close();
                    }
                });
                if sharp_menu_item(ui, s.close_tab, Some("Ctrl+W")) {
                    if let Some(id) = state.active_doc_id {
                        self.request_close_documents(&ctx, state, vec![id], false);
                    }
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_close_all, Some("Ctrl+Alt+W")) {
                    let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                    self.request_close_documents(&ctx, state, ids, false);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.save, Some("Ctrl+S")) {
                    if let Some(doc) = state.active_document() {
                        if let Some(p) = doc.file_path.as_deref() {
                            self.save_document_to_ora(doc, Path::new(p));
                        } else {
                            self.trigger_save_ora_dialog(&ctx, doc);
                        }
                    }
                    ui.close();
                }
                if sharp_menu_item(ui, s.save_as, Some("Ctrl+Shift+S")) {
                    if let Some(doc) = state.active_document() {
                        self.trigger_save_ora_dialog(&ctx, doc);
                    }
                    ui.close();
                }
                if let Some(doc) = state.active_document()
                    && let Some(imp) = doc.import_path.as_deref()
                {
                    let fname = Path::new(imp)
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("file");
                    let lbl = format!("{} {fname}", s.overwrite_file);
                    if sharp_menu_item(ui, &lbl, None) {
                        self.export_document_to_raster(doc, Path::new(imp), true);
                        ui.close();
                    }
                }
                if sharp_menu_item(ui, s.export, Some("Ctrl+Shift+E")) {
                    if let Some(doc) = state.active_document() {
                        self.trigger_export_dialog(&ctx, doc);
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.quit, Some("Ctrl+Q")) {
                    let ids: Vec<u64> = state.documents.iter().map(|d| d.id).collect();
                    self.request_close_documents(&ctx, state, ids, true);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_edit, |ui| {
                if sharp_menu_item(ui, s.undo, Some("Ctrl+Z")) {
                    self.undo_active_doc(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.redo, Some("Ctrl+Y")) {
                    self.redo_active_doc(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_cut, Some("Ctrl+X")) {
                    self.cut_active(state, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_copy, Some("Ctrl+C")) {
                    self.copy_active(state, false, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_copy_merged, Some("Ctrl+Shift+C")) {
                    self.copy_active(state, true, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_paste, Some("Ctrl+V")) {
                    self.paste_from_clipboard(state, false, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_paste_into_selection, Some("Ctrl+Shift+V")) {
                    self.paste_from_clipboard(state, true, s);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_clear, Some("Del")) {
                    self.clear_active_layer_pixels(state, s);
                    ui.close();
                }
                if sharp_menu_item(ui, "Fill...", Some("Shift+F5")) {
                    self.open_edit_fill_dialog(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_fill_fg, Some("Alt+Bksp")) {
                    self.fill_active_with_color(state, state.fg_color, s.menu_fill_fg, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_fill_bg, Some("Ctrl+Bksp")) {
                    self.fill_active_with_color(state, state.bg_color, s.menu_fill_bg, s);
                    ui.close();
                }
                if sharp_menu_item(ui, "Define Pattern...", None) {
                    self.open_define_pattern_dialog(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_free_transform, Some("Ctrl+T")) {
                    self.begin_free_transform(state, s);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.preferences, Some("Ctrl+K")) {
                    self.open_preferences(state);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_image, |ui| {
                if sharp_menu_item(ui, s.menu_image_size, Some("Ctrl+Alt+I")) {
                    self.open_image_size_dialog(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_canvas_size, Some("Ctrl+Alt+C")) {
                    self.open_canvas_size_dialog(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_crop_to_selection, None) {
                    self.crop_to_selection(&ctx, state, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_trim_transparent, None) {
                    self.trim_transparent_pixels(&ctx, state, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_duplicate_image, None) {
                    self.duplicate_active_document(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.menu_image_rotation, |ui| {
                    if sharp_menu_item(ui, s.menu_rotate_90_cw, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::Rotate90Cw,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_90_ccw, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::Rotate90Ccw,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_180, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::Rotate180,
                        );
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_flip_horizontal, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::FlipHorizontal,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_flip_vertical, None) {
                        self.apply_document_quick_transform(
                            &ctx,
                            state,
                            QuickTransformKind::FlipVertical,
                        );
                        ui.close();
                    }
                });
            });

            sharp_menu(ui, s.menu_layer, |ui| {
                if sharp_menu_item(ui, s.new_layer, Some("Ctrl+Shift+N")) {
                    self.dispatch(AppCommand::AddLayer { name: None });
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_new_vector_layer, None) {
                    self.dispatch(AppCommand::AddLayerOfKind {
                        kind: LayerNodeKind::Vector,
                        name: None,
                        parent_id: None,
                    });
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_new_group, Some("Ctrl+G")) {
                    if let Some(doc) = state.active_document() {
                        self.dispatch(AppCommand::GroupSelectedLayer {
                            id: doc.active_layer_id,
                            clipping: false,
                        });
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_duplicate_layer, Some("Ctrl+J")) {
                    if let Some(doc) = state.active_document() {
                        self.duplicate_layer_with_pixels(doc.active_layer_id);
                    }
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_rename_layer, Some("F2")) {
                    if let Some(doc) = state.active_document()
                        && let Some(layer) = doc.layers.iter().find(|l| l.id == doc.active_layer_id)
                    {
                        self.renaming_layer_id = Some(layer.id);
                        self.renaming_layer_buf = layer.name.clone();
                    }
                    ui.close();
                }
                if sharp_menu_item(ui, s.delete_layer, None) {
                    if let Some(doc) = state.active_document() {
                        self.dispatch(AppCommand::RemoveLayer {
                            id: doc.active_layer_id,
                        });
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_merge_down, Some("Ctrl+E")) {
                    if let Some(doc) = state.active_document() {
                        self.merge_layer_down_with_pixels(state, doc.active_layer_id);
                    }
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_merge_visible, Some("Ctrl+Alt+E")) {
                    self.merge_visible_layers(state);
                    ui.close();
                }
                let doc = state.active_document();
                ui.add_enabled_ui(doc.is_some(), |ui| {
                    if sharp_menu_item(ui, s.menu_flatten_image, None)
                        && let Some(doc) = doc
                    {
                        self.flatten_image(doc, s.menu_flatten_image, s.flattened_layer);
                        ui.close();
                    }
                });
                ui.add_enabled_ui(doc.and_then(Self::rasterizable_layer).is_some(), |ui| {
                    if sharp_menu_item(ui, s.menu_rasterize_layer, None)
                        && let Some(doc) = doc
                    {
                        self.rasterize_layer(doc, s.menu_rasterize_layer);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                let active_layer = state
                    .active_document()
                    .and_then(|d| d.layers.iter().find(|l| l.id == d.active_layer_id));
                if sharp_menu_selectable_item(
                    ui,
                    s.menu_toggle_visibility,
                    active_layer.is_some_and(|l| l.visible),
                ) {
                    if let Some(l) = active_layer {
                        self.dispatch(AppCommand::ToggleLayerVisibility { id: l.id });
                    }
                    ui.close();
                }
                if sharp_menu_selectable_item(
                    ui,
                    s.menu_toggle_lock,
                    active_layer.is_some_and(|l| l.locked),
                ) {
                    if let Some(l) = active_layer {
                        self.dispatch(AppCommand::ToggleLayerLock { id: l.id });
                    }
                    ui.close();
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_toggle_alpha_lock,
                    active_layer.is_some_and(|l| l.alpha_locked),
                    Some("/"),
                ) {
                    if let Some(l) = active_layer {
                        self.dispatch(AppCommand::ToggleLayerAlphaLock { id: l.id });
                    }
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.menu_layer_transform, |ui| {
                    if sharp_menu_item(ui, s.menu_flip_horizontal, None) {
                        self.apply_layer_quick_transform(
                            state,
                            s,
                            QuickTransformKind::FlipHorizontal,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_flip_vertical, None) {
                        self.apply_layer_quick_transform(
                            state,
                            s,
                            QuickTransformKind::FlipVertical,
                        );
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_rotate_90_cw, None) {
                        self.apply_layer_quick_transform(state, s, QuickTransformKind::Rotate90Cw);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_90_ccw, None) {
                        self.apply_layer_quick_transform(state, s, QuickTransformKind::Rotate90Ccw);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_rotate_180, None) {
                        self.apply_layer_quick_transform(state, s, QuickTransformKind::Rotate180);
                        ui.close();
                    }
                });
            });

            sharp_menu(ui, s.menu_select, |ui| {
                if sharp_menu_item(ui, s.sel_select_all, Some("Ctrl+A")) {
                    self.select_all_active(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.sel_deselect, Some("Ctrl+D")) {
                    self.deselect_active(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_reselect, Some("Ctrl+Shift+D")) {
                    self.reselect_active(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.sel_invert, Some("Ctrl+Shift+I")) {
                    self.invert_selection_active(state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_sel_from_layer_alpha, None) {
                    if let Some(doc) = state.active_document() {
                        self.select_from_layer_alpha(
                            state,
                            doc.active_layer_id,
                            SelectionOp::Replace,
                        );
                    }
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_sel_to_new_layer, Some("Ctrl+Alt+J")) {
                    self.selection_to_new_layer(state, s);
                    ui.close();
                }
                if sharp_menu_item(ui, s.chan_save_selection, None) {
                    self.save_selection_as_channel(state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.chan_load_selection, None) {
                    let ch_opt = match self.active_channel_idx {
                        1 => Some(0),
                        2 => Some(1),
                        3 => Some(2),
                        4 => Some(3),
                        _ => None,
                    };
                    self.load_channel_as_selection(
                        state,
                        ch_opt,
                        self.active_saved_channel_id,
                        SelectionOp::Replace,
                    );
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.menu_select_modify, |ui| {
                    if sharp_menu_item(ui, s.menu_sel_feather, Some("Shift+F6")) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Feather);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_expand, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Expand);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_contract, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Contract);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_border, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Border);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_sel_smooth, None) {
                        self.open_selection_modify_dialog(state, SelectionModifyKind::Smooth);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_sel_show_edges,
                    self.show_selection_edges,
                    Some("Ctrl+H"),
                ) {
                    self.show_selection_edges = !self.show_selection_edges;
                    ui.close();
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.opt_quick_mask,
                    state.quick_mask,
                    Some("Q"),
                ) {
                    self.dispatch(AppCommand::ToggleQuickMask);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_filter, |ui| {
                sharp_menu(ui, s.menu_adjust, |ui| {
                    if sharp_menu_item(ui, s.menu_auto_contrast, None) {
                        self.apply_one_click_filter(
                            state,
                            s,
                            s.menu_auto_contrast,
                            &AutoContrastFilter,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_auto_levels, None) {
                        self.apply_one_click_filter(
                            state,
                            s,
                            s.menu_auto_levels,
                            &AutoLevelsFilter,
                        );
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_auto_color, None) {
                        self.apply_one_click_filter(state, s, s.menu_auto_color, &AutoColorFilter);
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_brightness_contrast, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::BrightnessContrast);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_hsl, Some("Ctrl+U")) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Hsl);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_levels, Some("Ctrl+L")) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Levels);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_curves, Some("Ctrl+M")) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Curves);
                        ui.close();
                    }
                    sharp_menu_separator(ui);
                    if sharp_menu_item(ui, s.menu_invert, Some("Ctrl+I")) {
                        self.apply_one_click_filter(state, s, s.menu_invert, &InvertFilter);
                        ui.close();
                    }
                    if sharp_menu_item(ui, s.menu_desaturate, Some("Ctrl+Shift+U")) {
                        self.apply_one_click_filter(state, s, s.menu_desaturate, &DesaturateFilter);
                        ui.close();
                    }
                });
                sharp_menu(ui, s.menu_blur, |ui| {
                    if sharp_menu_item(ui, s.menu_gaussian_blur, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::GaussianBlur);
                        ui.close();
                    }
                });
                sharp_menu(ui, s.menu_enhance, |ui| {
                    if sharp_menu_item(ui, s.menu_sharpen, None) {
                        self.open_filter_dialog(state, s, FilterDialogKind::Sharpen);
                        ui.close();
                    }
                });
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.menu_liquify, Some("Ctrl+Shift+X")) {
                    self.open_liquify_dialog(state, s);
                    ui.close();
                }
            });

            sharp_menu(ui, s.menu_view, |ui| {
                if sharp_menu_item(ui, s.zoom_in, Some("+")) {
                    self.step_active_zoom(&ctx, state, true);
                    ui.close();
                }
                if sharp_menu_item(ui, s.zoom_out, Some("-")) {
                    self.step_active_zoom(&ctx, state, false);
                    ui.close();
                }
                if sharp_menu_item(ui, s.actual_size, Some("1")) {
                    self.set_active_zoom_pct(&ctx, state, 100.0);
                    ui.close();
                }
                if sharp_menu_item(ui, s.fit_canvas, Some("2")) {
                    self.fit_active_doc(&ctx, state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.fill_canvas, Some("3")) {
                    self.fill_active_doc(&ctx, state);
                    ui.close();
                }
                if sharp_menu_item(ui, s.menu_reset_view, Some("Ctrl+Alt+0")) {
                    self.reset_active_view(&ctx, state);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.rotate_left, Some("4")) {
                    self.rotate_active_by(state, -15.0);
                    ui.close();
                }
                if sharp_menu_item(ui, s.rotate_right, Some("6")) {
                    self.rotate_active_by(state, 15.0);
                    ui.close();
                }
                if sharp_menu_item(ui, s.reset_rotation, Some("5")) {
                    self.set_active_rotation(state, 0.0);
                    ui.close();
                }
                let mirrored = state
                    .active_doc_id
                    .and_then(|id| self.views_by_doc.get(&id))
                    .is_some_and(|v| v.mirrored_x);
                if sharp_menu_selectable_item_shortcut(ui, s.menu_mirror_view, mirrored, Some("M"))
                {
                    self.toggle_active_mirror_x(state);
                    ui.close();
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_fullscreen,
                    self.is_fullscreen,
                    Some("F11"),
                ) {
                    self.toggle_fullscreen(&ctx);
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.show_extras,
                    state.show_extras,
                    Some("Ctrl+Shift+H"),
                ) {
                    self.dispatch(AppCommand::ToggleExtras);
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.show_rulers,
                    state.show_rulers,
                    Some("Ctrl+R"),
                ) {
                    self.dispatch(AppCommand::ToggleRulers);
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.show_grid,
                    state.show_grid,
                    Some("Ctrl+'"),
                ) {
                    self.dispatch(AppCommand::ToggleGrid);
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.show_guides,
                    state.show_guides,
                    Some("Ctrl+;"),
                ) {
                    self.dispatch(AppCommand::ToggleGuides);
                }
                if sharp_menu_selectable_item(ui, s.show_pixel_grid, state.show_pixel_grid) {
                    self.dispatch(AppCommand::TogglePixelGrid);
                }
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    "Snap",
                    state.snap_config.enabled,
                    Some("Ctrl+Shift+;"),
                ) {
                    self.dispatch(AppCommand::ToggleSnap);
                }
                if sharp_menu_selectable_item(
                    ui,
                    "Smart Guides",
                    state.snap_config.show_smart_guides,
                ) {
                    self.dispatch(AppCommand::ToggleSmartGuides);
                }
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    "Lock Guides",
                    state.guides_locked,
                    Some("Ctrl+Alt+;"),
                ) {
                    self.dispatch(AppCommand::ToggleLockGuides);
                }
                if sharp_menu_item(ui, "New Guide / Layout...", None) {
                    self.active_new_guide_dialog = Some(NewGuideDialogState::open());
                    ui.close();
                }
                let has_guides = state
                    .active_document()
                    .is_some_and(|d| !d.guides.is_empty());
                if ui
                    .add_enabled_ui(has_guides, |ui| sharp_menu_item(ui, "Clear Guides", None))
                    .inner
                {
                    self.dispatch(AppCommand::ClearGuides);
                    ui.close();
                }
                if sharp_menu_item(ui, "Grid & Snap Settings...", None) {
                    self.active_grid_snap_dialog = Some(GridSnapDialogState::open(
                        ui_grid_from_proto(state.grid_config),
                        ui_snap_from_proto(state.snap_config),
                    ));
                    ui.close();
                }
                sharp_menu_separator(ui);
                sharp_menu(ui, s.theme, |ui| {
                    for (mode, lbl) in [
                        (ThemePref::System, s.theme_system),
                        (ThemePref::Dark, s.theme_dark),
                        (ThemePref::Light, s.theme_light),
                    ] {
                        if sharp_menu_selectable_item(ui, lbl, state.preferences.theme == mode) {
                            let mut next = state.preferences.clone();
                            next.theme = mode;
                            self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                            ui.close();
                        }
                    }
                });
                sharp_menu(ui, s.language, |ui| {
                    for loc in Locale::ALL {
                        if sharp_menu_selectable_item(
                            ui,
                            loc.native_label(),
                            state.preferences.locale == loc,
                        ) {
                            let mut next = state.preferences.clone();
                            next.locale = loc;
                            self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                            ui.close();
                        }
                    }
                });
            });

            sharp_menu(ui, s.menu_window, |ui| {
                if sharp_menu_selectable_item_shortcut(
                    ui,
                    s.menu_canvas_only,
                    self.canvas_only_mode,
                    Some("Tab"),
                ) {
                    self.canvas_only_mode = !self.canvas_only_mode;
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item(ui, s.menu_panel_tool_rail, self.show_tool_rail) {
                    self.show_tool_rail = !self.show_tool_rail;
                }
                if sharp_menu_selectable_item(ui, s.menu_panel_toolbar, self.show_toolbar) {
                    self.show_toolbar = !self.show_toolbar;
                }
                if sharp_menu_selectable_item(ui, s.menu_panel_sidebar, self.show_right_sidebar) {
                    self.show_right_sidebar = !self.show_right_sidebar;
                }
                if sharp_menu_selectable_item(ui, s.menu_panel_statusbar, self.show_statusbar) {
                    self.show_statusbar = !self.show_statusbar;
                }
                sharp_menu_separator(ui);
                if sharp_menu_selectable_item(
                    ui,
                    s.menu_tool_rail_two_cols,
                    state.preferences.tool_rail_two_columns,
                ) {
                    let mut next = state.preferences.clone();
                    next.tool_rail_two_columns = !next.tool_rail_two_columns;
                    self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                }
                if sharp_menu_selectable_item(
                    ui,
                    s.show_panel_titles,
                    state.preferences.show_panel_titles,
                ) {
                    let mut next = state.preferences.clone();
                    next.show_panel_titles = !next.show_panel_titles;
                    self.dispatch(AppCommand::UpdatePreferences { preferences: next });
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.reset_workspace, None) {
                    self.canvas_only_mode = false;
                    self.show_tool_rail = true;
                    self.show_toolbar = true;
                    self.show_right_sidebar = true;
                    self.show_statusbar = true;
                    self.color_panel_tab = 0;
                    self.color_panel_collapsed = false;
                    self.layers_group_tab = 0;
                    self.layers_panel_collapsed = false;
                    self.bottom_panel_tab = 0;
                    self.bottom_panel_collapsed = true;
                    self.dispatch(AppCommand::SetRightSidebarWidth { width: 280 });
                    ui.close();
                }
                if !state.documents.is_empty() {
                    sharp_menu_separator(ui);
                    for doc in &state.documents {
                        let is_act = state.active_doc_id == Some(doc.id);
                        if sharp_menu_selectable_item(ui, &doc.title, is_act) {
                            self.dispatch(AppCommand::SelectDocument { id: Some(doc.id) });
                            ui.close();
                        }
                    }
                }
            });

            self.render_plugin_menu(ui, state);
            sharp_menu(ui, s.menu_help, |ui| {
                if sharp_menu_item(ui, s.menu_shortcuts, Some("F1")) {
                    self.shortcuts_dialog_state.request_auto_fit();
                    self.shortcuts_open = true;
                    ui.close();
                }
                if sharp_menu_item(ui, "Crash Log...", None) {
                    self.crash_log_dialog_state.request_auto_fit();
                    self.crash_log_open = true;
                    ui.close();
                }
                sharp_menu_separator(ui);
                if sharp_menu_item(ui, s.about, None) {
                    self.about_dialog_state.request_auto_fit();
                    self.about_open = true;
                    ui.close();
                }
            });
        });
    }

    fn render_toolbar(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let ctx = ui.ctx().clone();
        if self.vector_width_undo.is_some() && !ctx.input(|i| i.pointer.any_down()) {
            self.flush_vector_width_undo(state);
        }
        if state.active_tool != ToolId::Gradient && self.gradient_tool.live_draft.is_some() {
            self.commit_gradient_live_draft(state);
        }
        toolbar_strip(ui, |ui| {
            let p = sharp_palette(&ctx);

            // Free Transform (`Ctrl+T`) / Floating Paste (`Ctrl+V`) interactive options bar
            if self.free_transform.is_some() {
                let mut changed = false;
                let mut do_apply = false;
                let mut do_to_new_layer = false;
                let mut do_cancel = false;
                if let Some(ft) = self.free_transform.as_mut() {
                    // Patchy rule: 4 checkable transform-type mode buttons lead the session row.
                    // Clicking an active mode toggles back to plain Free Transform.
                    let mode_specs = [
                        (
                            PainterIcon::TransformSkew,
                            "Skew (2, press 1 for Free Transform)",
                            TransformMode::Skew,
                        ),
                        (
                            PainterIcon::TransformDistort,
                            "Distort (3)",
                            TransformMode::Distort,
                        ),
                        (
                            PainterIcon::TransformPerspective,
                            "Perspective (4)",
                            TransformMode::Perspective,
                        ),
                        (
                            PainterIcon::TransformWarp,
                            "Warp Transform (5)",
                            TransformMode::Warp,
                        ),
                    ];
                    for (icon, tip, mode) in mode_specs {
                        if sharp_icon_button(ui, icon, Vec2::new(26.0, 22.0), ft.mode == mode, tip)
                            .clicked()
                        {
                            ft.set_mode(mode);
                            changed = true;
                        }
                    }
                    toolbar_divider(ui);

                    if ft.mode == TransformMode::Warp {
                        let preset_opts: Vec<(WarpPreset, &str)> =
                            WarpPreset::ALL.iter().map(|&wp| (wp, wp.label())).collect();
                        let prev_preset = ft.warp_preset;
                        sharp_dropdown_tipped(
                            ui,
                            "warp_preset_dd",
                            &mut ft.warp_preset,
                            &preset_opts,
                            88.0,
                            "Warp preset style",
                        );
                        if ft.warp_preset != prev_preset {
                            ft.apply_warp_preset();
                            changed = true;
                        }
                        if ft.warp_preset != WarpPreset::Custom {
                            ui.add_space(4.0);
                            if sharp_scrubber(
                                ui,
                                "Bend",
                                &mut ft.warp_bend,
                                -100.0..=100.0,
                                "%",
                                92.0,
                            ) {
                                ft.apply_warp_preset();
                                changed = true;
                            }
                        }
                        ui.add_space(4.0);
                        if sharp_button(
                            ui,
                            "Reset",
                            None,
                            ButtonVariant::Secondary,
                            Vec2::new(54.0, 22.0),
                        )
                        .on_hover_text("Reset warp mesh to flat")
                        .clicked()
                        {
                            ft.warp_preset = WarpPreset::Custom;
                            ft.warp_bend = 50.0;
                            ft.apply_warp_preset();
                            changed = true;
                        }
                    } else {
                        let (fw, fh) = ft.session.floating_size();
                        let base_w = fw.max(1) as f32;
                        let base_h = fh.max(1) as f32;
                        let cw = ft.session.canvas_w().max(1) as f32;
                        let ch = ft.session.canvas_h().max(1) as f32;

                        let mut cur_w = (base_w * ft.session.transform.scale_x).max(1.0);
                        let mut cur_h = (base_h * ft.session.transform.scale_y).max(1.0);
                        let mut cur_x = ft.session.transform.center_x - cur_w * 0.5;
                        let mut cur_y = ft.session.transform.center_y - cur_h * 0.5;
                        let mut ang = ft.session.transform.angle_rad.to_degrees();

                        if sharp_scrubber(ui, "X", &mut cur_x, -cw..=(cw * 2.0), "", 62.0) {
                            ft.session.transform.center_x = cur_x + cur_w * 0.5;
                            ft.session.custom_quad = None;
                            changed = true;
                        }
                        if sharp_scrubber(ui, "Y", &mut cur_y, -ch..=(ch * 2.0), "", 62.0) {
                            ft.session.transform.center_y = cur_y + cur_h * 0.5;
                            ft.session.custom_quad = None;
                            changed = true;
                        }
                        if sharp_scrubber(ui, "W", &mut cur_w, 1.0..=(cw * 4.0), "", 66.0) {
                            let new_sx = (cur_w / base_w).clamp(0.02, 32.0);
                            if ft.aspect_lock {
                                let ratio = ft.session.transform.scale_y.max(1e-4)
                                    / ft.session.transform.scale_x.max(1e-4);
                                ft.session.transform.scale_y = (new_sx * ratio).clamp(0.02, 32.0);
                            }
                            ft.session.transform.scale_x = new_sx;
                            ft.session.custom_quad = None;
                            changed = true;
                        }
                        if sharp_icon_button(
                            ui,
                            PainterIcon::LinkChain,
                            Vec2::new(22.0, 22.0),
                            ft.aspect_lock,
                            "Maintain aspect ratio (hold Shift while dragging to toggle)",
                        )
                        .clicked()
                        {
                            ft.aspect_lock = !ft.aspect_lock;
                        }
                        if sharp_scrubber(ui, "H", &mut cur_h, 1.0..=(ch * 4.0), "", 66.0) {
                            let new_sy = (cur_h / base_h).clamp(0.02, 32.0);
                            if ft.aspect_lock {
                                let ratio = ft.session.transform.scale_x.max(1e-4)
                                    / ft.session.transform.scale_y.max(1e-4);
                                ft.session.transform.scale_x = (new_sy * ratio).clamp(0.02, 32.0);
                            }
                            ft.session.transform.scale_y = new_sy;
                            ft.session.custom_quad = None;
                            changed = true;
                        }
                        if sharp_scrubber(
                            ui,
                            s.transform_angle,
                            &mut ang,
                            -180.0..=180.0,
                            "°",
                            74.0,
                        ) {
                            ft.session.transform.angle_rad = ang.to_radians();
                            ft.session.custom_quad = None;
                            changed = true;
                        }
                        toolbar_divider(ui);
                        if sharp_icon_button(
                            ui,
                            PainterIcon::FlipHorizontal,
                            Vec2::new(24.0, 22.0),
                            ft.session.transform.flip_h,
                            "Flip Horizontal (Alt+H)",
                        )
                        .clicked()
                        {
                            ft.session.transform.flip_h = !ft.session.transform.flip_h;
                            changed = true;
                        }
                        if sharp_icon_button(
                            ui,
                            PainterIcon::FlipVertical,
                            Vec2::new(24.0, 22.0),
                            ft.session.transform.flip_v,
                            "Flip Vertical (Alt+V)",
                        )
                        .clicked()
                        {
                            ft.session.transform.flip_v = !ft.session.transform.flip_v;
                            changed = true;
                        }
                        if sharp_icon_button(
                            ui,
                            PainterIcon::RotateClockwise,
                            Vec2::new(24.0, 22.0),
                            false,
                            "Rotate 90° Clockwise (Alt+R)",
                        )
                        .clicked()
                        {
                            ft.session.transform.angle_rad += std::f32::consts::FRAC_PI_2;
                            ft.session.custom_quad = None;
                            changed = true;
                        }
                    }

                    toolbar_divider(ui);
                    let interp_opts: Vec<(ResampleFilter, &str)> = ResampleFilter::ALL
                        .iter()
                        .map(|&f| (f, f.label()))
                        .collect();
                    let prev_filter = ft.session.filter;
                    sharp_dropdown_tipped(
                        ui,
                        "transform_interp_dd",
                        &mut ft.session.filter,
                        &interp_opts,
                        132.0,
                        "Resampling interpolation method",
                    );
                    if ft.session.filter != prev_filter {
                        changed = true;
                    }
                    toolbar_divider(ui);
                    if sharp_button(
                        ui,
                        "To Layer",
                        Some(PainterIcon::Layers),
                        ButtonVariant::Secondary,
                        Vec2::new(78.0, 22.0),
                    )
                    .on_hover_text(
                        "Promote floating paste / transform to a new Paint layer without flattening onto current layer",
                    )
                    .clicked()
                    {
                        do_to_new_layer = true;
                    }
                    if sharp_button(
                        ui,
                        s.apply_action,
                        Some(PainterIcon::Check),
                        ButtonVariant::Primary,
                        Vec2::new(68.0, 22.0),
                    )
                    .on_hover_text("Apply & Flatten into layer (Enter)")
                    .clicked()
                    {
                        do_apply = true;
                    }
                    if sharp_button(
                        ui,
                        s.dialog_cancel,
                        Some(PainterIcon::CancelCircle),
                        ButtonVariant::Danger,
                        Vec2::new(68.0, 22.0),
                    )
                    .on_hover_text("Cancel Transform (Esc)")
                    .clicked()
                    {
                        do_cancel = true;
                    }
                }
                if changed {
                    self.update_free_transform_preview();
                }
                if do_to_new_layer {
                    self.promote_free_transform_to_new_layer();
                } else if do_apply {
                    self.commit_free_transform();
                } else if do_cancel {
                    self.cancel_free_transform();
                }
                return;
            }

            let tool_icon = map_tool_icon(state.active_tool);
            let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            paint_svg_icon(ui.painter(), ic_rect.shrink(2.0), tool_icon, p.accent_hover);
            ui.label(tool_display_name(
                s,
                state.active_tool,
                self.marquee_ellipse_mode,
                self.lasso_polygonal_mode,
            ));
            toolbar_divider(ui);

            match state.active_tool {
                ToolId::Crop => {
                    let doc_dims = state.active_document().map(|d| (d.id, d.width, d.height));
                    if let Some((doc_id, dw, dh)) = doc_dims {
                        self.crop_tool.ensure_doc(doc_id);
                        let aspect_opts: Vec<(CropAspectMode, &str)> = CropAspectMode::ALL
                            .iter()
                            .map(|&m| (m, m.label(s)))
                            .collect();
                        if sharp_dropdown_tipped(
                            ui,
                            "crop_aspect_dd",
                            &mut self.crop_tool.aspect_mode,
                            &aspect_opts,
                            92.0,
                            "Crop aspect ratio constraint",
                        ) && let Some(r) = self.crop_tool.rect
                            && let Some(ratio) = self.crop_tool.aspect_mode.ratio(dw, dh)
                        {
                            let w = r.width() as f32;
                            let target_h =
                                (w / ratio).round().clamp(1.0, (dh - r.y0) as f32) as u32;
                            self.crop_tool.rect = Some(PixelRect {
                                x0: r.x0,
                                y0: r.y0,
                                x1: r.x1,
                                y1: (r.y0 + target_h).min(dh),
                            });
                        }
                        toolbar_divider(ui);
                        let cur = self.crop_tool.rect.unwrap_or(PixelRect {
                            x0: 0,
                            y0: 0,
                            x1: dw,
                            y1: dh,
                        });
                        let mut x = cur.x0 as f32;
                        let mut y = cur.y0 as f32;
                        let mut w = cur.width() as f32;
                        let mut h = cur.height() as f32;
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
                            if let Some(ratio) = self.crop_tool.aspect_mode.ratio(dw, dh) {
                                h = (w / ratio).clamp(1.0, dh as f32);
                            }
                            edited = true;
                        }
                        if sharp_scrubber(ui, "H", &mut h, 1.0..=(dh as f32), "", 68.0) {
                            if let Some(ratio) = self.crop_tool.aspect_mode.ratio(dw, dh) {
                                w = (h * ratio).clamp(1.0, dw as f32);
                            }
                            edited = true;
                        }
                        if edited {
                            let nx0 = (x.round() as u32).min(dw.saturating_sub(1));
                            let ny0 = (y.round() as u32).min(dh.saturating_sub(1));
                            let nx1 = (nx0 + (w.round() as u32).max(1)).min(dw);
                            let ny1 = (ny0 + (h.round() as u32).max(1)).min(dh);
                            self.crop_tool.rect = Some(PixelRect {
                                x0: nx0,
                                y0: ny0,
                                x1: nx1,
                                y1: ny1,
                            });
                        }
                        toolbar_divider(ui);
                        let has_crop = self.crop_tool.rect.is_some();
                        ui.add_enabled_ui(has_crop, |ui| {
                            if sharp_button(
                                ui,
                                s.apply_action,
                                Some(PainterIcon::Check),
                                ButtonVariant::Primary,
                                Vec2::new(68.0, 22.0),
                            )
                            .on_hover_text("Apply Crop (Enter)")
                            .clicked()
                                && let Some(rect) = self.crop_tool.rect
                            {
                                self.apply_document_crop(&ctx, state, rect, "Crop");
                            }
                            if sharp_button(
                                ui,
                                s.dialog_cancel,
                                Some(PainterIcon::CancelCircle),
                                ButtonVariant::Danger,
                                Vec2::new(68.0, 22.0),
                            )
                            .on_hover_text("Cancel Crop (Esc)")
                            .clicked()
                            {
                                self.crop_tool.clear();
                            }
                        });
                    }
                }
                ToolId::Move => {
                    let unit_count = if let Some(doc) = state.active_document() {
                        self.sync_move_tool_scope(doc);
                        self.move_alignment_units(doc).len()
                    } else {
                        0
                    };
                    match render_move_toolbar(ui, s, &mut self.move_tool, unit_count) {
                        MoveToolbarAction::None => {}
                        MoveToolbarAction::StartTransform(mode) => {
                            self.begin_free_transform_in_mode(state, s, mode);
                        }
                        MoveToolbarAction::FlipHorizontal => {
                            self.apply_layer_quick_transform(
                                state,
                                s,
                                QuickTransformKind::FlipHorizontal,
                            );
                        }
                        MoveToolbarAction::FlipVertical => {
                            self.apply_layer_quick_transform(
                                state,
                                s,
                                QuickTransformKind::FlipVertical,
                            );
                        }
                        MoveToolbarAction::Rotate90Cw => {
                            self.apply_layer_quick_transform(
                                state,
                                s,
                                QuickTransformKind::Rotate90Cw,
                            );
                        }
                        MoveToolbarAction::Align(edge) => {
                            if let Some(doc) = state.active_document() {
                                self.apply_move_align(doc, edge);
                            }
                        }
                        MoveToolbarAction::Distribute(mode) => {
                            if let Some(doc) = state.active_document() {
                                self.apply_move_distribute(doc, mode);
                            }
                        }
                    }
                }
                ToolId::Zoom => {
                    if sharp_icon_button(
                        ui,
                        PainterIcon::ZoomIn,
                        Vec2::new(24.0, 22.0),
                        !state.zoom_tool_zooms_out,
                        s.zoom_in,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::SetZoomToolOptions {
                            zooms_out: Some(false),
                            scrubby: None,
                        });
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::ZoomOut,
                        Vec2::new(24.0, 22.0),
                        state.zoom_tool_zooms_out,
                        s.zoom_out,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::SetZoomToolOptions {
                            zooms_out: Some(true),
                            scrubby: None,
                        });
                    }
                    toolbar_divider(ui);
                    let mut scrubby = state.zoom_scrubby;
                    if sharp_checkbox(ui, &mut scrubby, s.scrubby_zoom)
                        .on_hover_text("Drag left/right on canvas to zoom smoothly")
                        .changed()
                    {
                        self.dispatch(AppCommand::SetZoomToolOptions {
                            zooms_out: None,
                            scrubby: Some(scrubby),
                        });
                    }
                    toolbar_divider(ui);
                    if sharp_button(
                        ui,
                        "100%",
                        Some(PainterIcon::ActualSize),
                        ButtonVariant::Secondary,
                        Vec2::new(62.0, 22.0),
                    )
                    .on_hover_text("Actual Pixels (Ctrl+1)")
                    .clicked()
                    {
                        self.set_active_zoom_pct(&ctx, state, 100.0);
                    }
                    if sharp_button(
                        ui,
                        s.fit_canvas,
                        Some(PainterIcon::FitView),
                        ButtonVariant::Secondary,
                        Vec2::new(82.0, 22.0),
                    )
                    .on_hover_text("Fit Canvas on Screen (Ctrl+0)")
                    .clicked()
                    {
                        self.fit_active_doc(&ctx, state);
                    }
                    if sharp_button(
                        ui,
                        s.fill_canvas,
                        Some(PainterIcon::FillScreen),
                        ButtonVariant::Secondary,
                        Vec2::new(82.0, 22.0),
                    )
                    .on_hover_text("Fill Screen with Canvas")
                    .clicked()
                    {
                        self.fill_active_doc(&ctx, state);
                    }
                }
                ToolId::Hand => {
                    if sharp_button(
                        ui,
                        "100%",
                        Some(PainterIcon::ActualSize),
                        ButtonVariant::Secondary,
                        Vec2::new(62.0, 22.0),
                    )
                    .on_hover_text("Actual Pixels (Ctrl+1)")
                    .clicked()
                    {
                        self.set_active_zoom_pct(&ctx, state, 100.0);
                    }
                    if sharp_button(
                        ui,
                        s.fit_canvas,
                        Some(PainterIcon::FitView),
                        ButtonVariant::Secondary,
                        Vec2::new(82.0, 22.0),
                    )
                    .on_hover_text("Fit Canvas on Screen (Ctrl+0)")
                    .clicked()
                    {
                        self.fit_active_doc(&ctx, state);
                    }
                    if sharp_button(
                        ui,
                        s.fill_canvas,
                        Some(PainterIcon::FillScreen),
                        ButtonVariant::Secondary,
                        Vec2::new(82.0, 22.0),
                    )
                    .on_hover_text("Fill Screen with Canvas")
                    .clicked()
                    {
                        self.fill_active_doc(&ctx, state);
                    }
                }
                ToolId::RotateView => {
                    let cur_angle = state
                        .active_doc_id
                        .and_then(|id| self.views_by_doc.get(&id))
                        .map(|v| v.angle_deg)
                        .unwrap_or(0.0);
                    let mut ang = cur_angle as f32;
                    if sharp_scrubber(ui, s.rotation_angle, &mut ang, -180.0..=180.0, "°", 112.0) {
                        self.set_active_rotation(state, ang as f64);
                    }
                    toolbar_divider(ui);
                    if sharp_button(
                        ui,
                        s.reset_rotation,
                        Some(PainterIcon::RotateView),
                        ButtonVariant::Secondary,
                        Vec2::new(92.0, 22.0),
                    )
                    .on_hover_text("Reset canvas view rotation to 0°")
                    .clicked()
                    {
                        self.set_active_rotation(state, 0.0);
                    }
                }
                ToolId::MarqueeRect | ToolId::Lasso | ToolId::MagicWand => {
                    if state.active_tool == ToolId::MarqueeRect {
                        let opts = [(false, s.tool_marquee_rect), (true, s.tool_marquee_ellipse)];
                        sharp_dropdown_tipped(
                            ui,
                            "marquee_mode_dd",
                            &mut self.marquee_ellipse_mode,
                            &opts,
                            132.0,
                            "Switch between Rectangular and Elliptical Marquee",
                        );
                        toolbar_divider(ui);
                    } else if state.active_tool == ToolId::Lasso {
                        let prev = self.lasso_polygonal_mode;
                        let opts = [(false, s.tool_lasso), (true, s.tool_lasso_poly)];
                        sharp_dropdown_tipped(
                            ui,
                            "lasso_mode_dd",
                            &mut self.lasso_polygonal_mode,
                            &opts,
                            116.0,
                            "Switch between Freehand and Polygonal Lasso",
                        );
                        if self.lasso_polygonal_mode != prev {
                            self.polygonal_lasso_points.clear();
                            self.lasso_points.clear();
                        }
                        toolbar_divider(ui);
                    }

                    let mut op = state.selection_op;
                    let op_opts = [
                        (SelectionOp::Replace, s.sel_op_replace),
                        (SelectionOp::Add, s.sel_op_add),
                        (SelectionOp::Subtract, s.sel_op_sub),
                        (SelectionOp::Intersect, s.sel_op_intersect),
                    ];
                    if sharp_dropdown_tipped(
                        ui,
                        "sel_op_dd",
                        &mut op,
                        &op_opts,
                        92.0,
                        "Selection combination mode (Shift = Add, Alt = Subtract, Shift+Alt = Intersect)",
                    ) {
                        self.dispatch(AppCommand::SetSelectionOptions {
                            op: Some(op),
                            wand_tolerance: None,
                        });
                    }

                    toolbar_divider(ui);
                    if state.active_tool == ToolId::MagicWand {
                        let mut tol = state.wand_tolerance as f32;
                        if sharp_scrubber(ui, s.sel_tolerance, &mut tol, 0.0..=255.0, "", 104.0) {
                            self.dispatch(AppCommand::SetSelectionOptions {
                                op: None,
                                wand_tolerance: Some(tol.round() as u8),
                            });
                        }
                        toolbar_divider(ui);
                        sharp_checkbox(ui, &mut self.wand_contiguous, s.sel_contiguous)
                            .on_hover_text("Select only adjacent connected pixels");
                        ui.add_space(4.0);
                        sharp_checkbox(
                            ui,
                            &mut self.wand_sample_all_layers,
                            s.sel_sample_all_layers,
                        )
                        .on_hover_text("Sample colors across all visible layers");
                        ui.add_space(4.0);
                        sharp_checkbox(ui, &mut self.selection_anti_alias, s.sel_anti_alias)
                            .on_hover_text("Smooth jagged diagonal and curved selection edges");
                    } else {
                        sharp_checkbox(ui, &mut self.selection_anti_alias, s.sel_anti_alias)
                            .on_hover_text("Smooth jagged diagonal and curved selection edges");
                        toolbar_divider(ui);
                        sharp_scrubber(
                            ui,
                            s.sel_feather_px,
                            &mut self.selection_feather_px,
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
                        self.deselect_active(state);
                    }
                }
                ToolId::Eyedropper => {
                    render_eyedropper_options(ui, &mut self.eyedropper_tool, s);
                }
                ToolId::Fill => {
                    render_fill_options(ui, &mut self.fill_tool, s);
                }
                ToolId::Gradient => {
                    let out = render_gradient_options(
                        ui,
                        &mut self.gradient_tool,
                        state.fg_color,
                        state.bg_color,
                        self.active_gradient_editor.is_some(),
                        self.active_gradient_manager.is_some(),
                        s,
                    );
                    if out.open_editor {
                        let def_name = match self.gradient_tool.active_preset {
                            GradientPresetRef::Detached => String::new(),
                            _ => format!("{} Copy", self.gradient_tool.active_preset_label(s)),
                        };
                        self.active_gradient_editor = Some(GradientEditorDialogState::open(
                            self.gradient_tool.stops.clone(),
                            self.gradient_tool.selected_stop,
                            self.gradient_tool.active_preset,
                            self.gradient_tool.reverse,
                            def_name,
                        ));
                    }
                    if out.open_manager {
                        self.active_gradient_manager = Some(GradientManagerDialogState::open(
                            self.gradient_tool.active_preset,
                        ));
                    }
                    if out.apply {
                        self.commit_gradient_live_draft(state);
                    } else if out.cancel {
                        self.cancel_gradient_live_draft();
                    } else if out.params_changed && self.gradient_tool.live_draft.is_some() {
                        self.update_gradient_live_preview(state);
                    }
                }
                ToolId::Shape => {
                    render_shape_options(ui, &mut self.shape_tool, s);
                }
                ToolId::Pen => {
                    render_pen_options(ui, &mut self.pen_tool, s);
                    ui.separator();
                    let has_vec_paths = state.active_document().is_some_and(|doc| {
                        doc.layers
                            .iter()
                            .find(|l| l.id == doc.active_layer_id)
                            .is_some_and(|l| l.kind == LayerNodeKind::Vector)
                            && self
                                .vector_layers
                                .get(&doc.active_layer_id)
                                .is_some_and(|v| !v.is_empty())
                    });
                    if ui
                        .add_enabled_ui(has_vec_paths, |ui| {
                            sharp_button(
                                ui,
                                "Stroke Brush",
                                Some(PainterIcon::Brush),
                                ButtonVariant::Secondary,
                                Vec2::new(104.0, 22.0),
                            )
                            .on_hover_text(
                                "Stroke vector paths onto a new raster layer using the active Brush Style / 3-Slice Art Ribbon",
                            )
                        })
                        .inner
                        .clicked()
                    {
                        self.stroke_vector_paths_with_brush(state);
                    }
                }
                ToolId::Clone => {
                    let mut sz = state.brush_size as f32;
                    let mut hd = state.brush_hardness as f32;
                    let mut op = state.brush_opacity as f32;
                    let (sz_c, hd_c, op_c) = render_clone_toolbar(
                        ui,
                        s,
                        &mut self.clone_tool,
                        &mut sz,
                        &mut hd,
                        &mut op,
                    );
                    if sz_c || hd_c || op_c {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: sz_c.then_some(sz.round() as u16),
                            hardness: hd_c.then_some(hd.round() as u8),
                            opacity: op_c.then_some(op.round() as u8),
                            flow: None,
                        });
                    }
                }
                ToolId::Blur => {
                    let mut sz = state.brush_size as f32;
                    let mut hd = state.brush_hardness as f32;
                    let (sz_c, hd_c) =
                        render_blur_brush_toolbar(ui, s, &mut self.blur_tool, &mut sz, &mut hd);
                    if sz_c || hd_c {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: sz_c.then_some(sz.round() as u16),
                            hardness: hd_c.then_some(hd.round() as u8),
                            opacity: None,
                            flow: None,
                        });
                    }
                }
                ToolId::Dodge => {
                    let mut sz = state.brush_size as f32;
                    let mut hd = state.brush_hardness as f32;
                    let (sz_c, hd_c) =
                        render_dodge_toolbar(ui, s, &mut self.dodge_tool, &mut sz, &mut hd);
                    if sz_c || hd_c {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: sz_c.then_some(sz.round() as u16),
                            hardness: hd_c.then_some(hd.round() as u8),
                            opacity: None,
                            flow: None,
                        });
                    }
                }
                ToolId::Text => {
                    let has_draft = state
                        .active_doc_id
                        .is_some_and(|did| self.text_tool.has_draft(did));
                    let out = render_text_toolbar(ui, s, &mut self.text_tool, has_draft);
                    if out.commit
                        && let Some(doc) = state.active_document()
                    {
                        self.text_tool
                            .ensure_preview(ui.ctx(), state.fg_color, state.bg_color);
                        self.commit_text_draft(doc, state, s);
                    } else if out.cancel {
                        if let Some(doc) = state.active_document() {
                            self.cancel_text_draft(doc);
                        } else {
                            self.text_tool.clear_draft();
                        }
                    }
                }
                ToolId::SelectShape => {
                    let active_layer = state
                        .active_document()
                        .and_then(|doc| doc.layers.iter().find(|l| l.id == doc.active_layer_id));
                    let is_vector =
                        active_layer.is_some_and(|layer| layer.kind == LayerNodeKind::Vector);
                    if is_vector && let Some(doc) = state.active_document() {
                        self.sync_select_shape_scope(doc);
                    }
                    let (items, selected_ids) = if is_vector {
                        let layer_id = active_layer.map(|layer| layer.id).unwrap_or_default();
                        let items = self
                            .vector_layers
                            .get(&layer_id)
                            .cloned()
                            .unwrap_or_default();
                        (items, self.select_shape_tool.selected_ids.clone())
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    if self.select_shape_tool.mode == PathSelectMode::DirectSelection {
                        self.select_shape_tool.prune_nodes(&items);
                        let sel_nodes = self.select_shape_tool.selected_nodes.clone();
                        if let Some(action) = render_direct_select_options(ui, &items, &sel_nodes) {
                            self.apply_direct_select_inspector_action(state, action);
                        }
                    } else if let Some(action) = render_select_shape_options(
                        ui,
                        &items,
                        &selected_ids,
                        state.fg_color,
                        state.bg_color,
                        s,
                    ) {
                        self.apply_select_shape_inspector_action(state, s, action);
                    }
                    if is_vector && !items.is_empty() {
                        ui.separator();
                        if sharp_button(
                            ui,
                            "Stroke Brush",
                            Some(PainterIcon::Brush),
                            ButtonVariant::Secondary,
                            Vec2::new(104.0, 22.0),
                        )
                        .on_hover_text(
                            "Stroke selected vector paths (or all paths on layer) using the active Brush Style / 3-Slice Art Ribbon",
                        )
                        .clicked()
                        {
                            self.stroke_vector_paths_with_brush(state);
                        }
                    }
                }
                _ => {
                    // Unified 3-surface Brush Studio toolbar (Read-only Preset Dropdown + Brush Style + Manage Presets)
                    let builtins = builtin_brush_entries();
                    let cur_spec = current_ui_brush_spec(
                        state,
                        &self.brush_style,
                        &self.active_brush_custom_tip,
                        &self.active_art_ribbon,
                    );
                    let active_label = match self.active_brush_preset {
                        BrushPresetRef::BuiltIn(idx) => BUILTIN_BRUSH_PRESETS
                            .get(idx)
                            .map(|p| p.name.to_owned())
                            .unwrap_or_else(|| "Hard Round".to_owned()),
                        BrushPresetRef::Custom(idx) => self
                            .custom_brush_presets
                            .get(idx)
                            .map(|p| p.name.clone())
                            .unwrap_or_else(|| "Custom".to_owned()),
                        BrushPresetRef::Detached => "Custom (Unsaved)".to_owned(),
                    };
                    if let Some(picked) = brush_preset_dropdown(
                        ui,
                        &cur_spec,
                        &active_label,
                        self.active_brush_preset,
                        &builtins,
                        &self.custom_brush_presets,
                    ) {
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
                                    self.active_brush_custom_tip =
                                        custom_tip_from_ui(&cp.spec.custom_tip);
                                    self.active_art_ribbon =
                                        art_ribbon_from_ui(&cp.spec.art_ribbon_image);
                                    self.dispatch(apply_ui_brush_spec_command(
                                        format!("custom_{idx}"),
                                        &cp.spec,
                                    ));
                                }
                            }
                            BrushPresetRef::Detached => {}
                        }
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Sliders,
                        Vec2::new(24.0, 22.0),
                        self.active_brush_style_dialog.is_some(),
                        "Brush Style & Dynamics...",
                    )
                    .clicked()
                    {
                        let def_name = match self.active_brush_preset {
                            BrushPresetRef::Detached => String::new(),
                            _ => format!("{active_label} Copy"),
                        };
                        self.active_brush_style_dialog = Some(BrushStyleDialogState::open(
                            cur_spec,
                            self.active_brush_preset,
                            def_name,
                        ));
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Settings,
                        Vec2::new(24.0, 22.0),
                        self.active_brush_manager_dialog.is_some(),
                        "Manage Brush Presets...",
                    )
                    .clicked()
                    {
                        self.active_brush_manager_dialog =
                            Some(BrushManagerDialogState::open(self.active_brush_preset));
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Eraser,
                        Vec2::new(24.0, 22.0),
                        state.eraser_mode || state.active_tool == ToolId::Eraser,
                        s.brush_eraser_mode_tip,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::ToggleEraserMode);
                    }
                    toolbar_divider(ui);
                    let mut size = state.brush_size as f32;
                    if sharp_scrubber(ui, s.opt_size, &mut size, 1.0..=500.0, " px", 86.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: Some(size.round() as u16),
                            hardness: None,
                            opacity: None,
                            flow: None,
                        });
                    }
                    let mut hardness = state.brush_hardness as f32;
                    if sharp_scrubber(ui, s.opt_hardness, &mut hardness, 0.0..=100.0, "%", 96.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: None,
                            hardness: Some(hardness.round() as u8),
                            opacity: None,
                            flow: None,
                        });
                    }
                    let mut opacity = state.brush_opacity as f32;
                    if sharp_scrubber(ui, s.opt_opacity, &mut opacity, 0.0..=100.0, "%", 92.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: None,
                            hardness: None,
                            opacity: Some(opacity.round() as u8),
                            flow: None,
                        });
                    }
                    let mut flow = state.brush_flow as f32;
                    if sharp_scrubber(ui, s.opt_flow, &mut flow, 0.0..=100.0, "%", 82.0) {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: None,
                            hardness: None,
                            opacity: None,
                            flow: Some(flow.round() as u8),
                        });
                    }
                    let mut smooth = state.brush_smoothing_pct as f32;
                    if sharp_scrubber(ui, s.brush_smoothing, &mut smooth, 0.0..=100.0, "%", 90.0) {
                        self.dispatch(AppCommand::SetBrushTipOptions {
                            tip_shape: None,
                            spacing_pct: None,
                            roundness_pct: None,
                            angle_deg: None,
                            smoothing_mode: None,
                            smoothing_pct: Some(smooth.round() as u8),
                        });
                    }
                }
            }
        });
    }

    fn render_tool_rail(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        prefs: &PreferencesState,
        s: &Strings,
    ) {
        let ctx = ui.ctx().clone();
        let two_cols = prefs.tool_rail_two_columns;
        let bottom_reserved = if two_cols { 88.0 } else { 78.0 };
        let mut dbl_tool: Option<ToolId> = None;
        let mut open_picker_target: Option<ColorPickTarget> = None;
        let mut selected_tool: Option<ToolId> = None;
        let mut next_marquee_ellipse = self.marquee_ellipse_mode;
        let mut next_lasso_poly = self.lasso_polygonal_mode;
        let mut next_shape_kind = self.shape_tool.kind;
        let mut next_path_mode = self.select_shape_tool.mode;

        let toggled_cols = dock_tool_rail_left_with_toggle(
            ui,
            two_cols,
            s.tool_rail_toggle_cols,
            bottom_reserved,
            |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
                let btn_size = Vec2::splat(30.0);

                let mut render_btn = |ui: &mut Ui, tool: ToolId| {
                    let has_flyout = matches!(
                        tool,
                        ToolId::MarqueeRect | ToolId::Lasso | ToolId::Shape | ToolId::SelectShape
                    );
                    let tip = if tool == ToolId::SelectShape {
                        match next_path_mode {
                            PathSelectMode::PathSelection => "Path Selection (A)".to_owned(),
                            PathSelectMode::DirectSelection => "Direct Selection (A)".to_owned(),
                        }
                    } else {
                        tool_display_name(s, tool, next_marquee_ellipse, next_lasso_poly)
                    };
                    let icon = if tool == ToolId::SelectShape
                        && next_path_mode == PathSelectMode::DirectSelection
                    {
                        PainterIcon::DirectSelect
                    } else {
                        map_tool_icon(tool)
                    };
                    let r = sharp_tool_button_flyout(
                        ui,
                        icon,
                        btn_size,
                        state.active_tool == tool,
                        has_flyout,
                        &tip,
                    );
                    if r.double_clicked() {
                        dbl_tool = Some(tool);
                    } else if r.clicked() {
                        selected_tool = Some(tool);
                    }
                    if tool == ToolId::MarqueeRect {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            if sharp_menu_selectable_item(
                                ui,
                                s.tool_marquee_rect,
                                !next_marquee_ellipse,
                            ) {
                                next_marquee_ellipse = false;
                                selected_tool = Some(ToolId::MarqueeRect);
                                ui.close();
                            }
                            if sharp_menu_selectable_item(
                                ui,
                                s.tool_marquee_ellipse,
                                next_marquee_ellipse,
                            ) {
                                next_marquee_ellipse = true;
                                selected_tool = Some(ToolId::MarqueeRect);
                                ui.close();
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::Lasso {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            if sharp_menu_selectable_item(ui, s.tool_lasso, !next_lasso_poly) {
                                next_lasso_poly = false;
                                selected_tool = Some(ToolId::Lasso);
                                ui.close();
                            }
                            if sharp_menu_selectable_item(ui, s.tool_lasso_poly, next_lasso_poly) {
                                next_lasso_poly = true;
                                selected_tool = Some(ToolId::Lasso);
                                ui.close();
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::SelectShape {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            if sharp_menu_selectable_item(
                                ui,
                                "Path Selection (A)",
                                next_path_mode == PathSelectMode::PathSelection,
                            ) {
                                next_path_mode = PathSelectMode::PathSelection;
                                selected_tool = Some(ToolId::SelectShape);
                                ui.close();
                            }
                            if sharp_menu_selectable_item(
                                ui,
                                "Direct Selection (Shift+A)",
                                next_path_mode == PathSelectMode::DirectSelection,
                            ) {
                                next_path_mode = PathSelectMode::DirectSelection;
                                selected_tool = Some(ToolId::SelectShape);
                                ui.close();
                            }
                            ui.add_space(4.0);
                        });
                    } else if tool == ToolId::Shape {
                        r.context_menu(|ui| {
                            ui.set_width(196.0);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.add_space(4.0);
                            for &kind in &ShapeKind::ALL {
                                if sharp_menu_selectable_item(
                                    ui,
                                    shape_kind_label(s, kind),
                                    next_shape_kind == kind,
                                ) {
                                    next_shape_kind = kind;
                                    selected_tool = Some(ToolId::Shape);
                                    ui.close();
                                }
                            }
                            ui.add_space(4.0);
                        });
                    }
                };

                for (g_idx, group) in TOOL_RAIL_GROUPS.iter().enumerate() {
                    if g_idx > 0 {
                        tool_rail_group_divider(ui);
                    }
                    if two_cols {
                        for pair in group.chunks(2) {
                            ui.horizontal(|ui| {
                                for &tool in pair {
                                    render_btn(ui, tool);
                                }
                            });
                        }
                    } else {
                        for &tool in *group {
                            render_btn(ui, tool);
                        }
                    }
                }
            },
            |ui| {
                ui.vertical_centered(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(2.0, 4.0);
                    let well = fg_bg_swatch_pair(
                        ui,
                        "tool_rail_well",
                        state.fg_color,
                        state.bg_color,
                        !two_cols,
                        s.fg_swatch_tip,
                        s.bg_swatch_tip,
                        s.fg_bg_swap,
                        s.fg_bg_reset,
                    );
                    if well.clicked_fg {
                        open_picker_target = Some(ColorPickTarget::Foreground);
                    } else if well.clicked_bg {
                        open_picker_target = Some(ColorPickTarget::Background);
                    } else if well.swapped {
                        self.dispatch(AppCommand::SwapColors);
                    } else if well.reset {
                        self.dispatch(AppCommand::ResetColors);
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::QuickMask,
                        Vec2::splat(28.0),
                        state.quick_mask,
                        s.opt_quick_mask,
                    )
                    .clicked()
                    {
                        self.dispatch(AppCommand::ToggleQuickMask);
                    }
                });
            },
        );

        if toggled_cols {
            let mut updated = prefs.clone();
            updated.tool_rail_two_columns = !updated.tool_rail_two_columns;
            self.dispatch(AppCommand::UpdatePreferences {
                preferences: updated,
            });
        }

        if self.lasso_polygonal_mode != next_lasso_poly {
            self.polygonal_lasso_points.clear();
            self.lasso_points.clear();
        }
        self.marquee_ellipse_mode = next_marquee_ellipse;
        self.lasso_polygonal_mode = next_lasso_poly;
        self.shape_tool.kind = next_shape_kind;
        self.select_shape_tool.mode = next_path_mode;

        if let Some(tool) = selected_tool {
            if tool != ToolId::Lasso {
                self.polygonal_lasso_points.clear();
            }
            if tool == ToolId::Crop {
                self.activate_crop_tool(state);
            } else {
                self.dispatch(AppCommand::SelectTool { tool });
            }
        }

        if let Some(target) = open_picker_target {
            self.open_color_picker(target, state);
        }

        match dbl_tool {
            Some(ToolId::Hand) => self.fit_active_doc(&ctx, state),
            Some(ToolId::Zoom) => self.set_active_zoom_pct(&ctx, state, 100.0),
            Some(ToolId::RotateView) => self.set_active_rotation(state, 0.0),
            _ => {}
        }
    }

    fn render_right_sidebar(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        prefs: &PreferencesState,
        s: &Strings,
    ) {
        if state.fg_color != self.last_fg_for_hex {
            self.hex_input = format!(
                "{:02X}{:02X}{:02X}",
                state.fg_color[0], state.fg_color[1], state.fg_color[2]
            );
            self.last_fg_for_hex = state.fg_color;
        }

        let show_titles = prefs.show_panel_titles;
        let mut color_tab = self.color_panel_tab;
        let mut color_collapsed = self.color_panel_collapsed;
        let mut color_view = self.color_panel_view;
        let mut layers_tab = self.layers_group_tab;
        let mut layers_collapsed = self.layers_panel_collapsed;
        let mut bottom_tab = self.bottom_panel_tab;
        let mut bottom_collapsed = self.bottom_panel_collapsed;
        let mut pending_cmds: Vec<AppCommand> = Vec::new();
        let mut clone_bg_to_layer = false;
        let mut duplicate_layer_id: Option<u64> = None;
        let mut merge_down_layer_id: Option<u64> = None;
        let mut clear_layer_req = false;
        let mut select_layer_alpha_req: Option<(u64, SelectionOp)> = None;
        let mut open_picker_target: Option<ColorPickTarget> = None;
        let cursor_pos = self.cursor_canvas_pos;

        let resized = dock_sidebar_right(
            ui,
            state.right_sidebar_width as f32,
            232.0,
            520.0,
            |ui| {
                // =================================================================
                // Section 1 (Top, Expanded): Color | Swatches  (Patchy clone)
                // =================================================================
                let color_tabs = [
                    PanelTabSpec {
                        id: "color",
                        label: s.panel_color,
                        icon: PainterIcon::Palette,
                    },
                    PanelTabSpec {
                        id: "swatches",
                        label: s.panel_swatches,
                        icon: PainterIcon::Grid,
                    },
                ];
                let cur_color_tab = color_tab;
                let cur_color_view = color_view;
                let mut add_fg_swatch = false;
                dock_panel_with_header_action(
                    ui,
                    "panel_color_group",
                    &color_tabs,
                    &mut color_tab,
                    &mut color_collapsed,
                    show_titles,
                    |ui| {
                        if cur_color_tab == 0 {
                            let gear_resp = sharp_icon_button(
                                ui,
                                PainterIcon::Settings,
                                Vec2::splat(22.0),
                                false,
                                s.panel_color,
                            );
                            egui::Popup::menu(&gear_resp)
                                .frame(sharp_popup_frame(ui.ctx()))
                                .show(|ui| {
                                    ui.set_width(164.0);
                                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                                    for (mode, lbl) in [
                                        (ColorPanelView::HueCube, s.color_view_cube),
                                        (ColorPanelView::RgbSliders, s.color_view_rgb),
                                        (ColorPanelView::HsbSliders, s.color_view_hsb),
                                        (ColorPanelView::CmykSliders, s.color_view_cmyk),
                                    ] {
                                        if sharp_menu_selectable_item(ui, lbl, color_view == mode) {
                                            color_view = mode;
                                            ui.close();
                                        }
                                    }
                                });
                        } else if sharp_icon_button(
                            ui,
                            PainterIcon::Plus,
                            Vec2::splat(22.0),
                            false,
                            s.swatch_add_fg,
                        )
                        .clicked()
                        {
                            add_fg_swatch = true;
                        }
                    },
                    |ui, tab_idx| match tab_idx {
                        0 => {
                            // Patchy ColorDockPanel: Left 42×44 Color Well + Right compact picker/sliders
                            ui.horizontal_top(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                ui.push_id("color_panel_well", |ui| {
                                    let well = fg_bg_swatch_pair(
                                        ui,
                                        "color_panel_well",
                                        state.fg_color,
                                        state.bg_color,
                                        false,
                                        s.fg_swatch_tip,
                                        s.bg_swatch_tip,
                                        s.fg_bg_swap,
                                        s.fg_bg_reset,
                                    );
                                    if well.clicked_fg {
                                        open_picker_target = Some(ColorPickTarget::Foreground);
                                    } else if well.clicked_bg {
                                        open_picker_target = Some(ColorPickTarget::Background);
                                    } else if well.swapped {
                                        pending_cmds.push(AppCommand::SwapColors);
                                    } else if well.reset {
                                        pending_cmds.push(AppCommand::ResetColors);
                                    }
                                });

                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 3.0;
                                    match cur_color_view {
                                        ColorPanelView::HueCube => {
                                            if let Some(pick) =
                                                color_cube_picker(ui, state.fg_color, 86.0)
                                            {
                                                match pick.target {
                                                    ColorPickTarget::Foreground => pending_cmds
                                                        .push(AppCommand::SetForegroundColor {
                                                            rgb: pick.rgb,
                                                        }),
                                                    ColorPickTarget::Background => pending_cmds
                                                        .push(AppCommand::SetBackgroundColor {
                                                            rgb: pick.rgb,
                                                        }),
                                                }
                                            }
                                        }
                                        ColorPanelView::RgbSliders => {
                                            let mut r = state.fg_color[0] as f32;
                                            let mut g = state.fg_color[1] as f32;
                                            let mut b = state.fg_color[2] as f32;
                                            let mut ch = false;
                                            ch |= color_channel_slider(
                                                ui,
                                                "R",
                                                &mut r,
                                                255.0,
                                                "",
                                                Color32::from_rgb(0, g as u8, b as u8),
                                                Color32::from_rgb(255, g as u8, b as u8),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "G",
                                                &mut g,
                                                255.0,
                                                "",
                                                Color32::from_rgb(r as u8, 0, b as u8),
                                                Color32::from_rgb(r as u8, 255, b as u8),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "B",
                                                &mut b,
                                                255.0,
                                                "",
                                                Color32::from_rgb(r as u8, g as u8, 0),
                                                Color32::from_rgb(r as u8, g as u8, 255),
                                            );
                                            if ch {
                                                pending_cmds.push(AppCommand::SetForegroundColor {
                                                    rgb: [r as u8, g as u8, b as u8],
                                                });
                                            }
                                        }
                                        ColorPanelView::HsbSliders => {
                                            let (h, sat, val) = rgb_to_hsv(state.fg_color);
                                            let mut h_deg = (h * 360.0).round();
                                            let mut s_pct = (sat * 100.0).round();
                                            let mut b_pct = (val * 100.0).round();
                                            let pure = hsv_to_rgb(h, 1.0, 1.0);
                                            let gray = hsv_to_rgb(h, 0.0, val);
                                            let full_s = hsv_to_rgb(h, 1.0, val);
                                            let full_v = hsv_to_rgb(h, sat, 1.0);
                                            let mut ch = false;
                                            ch |= color_channel_slider(
                                                ui,
                                                "H",
                                                &mut h_deg,
                                                359.0,
                                                "°",
                                                Color32::from_rgb(255, 48, 48),
                                                Color32::from_rgb(pure[0], pure[1], pure[2]),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "S",
                                                &mut s_pct,
                                                100.0,
                                                "%",
                                                Color32::from_rgb(gray[0], gray[1], gray[2]),
                                                Color32::from_rgb(full_s[0], full_s[1], full_s[2]),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "B",
                                                &mut b_pct,
                                                100.0,
                                                "%",
                                                Color32::BLACK,
                                                Color32::from_rgb(full_v[0], full_v[1], full_v[2]),
                                            );
                                            if ch {
                                                let rgb = hsv_to_rgb(
                                                    (h_deg / 360.0).clamp(0.0, 1.0),
                                                    (s_pct / 100.0).clamp(0.0, 1.0),
                                                    (b_pct / 100.0).clamp(0.0, 1.0),
                                                );
                                                pending_cmds
                                                    .push(AppCommand::SetForegroundColor { rgb });
                                            }
                                        }
                                        ColorPanelView::CmykSliders => {
                                            let [mut c, mut m, mut y, mut k] =
                                                rgb_to_cmyk(state.fg_color);
                                            let mut ch = false;
                                            ch |= color_channel_slider(
                                                ui,
                                                "C",
                                                &mut c,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::from_rgb(0, 180, 230),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "M",
                                                &mut m,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::from_rgb(230, 0, 140),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "Y",
                                                &mut y,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::from_rgb(245, 220, 0),
                                            );
                                            ch |= color_channel_slider(
                                                ui,
                                                "K",
                                                &mut k,
                                                100.0,
                                                "%",
                                                Color32::WHITE,
                                                Color32::BLACK,
                                            );
                                            if ch {
                                                let rgb = cmyk_to_rgb(c, m, y, k);
                                                pending_cmds
                                                    .push(AppCommand::SetForegroundColor { rgb });
                                            }
                                        }
                                    }
                                });
                            });

                            // Compact Hex + RGB readout bar
                            ui.add_space(4.0);
                            let row_w = ui.available_width();
                            let hex_w = 62.0;
                            let rgb_w = ((row_w - 14.0 - hex_w - 16.0) / 3.0).clamp(36.0, 58.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                ui.label("#");
                                let resp = sharp_text_input(
                                    ui,
                                    &mut self.hex_input,
                                    "RRGGBB",
                                    Vec2::new(hex_w, 22.0),
                                );
                                if resp.changed()
                                    && let Some(parsed) = parse_hex_rgb(&self.hex_input)
                                {
                                    pending_cmds
                                        .push(AppCommand::SetForegroundColor { rgb: parsed });
                                }
                                let mut r = state.fg_color[0] as f32;
                                let mut g = state.fg_color[1] as f32;
                                let mut b = state.fg_color[2] as f32;
                                let mut ch = false;
                                ch |= sharp_scrubber(ui, "R", &mut r, 0.0..=255.0, "", rgb_w);
                                ch |= sharp_scrubber(ui, "G", &mut g, 0.0..=255.0, "", rgb_w);
                                ch |= sharp_scrubber(ui, "B", &mut b, 0.0..=255.0, "", rgb_w);
                                if ch {
                                    pending_cmds.push(AppCommand::SetForegroundColor {
                                        rgb: [r as u8, g as u8, b as u8],
                                    });
                                }
                            });
                        }
                        _ => {
                            // Swatches: LMB sets FG, RMB or Alt+LMB sets BG
                            let p = sharp_palette(ui.ctx());
                            let cell = 20.0;
                            let gap = 2.0;
                            let cols = ((ui.available_width() + gap) / (cell + gap))
                                .floor()
                                .max(6.0) as usize;
                            let alt_down = ui.ctx().input(|i| i.modifiers.alt);
                            egui::Grid::new("swatch_grid")
                                .spacing(Vec2::splat(gap))
                                .show(ui, |ui| {
                                    for (i, &rgb) in self.custom_swatches.iter().enumerate() {
                                        let (rect, resp) = ui
                                            .allocate_exact_size(Vec2::splat(cell), Sense::click());
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::ZERO,
                                            Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                                        );
                                        let is_fg = rgb == state.fg_color;
                                        let is_bg = rgb == state.bg_color;
                                        let stroke_col = if is_fg || resp.hovered() {
                                            p.accent
                                        } else if is_bg {
                                            p.text_primary
                                        } else {
                                            p.border_strong
                                        };
                                        ui.painter().rect_stroke(
                                            rect,
                                            CornerRadius::ZERO,
                                            Stroke::new(if is_fg { 1.5 } else { 1.0 }, stroke_col),
                                            StrokeKind::Inside,
                                        );
                                        if resp.secondary_clicked() || (resp.clicked() && alt_down)
                                        {
                                            pending_cmds
                                                .push(AppCommand::SetBackgroundColor { rgb });
                                        } else if resp.clicked() {
                                            pending_cmds
                                                .push(AppCommand::SetForegroundColor { rgb });
                                        }
                                        if (i + 1) % cols == 0 {
                                            ui.end_row();
                                        }
                                    }
                                });
                        }
                    },
                );
                if add_fg_swatch && !self.custom_swatches.contains(&state.fg_color) {
                    self.custom_swatches.push(state.fg_color);
                }

                // =================================================================
                // Section 2 (Middle, Flex-Fill): Layers | Channels | Paths
                // =================================================================
                let bottom_h_id = egui::Id::unique("painter_sidebar_bottom_h");
                let prev_bottom_h = ui.ctx().data(|d| d.get_temp::<f32>(bottom_h_id));
                let reserve_below = if bottom_collapsed {
                    25.0
                } else {
                    prev_bottom_h.unwrap_or(116.0).max(25.0)
                };

                let layer_tabs = [
                    PanelTabSpec {
                        id: "layers",
                        label: s.panel_layers,
                        icon: PainterIcon::Layers,
                    },
                    PanelTabSpec {
                        id: "channels",
                        label: s.panel_channels,
                        icon: PainterIcon::Sliders,
                    },
                    PanelTabSpec {
                        id: "paths",
                        label: s.panel_paths,
                        icon: PainterIcon::PenTool,
                    },
                ];
                dock_panel_flex(
                    ui,
                    "panel_layers_group",
                    &layer_tabs,
                    &mut layers_tab,
                    &mut layers_collapsed,
                    show_titles,
                    reserve_below,
                    120.0,
                    |ui, tab_idx| match tab_idx {
                        0 => {
                            let p = sharp_palette(ui.ctx());
                            let toolbar_h = 30.0;
                            sharp_text_input(
                                ui,
                                &mut self.layer_filter,
                                s.layer_filter_hint,
                                Vec2::new(ui.available_width(), 22.0),
                            );
                            ui.add_space(4.0);

                            if let Some(doc) = state.active_document() {
                                if let Some(active_layer) =
                                    doc.layers.iter().find(|l| l.id == doc.active_layer_id)
                                    && !self.render_selected_shape_controls(
                                        ui,
                                        state.active_tool,
                                        doc,
                                        active_layer,
                                        s,
                                    )
                                {
                                    let mut blend = active_layer.blend_mode;
                                    let mut opacity = active_layer.opacity_pct as f32;
                                    let mut fill = active_layer.fill_pct as f32;
                                    let lid = active_layer.id;
                                    let row_w = ui.available_width();
                                    let blend_w = (row_w * 0.36).clamp(72.0, 108.0);
                                    let rem_w = (row_w - blend_w - 8.0).max(80.0);
                                    let op_w = (rem_w * 0.54).floor();
                                    let fill_w = (rem_w - op_w - 4.0).floor().max(36.0);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        let modes = BlendMode::ALL.map(|mode| (mode, mode.label()));
                                        if sharp_dropdown_tipped(
                                            ui,
                                            "layer_blend_mode",
                                            &mut blend,
                                            &modes,
                                            blend_w,
                                            s.layer_blend_mode,
                                        ) {
                                            pending_cmds.push(AppCommand::SetLayerBlendMode {
                                                id: lid,
                                                blend_mode: blend,
                                            });
                                        }
                                        if sharp_value_toggle_button(
                                            ui,
                                            if op_w >= 82.0 { s.layer_opacity } else { "Op" },
                                            opacity,
                                            0.0..=100.0,
                                            "%",
                                            self.layer_slider_drawer == LayerSliderDrawer::Opacity,
                                            op_w,
                                        ) {
                                            self.layer_slider_drawer = if self.layer_slider_drawer
                                                == LayerSliderDrawer::Opacity
                                            {
                                                LayerSliderDrawer::None
                                            } else {
                                                LayerSliderDrawer::Opacity
                                            };
                                        }
                                        if sharp_value_toggle_button(
                                            ui,
                                            if fill_w >= 68.0 { s.layer_fill } else { "Fl" },
                                            fill,
                                            0.0..=100.0,
                                            "%",
                                            self.layer_slider_drawer == LayerSliderDrawer::Fill,
                                            fill_w,
                                        ) {
                                            self.layer_slider_drawer = if self.layer_slider_drawer
                                                == LayerSliderDrawer::Fill
                                            {
                                                LayerSliderDrawer::None
                                            } else {
                                                LayerSliderDrawer::Fill
                                            };
                                        }
                                    });
                                    ui.add_space(4.0);

                                    // Inline slider + numeric input row (no floating popover)
                                    match self.layer_slider_drawer {
                                        LayerSliderDrawer::Opacity => {
                                            let (ch, close) = sharp_inline_slider_row(
                                                ui,
                                                "layer_opacity_inline",
                                                &mut opacity,
                                                0.0..=100.0,
                                                "%",
                                            );
                                            if ch {
                                                pending_cmds.push(AppCommand::SetLayerOpacity {
                                                    id: lid,
                                                    opacity_pct: opacity.round() as u8,
                                                });
                                            }
                                            if close {
                                                self.layer_slider_drawer = LayerSliderDrawer::None;
                                            }
                                            ui.add_space(4.0);
                                        }
                                        LayerSliderDrawer::Fill => {
                                            let (ch, close) = sharp_inline_slider_row(
                                                ui,
                                                "layer_fill_inline",
                                                &mut fill,
                                                0.0..=100.0,
                                                "%",
                                            );
                                            if ch {
                                                pending_cmds.push(AppCommand::SetLayerFill {
                                                    id: lid,
                                                    fill_pct: fill.round() as u8,
                                                });
                                            }
                                            if close {
                                                self.layer_slider_drawer = LayerSliderDrawer::None;
                                            }
                                            ui.add_space(4.0);
                                        }
                                        LayerSliderDrawer::None => {}
                                    }
                                }

                                if let Some(layer) = doc
                                    .layers
                                    .iter()
                                    .find(|layer| layer.id == doc.active_layer_id)
                                    && let Some(effect) = layer.mask_effect.or_else(|| {
                                        painter_protocol::LayerMaskEffect::for_kind(layer.kind)
                                    })
                                {
                                    use painter_protocol::LayerMaskEffect;
                                    use painter_ui_components::chrome::{
                                        MaskEffectControls, layer_mask_controls,
                                    };
                                    let mut values = match effect {
                                        LayerMaskEffect::GaussianBlur { radius } => {
                                            MaskEffectControls::Blur {
                                                radius: f32::from(radius),
                                            }
                                        }
                                        LayerMaskEffect::Transform {
                                            x,
                                            y,
                                            scale_pct,
                                            rotation_deg,
                                        } => MaskEffectControls::Transform {
                                            values: [
                                                x as f32,
                                                y as f32,
                                                f32::from(scale_pct),
                                                f32::from(rotation_deg),
                                            ],
                                            max_offset: [doc.width as f32, doc.height as f32],
                                        },
                                    };
                                    if ui
                                        .add_enabled_ui(!layer.locked, |ui| {
                                            layer_mask_controls(ui, &mut values, s)
                                        })
                                        .inner
                                    {
                                        let effect = match values {
                                            MaskEffectControls::Blur { radius } => {
                                                LayerMaskEffect::GaussianBlur {
                                                    radius: radius.round() as u16,
                                                }
                                            }
                                            MaskEffectControls::Transform {
                                                values: [x, y, scale, rotation],
                                                ..
                                            } => LayerMaskEffect::Transform {
                                                x: x.round() as i32,
                                                y: y.round() as i32,
                                                scale_pct: scale.round() as u16,
                                                rotation_deg: rotation.round() as i16,
                                            },
                                        };
                                        pending_cmds.push(AppCommand::SetLayerMaskEffect {
                                            id: layer.id,
                                            effect,
                                        });
                                    }
                                    ui.add_space(4.0);
                                }

                                let bg_row_h = 30.0;
                                let bottom_fixed_h = bg_row_h + toolbar_h;
                                let list_max_h = (ui.available_height() - bottom_fixed_h).max(36.0);
                                let q = self.layer_filter.trim().to_ascii_lowercase();
                                let visible_tree = compute_visible_layer_tree(&doc.layers);
                                egui::ScrollArea::vertical()
                                    .id_salt("layers_list_scroll")
                                    .max_height(list_max_h)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        for (idx, depth) in visible_tree {
                                            let layer = &doc.layers[idx];
                                            if !q.is_empty()
                                                && !layer.name.to_ascii_lowercase().contains(&q)
                                            {
                                                continue;
                                            }
                                            let is_renaming =
                                                self.renaming_layer_id == Some(layer.id);
                                            let thumb_fill = layer.fill_rgba.map(|[r, g, b, a]| {
                                                Color32::from_rgba_unmultiplied(r, g, b, a)
                                            });
                                            let spec = KritaLayerRowSpec {
                                                id: layer.id,
                                                name: &layer.name,
                                                kind_icon: map_layer_kind_icon(layer.kind),
                                                depth,
                                                can_expand: layer.kind.is_group() || layer.kind == LayerNodeKind::Vector,
                                                vector_child: false,
                                                expanded: layer.expanded,
                                                visible: layer.visible,
                                                locked: layer.locked,
                                                alpha_locked: layer.alpha_locked,
                                                inherit_alpha: layer.inherit_alpha,
                                                selected: layer.id == doc.active_layer_id && self.selected_shape_ids_in_layer(layer.id, state.active_tool).is_empty(),
                                                color_label: layer.color_label.rgb(),
                                                thumb_fill,
                                                alpha_lock_tip: s.layer_alpha_lock_tip,
                                                inherit_alpha_tip: s.layer_inherit_alpha_tip,
                                            };
                                            let (out, row_resp, commit_rename) = krita_layer_row(
                                                ui,
                                                &spec,
                                                if is_renaming {
                                                    Some(&mut self.renaming_layer_buf)
                                                } else {
                                                    None
                                                },
                                            );
                                            if commit_rename {
                                                let new_name = self.renaming_layer_buf.clone();
                                                self.renaming_layer_id = None;
                                                pending_cmds.push(AppCommand::RenameLayer {
                                                    id: layer.id,
                                                    name: new_name,
                                                });
                                            }
                                            if out.double_clicked {
                                                self.renaming_layer_id = Some(layer.id);
                                                self.renaming_layer_buf = layer.name.clone();
                                            }
                                            if out.selected {
                                                let (cmd_down, shift_down, alt_down) =
                                                    ui.input(|i| {
                                                        (
                                                            i.modifiers.command || i.modifiers.ctrl,
                                                            i.modifiers.shift,
                                                            i.modifiers.alt,
                                                        )
                                                    });
                                                if cmd_down {
                                                    let op = if shift_down && alt_down {
                                                        SelectionOp::Intersect
                                                    } else if shift_down {
                                                        SelectionOp::Add
                                                    } else if alt_down {
                                                        SelectionOp::Subtract
                                                    } else {
                                                        SelectionOp::Replace
                                                    };
                                                    select_layer_alpha_req = Some((layer.id, op));
                                                } else {
                                                    self.select_shape_tool.clear();
                                                    self.move_tool.set_targets(vec![MoveTarget::Layer(layer.id)]);
                                                    pending_cmds.push(AppCommand::SelectLayer {
                                                        id: layer.id,
                                                    });
                                                }
                                            }
                                            if out.toggle_expand {
                                                pending_cmds.push(AppCommand::ToggleGroupExpanded {
                                                    id: layer.id,
                                                });
                                            }
                                            if out.toggle_visible {
                                                pending_cmds.push(
                                                    AppCommand::ToggleLayerVisibility {
                                                        id: layer.id,
                                                    },
                                                );
                                            }
                                            if out.toggle_alpha_lock {
                                                pending_cmds.push(
                                                    AppCommand::ToggleLayerAlphaLock {
                                                        id: layer.id,
                                                    },
                                                );
                                            }
                                            if out.toggle_inherit_alpha {
                                                pending_cmds.push(
                                                    AppCommand::ToggleLayerInheritAlpha {
                                                        id: layer.id,
                                                    },
                                                );
                                            }
                                            if out.toggle_lock {
                                                pending_cmds.push(AppCommand::ToggleLayerLock {
                                                    id: layer.id,
                                                });
                                            }

                                            // Krita Right-Click Context Menu on Layer Row
                                            egui::Popup::context_menu(&row_resp)
                                                .frame(sharp_popup_frame(ui.ctx()))
                                                .show(|ui| {
                                                ui.set_width(224.0);
                                                ui.set_max_width(224.0);
                                                ui.spacing_mut().item_spacing = Vec2::ZERO;
                                                ui.add_space(4.0);
                                                if layer.kind == LayerNodeKind::Vector
                                                    && sharp_menu_item(ui, s.export_vector_svg, None)
                                                {
                                                    self.vector_export_target = Some((doc.id, layer.id));
                                                    self.vector_export_dialog.save_file(ui.ctx(), s.export_vector_svg, None,
                                                        Some(format!("{}.svg", painter_protocol::sanitized_document_name(&layer.name))),
                                                        vec![FileFilterSpec::new("SVG (.svg)", &["svg"])]);
                                                    ui.close();
                                                }
                                                if !layer.kind.is_mask() {
                                                    for kind in [LayerNodeKind::FilterMask, LayerNodeKind::TransformMask] {
                                                        let label = match kind {
                                                            LayerNodeKind::FilterMask => s.layer_kind_effect_filter_mask,
                                                            _ => s.layer_kind_effect_transform_mask,
                                                        };
                                                        if sharp_menu_item(ui, label, None) {
                                                            pending_cmds.push(AppCommand::AddLayerOfKind { kind, name: None, parent_id: Some(layer.id) });
                                                            ui.close();
                                                        }
                                                    }
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_duplicate,
                                                    Some("Ctrl+J"),
                                                ) {
                                                    duplicate_layer_id = Some(layer.id);
                                                    ui.close();
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_merge_down,
                                                    Some("Ctrl+E"),
                                                ) {
                                                    merge_down_layer_id = Some(layer.id);
                                                    ui.close();
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_group,
                                                    Some("Ctrl+G"),
                                                ) {
                                                    pending_cmds.push(
                                                        AppCommand::GroupSelectedLayer {
                                                            id: layer.id,
                                                            clipping: false,
                                                        },
                                                    );
                                                    ui.close();
                                                }
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_clipping_group,
                                                    Some("Ctrl+Shift+G"),
                                                ) {
                                                    pending_cmds.push(
                                                        AppCommand::GroupSelectedLayer {
                                                            id: layer.id,
                                                            clipping: true,
                                                        },
                                                    );
                                                    ui.close();
                                                }
                                                sharp_menu_separator(ui);
                                                if sharp_menu_item(
                                                    ui,
                                                    s.layer_ctx_rename,
                                                    Some("F2"),
                                                ) {
                                                    self.renaming_layer_id = Some(layer.id);
                                                    self.renaming_layer_buf = layer.name.clone();
                                                    ui.close();
                                                }
                                                if sharp_menu_item(ui, s.layer_ctx_move_up, None) {
                                                    pending_cmds.push(AppCommand::MoveLayerOrder {
                                                        id: layer.id,
                                                        up: true,
                                                    });
                                                    ui.close();
                                                }
                                                if sharp_menu_item(ui, s.layer_ctx_move_down, None)
                                                {
                                                    pending_cmds.push(AppCommand::MoveLayerOrder {
                                                        id: layer.id,
                                                        up: false,
                                                    });
                                                    ui.close();
                                                }
                                                if layer.kind.is_raster_paintable()
                                                    && sharp_menu_item(
                                                        ui,
                                                        s.layer_ctx_clear,
                                                        Some("Del"),
                                                    )
                                                {
                                                    pending_cmds.push(AppCommand::SelectLayer {
                                                        id: layer.id,
                                                    });
                                                    clear_layer_req = true;
                                                    ui.close();
                                                }
                                                sharp_menu_separator(ui);
                                                // Krita 8-Color Label Palette Strip
                                                egui::Frame::NONE
                                                    .inner_margin(Margin::symmetric(10, 6))
                                                    .show(ui, |ui| {
                                                        ui.label(
                                                            egui::RichText::new(
                                                                s.layer_ctx_color_label,
                                                            )
                                                            .small()
                                                            .color(p.text_muted),
                                                        );
                                                        ui.add_space(4.0);
                                                        ui.horizontal(|ui| {
                                                            ui.spacing_mut().item_spacing.x = 4.0;
                                                            for lbl in LayerColorLabel::ALL {
                                                                let (r, lr) = ui
                                                                    .allocate_exact_size(
                                                                        Vec2::splat(16.0),
                                                                        Sense::click(),
                                                                    );
                                                                let fill = match lbl.rgb() {
                                                                    Some([cr, cg, cb]) => {
                                                                        Color32::from_rgb(
                                                                            cr, cg, cb,
                                                                        )
                                                                    }
                                                                    None => p.bg_app,
                                                                };
                                                                ui.painter().rect_filled(
                                                                    r,
                                                                    CornerRadius::ZERO,
                                                                    fill,
                                                                );
                                                                ui.painter().rect_stroke(
                                                                    r,
                                                                    CornerRadius::ZERO,
                                                                    Stroke::new(
                                                                        if layer.color_label == lbl
                                                                        {
                                                                            1.5
                                                                        } else {
                                                                            1.0
                                                                        },
                                                                        if layer.color_label == lbl
                                                                            || lr.hovered()
                                                                        {
                                                                            p.accent
                                                                        } else {
                                                                            p.border_strong
                                                                        },
                                                                    ),
                                                                    StrokeKind::Inside,
                                                                );
                                                                if lr.clicked() {
                                                                    pending_cmds.push(
                                                                        AppCommand::SetLayerColorLabel {
                                                                            id: layer.id,
                                                                            label: lbl,
                                                                        },
                                                                    );
                                                                    ui.close();
                                                                }
                                                            }
                                                        });
                                                    });
                                                sharp_menu_separator(ui);
                                                if sharp_menu_item(ui, s.delete_layer, None) {
                                                    pending_cmds.push(AppCommand::RemoveLayer {
                                                        id: layer.id,
                                                    });
                                                    ui.close();
                                                }
                                                ui.add_space(4.0);
                                            });
                                            if layer.kind == LayerNodeKind::Vector && layer.expanded {
                                                self.render_vector_layer_children(ui, state, doc, layer, depth, s);
                                            }
                                        }
                                    });

                                // Spring spacer: pins locked Background row + tool footer cleanly at bottom
                                vertical_spring_reserved(ui, bottom_fixed_h, 0.0);

                                // Locked bottom Background row (click to pick Transparent / White / Black / Custom / Convert)
                                let bg_rgba = doc.background_rgba;
                                let bg_tag = if bg_rgba[3] == 0 {
                                    s.new_doc_bg_transparent.to_owned()
                                } else if bg_rgba == [255, 255, 255, 255] {
                                    s.new_doc_bg_white.to_owned()
                                } else if bg_rgba == [0, 0, 0, 255] {
                                    s.new_doc_bg_black.to_owned()
                                } else {
                                    format!(
                                        "#{:02X}{:02X}{:02X}",
                                        bg_rgba[0], bg_rgba[1], bg_rgba[2]
                                    )
                                };
                                let bg_resp =
                                    background_layer_row(ui, s.bg_layer_label, &bg_tag, bg_rgba);
                                if bg_resp.clicked() && bg_rgba[3] > 0 {
                                    self.bg_hex_input = format!(
                                        "{:02X}{:02X}{:02X}",
                                        bg_rgba[0], bg_rgba[1], bg_rgba[2]
                                    );
                                }
                                egui::Popup::menu(&bg_resp)
                                    .id(ui.scope_id().with("bg_layer_popup"))
                                    .frame(sharp_popup_frame(ui.ctx()))
                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                    .show(|ui| {
                                        ui.set_width(224.0);
                                        ui.set_max_width(224.0);
                                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                                        if sharp_menu_selectable_item(
                                            ui,
                                            s.new_doc_bg_transparent,
                                            bg_rgba[3] == 0,
                                        ) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: [0, 0, 0, 0],
                                            });
                                            ui.close();
                                        }
                                        if sharp_menu_selectable_item(
                                            ui,
                                            s.new_doc_bg_white,
                                            bg_rgba == [255, 255, 255, 255],
                                        ) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: [255, 255, 255, 255],
                                            });
                                            ui.close();
                                        }
                                        if sharp_menu_selectable_item(
                                            ui,
                                            s.new_doc_bg_black,
                                            bg_rgba == [0, 0, 0, 255],
                                        ) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: [0, 0, 0, 255],
                                            });
                                            ui.close();
                                        }
                                        let fg_rgba = [
                                            state.fg_color[0],
                                            state.fg_color[1],
                                            state.fg_color[2],
                                            255,
                                        ];
                                        if sharp_menu_item(ui, s.bg_use_fg, None) {
                                            pending_cmds.push(AppCommand::SetDocumentBackground {
                                                rgba: fg_rgba,
                                            });
                                            ui.close();
                                        }
                                        sharp_menu_separator(ui);
                                        egui::Frame::NONE
                                            .inner_margin(Margin::symmetric(10, 6))
                                            .show(ui, |ui| {
                                                ui.spacing_mut().item_spacing = Vec2::new(4.0, 5.0);
                                                ui.label(
                                                    egui::RichText::new(s.bg_custom_color)
                                                        .small()
                                                        .color(p.text_secondary),
                                                );
                                                let cur_rgb = if bg_rgba[3] == 0 {
                                                    [255, 255, 255]
                                                } else {
                                                    [bg_rgba[0], bg_rgba[1], bg_rgba[2]]
                                                };
                                                if let Some(pick) =
                                                    color_cube_picker(ui, cur_rgb, 76.0)
                                                {
                                                    self.bg_hex_input = format!(
                                                        "{:02X}{:02X}{:02X}",
                                                        pick.rgb[0], pick.rgb[1], pick.rgb[2]
                                                    );
                                                    pending_cmds.push(
                                                        AppCommand::SetDocumentBackground {
                                                            rgba: [
                                                                pick.rgb[0],
                                                                pick.rgb[1],
                                                                pick.rgb[2],
                                                                255,
                                                            ],
                                                        },
                                                    );
                                                }
                                                ui.horizontal(|ui| {
                                                    ui.label("#");
                                                    let resp = sharp_text_input(
                                                        ui,
                                                        &mut self.bg_hex_input,
                                                        "RRGGBB",
                                                        Vec2::new(72.0, 22.0),
                                                    );
                                                    if resp.changed()
                                                        && let Some(rgb) =
                                                            parse_hex_rgb(&self.bg_hex_input)
                                                    {
                                                        pending_cmds.push(
                                                            AppCommand::SetDocumentBackground {
                                                                rgba: [rgb[0], rgb[1], rgb[2], 255],
                                                            },
                                                        );
                                                    }
                                                });
                                            });
                                        sharp_menu_separator(ui);
                                        if sharp_menu_item(ui, s.bg_clone_to_layer, None) {
                                            clone_bg_to_layer = true;
                                            ui.close();
                                        }
                                        ui.add_space(4.0);
                                    });

                                let div_y = ui.cursor().top();
                                ui.painter().line_segment(
                                    [
                                        Pos2::new(ui.max_rect().left(), div_y),
                                        Pos2::new(ui.max_rect().right(), div_y),
                                    ],
                                    Stroke::new(1.0, p.border),
                                );
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 2.0;
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Plus,
                                        Vec2::splat(24.0),
                                        false,
                                        s.new_layer,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::AddLayer { name: None });
                                    }
                                    // Krita "+" kind picker dropdown (Paint / Vector / Group / Fill / Clone / Filter / File / Mask)
                                    let kind_btn = sharp_icon_button(
                                        ui,
                                        PainterIcon::ChevronDown,
                                        Vec2::new(16.0, 24.0),
                                        false,
                                        s.new_layer,
                                    );
                                    egui::Popup::menu(&kind_btn)
                                        .frame(sharp_popup_frame(ui.ctx()))
                                        .show(|ui| {
                                            ui.set_width(224.0);
                                            ui.set_max_width(224.0);
                                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                                            for (kind, lbl) in [
                                                (LayerNodeKind::Paint, s.layer_kind_paint),
                                                (LayerNodeKind::Vector, s.layer_kind_vector),
                                                (LayerNodeKind::Group, s.layer_kind_group),
                                                (LayerNodeKind::Fill, s.layer_kind_fill),
                                                (LayerNodeKind::Clone, s.layer_kind_clone),
                                                (LayerNodeKind::Filter, s.layer_kind_filter),
                                                (LayerNodeKind::File, s.layer_kind_file),
                                                (
                                                    LayerNodeKind::TransparencyMask,
                                                    s.layer_kind_trans_mask,
                                                ),
                                                (
                                                    LayerNodeKind::FilterMask,
                                                    s.layer_kind_effect_filter_mask,
                                                ),
                                                (
                                                    LayerNodeKind::TransformMask,
                                                    s.layer_kind_effect_transform_mask,
                                                ),
                                            ] {
                                                if sharp_menu_item(ui, lbl, None) {
                                                    pending_cmds.push(AppCommand::AddLayerOfKind {
                                                        kind,
                                                        name: None,
                                                        parent_id: None,
                                                    });
                                                    ui.close();
                                                }
                                            }
                                            ui.add_space(4.0);
                                        });
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Folder,
                                        Vec2::splat(24.0),
                                        false,
                                        s.layer_kind_group,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::AddLayerOfKind {
                                            kind: LayerNodeKind::Group,
                                            name: None,
                                            parent_id: None,
                                        });
                                    }
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Mask,
                                        Vec2::splat(24.0),
                                        false,
                                        s.layer_kind_trans_mask,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::AddLayerOfKind {
                                            kind: LayerNodeKind::TransparencyMask,
                                            name: None,
                                            parent_id: Some(doc.active_layer_id),
                                        });
                                    }
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Trash,
                                        Vec2::splat(24.0),
                                        false,
                                        s.delete_layer,
                                    )
                                    .clicked()
                                    {
                                        pending_cmds.push(AppCommand::RemoveLayer {
                                            id: doc.active_layer_id,
                                        });
                                    }
                                });
                            }
                        }
                        1 => {
                            let p = sharp_palette(ui.ctx());
                            let toolbar_h = 30.0;
                            let ctrl_down =
                                ui.ctx().input(|i| i.modifiers.command || i.modifiers.ctrl);
                            let shift_down = ui.ctx().input(|i| i.modifiers.shift);
                            let alt_down = ui.ctx().input(|i| i.modifiers.alt);
                            let sel_op_mod = if shift_down && alt_down {
                                SelectionOp::Intersect
                            } else if shift_down {
                                SelectionOp::Add
                            } else if alt_down {
                                SelectionOp::Subtract
                            } else {
                                SelectionOp::Replace
                            };
                            let mut pending_load_sel: Option<(
                                Option<usize>,
                                Option<u64>,
                                SelectionOp,
                            )> = None;
                            let mut pending_save_sel = false;
                            let mut pending_new_alpha = false;
                            let mut pending_new_layer = false;
                            let mut pending_delete_saved = false;

                            let channels: [(&str, Color32, Option<usize>); 5] = [
                                ("RGB  (Ctrl+2)", p.text_secondary, None),
                                ("Red  (Ctrl+3)", Color32::from_rgb(220, 68, 68), Some(0)),
                                ("Green  (Ctrl+4)", Color32::from_rgb(68, 196, 98), Some(1)),
                                ("Blue  (Ctrl+5)", Color32::from_rgb(76, 136, 236), Some(2)),
                                ("Alpha", Color32::from_gray(190), Some(3)),
                            ];
                            let list_max_h = (ui.available_height() - toolbar_h).max(36.0);
                            egui::ScrollArea::vertical()
                                .id_salt("channels_list_scroll")
                                .max_height(list_max_h)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for (row_idx, (name, tint, idx_opt)) in
                                        channels.iter().enumerate()
                                    {
                                        let visible = match (self.channel_solo, idx_opt) {
                                            (Some(solo), Some(i)) => solo == *i,
                                            (Some(_), None) => false,
                                            (None, Some(i)) => self.channel_visible[*i],
                                            (None, None) => {
                                                self.channel_visible[0]
                                                    && self.channel_visible[1]
                                                    && self.channel_visible[2]
                                            }
                                        };
                                        let locked = match idx_opt {
                                            Some(i) => self.channel_locked[*i],
                                            None => {
                                                self.channel_locked[0]
                                                    && self.channel_locked[1]
                                                    && self.channel_locked[2]
                                            }
                                        };
                                        let is_selected = self.active_saved_channel_id.is_none()
                                            && self.active_channel_idx == row_idx;
                                        let out = layer_row_tinted(
                                            ui,
                                            "channel",
                                            row_idx as u64,
                                            name,
                                            Some(*tint),
                                            visible,
                                            locked,
                                            is_selected,
                                        );
                                        if out.selected {
                                            if ctrl_down {
                                                pending_load_sel =
                                                    Some((*idx_opt, None, sel_op_mod));
                                            } else {
                                                self.active_saved_channel_id = None;
                                                self.active_channel_idx = row_idx;
                                                match idx_opt {
                                                    None => {
                                                        self.channel_solo = None;
                                                        self.channel_visible = [true; 4];
                                                    }
                                                    Some(i) => {
                                                        self.channel_solo = Some(*i);
                                                    }
                                                }
                                            }
                                        }
                                        if out.toggle_visible {
                                            self.channel_solo = None;
                                            match idx_opt {
                                                Some(i) => {
                                                    self.channel_visible[*i] =
                                                        !self.channel_visible[*i];
                                                }
                                                None => {
                                                    let next = !visible;
                                                    self.channel_visible[0] = next;
                                                    self.channel_visible[1] = next;
                                                    self.channel_visible[2] = next;
                                                }
                                            }
                                        }
                                        if out.toggle_lock {
                                            match idx_opt {
                                                Some(i) => {
                                                    self.channel_locked[*i] =
                                                        !self.channel_locked[*i];
                                                }
                                                None => {
                                                    let next = !locked;
                                                    self.channel_locked[0] = next;
                                                    self.channel_locked[1] = next;
                                                    self.channel_locked[2] = next;
                                                }
                                            }
                                        }
                                    }

                                    // Saved Alpha Channels for active document
                                    if let Some(doc_id) = state.active_doc_id
                                        && let Some(saved_list) =
                                            self.saved_channels_by_doc.get_mut(&doc_id)
                                        && !saved_list.is_empty()
                                    {
                                        ui.add_space(4.0);
                                        for ch in saved_list.iter_mut() {
                                            let is_sel =
                                                self.active_saved_channel_id == Some(ch.id);
                                            let out = layer_row_tinted(
                                                ui,
                                                "saved_channel",
                                                ch.id,
                                                &ch.name,
                                                Some(Color32::from_rgb(
                                                    ch.overlay_color[0],
                                                    ch.overlay_color[1],
                                                    ch.overlay_color[2],
                                                )),
                                                ch.visible,
                                                false,
                                                is_sel,
                                            );
                                            if out.selected {
                                                if ctrl_down {
                                                    pending_load_sel =
                                                        Some((None, Some(ch.id), sel_op_mod));
                                                } else {
                                                    self.active_saved_channel_id = Some(ch.id);
                                                }
                                            }
                                            if out.toggle_visible {
                                                ch.visible = !ch.visible;
                                            }
                                        }
                                    }
                                });

                            vertical_spring_reserved(ui, toolbar_h, 0.0);
                            let div_y = ui.cursor().top();
                            ui.painter().line_segment(
                                [
                                    Pos2::new(ui.max_rect().left(), div_y),
                                    Pos2::new(ui.max_rect().right(), div_y),
                                ],
                                Stroke::new(1.0, p.border),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::MarqueeRect,
                                    Vec2::splat(24.0),
                                    false,
                                    s.chan_load_selection,
                                )
                                .clicked()
                                {
                                    let ch_opt = match self.active_channel_idx {
                                        1 => Some(0),
                                        2 => Some(1),
                                        3 => Some(2),
                                        4 => Some(3),
                                        _ => None,
                                    };
                                    pending_load_sel = Some((
                                        ch_opt,
                                        self.active_saved_channel_id,
                                        SelectionOp::Replace,
                                    ));
                                }
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Mask,
                                    Vec2::splat(24.0),
                                    false,
                                    s.chan_save_selection,
                                )
                                .clicked()
                                {
                                    pending_save_sel = true;
                                }
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Plus,
                                    Vec2::splat(24.0),
                                    false,
                                    s.chan_new_alpha,
                                )
                                .clicked()
                                {
                                    pending_new_alpha = true;
                                }
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Layers,
                                    Vec2::splat(24.0),
                                    false,
                                    s.chan_new_layer,
                                )
                                .clicked()
                                {
                                    pending_new_layer = true;
                                }
                                ui.add_enabled_ui(self.active_saved_channel_id.is_some(), |ui| {
                                    if sharp_icon_button(
                                        ui,
                                        PainterIcon::Trash,
                                        Vec2::splat(24.0),
                                        false,
                                        s.chan_delete,
                                    )
                                    .clicked()
                                    {
                                        pending_delete_saved = true;
                                    }
                                });
                            });

                            if let Some((ch_opt, sid, op)) = pending_load_sel {
                                self.load_channel_as_selection(state, ch_opt, sid, op);
                            }
                            if pending_save_sel {
                                self.save_selection_as_channel(state);
                            }
                            if pending_new_alpha {
                                self.new_empty_alpha_channel(state);
                            }
                            if pending_new_layer {
                                self.new_layer_from_active_channel(state);
                            }
                            if pending_delete_saved {
                                self.delete_active_saved_channel(state);
                            }
                        }
                        _ => {
                            let p = sharp_palette(ui.ctx());
                            let toolbar_h = 30.0;
                            let list_max_h = (ui.available_height() - toolbar_h).max(36.0);
                            egui::ScrollArea::vertical()
                                .id_salt("paths_list_scroll")
                                .max_height(list_max_h)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for (idx, path) in self.paths_list.iter_mut().enumerate() {
                                        let out = layer_row_tinted(
                                            ui,
                                            "path",
                                            path.id,
                                            &path.name,
                                            None,
                                            path.visible,
                                            path.locked,
                                            idx == self.active_path_idx,
                                        );
                                        if out.selected {
                                            self.active_path_idx = idx;
                                        }
                                        if out.toggle_visible {
                                            path.visible = !path.visible;
                                        }
                                        if out.toggle_lock {
                                            path.locked = !path.locked;
                                        }
                                    }
                                });

                            vertical_spring_reserved(ui, toolbar_h, 0.0);
                            let div_y = ui.cursor().top();
                            ui.painter().line_segment(
                                [
                                    Pos2::new(ui.max_rect().left(), div_y),
                                    Pos2::new(ui.max_rect().right(), div_y),
                                ],
                                Stroke::new(1.0, p.border),
                            );
                            ui.add_space(4.0);
                            ui.horizontal(|ui| {
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Plus,
                                    Vec2::splat(24.0),
                                    false,
                                    s.panel_paths,
                                )
                                .clicked()
                                {
                                    let id = self.next_path_id;
                                    self.next_path_id += 1;
                                    let n = self.paths_list.len() + 1;
                                    self.paths_list.push(PathItem {
                                        id,
                                        name: format!("Path {n}"),
                                        visible: true,
                                        locked: false,
                                    });
                                    self.active_path_idx = self.paths_list.len() - 1;
                                }
                                let can_delete = self.paths_list.len() > 1
                                    && self
                                        .paths_list
                                        .get(self.active_path_idx)
                                        .is_some_and(|p| !p.locked);
                                if sharp_icon_button(
                                    ui,
                                    PainterIcon::Trash,
                                    Vec2::splat(24.0),
                                    false,
                                    s.delete_layer,
                                )
                                .clicked()
                                    && can_delete
                                {
                                    self.paths_list.remove(self.active_path_idx);
                                    self.active_path_idx = self
                                        .active_path_idx
                                        .min(self.paths_list.len().saturating_sub(1));
                                }
                            });
                        }
                    },
                );

                // =================================================================
                // Section 3 (Bottom, Collapsed by default): Properties | Info | History
                // =================================================================
                let bottom_tabs = [
                    PanelTabSpec {
                        id: "props",
                        label: s.panel_properties,
                        icon: PainterIcon::Sliders,
                    },
                    PanelTabSpec {
                        id: "info",
                        label: s.panel_info,
                        icon: PainterIcon::Info,
                    },
                    PanelTabSpec {
                        id: "history",
                        label: s.panel_history,
                        icon: PainterIcon::History,
                    },
                ];
                let measured_bottom_h = dock_panel(
                    ui,
                    "panel_bottom_group",
                    &bottom_tabs,
                    &mut bottom_tab,
                    &mut bottom_collapsed,
                    show_titles,
                    |ui, tab_idx| match tab_idx {
                        0 => {
                            if let Some(doc) = state.active_document() {
                                ui.label(format!("Document: {}", doc.title));
                                ui.label(format!("Size: {} × {} px", doc.width, doc.height));
                                ui.label(format!(
                                    "{} DPI · {} · {}",
                                    doc.dpi,
                                    doc.color_space_tag(),
                                    doc.color_profile.label()
                                ));
                                ui.label(format!(
                                    "RAM: {}{}",
                                    format_bytes_human(doc.estimated_layer_bytes()),
                                    s.new_doc_per_layer
                                ));
                            } else {
                                ui.label(s.home_tab);
                            }
                        }
                        1 => {
                            if let Some(doc) = state.active_document() {
                                ui.label(format!(
                                    "{} × {} px ({} DPI)",
                                    doc.width, doc.height, doc.dpi
                                ));
                            }
                            ui.label(format!(
                                "FG: #{:02X}{:02X}{:02X}   BG: #{:02X}{:02X}{:02X}",
                                state.fg_color[0],
                                state.fg_color[1],
                                state.fg_color[2],
                                state.bg_color[0],
                                state.bg_color[1],
                                state.bg_color[2]
                            ));
                            if let Some(pos) = cursor_pos {
                                ui.label(format!(
                                    "{}: {:.0}, {:.0}",
                                    s.status_cursor, pos.x, pos.y
                                ));
                            }
                        }
                        _ => {
                            for entry in state.history_entries.iter().rev().take(10) {
                                ui.label(entry);
                            }
                        }
                    },
                );
                if prev_bottom_h.is_none_or(|prev| (prev - measured_bottom_h).abs() > 1.0) {
                    ui.ctx()
                        .data_mut(|d| d.insert_temp(bottom_h_id, measured_bottom_h));
                    ui.ctx().request_repaint();
                }
            },
        );

        self.color_panel_tab = color_tab;
        self.color_panel_collapsed = color_collapsed;
        self.color_panel_view = color_view;
        self.layers_group_tab = layers_tab;
        self.layers_panel_collapsed = layers_collapsed;
        self.bottom_panel_tab = bottom_tab;
        self.bottom_panel_collapsed = bottom_collapsed;
        let is_mask_drag = ui.input(|input| input.pointer.primary_down());
        for cmd in pending_cmds {
            if let AppCommand::SetLayerMaskEffect { id, effect } = cmd
                && let Some(doc) = state.active_document()
                && let Some(layer) = doc.layers.iter().find(|layer| layer.id == id)
                && let Some(before) = layer
                    .mask_effect
                    .or_else(|| painter_protocol::LayerMaskEffect::for_kind(layer.kind))
                && before != effect
            {
                if self.dragging_mask_effect == Some(id)
                    && let Some(tx) = self.undo_stack.last_mut().filter(|tx| tx.doc_id == doc.id)
                    && let [
                        UndoDelta::LayerMaskEffect {
                            layer_id, after, ..
                        },
                    ] = tx.deltas.as_mut_slice()
                    && *layer_id == id
                {
                    *after = effect;
                } else {
                    self.push_history(HistoryTransaction {
                        doc_id: doc.id,
                        label: "Edit Layer Mask".into(),
                        deltas: vec![UndoDelta::LayerMaskEffect {
                            layer_id: id,
                            before,
                            after: effect,
                        }],
                    });
                }
                self.dragging_mask_effect = is_mask_drag.then_some(id);
            }
            self.dispatch(cmd);
        }
        if !is_mask_drag {
            self.dragging_mask_effect = None;
        }
        if let Some(lid) = duplicate_layer_id {
            self.duplicate_layer_with_pixels(lid);
        }
        if let Some(lid) = merge_down_layer_id {
            self.merge_layer_down_with_pixels(state, lid);
        }
        if clear_layer_req {
            let latest = self.host.core.latest_snapshot();
            self.clear_active_layer_pixels(&latest, s);
        }
        if let Some((lid, op)) = select_layer_alpha_req {
            self.select_from_layer_alpha(state, lid, op);
        }
        if let Some(target) = open_picker_target {
            self.open_color_picker(target, state);
        }
        if clone_bg_to_layer && let Some(doc) = state.active_document() {
            let bg = doc.background_rgba;
            let (w, h) = (doc.width, doc.height);
            self.dispatch(AppCommand::CloneBackgroundToLayer);
            let next_state = self.host.core.latest_snapshot();
            if let Some(updated_doc) = next_state.active_document() {
                let new_lid = updated_doc.active_layer_id;
                let mut buf = vec![0u8; (w as usize) * (h as usize) * 4];
                if bg[3] > 0 {
                    for px in buf.as_chunks_mut::<4>().0 {
                        *px = bg;
                    }
                }
                self.layer_pixels.insert(new_lid, (w, h, buf));
                self.layer_textures.remove(&new_lid);
            }
        }

        if let Some(new_w) = resized {
            self.dispatch(AppCommand::SetRightSidebarWidth {
                width: new_w.round() as u16,
            });
        }
    }

    fn render_status_bar(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        s: &Strings,
        desktop_label: &str,
        effective_scale: f32,
    ) {
        let ctx = ui.ctx().clone();
        status_bar_strip(ui, |ui| {
            let p = sharp_palette(&ctx);
            if let Some(doc) = state.active_document() {
                let ppp = ctx.pixels_per_point();
                let (view_zoom, view_angle, view_mirrored) = self
                    .views_by_doc
                    .get(&doc.id)
                    .map(|v| (v.view_zoom_pct(ppp), v.angle_deg, v.mirrored_x))
                    .unwrap_or((doc.zoom_pct as f64, 0.0, false));
                let zout = status_zoom_control(ui, view_zoom, s.fit_canvas);
                if let Some(pct) = zout.set_zoom_pct {
                    self.set_active_zoom_pct(&ctx, state, pct);
                }
                if zout.fit_screen {
                    self.fit_active_doc(&ctx, state);
                }
                if self.is_channel_view_filtered() {
                    toolbar_divider(ui);
                    let chip = format!("{}: {}", s.chan_viewing, self.channel_view_summary());
                    if sharp_button(
                        ui,
                        &chip,
                        None,
                        ButtonVariant::Primary,
                        Vec2::new(112.0, 18.0),
                    )
                    .clicked()
                    {
                        self.reset_channel_view();
                    }
                }
                if view_angle.abs() > 0.05 {
                    toolbar_divider(ui);
                    ui.label(
                        egui::RichText::new(format!("{view_angle:.1}°")).color(p.accent_hover),
                    );
                }
                if view_mirrored {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new("Mirrored").color(p.accent_hover));
                }
                toolbar_divider(ui);
                ui.label(
                    egui::RichText::new(format!(
                        "{} × {} px · {} DPI · {}",
                        doc.width,
                        doc.height,
                        doc.dpi,
                        doc.color_space_tag()
                    ))
                    .color(p.text_secondary),
                );
                if let Some(pos) = self.cursor_canvas_pos {
                    toolbar_divider(ui);
                    ui.label(
                        egui::RichText::new(format!("X: {:.0}  Y: {:.0}", pos.x, pos.y))
                            .color(p.text_secondary),
                    );
                }
                if state.quick_mask {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new(s.quick_mask_active).color(p.danger));
                }
                if !self.show_selection_edges && self.has_active_selection(doc.id) {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new(s.sel_edges_hidden).color(p.accent_hover));
                }
                if let Some(notice) = &self.status_notice {
                    toolbar_divider(ui);
                    ui.label(egui::RichText::new(notice).color(p.accent_hover));
                }
            } else {
                ui.label(
                    egui::RichText::new(self.status_notice.as_deref().unwrap_or(s.status_ready))
                        .color(p.text_secondary),
                );
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let channel = if self.is_dev { "DEV" } else { "PROD" };
                ui.label(
                    egui::RichText::new(format!(
                        "{desktop_label} · {}: {:.0}% · {channel}",
                        s.status_scale,
                        effective_scale * 100.0
                    ))
                    .color(p.text_muted),
                );
            });
        });
    }

    fn render_central_area(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let p = sharp_palette(ui.ctx());
        CentralPanel::default()
            .frame(Frame::NONE.fill(p.bg_canvas).inner_margin(Margin::ZERO))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;

                // 1. Document Tab Bar
                let tab_items: Vec<DocTabItem<'_>> = state
                    .documents
                    .iter()
                    .map(|d| DocTabItem {
                        id: d.id,
                        title: &d.title,
                        zoom_pct: d.zoom_pct,
                        dirty: d.dirty,
                    })
                    .collect();
                let tab_out = document_tab_bar(
                    ui,
                    s.home_tab,
                    &tab_items,
                    state.active_doc_id,
                    s.new_document,
                    s.close_tab,
                );
                if let Some((id, pos)) = tab_out.context_menu_doc {
                    self.tab_context_menu = Some((id, pos));
                }
                if tab_out.select_home {
                    self.tab_context_menu = None;
                    self.dispatch(AppCommand::SelectDocument { id: None });
                } else if let Some(id) = tab_out.close_doc {
                    self.tab_context_menu = None;
                    self.request_close_documents(ui.ctx(), state, vec![id], false);
                } else if let Some(id) = tab_out.select_doc {
                    self.tab_context_menu = None;
                    self.dispatch(AppCommand::SelectDocument { id: Some(id) });
                } else if tab_out.new_doc {
                    self.tab_context_menu = None;
                    self.open_new_document(state);
                }

                // 2. Canvas or Home Screen
                if let Some(doc) = state.active_document() {
                    self.render_document_canvas(ui, state, doc, s);
                } else {
                    self.render_home_screen(ui, state, s);
                }
            });
    }

    fn render_home_screen(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
        let p = sharp_palette(ui.ctx());
        let avail = ui.available_rect_before_wrap();
        ui.allocate_rect(avail, Sense::hover());

        let block_w = (avail.width() - 48.0).clamp(360.0, 620.0);
        let block_h = 300.0;
        let block_rect = Rect::from_center_size(avail.center(), Vec2::new(block_w, block_h));

        ui.scope_builder(egui::UiBuilder::new().max_rect(block_rect), |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(48.0), Sense::hover());
                    ui.painter()
                        .rect_filled(logo_rect, CornerRadius::ZERO, p.bg_elevated);
                    ui.painter().rect_stroke(
                        logo_rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.0, p.accent),
                        StrokeKind::Inside,
                    );
                    paint_svg_icon(
                        ui.painter(),
                        logo_rect.shrink(10.0),
                        PainterIcon::Brush,
                        p.accent,
                    );
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("Photon Painter")
                                .size(22.0)
                                .color(p.text_primary),
                        );
                        ui.label(egui::RichText::new(s.home_tagline).color(p.text_secondary));
                    });
                });

                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    if sharp_button(
                        ui,
                        s.home_new_doc,
                        Some(PainterIcon::NewFile),
                        ButtonVariant::Primary,
                        Vec2::new(132.0, 32.0),
                    )
                    .clicked()
                    {
                        self.open_new_document(state);
                    }
                    ui.add_space(8.0);
                    if sharp_button(
                        ui,
                        s.home_from_clipboard,
                        Some(PainterIcon::Layers),
                        ButtonVariant::Secondary,
                        Vec2::new(132.0, 32.0),
                    )
                    .clicked()
                    {
                        self.new_document_from_clipboard(ui.ctx(), s);
                    }
                    ui.add_space(8.0);
                    if sharp_button(
                        ui,
                        s.home_open,
                        Some(PainterIcon::OpenFile),
                        ButtonVariant::Secondary,
                        Vec2::new(120.0, 32.0),
                    )
                    .clicked()
                    {
                        self.trigger_open_dialog(ui.ctx());
                    }
                });

                ui.add_space(20.0);
                ui.label(egui::RichText::new(s.home_recent).color(p.text_primary));
                ui.add_space(6.0);
                if self.recent_files.is_empty() {
                    let (box_rect, _) =
                        ui.allocate_exact_size(Vec2::new(block_w, 120.0), Sense::hover());
                    ui.painter()
                        .rect_filled(box_rect, CornerRadius::ZERO, p.bg_surface);
                    ui.painter().rect_stroke(
                        box_rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.0, p.border),
                        StrokeKind::Inside,
                    );
                    let galley = ui.painter().layout_no_wrap(
                        s.home_no_recent.to_owned(),
                        egui::TextStyle::Body.resolve(ui.style()),
                        p.text_muted,
                    );
                    ui.painter().galley(
                        Pos2::new(
                            box_rect.center().x - galley.size().x * 0.5,
                            box_rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        p.text_muted,
                    );
                } else {
                    let recents = self.recent_files.clone();
                    Frame::NONE
                        .fill(p.bg_surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .inner_margin(Margin::same(4))
                        .show(ui, |ui| {
                            ui.set_width(block_w - 8.0);
                            for path in recents.iter().take(6) {
                                let name = path
                                    .file_name()
                                    .unwrap_or(path.as_os_str())
                                    .to_string_lossy();
                                let full = path.to_string_lossy();
                                let (r_rect, r_resp) = ui.allocate_exact_size(
                                    Vec2::new(block_w - 16.0, 26.0),
                                    Sense::click(),
                                );
                                if r_resp.hovered() {
                                    ui.painter().rect_filled(
                                        r_rect,
                                        CornerRadius::ZERO,
                                        p.bg_hover,
                                    );
                                }
                                let g1 = ui.painter().layout_no_wrap(
                                    name.into_owned(),
                                    egui::TextStyle::Body.resolve(ui.style()),
                                    p.text_primary,
                                );
                                ui.painter()
                                    .with_clip_rect(r_rect.shrink2(Vec2::new(8.0, 0.0)))
                                    .galley(
                                        Pos2::new(
                                            r_rect.left() + 8.0,
                                            r_rect.center().y - g1.size().y * 0.5,
                                        ),
                                        g1,
                                        p.text_primary,
                                    );
                                if r_resp.on_hover_text(full.as_ref()).clicked() {
                                    self.open_recent_file(path, s);
                                }
                            }
                        });
                }
            });
        });
    }

    fn render_document_canvas(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        doc: &painter_protocol::DocumentTab,
        s: &Strings,
    ) {
        let ctx = ui.ctx().clone();
        let p = sharp_palette(&ctx);
        let ppp = ctx.pixels_per_point();
        let avail = ui.available_rect_before_wrap();
        let ruler_top_h = if state.show_rulers { 20.0 } else { 0.0 };
        let ruler_left_w = if state.show_rulers { 26.0 } else { 0.0 };
        let viewport_rect = Rect::from_min_max(
            Pos2::new(avail.left() + ruler_left_w, avail.top() + ruler_top_h),
            avail.right_bottom(),
        );
        self.last_viewport_rect = viewport_rect;

        let doc_size = Vec2::new(doc.width as f32, doc.height as f32);
        let view = self.views_by_doc.entry(doc.id).or_default();
        let was_init = view.initialized;
        view.sync_viewport_resize(viewport_rect, doc_size, ppp);
        if !was_init {
            let pct = view.view_zoom_pct(ppp);
            self.sync_core_zoom_pct(pct);
        }

        let top_ruler_rect = Rect::from_min_max(
            Pos2::new(avail.left() + ruler_left_w, avail.top()),
            Pos2::new(avail.right(), avail.top() + ruler_top_h),
        );
        let left_ruler_rect = Rect::from_min_max(
            Pos2::new(avail.left(), avail.top() + ruler_top_h),
            Pos2::new(avail.left() + ruler_left_w, avail.bottom()),
        );
        let top_ruler_resp = if state.show_rulers {
            Some(ui.interact(
                top_ruler_rect,
                ui.scope_id().with("top_ruler_guide_drag"),
                Sense::drag(),
            ))
        } else {
            None
        };
        let left_ruler_resp = if state.show_rulers {
            Some(ui.interact(
                left_ruler_rect,
                ui.scope_id().with("left_ruler_guide_drag"),
                Sense::drag(),
            ))
        } else {
            None
        };
        let resp = ui.allocate_rect(viewport_rect, Sense::click_and_drag());

        // Prevent Spacebar panning from activating any previously focused toolbar/rail/tab button
        let wants_kb = self.plugins.workspace_locked() || ctx.egui_wants_keyboard_input();
        if !wants_kb
            && (resp.clicked() || resp.drag_started() || ctx.input(|i| i.key_down(Key::Space)))
            && let Some(fid) = ctx.memory(|m| m.focused())
        {
            ctx.memory_mut(|m| m.surrender_focus(fid));
        }

        // Read modifiers, pinch-to-zoom, and raw wheel events (separating Line vs Point units)
        let (
            space_down,
            middle_down,
            ctrl_down,
            alt_down,
            shift_down,
            pinch_zoom,
            wheel_line_delta,
            wheel_point_delta,
        ) = ctx.input_mut(|i| {
            let mut line_d = Vec2::ZERO;
            let mut point_d = Vec2::ZERO;
            for ev in &i.events {
                if let egui::Event::MouseWheel { unit, delta, .. } = ev {
                    match unit {
                        egui::MouseWheelUnit::Line => line_d += *delta,
                        egui::MouseWheelUnit::Point => point_d += *delta,
                        egui::MouseWheelUnit::Page => line_d += *delta * 4.0,
                    }
                }
            }
            let space_active = i.key_down(Key::Space) && !wants_kb;
            if space_active {
                let _ = i.consume_key(egui::Modifiers::NONE, Key::Space);
            }
            (
                space_active,
                i.pointer.middle_down(),
                i.modifiers.ctrl || i.modifiers.command,
                i.modifiers.alt,
                i.modifiers.shift,
                i.zoom_delta(),
                line_d,
                point_d,
            )
        });

        // 1a. Native Touchpad Pinch-to-Zoom (1:1 at pointer)
        if resp.hovered() && (pinch_zoom - 1.0).abs() > 0.001 {
            let anchor = resp.hover_pos().unwrap_or_else(|| viewport_rect.center());
            let view = self.views_by_doc.entry(doc.id).or_default();
            view.zoom_at_widget_point(anchor, pinch_zoom as f64, ppp, viewport_rect, doc_size);
            let pct = view.view_zoom_pct(ppp);
            self.sync_core_zoom_pct(pct);
        }

        // 1b. Normalized Krita Wheel / Touchpad Swipe navigation (calibrated for Wayland/X11/Windows):
        //     - Plain Wheel/Swipe: Zoom at cursor (Line = 1.06^lines; Point = 1.0012^px, clamped ±20%/frame)
        //     - Shift + Wheel/Swipe: Pan horizontally (Line = 24px/line; Point = 0.75x px)
        //     - Ctrl  + Wheel/Swipe: Pan 2D (Line = 24px/line; Point = 0.75x px)
        let has_line = wheel_line_delta.x.abs() > 0.001 || wheel_line_delta.y.abs() > 0.001;
        let has_point = wheel_point_delta.x.abs() > 0.01 || wheel_point_delta.y.abs() > 0.01;
        if resp.hovered() && (has_line || has_point) {
            let view = self.views_by_doc.entry(doc.id).or_default();
            let pan_px = wheel_line_delta * 24.0 + wheel_point_delta * 0.75;
            if shift_down {
                let d = if pan_px.x.abs() > 0.01 {
                    pan_px.x
                } else {
                    pan_px.y
                };
                view.pan.x += d;
                view.constrain_pan(viewport_rect, doc_size);
            } else if ctrl_down {
                view.pan += pan_px;
                view.constrain_pan(viewport_rect, doc_size);
            } else {
                let mut factor = 1.0_f64;
                if wheel_line_delta.y.abs() > 0.001 {
                    factor *= 1.06_f64.powf(wheel_line_delta.y as f64);
                }
                if wheel_point_delta.y.abs() > 0.01 {
                    factor *= 1.0012_f64.powf(wheel_point_delta.y as f64);
                }
                factor = factor.clamp(1.0 / 1.20, 1.20);
                if (factor - 1.0).abs() > 0.0005 {
                    let anchor = resp.hover_pos().unwrap_or_else(|| viewport_rect.center());
                    view.zoom_at_widget_point(anchor, factor, ppp, viewport_rect, doc_size);
                    let pct = view.view_zoom_pct(ppp);
                    self.sync_core_zoom_pct(pct);
                } else if wheel_point_delta.x.abs() > 0.01 {
                    // Pure horizontal touchpad swipe pans X instead of zooming out
                    view.pan.x += wheel_point_delta.x * 0.75;
                    view.constrain_pan(viewport_rect, doc_size);
                }
            }
        }

        // Krita navigation modes:
        // - Middle-Click or Space+LMB:
        //     + Ctrl  => Smooth Zoom Drag (Krita default!)
        //     + Shift => Free Rotate Canvas (Krita default!)
        //     + plain => Pan Canvas
        let nav_chord = middle_down || space_down;
        let krita_chord_zoom = nav_chord && ctrl_down;
        let krita_chord_rotate = nav_chord && shift_down && !ctrl_down;
        let hand_mode =
            (state.active_tool == ToolId::Hand && !krita_chord_zoom && !krita_chord_rotate)
                || (nav_chord && !ctrl_down && !shift_down);
        let zoom_mode = state.active_tool == ToolId::Zoom && !nav_chord;
        let rotate_mode =
            (state.active_tool == ToolId::RotateView && !nav_chord) || krita_chord_rotate;

        // 2. Cursor icon feedback for Krita navigation modes
        if resp.hovered() {
            if krita_chord_rotate || rotate_mode {
                ctx.set_cursor_icon(egui::CursorIcon::Alias);
            } else if krita_chord_zoom {
                ctx.set_cursor_icon(egui::CursorIcon::ZoomIn);
            } else if hand_mode {
                ctx.set_cursor_icon(if resp.dragged() {
                    egui::CursorIcon::Grabbing
                } else {
                    egui::CursorIcon::Grab
                });
            } else if zoom_mode {
                let out_dir = state.zoom_tool_zooms_out ^ alt_down;
                ctx.set_cursor_icon(if out_dir {
                    egui::CursorIcon::ZoomOut
                } else {
                    egui::CursorIcon::ZoomIn
                });
            }
        }

        // 3a. Krita Ctrl + Middle-Drag / Ctrl + Space + Drag => Smooth Zoom
        if krita_chord_zoom {
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.krita_zoom_anchor = Some(pos);
            }
            if resp.dragged() {
                let anchor = self
                    .krita_zoom_anchor
                    .or_else(|| resp.interact_pointer_pos())
                    .unwrap_or_else(|| viewport_rect.center());
                let delta = resp.drag_delta();
                // Dragging up (-y) or right (+x) zooms in, matching Krita (normalized 1.005/px)
                let amount = (-delta.y + delta.x * 0.5) as f64;
                if amount.abs() > 0.01 {
                    let factor = 1.005_f64.powf(amount);
                    let view = self.views_by_doc.entry(doc.id).or_default();
                    view.zoom_at_widget_point(anchor, factor, ppp, viewport_rect, doc_size);
                    let pct = view.view_zoom_pct(ppp);
                    self.sync_core_zoom_pct(pct);
                }
            }
            if resp.drag_stopped() {
                self.krita_zoom_anchor = None;
            }
        } else {
            self.krita_zoom_anchor = None;
        }

        // 3b. Hand tool / Spacebar / Middle-mouse Pan
        if nav_chord && resp.drag_started() {
            self.nav_drag_active = true;
        }
        if (hand_mode || self.nav_drag_active)
            && resp.dragged()
            && !krita_chord_zoom
            && !krita_chord_rotate
        {
            let view = self.views_by_doc.entry(doc.id).or_default();
            view.pan += resp.drag_delta();
            view.constrain_pan(viewport_rect, doc_size);
        }

        // 4. Zoom Tool: Click (Ladder) / Scrubby Drag / Zoom Marquee
        if zoom_mode && !middle_down {
            let zoom_out = state.zoom_tool_zooms_out ^ alt_down;
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                self.zoom_drag_start = Some(pos);
                self.zoom_drag_current = Some(pos);
                self.zoom_scrub_active = false;
            }
            if resp.dragged()
                && let (Some(start), Some(cur)) =
                    (self.zoom_drag_start, resp.interact_pointer_pos())
            {
                self.zoom_drag_current = Some(cur);
                let travel = (cur.x - start.x).abs() + (cur.y - start.y).abs();
                if state.zoom_scrubby && (self.zoom_scrub_active || travel >= ZOOM_CLICK_SLOP_PX) {
                    self.zoom_scrub_active = true;
                    let dx = resp.drag_delta().x as f64;
                    if dx.abs() > 0.01 {
                        let factor = ZOOM_DRAG_FACTOR_PER_PX.powf(dx);
                        let view = self.views_by_doc.entry(doc.id).or_default();
                        view.zoom_at_widget_point(start, factor, ppp, viewport_rect, doc_size);
                        let pct = view.view_zoom_pct(ppp);
                        self.sync_core_zoom_pct(pct);
                    }
                }
            }
            if resp.drag_stopped() {
                if let (Some(start), Some(end)) =
                    (self.zoom_drag_start.take(), self.zoom_drag_current.take())
                {
                    let travel = (end.x - start.x).abs() + (end.y - start.y).abs();
                    if self.zoom_scrub_active {
                        self.zoom_scrub_active = false;
                    } else if travel < ZOOM_CLICK_SLOP_PX {
                        let view = self.views_by_doc.entry(doc.id).or_default();
                        let cur = view.view_zoom_pct(ppp);
                        let next = next_zoom_ladder_step(cur, !zoom_out);
                        view.zoom_at_widget_point(
                            start,
                            next / cur.max(0.01),
                            ppp,
                            viewport_rect,
                            doc_size,
                        );
                        let pct = view.view_zoom_pct(ppp);
                        self.sync_core_zoom_pct(pct);
                    } else if !zoom_out {
                        let view = self.views_by_doc.entry(doc.id).or_default();
                        let tf = view.transform(doc_size);
                        let a = tf.map_to_document(start);
                        let b = tf.map_to_document(end);
                        let doc_marquee = Rect::from_two_pos(a, b);
                        view.zoom_to_document_rect(doc_marquee, viewport_rect, doc_size, ppp);
                        let pct = view.view_zoom_pct(ppp);
                        self.sync_core_zoom_pct(pct);
                    }
                }
                self.zoom_scrub_active = false;
            } else if resp.clicked()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let view = self.views_by_doc.entry(doc.id).or_default();
                let cur = view.view_zoom_pct(ppp);
                let next = next_zoom_ladder_step(cur, !zoom_out);
                view.zoom_at_widget_point(pos, next / cur.max(0.01), ppp, viewport_rect, doc_size);
                let pct = view.view_zoom_pct(ppp);
                self.sync_core_zoom_pct(pct);
            }
        }

        // 5. Rotate View Tool OR Krita Shift+Middle / Shift+Space Free Rotate
        if rotate_mode {
            let center = viewport_rect.center();
            if resp.drag_started()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let view = self.views_by_doc.entry(doc.id).or_default();
                self.rotate_drag_active = true;
                self.rotate_start_pointer_angle = ((pos.y - center.y) as f64)
                    .atan2((pos.x - center.x) as f64)
                    .to_degrees();
                self.rotate_start_view_angle = view.angle_deg;
            }
            if resp.dragged()
                && self.rotate_drag_active
                && let Some(pos) = resp.interact_pointer_pos()
            {
                let cur_ang = ((pos.y - center.y) as f64)
                    .atan2((pos.x - center.x) as f64)
                    .to_degrees();
                let mut next =
                    self.rotate_start_view_angle + (cur_ang - self.rotate_start_pointer_angle);
                // Snap to 15° when using Rotate Tool + Shift (or Ctrl+Shift during chord)
                if (!krita_chord_rotate && shift_down) || (krita_chord_rotate && alt_down) {
                    next = (next / 15.0).round() * 15.0;
                }
                let view = self.views_by_doc.entry(doc.id).or_default();
                view.set_rotation_about_center(next, viewport_rect, doc_size);
            }
            if resp.drag_stopped() {
                self.rotate_drag_active = false;
            }
        } else {
            self.rotate_drag_active = false;
        }

        let (tf, view_zoom_pct, view_angle_deg) = {
            let view = self.views_by_doc.entry(doc.id).or_default();
            (
                view.transform(doc_size),
                view.view_zoom_pct(ppp),
                view.angle_deg,
            )
        };

        // 5b. Interactive Ruler Drag-to-Create Guides & Existing Guide Move/Delete
        let mut hovered_guide_id: Option<u64> = None;
        if let Some(ref tr) = top_ruler_resp {
            if tr.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            if tr.drag_started()
                && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
            {
                let dpt = tf.map_to_document(pos);
                self.active_guide_drag = Some((None, GuideOrientation::Horizontal, dpt.y));
            }
        }
        if let Some(ref lr) = left_ruler_resp {
            if lr.hovered() {
                ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if lr.drag_started()
                && let Some(pos) = ctx.input(|i| i.pointer.interact_pos())
            {
                let dpt = tf.map_to_document(pos);
                self.active_guide_drag = Some((None, GuideOrientation::Vertical, dpt.x));
            }
        }
        if self.active_guide_drag.is_none()
            && !nav_chord
            && !self.nav_drag_active
            && state.show_extras
            && state.show_guides
            && !state.guides_locked
            && matches!(state.active_tool, ToolId::Move | ToolId::SelectShape)
            && let Some(pointer) = resp.hover_pos().or_else(|| resp.interact_pointer_pos())
            && let Some((gid, orient)) = Self::hit_test_guide(doc, &tf, pointer)
        {
            hovered_guide_id = Some(gid);
            ctx.set_cursor_icon(match orient {
                GuideOrientation::Vertical => egui::CursorIcon::ResizeHorizontal,
                GuideOrientation::Horizontal => egui::CursorIcon::ResizeVertical,
            });
            if resp.drag_started() {
                let dpt = tf.map_to_document(pointer);
                let pos_px = match orient {
                    GuideOrientation::Vertical => dpt.x,
                    GuideOrientation::Horizontal => dpt.y,
                };
                self.active_guide_drag = Some((Some(gid), orient, pos_px));
            }
        }
        if let Some((gid_opt, orient, ref mut pos_px)) = self.active_guide_drag {
            ctx.set_cursor_icon(match orient {
                GuideOrientation::Vertical => egui::CursorIcon::ResizeHorizontal,
                GuideOrientation::Horizontal => egui::CursorIcon::ResizeVertical,
            });
            if let Some(pos) =
                ctx.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()))
            {
                let dpt = tf.map_to_document(pos);
                let mut next = match orient {
                    GuideOrientation::Vertical => dpt.x,
                    GuideOrientation::Horizontal => dpt.y,
                };
                if shift_down {
                    next = (next / 10.0).round() * 10.0;
                } else {
                    next = next.round();
                }
                *pos_px = next;
                if let Some(gid) = gid_opt {
                    hovered_guide_id = Some(gid);
                }
            }
            if !ctx.input(|i| i.pointer.primary_down()) {
                let final_pos = *pos_px;
                let inside_vp = ctx
                    .input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()))
                    .is_some_and(|p| viewport_rect.contains(p));
                self.active_guide_drag = None;
                match (gid_opt, inside_vp) {
                    (None, true) => {
                        self.dispatch(AppCommand::AddGuide {
                            orientation: orient,
                            pos_px: final_pos,
                        });
                    }
                    (Some(gid), true) => {
                        self.dispatch(AppCommand::MoveGuide {
                            id: gid,
                            pos_px: final_pos,
                        });
                    }
                    (Some(gid), false) => {
                        // Dragging a guide back onto the ruler removes it (Photoshop convention)
                        self.dispatch(AppCommand::RemoveGuide { id: gid });
                    }
                    (None, false) => {}
                }
            }
        }

        // 6. Track cursor + Selection Tools + Live BrushStrokeSession (Tier 1 Engine)
        let mut brush_resize_preview: Option<(Pos2, f32, f32)> = None;
        let is_paint_tool = matches!(
            state.active_tool,
            ToolId::Brush | ToolId::Eraser | ToolId::Clone | ToolId::Blur | ToolId::Dodge
        );
        let is_eraser_active = state.eraser_mode || state.active_tool == ToolId::Eraser;
        let active_layer_opt = doc.layers.iter().find(|l| l.id == doc.active_layer_id);
        // Keep object-level vector selection scoped to the active document/layer.
        self.sync_select_shape_scope(doc);
        let has_sel_for_paint = self.has_active_selection(doc.id);
        let paint_resolution = resolve_apply_targets(
            doc,
            default_apply_options(has_sel_for_paint, state.quick_mask),
            OperationKind::PixelPaint,
            has_sel_for_paint,
            state.quick_mask,
        );
        let can_paint_active = paint_resolution.is_ok();
        let paint_block_reason = paint_resolution.err();
        let hover_screen_pt = resp.hover_pos().or_else(|| resp.interact_pointer_pos());
        self.eyedropper_tool.active_sample = None;

        if let Some(pointer) = hover_screen_pt {
            let doc_pt = tf.map_to_document(pointer);
            self.cursor_canvas_pos = Some(doc_pt);

            // Effective SelectionOp (Shift=Add, Alt=Subtract, Shift+Alt=Intersect, else toolbar op)
            let eff_sel_op = if shift_down && alt_down {
                SelectionOp::Intersect
            } else if shift_down {
                SelectionOp::Add
            } else if alt_down {
                SelectionOp::Subtract
            } else {
                state.selection_op
            };

            if !nav_chord && !self.nav_drag_active && self.active_guide_drag.is_none() {
                if self
                    .free_transform
                    .as_ref()
                    .is_some_and(|ft| ft.session.doc_id() == doc.id)
                {
                    let mut preview_dirty = false;
                    let mut do_commit_ft = false;
                    if let Some(ft) = self.free_transform.as_mut() {
                        let (fw, fh) = ft.session.floating_size();
                        let base = PixelRect {
                            x0: 0,
                            y0: 0,
                            x1: fw,
                            y1: fh,
                        };
                        if ft.mode == TransformMode::Warp
                            && let Some(grid) = ft.session.warp_grid
                        {
                            let hover_pt = hit_test_warp_control_point(pointer, &grid, &tf);
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(if ft.drag_warp_point.is_some() {
                                    egui::CursorIcon::Grabbing
                                } else if hover_pt.is_some() {
                                    egui::CursorIcon::Grab
                                } else {
                                    egui::CursorIcon::Move
                                });
                            }
                            if resp.drag_started() {
                                ft.drag_start_doc = doc_pt;
                                ft.drag_start_warp = Some(grid);
                                ft.drag_warp_point = hover_pt;
                            } else if resp.dragged()
                                && let Some(start_grid) = ft.drag_start_warp
                            {
                                let dx = doc_pt.x - ft.drag_start_doc.x;
                                let dy = doc_pt.y - ft.drag_start_doc.y;
                                let mut next_grid = start_grid;
                                if let Some(pt_idx) = ft.drag_warp_point {
                                    next_grid[pt_idx][0] += dx;
                                    next_grid[pt_idx][1] += dy;
                                    ft.warp_preset = WarpPreset::Custom;
                                } else {
                                    for p in &mut next_grid {
                                        p[0] += dx;
                                        p[1] += dy;
                                    }
                                }
                                ft.session.warp_grid = Some(next_grid);
                                preview_dirty = true;
                            }
                        } else {
                            let doc_corners = ft.session.current_corners();
                            let screen_corners =
                                doc_corners.map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)));
                            let hover_mode = if ft.drag_mode != TransformDragMode::None {
                                ft.drag_mode
                            } else {
                                hit_test_transform_handle(pointer, screen_corners)
                            };
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(cursor_for_transform_mode(hover_mode));
                            }
                            if resp.double_clicked()
                                && hit_test_transform_handle(pointer, screen_corners)
                                    == TransformDragMode::Translate
                            {
                                do_commit_ft = true;
                            } else if resp.drag_started() {
                                ft.drag_mode = hit_test_transform_handle(pointer, screen_corners);
                                ft.drag_start_doc = doc_pt;
                                ft.drag_start_transform = ft.session.transform;
                                ft.drag_start_quad = doc_corners;
                                ft.drag_start_angle = (doc_pt.y - ft.session.transform.center_y)
                                    .atan2(doc_pt.x - ft.session.transform.center_x);
                            } else if resp.dragged() && ft.drag_mode != TransformDragMode::None {
                                if matches!(
                                    ft.mode,
                                    TransformMode::Skew
                                        | TransformMode::Distort
                                        | TransformMode::Perspective
                                ) {
                                    let next_quad = apply_quad_transform_drag(
                                        ft.drag_start_quad,
                                        ft.mode,
                                        ft.drag_mode,
                                        ft.drag_start_doc,
                                        doc_pt,
                                    );
                                    ft.session.custom_quad = Some(next_quad);
                                } else {
                                    ft.session.transform = apply_transform_drag(
                                        base,
                                        ft.drag_start_transform,
                                        ft.drag_mode,
                                        ft.drag_start_doc,
                                        doc_pt,
                                        ft.drag_start_angle,
                                        shift_down,
                                        alt_down,
                                        ft.aspect_lock,
                                    );
                                }
                                preview_dirty = true;
                            }
                        }
                    }
                    if do_commit_ft {
                        self.commit_free_transform();
                    } else if preview_dirty {
                        self.update_free_transform_preview();
                    }
                } else if is_brush_resize_tool(state.active_tool)
                    && shift_down
                    && !ctrl_down
                    && !alt_down
                    && (resp.dragged()
                        || (resp.is_pointer_button_down_on()
                            && ctx.input(|i| i.pointer.primary_pressed())))
                {
                    if self.brush_resize_anchor.is_none() {
                        self.brush_resize_anchor = Some((pointer, state.brush_size as f32));
                    }
                    if resp.dragged()
                        && let Some((anchor, start_size)) = self.brush_resize_anchor
                    {
                        ctx.set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        let zoom = tf.zoom() as f32;
                        let next_size =
                            compute_quick_brush_size(start_size, pointer.x - anchor.x, zoom);
                        let next_u16 = next_size.round().clamp(1.0, 500.0) as u16;
                        if next_u16 != state.brush_size {
                            self.dispatch(AppCommand::SetBrushOptions {
                                size: Some(next_u16),
                                hardness: None,
                                opacity: None,
                                flow: None,
                            });
                        }
                        let snapped_f32 = next_u16 as f32;
                        brush_resize_preview =
                            Some((anchor, snapped_f32 * zoom * 0.5, snapped_f32));
                    }
                } else if state.active_tool == ToolId::Eyedropper
                    || (ctrl_down && is_quick_sampler_host_tool(state.active_tool))
                    || (alt_down && is_alt_quick_sampler_host_tool(state.active_tool))
                {
                    if resp.hovered() || resp.dragged() {
                        ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                    }
                    let (primary_pressed, primary_down) =
                        ctx.input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down()));
                    let sample_now = (resp.is_pointer_button_down_on() && primary_pressed)
                        || resp.clicked()
                        || resp.drag_started()
                        || resp.dragged()
                        || (resp.is_pointer_button_down_on() && primary_down);
                    if sample_now
                        && let Some(rgb) =
                            self.sample_canvas_color(doc, doc_pt, resp.dragged() || primary_down)
                    {
                        self.eyedropper_tool.active_sample = Some((pointer, rgb));
                        let pick_bg = if state.active_tool == ToolId::Eyedropper {
                            alt_down
                        } else {
                            // On Brush/Eraser/Fill/Gradient:
                            //   Alt+Click or Ctrl+Click => Foreground
                            //   Ctrl+Alt+Click or Shift+Alt+Click => Background
                            alt_down && (ctrl_down || shift_down)
                        };
                        if pick_bg {
                            self.dispatch(AppCommand::SetBackgroundColor { rgb });
                        } else {
                            self.dispatch(AppCommand::SetForegroundColor { rgb });
                        }
                    }
                } else {
                    match state.active_tool {
                        ToolId::Crop => {
                            self.crop_tool.ensure_doc(doc.id);
                            let aspect = self.crop_tool.aspect_mode.ratio(doc.width, doc.height);
                            let hover_handle = if self.crop_tool.drag_handle != CropHandle::None {
                                self.crop_tool.drag_handle
                            } else if let Some(r) = self.crop_tool.rect {
                                let sr = Rect::from_two_pos(
                                    tf.map_to_widget(Pos2::new(r.x0 as f32, r.y0 as f32)),
                                    tf.map_to_widget(Pos2::new(r.x1 as f32, r.y1 as f32)),
                                );
                                hit_test_crop_handle(pointer, sr)
                            } else {
                                CropHandle::NewDrag
                            };
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(cursor_for_crop_handle(hover_handle));
                            }
                            if resp.clicked() && !resp.dragged() && self.crop_tool.rect.is_none() {
                                self.crop_tool.rect = Some(PixelRect {
                                    x0: 0,
                                    y0: 0,
                                    x1: doc.width,
                                    y1: doc.height,
                                });
                            } else if resp.drag_started() {
                                self.crop_tool.drag_handle = hover_handle;
                                self.crop_tool.drag_start_doc = doc_pt;
                                self.crop_tool.drag_start_rect = self.crop_tool.rect;
                                if hover_handle == CropHandle::NewDrag {
                                    self.crop_tool.rect = rect_from_new_crop_drag(
                                        doc_pt, doc_pt, doc.width, doc.height, aspect,
                                    );
                                }
                            } else if resp.dragged() {
                                match self.crop_tool.drag_handle {
                                    CropHandle::NewDrag => {
                                        self.crop_tool.rect = rect_from_new_crop_drag(
                                            self.crop_tool.drag_start_doc,
                                            doc_pt,
                                            doc.width,
                                            doc.height,
                                            aspect,
                                        );
                                    }
                                    CropHandle::None => {}
                                    handle => {
                                        if let Some(start_r) = self.crop_tool.drag_start_rect {
                                            let delta = doc_pt - self.crop_tool.drag_start_doc;
                                            self.crop_tool.rect = Some(apply_crop_handle_drag(
                                                start_r, handle, delta, doc.width, doc.height,
                                                aspect,
                                            ));
                                        }
                                    }
                                }
                            }
                        }
                        ToolId::Move => {
                            self.sync_move_tool_scope(doc);

                            // Right-click: open objects/layers-under-pointer selection menu (transparent passes through)
                            if resp.secondary_clicked() {
                                let hits = self.hit_test_move_targets_at(doc, &tf, pointer, doc_pt);
                                if !hits.is_empty() {
                                    self.move_tool.context_menu = Some((pointer, hits));
                                } else {
                                    self.move_tool.context_menu = None;
                                }
                            }

                            // Compute passive Transform Controls bounds & handle under cursor
                            let passive_bounds = if self.move_tool.show_transform_controls
                                && self.free_transform.is_none()
                            {
                                self.move_passive_transform_bounds(doc)
                            } else {
                                None
                            };
                            let passive_handle = passive_bounds
                                .map(|b| {
                                    let corners = passive_transform_screen_corners(&tf, b);
                                    hit_test_passive_transform_handle(pointer, corners)
                                })
                                .unwrap_or(TransformDragMode::None);
                            let passive_is_resize_or_rot = !matches!(
                                passive_handle,
                                TransformDragMode::None | TransformDragMode::Translate
                            );

                            // Update hover outline (hidden while dragging or over active transform box)
                            if resp.hovered()
                                && self.move_tool.multi_drag.is_none()
                                && self.move_tool.marquee_drag.is_none()
                                && self.select_shape_drag.is_none()
                                && !passive_is_resize_or_rot
                            {
                                let click_selects = self.move_tool.auto_select || ctrl_down;
                                let next_hover = if click_selects {
                                    self.topmost_move_target_at(doc, &tf, pointer, doc_pt)
                                        .and_then(|raw| {
                                            let target =
                                                self.resolve_move_target(doc, raw, !ctrl_down);
                                            let already_boxed =
                                                self.move_tool.show_transform_controls
                                                    && self.move_tool.selected_targets.len() == 1
                                                    && self.move_tool.selected_targets[0] == target;
                                            if already_boxed {
                                                None
                                            } else {
                                                self.move_target_bounds(doc, target)
                                                    .map(|b| (target, b))
                                            }
                                        })
                                } else {
                                    None
                                };
                                self.move_tool.hover_outline = next_hover;
                            } else if !resp.hovered() {
                                self.move_tool.hover_outline = None;
                            }

                            // Smart cursor
                            if resp.hovered() || resp.dragged() {
                                if self.move_tool.marquee_drag.is_some() {
                                    ctx.set_cursor_icon(egui::CursorIcon::Crosshair);
                                } else if passive_is_resize_or_rot {
                                    ctx.set_cursor_icon(cursor_for_transform_mode(passive_handle));
                                } else if resp.dragged() {
                                    ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
                                } else {
                                    ctx.set_cursor_icon(egui::CursorIcon::Grab);
                                }
                            }

                            // Double-click a Text Object on a Vector Layer -> open live Text Editor!
                            if resp.double_clicked()
                                && let Ok(lid) = self.check_vector_edit_target(doc)
                                && let Some(items) = self.vector_layers.get(&lid)
                                && let Some(idx) = hit_test_vector_item(&tf, items, pointer, 9.0)
                                && items[idx].is_text()
                            {
                                let item_clone = items[idx].clone();
                                self.move_tool.clear_transient();
                                self.text_tool.begin_edit_item(doc.id, lid, &item_clone);
                                self.rerender_vector_layer(doc, lid, None, None);
                                self.dispatch(AppCommand::SelectTool { tool: ToolId::Text });
                            } else if resp.drag_started() {
                                self.move_tool.context_menu = None;
                                self.move_tool.hover_outline = None;

                                // Priority 1: Passive Transform Controls corner/edge/rotate handle
                                if passive_is_resize_or_rot {
                                    let single_vector = self.move_tool.selected_layer_ids.len()
                                        <= 1
                                        && active_layer_opt
                                            .is_some_and(|l| l.kind == LayerNodeKind::Vector);
                                    if single_vector {
                                        let lid = doc.active_layer_id;
                                        if self.select_shape_tool.selected_ids.is_empty() {
                                            self.select_shape_tool.selected_ids = self
                                                .snapshot_vector_items(lid)
                                                .iter()
                                                .map(|it| it.id)
                                                .collect();
                                        }
                                        self.begin_select_shape_drag(
                                            doc,
                                            &tf,
                                            pointer,
                                            [doc_pt.x, doc_pt.y],
                                            shift_down,
                                            alt_down,
                                            s,
                                        );
                                    } else {
                                        self.begin_free_transform(state, s);
                                        if let Some(ft) = self.free_transform.as_mut() {
                                            ft.drag_mode = passive_handle;
                                            ft.drag_start_doc = doc_pt;
                                            ft.drag_start_transform = ft.session.transform;
                                            ft.drag_start_angle = (doc_pt.y
                                                - ft.session.transform.center_y)
                                                .atan2(doc_pt.x - ft.session.transform.center_x);
                                        }
                                    }
                                } else {
                                    // Priority 2: Click inside an active pixel selection (Floating Selection drag)
                                    let inside_pixel_sel = !alt_down
                                        && doc_pt.x >= 0.0
                                        && doc_pt.y >= 0.0
                                        && self.selections_by_doc.get(&doc.id).is_some_and(|m| {
                                            !m.is_empty()
                                                && m.alpha_at(
                                                    doc_pt.x.floor() as u32,
                                                    doc_pt.y.floor() as u32,
                                                ) > 0.0
                                        })
                                        && active_layer_opt
                                            .is_some_and(|l| l.kind == LayerNodeKind::Paint);

                                    if inside_pixel_sel {
                                        let lid = doc.active_layer_id;
                                        self.begin_multi_target_move_drag(
                                            doc,
                                            &[MoveTarget::Layer(lid)],
                                            doc_pt,
                                            true,
                                        );
                                    } else {
                                        // Priority 3: Auto-Select (Object/Layer/Group) / Ctrl-Select / Marquee Select
                                        let click_selects = self.move_tool.auto_select || ctrl_down;
                                        let hit_target = if click_selects {
                                            self.topmost_move_target_at(doc, &tf, pointer, doc_pt)
                                                .map(|raw| {
                                                    self.resolve_move_target(
                                                        doc,
                                                        raw,
                                                        !ctrl_down && !shift_down,
                                                    )
                                                })
                                        } else {
                                            None
                                        };

                                        if click_selects && hit_target.is_none() {
                                            // Drag on transparent/empty space -> Rubber-band Marquee cross-layer object selection!
                                            self.move_tool.marquee_drag =
                                                Some((doc.id, doc_pt, doc_pt, shift_down));
                                        } else {
                                            // Determine which MoveTarget(s) will move
                                            let mut drag_targets =
                                                self.move_tool.selected_targets.clone();
                                            if let Some(target) = hit_target {
                                                if matches!(target, MoveTarget::VectorObject { .. })
                                                {
                                                    self.reveal_vector_layer(
                                                        doc,
                                                        target.layer_id(),
                                                    );
                                                }
                                                if shift_down {
                                                    if !drag_targets.contains(&target) {
                                                        drag_targets.push(target);
                                                        self.move_tool
                                                            .set_targets(drag_targets.clone());
                                                        self.dispatch(AppCommand::SelectLayer {
                                                            id: target.layer_id(),
                                                        });
                                                    }
                                                } else if drag_targets.contains(&target) {
                                                    if drag_targets.len() > 1 {
                                                        self.move_tool.pending_collapse_target =
                                                            Some(target);
                                                    }
                                                } else {
                                                    drag_targets = vec![target];
                                                    self.move_tool
                                                        .set_targets(drag_targets.clone());
                                                    self.dispatch(AppCommand::SelectLayer {
                                                        id: target.layer_id(),
                                                    });
                                                }
                                            } else if drag_targets.is_empty() {
                                                drag_targets
                                                    .push(MoveTarget::Layer(doc.active_layer_id));
                                                self.move_tool.set_targets(drag_targets.clone());
                                            }

                                            // Priority 4: Alt + Drag duplicates target layer(s)/object(s) first!
                                            if alt_down
                                                && drag_targets
                                                    .iter()
                                                    .all(|t| matches!(t, MoveTarget::Layer(_)))
                                            {
                                                let root_ids: Vec<u64> = drag_targets
                                                    .iter()
                                                    .map(|t| t.layer_id())
                                                    .collect();
                                                let (work_doc, effective_roots) = self
                                                    .duplicate_layers_for_alt_drag(doc, &root_ids);
                                                let dup_targets: Vec<MoveTarget> = effective_roots
                                                    .into_iter()
                                                    .map(MoveTarget::Layer)
                                                    .collect();
                                                self.begin_multi_target_move_drag(
                                                    &work_doc,
                                                    &dup_targets,
                                                    doc_pt,
                                                    false,
                                                );
                                            } else {
                                                self.begin_multi_target_move_drag(
                                                    doc,
                                                    &drag_targets,
                                                    doc_pt,
                                                    false,
                                                );
                                                if self.move_tool.multi_drag.is_none() {
                                                    self.status_notice = Some(
                                                        "Layer position is locked.".to_owned(),
                                                    );
                                                }
                                            }
                                        }
                                    }
                                }
                            } else if resp.dragged() {
                                if let Some((_, _, cur, _)) = self.move_tool.marquee_drag.as_mut() {
                                    *cur = doc_pt;
                                } else if self.select_shape_drag.is_some() {
                                    self.update_select_shape_drag(
                                        state,
                                        doc,
                                        tf.zoom() as f32,
                                        [doc_pt.x, doc_pt.y],
                                        shift_down,
                                    );
                                } else if self.move_tool.multi_drag.is_some() {
                                    self.update_multi_layer_move_drag(
                                        state,
                                        doc,
                                        tf.zoom() as f32,
                                        doc_pt,
                                        shift_down,
                                    );
                                }
                            } else if resp.clicked() {
                                self.move_tool.context_menu = None;
                                let click_selects = self.move_tool.auto_select || ctrl_down;
                                if click_selects {
                                    let hit_target = self
                                        .topmost_move_target_at(doc, &tf, pointer, doc_pt)
                                        .map(|raw| {
                                            self.resolve_move_target(
                                                doc,
                                                raw,
                                                !ctrl_down && !shift_down,
                                            )
                                        });
                                    if let Some(target) = hit_target {
                                        if shift_down {
                                            if let Some(pos) = self
                                                .move_tool
                                                .selected_targets
                                                .iter()
                                                .position(|&t| t == target)
                                            {
                                                if self.move_tool.selected_targets.len() > 1 {
                                                    self.move_tool.selected_targets.remove(pos);
                                                    self.move_tool.sync_layer_ids_from_targets();
                                                }
                                            } else {
                                                self.move_tool.selected_targets.push(target);
                                                self.move_tool.sync_layer_ids_from_targets();
                                                self.dispatch(AppCommand::SelectLayer {
                                                    id: target.layer_id(),
                                                });
                                            }
                                        } else {
                                            self.move_tool.set_targets(vec![target]);
                                            self.dispatch(AppCommand::SelectLayer {
                                                id: target.layer_id(),
                                            });
                                        }
                                    } else if !shift_down {
                                        // Empty click: collapse multi-selection back to active layer
                                        self.move_tool.set_single_layer(doc.active_layer_id);
                                    }
                                }
                            }
                        }
                        ToolId::MarqueeRect => {
                            let inside_sel = eff_sel_op == SelectionOp::Replace
                                && self.selections_by_doc.get(&doc.id).is_some_and(|m| {
                                    !m.is_empty()
                                        && doc_pt.x >= 0.0
                                        && doc_pt.y >= 0.0
                                        && (doc_pt.x as u32) < doc.width
                                        && (doc_pt.y as u32) < doc.height
                                        && m.alpha_at(doc_pt.x as u32, doc_pt.y as u32) > 0.0
                                });
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(
                                    if self.selection_move_drag.is_some() || inside_sel {
                                        egui::CursorIcon::Move
                                    } else {
                                        egui::CursorIcon::Crosshair
                                    },
                                );
                            }
                            if resp.drag_started() {
                                if inside_sel && let Some(sel) = self.selections_by_doc.get(&doc.id)
                                {
                                    self.selection_move_drag =
                                        Some((doc.id, doc_pt, sel.raw_mask().to_vec()));
                                } else {
                                    self.marquee_drag_op = eff_sel_op;
                                    self.marquee_drag = Some((doc_pt, doc_pt, doc_pt));
                                }
                            } else if resp.dragged() {
                                if let Some((did, start, before_mask)) =
                                    self.selection_move_drag.as_ref()
                                    && *did == doc.id
                                {
                                    let mut dx = (doc_pt.x - start.x).round() as i32;
                                    let mut dy = (doc_pt.y - start.y).round() as i32;
                                    if shift_down {
                                        if dx.abs() >= dy.abs() {
                                            dy = 0;
                                        } else {
                                            dx = 0;
                                        }
                                    }
                                    if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                                        sel.raw_mask_mut().copy_from_slice(before_mask);
                                        sel.rebuild_cache();
                                        sel.translate(dx, dy);
                                        self.invalidate_quick_mask_texture(doc.id);
                                    }
                                } else if let Some((start, _, _)) = self.marquee_drag {
                                    let (a, b) =
                                        compute_marquee_rect(start, doc_pt, shift_down, alt_down);
                                    self.marquee_drag = Some((start, a, b));
                                }
                            }
                        }
                        ToolId::Lasso => {
                            let inside_sel = !self.lasso_polygonal_mode
                                && eff_sel_op == SelectionOp::Replace
                                && self.selections_by_doc.get(&doc.id).is_some_and(|m| {
                                    !m.is_empty()
                                        && doc_pt.x >= 0.0
                                        && doc_pt.y >= 0.0
                                        && (doc_pt.x as u32) < doc.width
                                        && (doc_pt.y as u32) < doc.height
                                        && m.alpha_at(doc_pt.x as u32, doc_pt.y as u32) > 0.0
                                });
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(
                                    if self.selection_move_drag.is_some() || inside_sel {
                                        egui::CursorIcon::Move
                                    } else {
                                        egui::CursorIcon::Crosshair
                                    },
                                );
                            }
                            if self.lasso_polygonal_mode {
                                if resp.double_clicked() {
                                    if self.polygonal_lasso_points.len() >= 3 {
                                        self.commit_polygonal_lasso(state);
                                    }
                                } else if resp.clicked() {
                                    let close_to_first = self.polygonal_lasso_points.len() >= 3
                                        && {
                                            let first = self.polygonal_lasso_points[0];
                                            let first_screen =
                                                tf.map_to_widget(Pos2::new(first.0, first.1));
                                            pointer.distance(first_screen) <= 8.0
                                        };
                                    if close_to_first {
                                        self.commit_polygonal_lasso(state);
                                    } else {
                                        if self.polygonal_lasso_points.is_empty() {
                                            self.polygonal_lasso_op = eff_sel_op;
                                        }
                                        self.polygonal_lasso_points.push((doc_pt.x, doc_pt.y));
                                    }
                                }
                            } else if resp.drag_started() {
                                if inside_sel && let Some(sel) = self.selections_by_doc.get(&doc.id)
                                {
                                    self.selection_move_drag =
                                        Some((doc.id, doc_pt, sel.raw_mask().to_vec()));
                                } else {
                                    self.lasso_drag_op = eff_sel_op;
                                    self.lasso_points.clear();
                                    self.lasso_points.push(doc_pt);
                                }
                            } else if resp.dragged() {
                                if let Some((did, start, before_mask)) =
                                    self.selection_move_drag.as_ref()
                                    && *did == doc.id
                                {
                                    let mut dx = (doc_pt.x - start.x).round() as i32;
                                    let mut dy = (doc_pt.y - start.y).round() as i32;
                                    if shift_down {
                                        if dx.abs() >= dy.abs() {
                                            dy = 0;
                                        } else {
                                            dx = 0;
                                        }
                                    }
                                    if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                                        sel.raw_mask_mut().copy_from_slice(before_mask);
                                        sel.rebuild_cache();
                                        sel.translate(dx, dy);
                                        self.invalidate_quick_mask_texture(doc.id);
                                    }
                                } else if self
                                    .lasso_points
                                    .last()
                                    .is_none_or(|p| p.distance(doc_pt) >= 2.0)
                                {
                                    self.lasso_points.push(doc_pt);
                                }
                            }
                        }
                        ToolId::MagicWand => {
                            let inside_sel = eff_sel_op == SelectionOp::Replace
                                && self.selections_by_doc.get(&doc.id).is_some_and(|m| {
                                    !m.is_empty()
                                        && doc_pt.x >= 0.0
                                        && doc_pt.y >= 0.0
                                        && (doc_pt.x as u32) < doc.width
                                        && (doc_pt.y as u32) < doc.height
                                        && m.alpha_at(doc_pt.x as u32, doc_pt.y as u32) > 0.0
                                });
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(
                                    if self.selection_move_drag.is_some() || inside_sel {
                                        egui::CursorIcon::Move
                                    } else {
                                        egui::CursorIcon::Crosshair
                                    },
                                );
                            }
                            if resp.drag_started()
                                && inside_sel
                                && let Some(sel) = self.selections_by_doc.get(&doc.id)
                            {
                                self.selection_move_drag =
                                    Some((doc.id, doc_pt, sel.raw_mask().to_vec()));
                            } else if resp.dragged()
                                && let Some((did, start, before_mask)) =
                                    self.selection_move_drag.as_ref()
                                && *did == doc.id
                            {
                                let mut dx = (doc_pt.x - start.x).round() as i32;
                                let mut dy = (doc_pt.y - start.y).round() as i32;
                                if shift_down {
                                    if dx.abs() >= dy.abs() {
                                        dy = 0;
                                    } else {
                                        dx = 0;
                                    }
                                }
                                if let Some(sel) = self.selections_by_doc.get_mut(&doc.id) {
                                    sel.raw_mask_mut().copy_from_slice(before_mask);
                                    sel.rebuild_cache();
                                    sel.translate(dx, dy);
                                    self.invalidate_quick_mask_texture(doc.id);
                                }
                            } else if resp.clicked() {
                                let sx = doc_pt.x.floor() as i32;
                                let sy = doc_pt.y.floor() as i32;
                                if sx >= 0
                                    && sy >= 0
                                    && (sx as u32) < doc.width
                                    && (sy as u32) < doc.height
                                {
                                    let sample_buf = if self.wand_sample_all_layers {
                                        let owned_layers = self.build_doc_layer_buffers(doc);
                                        let exports: Vec<OraLayerExport<'_>> = owned_layers
                                            .iter()
                                            .map(|(name, vis, op, bm, buf, vjson)| OraLayerExport {
                                                name,
                                                visible: *vis,
                                                opacity_pct: *op,
                                                blend_mode: *bm,
                                                rgba8: buf,
                                                vector_json: vjson.as_deref(),
                                            })
                                            .collect();
                                        composite_flat_rgba8(
                                            doc.width,
                                            doc.height,
                                            doc.background_rgba,
                                            &exports,
                                        )
                                    } else {
                                        let byte_len =
                                            (doc.width as usize) * (doc.height as usize) * 4;
                                        self.layer_pixels
                                            .get(&doc.active_layer_id)
                                            .filter(|(w, h, _)| *w == doc.width && *h == doc.height)
                                            .map(|(_, _, p)| p.clone())
                                            .unwrap_or_else(|| vec![0u8; byte_len])
                                    };
                                    let before = self
                                        .selections_by_doc
                                        .get(&doc.id)
                                        .map(|m| m.raw_mask().to_vec());
                                    let sel =
                                        self.selections_by_doc.entry(doc.id).or_insert_with(|| {
                                            SelectionMask::new_empty(doc.width, doc.height)
                                        });
                                    sel.apply_magic_wand_ex(
                                        &sample_buf,
                                        sx as u32,
                                        sy as u32,
                                        state.wand_tolerance,
                                        self.wand_contiguous,
                                        self.selection_anti_alias,
                                        eff_sel_op,
                                    );
                                    let after = Some(sel.raw_mask().to_vec());
                                    self.invalidate_quick_mask_texture(doc.id);
                                    self.push_selection_undo(
                                        doc.id,
                                        "Magic Wand",
                                        doc.width,
                                        doc.height,
                                        before,
                                        after,
                                    );
                                }
                            }
                        }
                        ToolId::Brush | ToolId::Eraser => {
                            if resp.hovered() && !can_paint_active {
                                ctx.set_cursor_icon(egui::CursorIcon::NotAllowed);
                            }
                            if shift_down
                                && !ctrl_down
                                && resp.clicked()
                                && can_paint_active
                                && let Some((prev_doc_id, prev_pt)) = self.last_brush_end_pt
                                && prev_doc_id == doc.id
                            {
                                // Patchy/Krita Shift+Click: join previous stroke end with straight line
                                let lid = doc.active_layer_id;
                                let alpha_locked = active_layer_opt.is_some_and(|l| l.alpha_locked);
                                let params = BrushStrokeParams {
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
                                    smoothing_mode: BrushSmoothingMode::Off,
                                    smoothing_amount: 0.0,
                                    blend_mode: BlendMode::Normal,
                                    alpha_locked,
                                    eraser_mode: is_eraser_active,
                                    style: self.brush_style.clone(),
                                    custom_tip: self.active_brush_custom_tip.clone(),
                                    art_ribbon: self.active_art_ribbon.clone(),
                                };
                                let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                                let buf = &mut self
                                    .layer_pixels
                                    .entry(lid)
                                    .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                                    .2;
                                let sel_ref = self.selections_by_doc.get(&doc.id);
                                let undo_opt = if self.brush_style.art_ribbon.enabled
                                    && self.active_art_ribbon.is_some()
                                {
                                    let u = stroke_polyline_with_brush(
                                        doc.id,
                                        lid,
                                        doc.width,
                                        doc.height,
                                        buf,
                                        sel_ref,
                                        params,
                                        &[(prev_pt.x, prev_pt.y), (doc_pt.x, doc_pt.y)],
                                    );
                                    if let Some(ref undo) = u {
                                        self.update_layer_texture_partial(lid, undo.rect);
                                    }
                                    u
                                } else {
                                    let (mut sess, d0) = BrushStrokeSession::begin(
                                        doc.id, lid, doc.width, doc.height, buf, sel_ref, params,
                                        prev_pt.x, prev_pt.y,
                                    );
                                    let d1 = sess.stamp_line(
                                        buf,
                                        sel_ref,
                                        (prev_pt.x, prev_pt.y),
                                        (doc_pt.x, doc_pt.y),
                                    );
                                    let u = sess.finish(buf);
                                    if let Some(dirty) = PixelRect::union_opt(d0, d1) {
                                        self.update_layer_texture_partial(lid, dirty);
                                    }
                                    u
                                };
                                if let Some(undo) = undo_opt {
                                    self.push_pixel_undo(
                                        if is_eraser_active {
                                            "Eraser Stroke"
                                        } else {
                                            "Brush Stroke"
                                        },
                                        undo,
                                    );
                                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                }
                                self.last_brush_end_pt = Some((doc.id, doc_pt));
                            } else if !shift_down {
                                self.brush_resize_anchor = None;
                                let (primary_pressed, primary_down) = ctx.input(|i| {
                                    (i.pointer.primary_pressed(), i.pointer.primary_down())
                                });
                                let brush_press_start = resp.is_pointer_button_down_on()
                                    && primary_pressed
                                    && self.active_brush_session.is_none()
                                    && self.active_mask_stroke.is_none()
                                    && self.active_ribbon_stroke.is_none();
                                let use_art_ribbon = !state.quick_mask
                                    && self.brush_style.art_ribbon.enabled
                                    && self.active_art_ribbon.is_some();
                                if brush_press_start {
                                    if can_paint_active {
                                        if use_art_ribbon {
                                            self.active_ribbon_stroke =
                                                Some((doc.id, doc.active_layer_id, vec![doc_pt]));
                                        } else {
                                            let alpha_locked =
                                                active_layer_opt.is_some_and(|l| l.alpha_locked);
                                            let params = self.build_active_brush_params(
                                                state,
                                                alpha_locked,
                                                is_eraser_active,
                                            );
                                            if state.quick_mask {
                                                let sel = self
                                                    .selections_by_doc
                                                    .entry(doc.id)
                                                    .or_insert_with(|| {
                                                        SelectionMask::new_empty(
                                                            doc.width, doc.height,
                                                        )
                                                    });
                                                let (sess, dirty) = BrushMaskStrokeSession::begin(
                                                    doc.id, sel, params, doc_pt.x, doc_pt.y,
                                                );
                                                self.active_mask_stroke = Some(sess);
                                                if let Some(d) = dirty {
                                                    self.update_quick_mask_texture_partial(
                                                        doc.id, d,
                                                    );
                                                }
                                            } else {
                                                let lid = doc.active_layer_id;
                                                let byte_len = (doc.width as usize)
                                                    * (doc.height as usize)
                                                    * 4;
                                                let buf = &mut self
                                                    .layer_pixels
                                                    .entry(lid)
                                                    .or_insert_with(|| {
                                                        (doc.width, doc.height, vec![0u8; byte_len])
                                                    })
                                                    .2;
                                                let sel_ref = self.selections_by_doc.get(&doc.id);
                                                let (sess, dirty) = BrushStrokeSession::begin(
                                                    doc.id, lid, doc.width, doc.height, buf,
                                                    sel_ref, params, doc_pt.x, doc_pt.y,
                                                );
                                                self.active_brush_session = Some(sess);
                                                if let Some(d) = dirty {
                                                    self.update_layer_texture_partial(lid, d);
                                                }
                                            }
                                        }
                                    } else if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else if primary_down || resp.dragged() {
                                    if let Some((did, _lid, pts)) =
                                        self.active_ribbon_stroke.as_mut()
                                        && *did == doc.id
                                    {
                                        if pts.last().is_none_or(|p| p.distance(doc_pt) >= 2.0) {
                                            pts.push(doc_pt);
                                        }
                                    } else if let Some(sess) = self.active_mask_stroke.as_mut()
                                        && sess.doc_id() == doc.id
                                    {
                                        let dirty = if let Some(sel) =
                                            self.selections_by_doc.get_mut(&doc.id)
                                        {
                                            sess.move_to(sel, doc_pt.x, doc_pt.y)
                                        } else {
                                            None
                                        };
                                        if let Some(d) = dirty {
                                            self.update_quick_mask_texture_partial(doc.id, d);
                                        }
                                    } else if let Some(sess) = self.active_brush_session.as_mut()
                                        && sess.doc_id() == doc.id
                                    {
                                        let lid = sess.layer_id();
                                        let sel_ref = self.selections_by_doc.get(&doc.id);
                                        let dirty = if let Some((_, _, buf)) =
                                            self.layer_pixels.get_mut(&lid)
                                        {
                                            sess.move_to(buf, sel_ref, doc_pt.x, doc_pt.y)
                                        } else {
                                            None
                                        };
                                        if let Some(d) = dirty {
                                            self.update_layer_texture_partial(lid, d);
                                        }
                                    }
                                }
                            }
                        }
                        ToolId::Fill => {
                            let fill_res = resolve_apply_targets(
                                doc,
                                default_apply_options(has_sel_for_paint, false),
                                OperationKind::PixelPaint,
                                has_sel_for_paint,
                                false,
                            );
                            if resp.hovered() {
                                ctx.set_cursor_icon(if fill_res.is_err() {
                                    egui::CursorIcon::NotAllowed
                                } else {
                                    egui::CursorIcon::Crosshair
                                });
                            }
                            if resp.clicked() {
                                match fill_res {
                                    Err(reason) => {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                    Ok(_) => {
                                        let sx = doc_pt.x.floor() as i32;
                                        let sy = doc_pt.y.floor() as i32;
                                        if sx >= 0
                                            && sy >= 0
                                            && (sx as u32) < doc.width
                                            && (sy as u32) < doc.height
                                        {
                                            let lid = doc.active_layer_id;
                                            let alpha_locked =
                                                active_layer_opt.is_some_and(|l| l.alpha_locked);
                                            let color = if self.fill_tool.use_bg_color {
                                                state.bg_color
                                            } else {
                                                state.fg_color
                                            };
                                            let sample_buf = if self.fill_tool.sample_all_layers {
                                                self.composite_doc_buffer(doc)
                                            } else {
                                                self.snapshot_layer_pixels(doc, lid)
                                            };
                                            let byte_len =
                                                (doc.width as usize) * (doc.height as usize) * 4;
                                            let dst_buf = &mut self
                                                .layer_pixels
                                                .entry(lid)
                                                .or_insert_with(|| {
                                                    (doc.width, doc.height, vec![0u8; byte_len])
                                                })
                                                .2;
                                            let sel_ref = self.selections_by_doc.get(&doc.id);
                                            let params = FillParams {
                                                color,
                                                opacity: 1.0,
                                                tolerance: self.fill_tool.tolerance,
                                                contiguous: self.fill_tool.contiguous,
                                                grow_px: self.fill_tool.grow_px,
                                                blend_mode: BlendMode::Normal,
                                                alpha_locked,
                                            };
                                            if let Some(undo) = flood_fill_rgba(
                                                doc.id,
                                                lid,
                                                &sample_buf,
                                                dst_buf,
                                                doc.width,
                                                doc.height,
                                                sx as u32,
                                                sy as u32,
                                                sel_ref,
                                                params,
                                            ) {
                                                let dirty = undo.rect;
                                                self.update_layer_texture_partial(lid, dirty);
                                                self.push_pixel_undo("Flood Fill", undo);
                                                self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        ToolId::Gradient => {
                            let can_grad = state.quick_mask || can_paint_active;
                            let lid = doc.active_layer_id;
                            let hit_handle = self.gradient_tool.live_draft.as_ref().and_then(|d| {
                                if d.doc_id != doc.id
                                    || d.layer_id != lid
                                    || d.quick_mask != state.quick_mask
                                {
                                    return None;
                                }
                                let ptr_w = tf.map_to_widget(doc_pt);
                                let a_w = tf.map_to_widget(Pos2::new(d.start[0], d.start[1]));
                                let b_w = tf.map_to_widget(Pos2::new(d.end[0], d.end[1]));
                                if ptr_w.distance(a_w) <= 10.0 {
                                    Some(GradientHandleDrag::Start)
                                } else if ptr_w.distance(b_w) <= 10.0 {
                                    Some(GradientHandleDrag::End)
                                } else {
                                    None
                                }
                            });
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(if !can_grad {
                                    egui::CursorIcon::NotAllowed
                                } else if self.gradient_tool.drag_handle != GradientHandleDrag::None
                                {
                                    egui::CursorIcon::Grabbing
                                } else if hit_handle.is_some() {
                                    egui::CursorIcon::Grab
                                } else {
                                    egui::CursorIcon::Crosshair
                                });
                            }
                            if resp.drag_started() {
                                if !can_grad {
                                    if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else if let Some(h) = hit_handle {
                                    self.gradient_tool.drag_handle = h;
                                } else {
                                    let pt = [doc_pt.x, doc_pt.y];
                                    let reuse_existing =
                                        self.gradient_tool.live_draft.as_ref().is_some_and(|d| {
                                            d.doc_id == doc.id
                                                && d.layer_id == lid
                                                && d.quick_mask == state.quick_mask
                                        });
                                    if reuse_existing {
                                        if let Some(d) = self.gradient_tool.live_draft.as_mut() {
                                            d.start = pt;
                                            d.end = pt;
                                        }
                                        self.gradient_tool.drag_handle = GradientHandleDrag::End;
                                        self.update_gradient_live_preview(state);
                                    } else {
                                        if self.gradient_tool.live_draft.is_some() {
                                            self.cancel_gradient_live_draft();
                                        }
                                        let (before_buf, before_sel_present) = if state.quick_mask {
                                            if let Some(sel) = self.selections_by_doc.get(&doc.id) {
                                                (sel.raw_mask().to_vec(), true)
                                            } else {
                                                (
                                                    vec![
                                                        0u8;
                                                        (doc.width as usize)
                                                            * (doc.height as usize)
                                                    ],
                                                    false,
                                                )
                                            }
                                        } else {
                                            let byte_len =
                                                (doc.width as usize) * (doc.height as usize) * 4;
                                            let buf = self
                                                .layer_pixels
                                                .entry(lid)
                                                .or_insert_with(|| {
                                                    (doc.width, doc.height, vec![0u8; byte_len])
                                                })
                                                .2
                                                .clone();
                                            (buf, false)
                                        };
                                        self.gradient_tool.live_draft = Some(GradientLiveDraft {
                                            doc_id: doc.id,
                                            layer_id: lid,
                                            quick_mask: state.quick_mask,
                                            start: pt,
                                            end: pt,
                                            before_buf,
                                            before_sel_present,
                                        });
                                        self.gradient_tool.drag_handle = GradientHandleDrag::End;
                                    }
                                }
                            } else if resp.dragged()
                                && self.gradient_tool.drag_handle != GradientHandleDrag::None
                            {
                                let raw_pt = [doc_pt.x, doc_pt.y];
                                if let Some(d) = self.gradient_tool.live_draft.as_mut() {
                                    match self.gradient_tool.drag_handle {
                                        GradientHandleDrag::Start => {
                                            d.start = if shift_down {
                                                snap_angle_15_deg(d.end, raw_pt)
                                            } else {
                                                raw_pt
                                            };
                                        }
                                        GradientHandleDrag::End => {
                                            d.end = if shift_down {
                                                snap_angle_15_deg(d.start, raw_pt)
                                            } else {
                                                raw_pt
                                            };
                                        }
                                        GradientHandleDrag::None => {}
                                    }
                                }
                                self.update_gradient_live_preview(state);
                            }
                        }
                        ToolId::Shape => {
                            let shape_res = self.check_shape_or_pen_target(doc);
                            if resp.hovered() || resp.dragged() {
                                ctx.set_cursor_icon(if shape_res.is_ok() {
                                    egui::CursorIcon::Crosshair
                                } else {
                                    egui::CursorIcon::NotAllowed
                                });
                            }
                            if resp.drag_started() {
                                match shape_res {
                                    Err(reason) => {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                    Ok(_) => {
                                        let snapped = self.snap_doc_point(
                                            state,
                                            doc,
                                            tf.zoom() as f32,
                                            doc_pt,
                                            &[],
                                        );
                                        let pt = [snapped.x, snapped.y];
                                        self.shape_tool.drag_start = Some(pt);
                                        self.shape_tool.drag_end = Some(pt);
                                        self.shape_tool.drag_shift = shift_down;
                                        self.shape_tool.drag_alt = alt_down;
                                    }
                                }
                            } else if resp.dragged() && self.shape_tool.drag_start.is_some() {
                                let snapped =
                                    self.snap_doc_point(state, doc, tf.zoom() as f32, doc_pt, &[]);
                                self.shape_tool.drag_end = Some([snapped.x, snapped.y]);
                                self.shape_tool.drag_shift = shift_down;
                                self.shape_tool.drag_alt = alt_down;
                            }
                        }
                        ToolId::Pen => match self.pen_tool.mode {
                            PenToolMode::DrawCurve => {
                                let pen_res = self.check_shape_or_pen_target(doc);
                                if resp.hovered() || resp.dragged() {
                                    ctx.set_cursor_icon(if pen_res.is_ok() {
                                        egui::CursorIcon::Crosshair
                                    } else {
                                        egui::CursorIcon::NotAllowed
                                    });
                                }
                                if self.pen_tool.draft_doc_id.is_some_and(|did| did != doc.id) {
                                    self.pen_tool.clear_draft();
                                }
                                let close_to_first = self.pen_tool.draft_nodes.len() >= 3
                                    && self.pen_tool.draft_nodes.first().is_some_and(|first| {
                                        let fs =
                                            tf.map_to_widget(Pos2::new(first.pos[0], first.pos[1]));
                                        pointer.distance(fs) <= 10.0
                                    });
                                if resp.drag_started() {
                                    match pen_res {
                                        Err(reason) => {
                                            self.status_notice =
                                                Some(block_reason_message(s, reason).to_owned());
                                        }
                                        Ok(_) => {
                                            if close_to_first {
                                                self.commit_pen_draft(doc, state, true, s);
                                            } else {
                                                self.pen_tool.draft_doc_id = Some(doc.id);
                                                self.pen_tool
                                                    .draft_nodes
                                                    .push(BezierNode::corner([doc_pt.x, doc_pt.y]));
                                                self.pen_tool.dragging_new_node = true;
                                            }
                                        }
                                    }
                                } else if resp.dragged() && self.pen_tool.dragging_new_node {
                                    if let Some(last) = self.pen_tool.draft_nodes.last_mut() {
                                        let pos = last.pos;
                                        let dist = (doc_pt.x - pos[0]).hypot(doc_pt.y - pos[1]);
                                        if dist > 2.0 {
                                            last.handle_out = [doc_pt.x, doc_pt.y];
                                            last.handle_in =
                                                [2.0 * pos[0] - doc_pt.x, 2.0 * pos[1] - doc_pt.y];
                                            last.smooth = true;
                                        }
                                    }
                                } else if resp.clicked() {
                                    match pen_res {
                                        Err(reason) => {
                                            self.status_notice =
                                                Some(block_reason_message(s, reason).to_owned());
                                        }
                                        Ok(_) => {
                                            if close_to_first {
                                                self.commit_pen_draft(doc, state, true, s);
                                            } else {
                                                self.pen_tool.draft_doc_id = Some(doc.id);
                                                self.pen_tool
                                                    .draft_nodes
                                                    .push(BezierNode::corner([doc_pt.x, doc_pt.y]));
                                            }
                                        }
                                    }
                                }
                            }
                            PenToolMode::EditNodes => {
                                let edit_res = self.check_vector_edit_target(doc);
                                if resp.hovered() || resp.dragged() {
                                    ctx.set_cursor_icon(if edit_res.is_err() {
                                        egui::CursorIcon::NotAllowed
                                    } else if self.pen_tool.drag_target != PenNodeDragTarget::None {
                                        egui::CursorIcon::Grabbing
                                    } else {
                                        egui::CursorIcon::Default
                                    });
                                }
                                if let Ok(lid) = edit_res {
                                    let active_item_idx =
                                        self.vector_layers.get(&lid).filter(|v| !v.is_empty()).map(
                                            |v| {
                                                self.pen_tool
                                                    .selected_item_idx
                                                    .filter(|&i| i < v.len())
                                                    .unwrap_or(v.len() - 1)
                                            },
                                        );
                                    if resp.secondary_clicked() {
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                            && let PenNodeDragTarget::Anchor(n_idx) =
                                                hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                )
                                        {
                                            self.pen_tool.selected_item_idx = Some(i_idx);
                                            self.pen_tool.selected_node_idx = Some(n_idx);
                                            self.pen_tool.node_menu = Some((i_idx, n_idx, pointer));
                                        } else {
                                            self.pen_tool.node_menu = None;
                                        }
                                    } else if resp.double_clicked() {
                                        self.pen_tool.node_menu = None;
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                            && let PenNodeDragTarget::Anchor(n_idx) =
                                                hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                )
                                        {
                                            let before = self.snapshot_vector_items(lid);
                                            if let Some(items) = self.vector_layers.get_mut(&lid)
                                                && let Some(item) = items.get_mut(i_idx)
                                            {
                                                toggle_node_smooth(item, n_idx);
                                            }
                                            self.pen_tool.selected_node_idx = Some(n_idx);
                                            self.rerender_vector_layer(
                                                doc,
                                                lid,
                                                Some(before),
                                                Some("Toggle Smooth Node"),
                                            );
                                        }
                                    } else if resp.drag_started() {
                                        self.pen_tool.node_menu = None;
                                        let mut hit = PenNodeDragTarget::None;
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                        {
                                            hit = hit_test_vector_node_or_handle(
                                                &tf, item, pointer, 9.0,
                                            );
                                            if hit != PenNodeDragTarget::None {
                                                self.pen_tool.selected_item_idx = Some(i_idx);
                                            }
                                        }
                                        if hit == PenNodeDragTarget::None
                                            && let Some(items) = self.vector_layers.get(&lid)
                                            && let Some(new_i) =
                                                hit_test_vector_item(&tf, items, pointer, 9.0)
                                        {
                                            self.pen_tool.selected_item_idx = Some(new_i);
                                            if let Some(item) = items.get(new_i) {
                                                hit = hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                );
                                            }
                                        }
                                        if hit != PenNodeDragTarget::None {
                                            self.pen_tool.drag_before_items =
                                                Some(self.snapshot_vector_items(lid));
                                            self.pen_tool.drag_target = hit;
                                            let sel_n = match hit {
                                                PenNodeDragTarget::Anchor(n)
                                                | PenNodeDragTarget::HandleIn(n)
                                                | PenNodeDragTarget::HandleOut(n) => Some(n),
                                                PenNodeDragTarget::None => None,
                                            };
                                            self.pen_tool.selected_node_idx = sel_n;
                                        }
                                    } else if resp.dragged()
                                        && self.pen_tool.drag_target != PenNodeDragTarget::None
                                    {
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(items) = self.vector_layers.get_mut(&lid)
                                            && let Some(item) = items.get_mut(i_idx)
                                        {
                                            move_vector_node_or_handle(
                                                item,
                                                self.pen_tool.drag_target,
                                                [doc_pt.x, doc_pt.y],
                                                alt_down,
                                            );
                                        }
                                        self.rerender_vector_layer(doc, lid, None, None);
                                    } else if resp.clicked() {
                                        self.pen_tool.node_menu = None;
                                        if let Some(i_idx) = active_item_idx
                                            && let Some(item) = self
                                                .vector_layers
                                                .get(&lid)
                                                .and_then(|v| v.get(i_idx))
                                            && let PenNodeDragTarget::Anchor(n_idx) =
                                                hit_test_vector_node_or_handle(
                                                    &tf, item, pointer, 9.0,
                                                )
                                        {
                                            self.pen_tool.selected_item_idx = Some(i_idx);
                                            self.pen_tool.selected_node_idx = Some(n_idx);
                                        } else if let Some(items) = self.vector_layers.get(&lid)
                                            && let Some(new_i) =
                                                hit_test_vector_item(&tf, items, pointer, 9.0)
                                        {
                                            self.pen_tool.selected_item_idx = Some(new_i);
                                            self.pen_tool.selected_node_idx = None;
                                        }
                                    }
                                } else if (resp.clicked() || resp.drag_started())
                                    && let Err(reason) = edit_res
                                {
                                    self.status_notice =
                                        Some(block_reason_message(s, reason).to_owned());
                                }
                            }
                        },
                        ToolId::Clone => {
                            if alt_down && (resp.clicked() || resp.drag_started()) {
                                self.clone_tool.source_pos = Some([doc_pt.x, doc_pt.y]);
                                self.clone_tool.aligned_offset = None;
                                self.clone_tool.live_source_pos = Some([doc_pt.x, doc_pt.y]);
                            } else if resp.drag_started() || resp.clicked() {
                                if !can_paint_active {
                                    if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else if let Some(src_pt) = self.clone_tool.source_pos {
                                    let offset = if self.clone_tool.aligned {
                                        if let Some(off) = self.clone_tool.aligned_offset {
                                            off
                                        } else {
                                            let off = [src_pt[0] - doc_pt.x, src_pt[1] - doc_pt.y];
                                            self.clone_tool.aligned_offset = Some(off);
                                            off
                                        }
                                    } else {
                                        [src_pt[0] - doc_pt.x, src_pt[1] - doc_pt.y]
                                    };
                                    self.clone_tool.live_source_pos =
                                        Some([doc_pt.x + offset[0], doc_pt.y + offset[1]]);
                                    let lid = doc.active_layer_id;
                                    let alpha_locked =
                                        active_layer_opt.is_some_and(|l| l.alpha_locked);
                                    let src_buf = if self.clone_tool.sample_all_layers {
                                        self.composite_doc_buffer(doc)
                                    } else {
                                        self.snapshot_layer_pixels(doc, lid)
                                    };
                                    let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                                    let buf = &mut self
                                        .layer_pixels
                                        .entry(lid)
                                        .or_insert_with(|| {
                                            (doc.width, doc.height, vec![0u8; byte_len])
                                        })
                                        .2;
                                    let sel_ref = self.selections_by_doc.get(&doc.id);
                                    let params = CloneStampParams {
                                        size: state.brush_size as f32,
                                        hardness: state.brush_hardness as f32 / 100.0,
                                        opacity: state.brush_opacity as f32 / 100.0,
                                        alpha_locked,
                                        source_offset: offset,
                                    };
                                    let (sess, dirty) = CloneStampSession::begin(
                                        doc.id, lid, doc.width, doc.height, buf, src_buf, sel_ref,
                                        params, doc_pt.x, doc_pt.y,
                                    );
                                    if let Some(d) = dirty {
                                        self.update_layer_texture_partial(lid, d);
                                    }
                                    if resp.clicked() && !resp.dragged() {
                                        if let Some((_, _, b)) = self.layer_pixels.get(&lid)
                                            && let Some(undo) = sess.finish(b)
                                        {
                                            self.push_pixel_undo(s.tool_clone, undo);
                                            self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                        }
                                    } else {
                                        self.clone_tool.active_session = Some(sess);
                                    }
                                } else {
                                    self.status_notice = Some(s.clone_hint.to_owned());
                                }
                            } else if resp.dragged()
                                && let Some(sess) = self.clone_tool.active_session.as_mut()
                            {
                                let lid = doc.active_layer_id;
                                let sel_ref = self.selections_by_doc.get(&doc.id);
                                if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid)
                                    && let Some(d) = sess.move_to(buf, sel_ref, doc_pt.x, doc_pt.y)
                                {
                                    self.update_layer_texture_partial(lid, d);
                                }
                                if let Some(off) = self.clone_tool.aligned_offset {
                                    self.clone_tool.live_source_pos =
                                        Some([doc_pt.x + off[0], doc_pt.y + off[1]]);
                                }
                            }
                        }
                        ToolId::Blur => {
                            if resp.drag_started() || resp.clicked() {
                                if !can_paint_active {
                                    if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else {
                                    let lid = doc.active_layer_id;
                                    let alpha_locked =
                                        active_layer_opt.is_some_and(|l| l.alpha_locked);
                                    let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                                    let buf = &mut self
                                        .layer_pixels
                                        .entry(lid)
                                        .or_insert_with(|| {
                                            (doc.width, doc.height, vec![0u8; byte_len])
                                        })
                                        .2;
                                    let sel_ref = self.selections_by_doc.get(&doc.id);
                                    let params = BlurBrushParams {
                                        mode: self.blur_tool.mode,
                                        size: state.brush_size as f32,
                                        hardness: state.brush_hardness as f32 / 100.0,
                                        strength: self.blur_tool.strength as f32 / 100.0,
                                        alpha_locked,
                                    };
                                    let (sess, dirty) = BlurBrushSession::begin(
                                        doc.id, lid, doc.width, doc.height, buf, sel_ref, params,
                                        doc_pt.x, doc_pt.y,
                                    );
                                    if let Some(d) = dirty {
                                        self.update_layer_texture_partial(lid, d);
                                    }
                                    if resp.clicked() && !resp.dragged() {
                                        if let Some((_, _, b)) = self.layer_pixels.get(&lid)
                                            && let Some(undo) = sess.finish(b)
                                        {
                                            self.push_pixel_undo(s.tool_blur, undo);
                                            self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                        }
                                    } else {
                                        self.blur_tool.active_session = Some(sess);
                                    }
                                }
                            } else if resp.dragged()
                                && let Some(sess) = self.blur_tool.active_session.as_mut()
                            {
                                let lid = doc.active_layer_id;
                                let sel_ref = self.selections_by_doc.get(&doc.id);
                                if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid)
                                    && let Some(d) = sess.move_to(buf, sel_ref, doc_pt.x, doc_pt.y)
                                {
                                    self.update_layer_texture_partial(lid, d);
                                }
                            }
                        }
                        ToolId::Dodge => {
                            if resp.drag_started() || resp.clicked() {
                                if !can_paint_active {
                                    if let Some(reason) = paint_block_reason {
                                        self.status_notice =
                                            Some(block_reason_message(s, reason).to_owned());
                                    }
                                } else {
                                    let lid = doc.active_layer_id;
                                    let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                                    let buf = &mut self
                                        .layer_pixels
                                        .entry(lid)
                                        .or_insert_with(|| {
                                            (doc.width, doc.height, vec![0u8; byte_len])
                                        })
                                        .2;
                                    let sel_ref = self.selections_by_doc.get(&doc.id);
                                    let params = DodgeBurnParams {
                                        mode: self.dodge_tool.mode,
                                        range: self.dodge_tool.range,
                                        size: state.brush_size as f32,
                                        hardness: state.brush_hardness as f32 / 100.0,
                                        exposure: self.dodge_tool.exposure as f32 / 100.0,
                                    };
                                    let (sess, dirty) = DodgeBurnSession::begin(
                                        doc.id, lid, doc.width, doc.height, buf, sel_ref, params,
                                        doc_pt.x, doc_pt.y,
                                    );
                                    if let Some(d) = dirty {
                                        self.update_layer_texture_partial(lid, d);
                                    }
                                    if resp.clicked() && !resp.dragged() {
                                        if let Some((_, _, b)) = self.layer_pixels.get(&lid)
                                            && let Some(undo) = sess.finish(b)
                                        {
                                            self.push_pixel_undo(s.tool_dodge, undo);
                                            self.dispatch(AppCommand::MarkDirty { id: doc.id });
                                        }
                                    } else {
                                        self.dodge_tool.active_session = Some(sess);
                                    }
                                }
                            } else if resp.dragged()
                                && let Some(sess) = self.dodge_tool.active_session.as_mut()
                            {
                                let lid = doc.active_layer_id;
                                let sel_ref = self.selections_by_doc.get(&doc.id);
                                if let Some((_, _, buf)) = self.layer_pixels.get_mut(&lid)
                                    && let Some(d) = sess.move_to(buf, sel_ref, doc_pt.x, doc_pt.y)
                                {
                                    self.update_layer_texture_partial(lid, d);
                                }
                            }
                        }
                        ToolId::Text => {
                            if resp.hovered() {
                                ctx.set_cursor_icon(egui::CursorIcon::Text);
                            }
                            if resp.drag_started() && self.text_tool.has_draft(doc.id) {
                                if let Some(anchor) = self.text_tool.anchor_doc {
                                    self.text_tool.dragging_anchor = true;
                                    self.text_tool.drag_offset =
                                        [doc_pt.x - anchor[0], doc_pt.y - anchor[1]];
                                }
                            } else if resp.dragged() && self.text_tool.dragging_anchor {
                                self.text_tool.anchor_doc = Some([
                                    doc_pt.x - self.text_tool.drag_offset[0],
                                    doc_pt.y - self.text_tool.drag_offset[1],
                                ]);
                            } else if resp.clicked() {
                                if !self.text_tool.has_draft(doc.id) {
                                    // Clicking an existing Text Object on the active Vector Layer
                                    // opens it for live non-destructive re-editing.
                                    let hit_text =
                                        self.check_vector_edit_target(doc).ok().and_then(|lid| {
                                            let items = self.vector_layers.get(&lid)?;
                                            let idx =
                                                hit_test_vector_item(&tf, items, pointer, 9.0)?;
                                            let item = items.get(idx)?;
                                            item.is_text().then(|| (lid, item.clone()))
                                        });
                                    if let Some((lid, item)) = hit_text {
                                        self.text_tool.begin_edit_item(doc.id, lid, &item);
                                        self.rerender_vector_layer(doc, lid, None, None);
                                    } else {
                                        self.text_tool.begin_draft(doc.id, [doc_pt.x, doc_pt.y]);
                                    }
                                } else {
                                    self.text_tool.anchor_doc = Some([doc_pt.x, doc_pt.y]);
                                }
                            }
                        }
                        ToolId::SelectShape
                            if self.select_shape_tool.mode == PathSelectMode::DirectSelection =>
                        {
                            // Direct Selection (`A` / `Shift+A`): generous hit-test, immediate press-to-grab,
                            // live hover feedback, segment drag, and multi-node & Bézier handle editing.
                            let (primary_pressed, primary_down) = ctx
                                .input(|i| (i.pointer.primary_pressed(), i.pointer.primary_down()));
                            let cross_layer_hit = if primary_pressed
                                && resp.is_pointer_button_down_on()
                                && self.select_shape_tool.direct_drag_mode
                                    == DirectSelectDragMode::None
                            {
                                self.pick_vector_on_canvas(doc, &tf, pointer)
                                    .filter(|(id, _)| *id != doc.active_layer_id)
                            } else {
                                None
                            };
                            if let Some((lid, idx)) = cross_layer_hit {
                                self.activate_canvas_vector_layer(doc, lid);
                                self.select_shape_tool.selected_ids =
                                    vec![self.vector_layers[&lid][idx].id];
                            }
                            if let Some(lid) = cross_layer_hit
                                .map(|(id, _)| id)
                                .or_else(|| self.check_vector_edit_target(doc).ok())
                            {
                                let live_hit = if self.select_shape_tool.direct_drag_mode
                                    == DirectSelectDragMode::None
                                {
                                    self.vector_layers
                                        .get(&lid)
                                        .map(|items| {
                                            hit_test_direct_select(
                                                &tf,
                                                items,
                                                &self.select_shape_tool.selected_nodes,
                                                pointer,
                                            )
                                        })
                                        .unwrap_or(DirectSelectHoverTarget::None)
                                } else {
                                    self.select_shape_tool.direct_hover_target
                                };
                                self.select_shape_tool.direct_hover_target = live_hit;

                                if resp.hovered() || primary_down {
                                    ctx.set_cursor_icon(
                                        if self.select_shape_tool.direct_drag_mode
                                            != DirectSelectDragMode::None
                                        {
                                            if self.select_shape_tool.direct_drag_mode
                                                == DirectSelectDragMode::MarqueeNodes
                                            {
                                                egui::CursorIcon::Crosshair
                                            } else {
                                                egui::CursorIcon::Grabbing
                                            }
                                        } else if live_hit != DirectSelectHoverTarget::None {
                                            egui::CursorIcon::Grab
                                        } else {
                                            egui::CursorIcon::Default
                                        },
                                    );
                                }

                                if resp.double_clicked()
                                    && let DirectSelectHoverTarget::Anchor(iid, nidx) = live_hit
                                {
                                    // Double-click anchor node -> toggle Smooth <-> Corner
                                    self.select_shape_tool.clear_direct_drag();
                                    self.select_shape_tool.selected_nodes = vec![(iid, nidx)];
                                    self.apply_direct_select_inspector_action(
                                        state,
                                        DirectSelectInspectorAction::ToggleSmooth,
                                    );
                                } else if resp.is_pointer_button_down_on()
                                    && primary_pressed
                                    && self.select_shape_tool.direct_drag_mode
                                        == DirectSelectDragMode::None
                                {
                                    // Immediate press-to-grab (zero drag-slop miss!)
                                    let before = self.snapshot_vector_items(lid);
                                    match live_hit {
                                        DirectSelectHoverTarget::HandleIn(iid, nidx) => {
                                            self.select_shape_tool.direct_drag_mode =
                                                DirectSelectDragMode::HandleIn;
                                            self.select_shape_tool.direct_active_handle =
                                                Some((iid, nidx));
                                            self.select_shape_tool.direct_drag_before =
                                                Some(before);
                                            self.select_shape_tool.direct_drag_start_doc =
                                                [doc_pt.x, doc_pt.y];
                                        }
                                        DirectSelectHoverTarget::HandleOut(iid, nidx) => {
                                            self.select_shape_tool.direct_drag_mode =
                                                DirectSelectDragMode::HandleOut;
                                            self.select_shape_tool.direct_active_handle =
                                                Some((iid, nidx));
                                            self.select_shape_tool.direct_drag_before =
                                                Some(before);
                                            self.select_shape_tool.direct_drag_start_doc =
                                                [doc_pt.x, doc_pt.y];
                                        }
                                        DirectSelectHoverTarget::Anchor(iid, nidx) => {
                                            let key = (iid, nidx);
                                            if shift_down {
                                                if let Some(pos) = self
                                                    .select_shape_tool
                                                    .selected_nodes
                                                    .iter()
                                                    .position(|&k| k == key)
                                                {
                                                    self.select_shape_tool
                                                        .selected_nodes
                                                        .remove(pos);
                                                } else {
                                                    self.select_shape_tool.selected_nodes.push(key);
                                                }
                                            } else if !self
                                                .select_shape_tool
                                                .selected_nodes
                                                .contains(&key)
                                            {
                                                self.select_shape_tool.selected_nodes = vec![key];
                                            }
                                            if !self.select_shape_tool.selected_nodes.is_empty() {
                                                self.select_shape_tool.direct_drag_mode =
                                                    DirectSelectDragMode::MoveNodes;
                                                self.select_shape_tool.direct_drag_before =
                                                    Some(before);
                                                self.select_shape_tool.direct_drag_start_doc =
                                                    [doc_pt.x, doc_pt.y];
                                            }
                                        }
                                        DirectSelectHoverTarget::Segment(iid, a_idx, b_idx) => {
                                            let ka = (iid, a_idx);
                                            let kb = (iid, b_idx);
                                            if shift_down {
                                                for k in [ka, kb] {
                                                    if !self
                                                        .select_shape_tool
                                                        .selected_nodes
                                                        .contains(&k)
                                                    {
                                                        self.select_shape_tool
                                                            .selected_nodes
                                                            .push(k);
                                                    }
                                                }
                                            } else {
                                                self.select_shape_tool.selected_nodes =
                                                    vec![ka, kb];
                                            }
                                            self.select_shape_tool.direct_drag_mode =
                                                DirectSelectDragMode::MoveNodes;
                                            self.select_shape_tool.direct_drag_before =
                                                Some(before);
                                            self.select_shape_tool.direct_drag_start_doc =
                                                [doc_pt.x, doc_pt.y];
                                        }
                                        DirectSelectHoverTarget::None => {
                                            self.select_shape_tool.direct_drag_mode =
                                                DirectSelectDragMode::MarqueeNodes;
                                            self.select_shape_tool.direct_drag_start_doc =
                                                [doc_pt.x, doc_pt.y];
                                            self.select_shape_tool.direct_marquee =
                                                Some([doc_pt.x, doc_pt.y, doc_pt.x, doc_pt.y]);
                                            self.select_shape_tool.direct_marquee_additive =
                                                shift_down;
                                        }
                                    }
                                } else if primary_down || resp.dragged() {
                                    match self.select_shape_tool.direct_drag_mode {
                                        DirectSelectDragMode::MarqueeNodes => {
                                            let s0 = self.select_shape_tool.direct_drag_start_doc;
                                            self.select_shape_tool.direct_marquee =
                                                Some([s0[0], s0[1], doc_pt.x, doc_pt.y]);
                                        }
                                        DirectSelectDragMode::MoveNodes => {
                                            if let Some(before) =
                                                self.select_shape_tool.direct_drag_before.clone()
                                            {
                                                let s0 =
                                                    self.select_shape_tool.direct_drag_start_doc;
                                                let snapped = self.snap_doc_point(
                                                    state,
                                                    doc,
                                                    tf.zoom() as f32,
                                                    doc_pt,
                                                    &[lid],
                                                );
                                                let mut dx = snapped.x - s0[0];
                                                let mut dy = snapped.y - s0[1];
                                                if shift_down {
                                                    if dx.abs() >= dy.abs() {
                                                        dy = 0.0;
                                                    } else {
                                                        dx = 0.0;
                                                    }
                                                }
                                                let mut next = before;
                                                for &(iid, nidx) in
                                                    &self.select_shape_tool.selected_nodes
                                                {
                                                    if let Some(it) =
                                                        next.iter_mut().find(|it| it.id == iid)
                                                        && let Some(node) = it.nodes.get_mut(nidx)
                                                    {
                                                        node.pos[0] += dx;
                                                        node.pos[1] += dy;
                                                        node.handle_in[0] += dx;
                                                        node.handle_in[1] += dy;
                                                        node.handle_out[0] += dx;
                                                        node.handle_out[1] += dy;
                                                    }
                                                }
                                                self.vector_layers.insert(lid, next);
                                                self.rerender_vector_layer(doc, lid, None, None);
                                            }
                                        }
                                        DirectSelectDragMode::HandleIn
                                        | DirectSelectDragMode::HandleOut => {
                                            if let Some(before) =
                                                self.select_shape_tool.direct_drag_before.clone()
                                                && let Some((iid, nidx)) =
                                                    self.select_shape_tool.direct_active_handle
                                            {
                                                let target =
                                                    if self.select_shape_tool.direct_drag_mode
                                                        == DirectSelectDragMode::HandleIn
                                                    {
                                                        PenNodeDragTarget::HandleIn(nidx)
                                                    } else {
                                                        PenNodeDragTarget::HandleOut(nidx)
                                                    };
                                                let mut next = before;
                                                if let Some(it) =
                                                    next.iter_mut().find(|it| it.id == iid)
                                                {
                                                    move_vector_node_or_handle(
                                                        it,
                                                        target,
                                                        [doc_pt.x, doc_pt.y],
                                                        alt_down,
                                                    );
                                                }
                                                self.vector_layers.insert(lid, next);
                                                self.rerender_vector_layer(doc, lid, None, None);
                                            }
                                        }
                                        DirectSelectDragMode::None => {}
                                    }
                                } else if resp.clicked()
                                    && live_hit == DirectSelectHoverTarget::None
                                    && !shift_down
                                {
                                    // Clean click on empty canvas (not near any handle/node/segment) clears selection
                                    self.select_shape_tool.selected_nodes.clear();
                                }
                            }
                        }
                        ToolId::SelectShape => {
                            // Object-level selection & transform (Krita "Select Shapes").
                            if resp.hovered() || resp.dragged() {
                                let cursor = self.select_shape_hover_cursor(
                                    doc,
                                    &tf,
                                    pointer,
                                    resp.dragged(),
                                );
                                ctx.set_cursor_icon(cursor);
                            }
                            if resp.drag_started() {
                                self.begin_select_shape_drag(
                                    doc,
                                    &tf,
                                    pointer,
                                    [doc_pt.x, doc_pt.y],
                                    shift_down,
                                    alt_down,
                                    s,
                                );
                            } else if resp.dragged() {
                                if self.select_shape_drag.is_some() {
                                    self.update_select_shape_drag(
                                        state,
                                        doc,
                                        tf.zoom() as f32,
                                        [doc_pt.x, doc_pt.y],
                                        shift_down,
                                    );
                                }
                            } else if resp.double_clicked() {
                                // Double-click a Text Object -> Text Tool live editor;
                                // Double-click a Bézier shape -> Pen EditNodes focused on that shape.
                                if let Some((lid, idx)) =
                                    self.pick_vector_on_canvas(doc, &tf, pointer)
                                {
                                    self.activate_canvas_vector_layer(doc, lid);
                                    let items = &self.vector_layers[&lid];
                                    if items[idx].is_text() {
                                        let item_clone = items[idx].clone();
                                        self.select_shape_tool.drag_mode =
                                            SelectShapeDragMode::None;
                                        self.select_shape_drag = None;
                                        self.text_tool.begin_edit_item(doc.id, lid, &item_clone);
                                        self.rerender_vector_layer(doc, lid, None, None);
                                        self.dispatch(AppCommand::SelectTool {
                                            tool: ToolId::Text,
                                        });
                                    } else {
                                        // Double-click a Bézier shape/path -> Direct Selection on that path!
                                        let item_id = items[idx].id;
                                        self.select_shape_tool.drag_mode =
                                            SelectShapeDragMode::None;
                                        self.select_shape_drag = None;
                                        self.select_shape_tool.mode =
                                            PathSelectMode::DirectSelection;
                                        self.select_shape_tool.selected_nodes =
                                            if !items[idx].nodes.is_empty() {
                                                vec![(item_id, 0)]
                                            } else {
                                                Vec::new()
                                            };
                                    }
                                }
                            } else if resp.clicked() {
                                if let Some((lid, idx)) =
                                    self.pick_vector_on_canvas(doc, &tf, pointer)
                                {
                                    self.activate_canvas_vector_layer(doc, lid);
                                    let hit_id = self.vector_layers[&lid][idx].id;
                                    if shift_down {
                                        if let Some(pos) = self
                                            .select_shape_tool
                                            .selected_ids
                                            .iter()
                                            .position(|&id| id == hit_id)
                                        {
                                            self.select_shape_tool.selected_ids.remove(pos);
                                        } else {
                                            self.select_shape_tool.selected_ids.push(hit_id);
                                        }
                                    } else if !self.select_shape_tool.selected_ids.contains(&hit_id)
                                    {
                                        self.select_shape_tool.selected_ids = vec![hit_id];
                                    }
                                } else if !shift_down {
                                    self.select_shape_tool.selected_ids.clear();
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        if resp.drag_stopped() {
            self.nav_drag_active = false;
            if let Some((did, _, before_mask)) = self.selection_move_drag.take()
                && did == doc.id
                && let Some(sel) = self.selections_by_doc.get(&did)
            {
                let after = sel.raw_mask().to_vec();
                if after != before_mask {
                    self.push_selection_undo(
                        did,
                        "Move Selection",
                        doc.width,
                        doc.height,
                        Some(before_mask),
                        Some(after),
                    );
                }
            }
            self.text_tool.dragging_anchor = false;
            if let Some(sess) = self.clone_tool.active_session.take() {
                let lid = doc.active_layer_id;
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && let Some(undo) = sess.finish(buf)
                {
                    self.push_pixel_undo(s.tool_clone, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            if let Some(sess) = self.blur_tool.active_session.take() {
                let lid = doc.active_layer_id;
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && let Some(undo) = sess.finish(buf)
                {
                    self.push_pixel_undo(s.tool_blur, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            if let Some(sess) = self.dodge_tool.active_session.take() {
                let lid = doc.active_layer_id;
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && let Some(undo) = sess.finish(buf)
                {
                    self.push_pixel_undo(s.tool_dodge, undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc.id });
                }
            }
            self.brush_resize_anchor = None;
            self.eyedropper_tool.cached_composite = None;
            self.eyedropper_tool.active_sample = None;
            self.pen_tool.dragging_new_node = false;
            if self.pen_tool.drag_target != PenNodeDragTarget::None {
                self.pen_tool.drag_target = PenNodeDragTarget::None;
                if let Some(before) = self.pen_tool.drag_before_items.take()
                    && let Ok(lid) = self.check_vector_edit_target(doc)
                {
                    self.rerender_vector_layer(doc, lid, Some(before), Some("Edit Vector Node"));
                }
            }
            // Commit the SelectShape / vector-Move / Direct Selection drag as a single Undo transaction.
            if self.select_shape_tool.drag_mode != SelectShapeDragMode::None {
                self.finish_select_shape_drag(state, s);
            }
            if self.select_shape_tool.direct_drag_mode != DirectSelectDragMode::None {
                self.finish_direct_select_drag(doc);
            }
            self.gradient_tool.drag_handle = GradientHandleDrag::None;
            if self.shape_tool.drag_start.is_some() {
                let id = self.alloc_vector_item_id();
                let item_opt = self
                    .shape_tool
                    .build_item(id, state.fg_color, state.bg_color);
                self.shape_tool.drag_start = None;
                self.shape_tool.drag_end = None;
                if let Some(item) = item_opt {
                    let label = shape_kind_label(s, self.shape_tool.kind);
                    self.commit_vector_or_paint_item(doc, item, label, s);
                }
            }
            self.crop_tool.drag_handle = CropHandle::None;
            if let Some(ft) = self.free_transform.as_mut() {
                ft.drag_mode = TransformDragMode::None;
                ft.drag_warp_point = None;
                ft.drag_start_warp = None;
            }
            if let Some(md) = self.move_drag.take() {
                let doc_id = md.session.doc_id();
                let lid = md.session.layer_id();
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid) {
                    let sel_ref = self.selections_by_doc.get(&doc_id);
                    let tx = md.session.commit_transaction("Move", buf, sel_ref);
                    if !tx.is_empty() {
                        self.push_history(tx);
                        self.dispatch(AppCommand::MarkDirty { id: doc_id });
                    }
                }
            }
            if self.move_tool.multi_drag.is_some() {
                self.commit_multi_layer_move_drag();
            }
            if let Some(collapse_target) = self.move_tool.pending_collapse_target.take() {
                self.move_tool.set_targets(vec![collapse_target]);
                self.dispatch(AppCommand::SelectLayer {
                    id: collapse_target.layer_id(),
                });
            }
            if let Some((did, a, b, additive)) = self.move_tool.marquee_drag.take()
                && did == doc.id
            {
                let matches = self.collect_move_marquee_matches(doc, a, b);
                if !matches.is_empty() {
                    if additive {
                        for (t, _) in &matches {
                            if !self.move_tool.selected_targets.contains(t) {
                                self.move_tool.selected_targets.push(*t);
                            }
                        }
                        self.move_tool.sync_layer_ids_from_targets();
                    } else {
                        self.move_tool
                            .set_targets(matches.iter().map(|(t, _)| *t).collect());
                    }
                    self.dispatch(AppCommand::SelectLayer {
                        id: matches[0].0.layer_id(),
                    });
                } else if !additive {
                    self.move_tool.set_single_layer(doc.active_layer_id);
                }
            }
            // Finalize Marquee (Rectangular or Elliptical) selection
            if let Some((_, a, b)) = self.marquee_drag.take()
                && let Some(pr) = PixelRect::from_clamped(
                    a.x.min(b.x).floor() as i32,
                    a.y.min(b.y).floor() as i32,
                    a.x.max(b.x).ceil() as i32,
                    a.y.max(b.y).ceil() as i32,
                    doc.width,
                    doc.height,
                )
            {
                let before = self
                    .selections_by_doc
                    .get(&doc.id)
                    .map(|m| m.raw_mask().to_vec());
                let sel = self
                    .selections_by_doc
                    .entry(doc.id)
                    .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
                let label = if self.marquee_ellipse_mode {
                    sel.apply_ellipse(pr, self.selection_anti_alias, self.marquee_drag_op);
                    "Elliptical Marquee Selection"
                } else {
                    sel.apply_rect(pr, self.marquee_drag_op);
                    "Marquee Selection"
                };
                if self.selection_feather_px > 0.1 {
                    sel.feather(self.selection_feather_px);
                }
                let after = Some(sel.raw_mask().to_vec());
                self.invalidate_quick_mask_texture(doc.id);
                self.push_selection_undo(doc.id, label, doc.width, doc.height, before, after);
            }
            // Finalize Freehand Lasso polygon selection
            if self.lasso_points.len() >= 3 {
                let pts: Vec<(f32, f32)> =
                    self.lasso_points.drain(..).map(|pt| (pt.x, pt.y)).collect();
                let before = self
                    .selections_by_doc
                    .get(&doc.id)
                    .map(|m| m.raw_mask().to_vec());
                let sel = self
                    .selections_by_doc
                    .entry(doc.id)
                    .or_insert_with(|| SelectionMask::new_empty(doc.width, doc.height));
                sel.apply_polygon_ex(&pts, self.selection_anti_alias, self.lasso_drag_op);
                if self.selection_feather_px > 0.1 {
                    sel.feather(self.selection_feather_px);
                }
                let after = Some(sel.raw_mask().to_vec());
                self.invalidate_quick_mask_texture(doc.id);
                self.push_selection_undo(
                    doc.id,
                    "Lasso Selection",
                    doc.width,
                    doc.height,
                    before,
                    after,
                );
            } else {
                self.lasso_points.clear();
            }
        }
        // Finalize Brush / Quick Mask / Direct Selection strokes on pointer release (including single click/tap)
        if resp.drag_stopped() || !ctx.input(|i| i.pointer.primary_down()) {
            self.brush_resize_anchor = None;
            self.active_smart_guides.clear();
            if self.select_shape_tool.direct_drag_mode != DirectSelectDragMode::None {
                self.finish_direct_select_drag(doc);
            }
            // Finalize live Quick Mask BrushMaskStrokeSession -> UndoDelta::SelectionPatch
            if let Some(sess) = self.active_mask_stroke.take() {
                let doc_id = sess.doc_id();
                if let Some(sel) = self.selections_by_doc.get_mut(&doc_id)
                    && let Some(delta) = sess.finish(sel)
                {
                    self.invalidate_quick_mask_texture(doc_id);
                    self.push_history(HistoryTransaction {
                        doc_id,
                        label: "Quick Mask Stroke".to_owned(),
                        deltas: vec![delta],
                    });
                }
            }
            // Finalize live BrushStrokeSession -> lightweight PixelPatchUndo
            if let Some(sess) = self.active_brush_session.take() {
                let lid = sess.layer_id();
                let doc_id = sess.doc_id();
                let (lx, ly) = sess.last_point();
                self.last_brush_end_pt = Some((doc_id, Pos2::new(lx, ly)));
                if let Some((_, _, buf)) = self.layer_pixels.get(&lid)
                    && let Some(undo) = sess.finish(buf)
                {
                    self.push_pixel_undo(
                        if is_eraser_active {
                            "Eraser Stroke"
                        } else {
                            "Brush Stroke"
                        },
                        undo,
                    );
                    self.dispatch(AppCommand::MarkDirty { id: doc_id });
                }
            }
            // Finalize freehand 3-Slice Art Ribbon stroke along drawn polyline
            if let Some((doc_id, lid, pts)) = self.active_ribbon_stroke.take()
                && doc_id == doc.id
                && pts.len() >= 2
            {
                if let Some(&last_pt) = pts.last() {
                    self.last_brush_end_pt = Some((doc_id, last_pt));
                }
                let alpha_locked = active_layer_opt.is_some_and(|l| l.alpha_locked);
                let params = self.build_active_brush_params(state, alpha_locked, is_eraser_active);
                let poly: Vec<(f32, f32)> = pts.into_iter().map(|p| (p.x, p.y)).collect();
                let byte_len = (doc.width as usize) * (doc.height as usize) * 4;
                let buf = &mut self
                    .layer_pixels
                    .entry(lid)
                    .or_insert_with(|| (doc.width, doc.height, vec![0u8; byte_len]))
                    .2;
                let sel_ref = self.selections_by_doc.get(&doc_id);
                if let Some(undo) = stroke_polyline_with_brush(
                    doc_id, lid, doc.width, doc.height, buf, sel_ref, params, &poly,
                ) {
                    self.update_layer_texture_partial(lid, undo.rect);
                    self.push_pixel_undo("Art Ribbon Stroke", undo);
                    self.dispatch(AppCommand::MarkDirty { id: doc_id });
                }
            }
        }

        // 7. Render Document (upright or rotated) via CanvasViewTransform
        let painter = ui.painter_at(viewport_rect);
        let doc_bounds_rect = Rect::from_min_size(Pos2::ZERO, doc_size);
        let corners = tf.map_document_rect(doc_bounds_rect);
        let doc_screen_bb = tf.document_widget_bounds();

        if tf.axis_aligned() {
            comp_egui_kit::paint_alpha_checkerboard(&painter, doc_screen_bb, 10.0);
        }
        let [br, bg, bb, ba] = doc.background_rgba;
        let bg_fill = if ba > 0 {
            Color32::from_rgba_unmultiplied(br, bg, bb, ba)
        } else if !tf.axis_aligned() {
            Color32::from_rgb(204, 204, 204)
        } else {
            Color32::TRANSPARENT
        };
        paint_doc_quad(&painter, corners, bg_fill, Stroke::NONE);

        // Render loaded raster/ORA layer textures using Patchy display interpolation rule
        let tex_filter = display_texture_filter(view_zoom_pct, !tf.axis_aligned());
        self.canvas_tex_filter = tex_filter;
        let tex_opts = Self::canvas_texture_options(tex_filter);
        let doc_painter = if tf.axis_aligned() {
            ui.painter_at(doc_screen_bb.intersect(viewport_rect))
        } else {
            ui.painter_at(viewport_rect)
        };
        let has_live_effects =
            painter_core::engine::layer_effects::has_live_layer_effects(&doc.layers)
                || self.plugins.preview(doc).is_some();
        if has_live_effects {
            let texture = self.layer_effect_texture(&ctx, doc);
            let mut mesh = egui::Mesh::with_texture(texture.id());
            for (pos, uv) in corners.into_iter().zip([
                Pos2::ZERO,
                Pos2::new(1.0, 0.0),
                Pos2::new(1.0, 1.0),
                Pos2::new(0.0, 1.0),
            ]) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos,
                    uv,
                    color: Color32::WHITE,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            doc_painter.add(egui::Shape::mesh(mesh));
        } else {
            self.mask_composite_texture = None;
        }
        for layer in doc.layers.iter().rev().filter(|_| !has_live_effects) {
            if !is_layer_effectively_visible(&doc.layers, layer)
                || layer.opacity_pct == 0
                || layer.kind.is_group()
                || layer.kind.is_mask()
            {
                continue;
            }
            if layer.kind == LayerNodeKind::Fill
                && let Some([fr, fg, fb, fa]) = layer.fill_rgba
            {
                let eff_a = ((fa as f32 / 255.0) * (layer.opacity_pct as f32 / 100.0) * 255.0)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                paint_doc_quad(
                    &doc_painter,
                    corners,
                    Color32::from_rgba_unmultiplied(fr, fg, fb, eff_a),
                    Stroke::NONE,
                );
                continue;
            }
            let pixel_src_id = if layer.kind == LayerNodeKind::Clone {
                layer.clone_source_id.unwrap_or(layer.id)
            } else {
                layer.id
            };
            if let Some((w, h, rgba)) = self.layer_pixels.get(&pixel_src_id) {
                let mut newly_created = false;
                let tex = self.layer_textures.entry(pixel_src_id).or_insert_with(|| {
                    newly_created = true;
                    let img = ColorImage::from_rgba_unmultiplied([*w as usize, *h as usize], rgba);
                    ctx.load_texture(format!("layer-tex-{pixel_src_id}"), img, tex_opts)
                });
                if newly_created {
                    self.layer_texture_filters.insert(pixel_src_id, tex_filter);
                } else if self.layer_texture_filters.get(&pixel_src_id) != Some(&tex_filter)
                    && rgba.len() >= 4
                {
                    let px0 = ColorImage::from_rgba_unmultiplied([1, 1], &rgba[..4]);
                    tex.set_partial([0, 0], px0, tex_opts);
                    self.layer_texture_filters.insert(pixel_src_id, tex_filter);
                }
                let alpha = ((layer.opacity_pct as f32 / 100.0) * 255.0).round() as u8;
                let tint = Color32::from_rgba_unmultiplied(255, 255, 255, alpha);
                let mut mesh = egui::Mesh::with_texture(tex.id());
                let uvs = [
                    Pos2::new(0.0, 0.0),
                    Pos2::new(1.0, 0.0),
                    Pos2::new(1.0, 1.0),
                    Pos2::new(0.0, 1.0),
                ];
                for (c, uv) in corners.iter().zip(uvs.iter()) {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: *c,
                        uv: *uv,
                        color: tint,
                    });
                }
                mesh.add_triangle(0, 1, 2);
                mesh.add_triangle(0, 2, 3);
                doc_painter.add(egui::Shape::mesh(mesh));
            }
        }

        // Live Channel View overlay (single-channel grayscale solo or multi-channel RGB filter)
        if self.is_channel_view_filtered() {
            let comp = self.composite_doc_buffer(doc);
            let filtered = render_channel_view_rgba(&comp, self.channel_visible, self.channel_solo);
            let img = ColorImage::from_rgba_unmultiplied(
                [doc.width as usize, doc.height as usize],
                &filtered,
            );
            let tex_opts = TextureOptions {
                magnification: tex_filter,
                minification: egui::TextureFilter::Linear,
                ..Default::default()
            };
            let tex = if let Some(existing) = self.channel_view_texture.as_mut() {
                existing.set(img, tex_opts);
                existing
            } else {
                self.channel_view_texture.insert(ctx.load_texture(
                    "channel_view_filtered",
                    img,
                    tex_opts,
                ))
            };
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let uvs = [
                Pos2::new(0.0, 0.0),
                Pos2::new(1.0, 0.0),
                Pos2::new(1.0, 1.0),
                Pos2::new(0.0, 1.0),
            ];
            for (c, uv) in corners.iter().zip(uvs.iter()) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *c,
                    uv: *uv,
                    color: Color32::WHITE,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            doc_painter.add(egui::Shape::mesh(mesh));
        }

        // Saved Alpha Channel translucent colored overlays (when their eye is enabled)
        if let Some(saved_list) = self.saved_channels_by_doc.get(&doc.id)
            && let Some(vis_ch) = saved_list.iter().find(|c| c.visible)
        {
            let overlay_rgba = render_saved_channel_overlay_rgba(vis_ch);
            let img = ColorImage::from_rgba_unmultiplied(
                [vis_ch.width as usize, vis_ch.height as usize],
                &overlay_rgba,
            );
            let tex_opts = TextureOptions {
                magnification: tex_filter,
                minification: egui::TextureFilter::Linear,
                ..Default::default()
            };
            let tex = if let Some(existing) = self.saved_channel_overlay_tex.as_mut() {
                existing.set(img, tex_opts);
                existing
            } else {
                self.saved_channel_overlay_tex.insert(ctx.load_texture(
                    "saved_channel_overlay",
                    img,
                    tex_opts,
                ))
            };
            let mut mesh = egui::Mesh::with_texture(tex.id());
            let uvs = [
                Pos2::new(0.0, 0.0),
                Pos2::new(1.0, 0.0),
                Pos2::new(1.0, 1.0),
                Pos2::new(0.0, 1.0),
            ];
            for (c, uv) in corners.iter().zip(uvs.iter()) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *c,
                    uv: *uv,
                    color: Color32::WHITE,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            doc_painter.add(egui::Shape::mesh(mesh));
        }

        // Quick Mask translucent red overlay (masked-out pixels shown in red tint)
        if state.quick_mask {
            let doc_id = doc.id;
            let dw = doc.width as usize;
            let dh = doc.height as usize;
            let sel_opt = self.selections_by_doc.get(&doc_id);
            let mut qm_created = false;
            let qm_tex = self.quick_mask_textures.entry(doc_id).or_insert_with(|| {
                qm_created = true;
                let mut rgba = vec![0u8; dw * dh * 4];
                if let Some(sel) = sel_opt
                    && sel.width() == doc.width
                    && sel.height() == doc.height
                {
                    let raw = sel.raw_mask();
                    for (i, &m) in raw.iter().enumerate() {
                        let alpha = (((255u16 - m as u16) * 110) / 255) as u8;
                        let off = i * 4;
                        rgba[off] = 220;
                        rgba[off + 1] = 40;
                        rgba[off + 2] = 40;
                        rgba[off + 3] = alpha;
                    }
                } else {
                    for chunk in rgba.as_chunks_mut::<4>().0 {
                        *chunk = [220, 40, 40, 110];
                    }
                }
                let img = ColorImage::from_rgba_unmultiplied([dw, dh], &rgba);
                ctx.load_texture(format!("quick-mask-tex-{doc_id}"), img, tex_opts)
            });
            if qm_created {
                self.quick_mask_texture_filters.insert(doc_id, tex_filter);
            } else if self.quick_mask_texture_filters.get(&doc_id) != Some(&tex_filter) {
                let alpha = sel_opt
                    .and_then(|s| s.raw_mask().first().copied())
                    .map_or(110u8, |m| (((255u16 - m as u16) * 110) / 255) as u8);
                let px0 = ColorImage::from_rgba_unmultiplied([1, 1], &[220, 40, 40, alpha]);
                qm_tex.set_partial([0, 0], px0, tex_opts);
                self.quick_mask_texture_filters.insert(doc_id, tex_filter);
            }
            let mut mesh = egui::Mesh::with_texture(qm_tex.id());
            let uvs = [
                Pos2::new(0.0, 0.0),
                Pos2::new(1.0, 0.0),
                Pos2::new(1.0, 1.0),
                Pos2::new(0.0, 1.0),
            ];
            for (c, uv) in corners.iter().zip(uvs.iter()) {
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: *c,
                    uv: *uv,
                    color: Color32::WHITE,
                });
            }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            doc_painter.add(egui::Shape::mesh(mesh));
        }

        // 8. Extras overlays (Configurable Grid, User Guides, Smart Guides, Pixel Grid >= 600%)
        if state.show_extras {
            if state.show_grid {
                let ui_grid = ui_grid_from_proto(state.grid_config);
                paint_configurable_grid(&doc_painter, &tf, doc_size, &ui_grid);
            }

            if state.show_guides || self.active_guide_drag.is_some() {
                let ui_guides: Vec<UiGuideLine> = doc
                    .guides
                    .iter()
                    .filter(|g| {
                        self.active_guide_drag
                            .is_none_or(|(drag_id, _, _)| drag_id != Some(g.id))
                    })
                    .map(|g| ui_guide_from_proto(*g))
                    .collect();
                let preview = self.active_guide_drag.map(|(_, o, pos)| {
                    (
                        match o {
                            GuideOrientation::Horizontal => UiGuideOrientation::Horizontal,
                            GuideOrientation::Vertical => UiGuideOrientation::Vertical,
                        },
                        pos,
                    )
                });
                let ptr = ctx.input(|i| i.pointer.interact_pos().or_else(|| i.pointer.hover_pos()));
                paint_user_guides(
                    &painter,
                    viewport_rect,
                    &tf,
                    doc_size,
                    &ui_guides,
                    hovered_guide_id,
                    preview,
                    ptr,
                    state.guides_locked,
                );
            }

            if state.snap_config.show_smart_guides && !self.active_smart_guides.is_empty() {
                let ui_segs: Vec<UiSmartGuideSegment> = self
                    .active_smart_guides
                    .iter()
                    .map(ui_smart_guide_from_core)
                    .collect();
                paint_smart_guides(&painter, &tf, &ui_segs);
            }

            if state.show_pixel_grid {
                paint_pixel_grid(&doc_painter, viewport_rect, &tf, view_zoom_pct);
            }
        }

        // Document border
        paint_doc_quad(
            &painter,
            corners,
            Color32::TRANSPARENT,
            Stroke::new(1.0, p.border_strong),
        );

        // Zoom Marquee preview (when Scrubby Zoom is OFF)
        if zoom_mode
            && !state.zoom_scrubby
            && !(state.zoom_tool_zooms_out ^ alt_down)
            && let (Some(a), Some(b)) = (self.zoom_drag_start, self.zoom_drag_current)
            && ((b.x - a.x).abs() + (b.y - a.y).abs()) >= ZOOM_CLICK_SLOP_PX
        {
            let mr = Rect::from_two_pos(a, b);
            painter.rect_filled(
                mr,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(p.accent.r(), p.accent.g(), p.accent.b(), 32),
            );
            painter.rect_stroke(
                mr,
                CornerRadius::ZERO,
                Stroke::new(1.0, p.accent),
                StrokeKind::Inside,
            );
        }

        // Animated Marching Ants for active SelectionMask
        if self.show_selection_edges
            && let Some(sel) = self.selections_by_doc.get(&doc.id)
            && !sel.is_empty()
        {
            let segs: Vec<(i32, i32, i32, i32)> = sel
                .contour_edges()
                .iter()
                .map(|c| (c.x0, c.y0, c.x1, c.y1))
                .collect();
            let t = ctx.input(|i| i.time);
            paint_selection_marching_ants(&painter, &tf, &segs, t);
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }

        // Live Marquee (Rect / Ellipse) & Lasso (Freehand / Polygonal) previews
        if let Some((_, a, b)) = self.marquee_drag {
            if self.marquee_ellipse_mode {
                paint_ellipse_preview(&painter, &tf, a, b);
            } else {
                let mr = Rect::from_two_pos(tf.map_to_widget(a), tf.map_to_widget(b));
                painter.rect_stroke(
                    mr,
                    CornerRadius::ZERO,
                    Stroke::new(1.5, Color32::BLACK),
                    StrokeKind::Outside,
                );
                painter.rect_stroke(
                    mr,
                    CornerRadius::ZERO,
                    Stroke::new(1.0, Color32::WHITE),
                    StrokeKind::Inside,
                );
            }
        }
        if self.lasso_points.len() >= 2 {
            let pts: Vec<Pos2> = self
                .lasso_points
                .iter()
                .map(|&pt| tf.map_to_widget(pt))
                .collect();
            painter.add(egui::Shape::line(
                pts.clone(),
                Stroke::new(2.0, Color32::BLACK),
            ));
            painter.add(egui::Shape::line(pts, Stroke::new(1.0, Color32::WHITE)));
        }
        if state.active_tool == ToolId::Lasso
            && self.lasso_polygonal_mode
            && !self.polygonal_lasso_points.is_empty()
        {
            paint_polygonal_lasso_preview(
                &painter,
                &tf,
                &self.polygonal_lasso_points,
                self.cursor_canvas_pos,
                p.accent,
            );
        }

        // Crop Tool overlay (`C`, `ToolId::Crop`)
        if state.active_tool == ToolId::Crop {
            let doc_screen_rect = Rect::from_two_pos(corners[0], corners[2]);
            if self.crop_tool.doc_id == Some(doc.id)
                && let Some(r) = self.crop_tool.rect
            {
                let crop_screen_rect = Rect::from_two_pos(
                    tf.map_to_widget(Pos2::new(r.x0 as f32, r.y0 as f32)),
                    tf.map_to_widget(Pos2::new(r.x1 as f32, r.y1 as f32)),
                );
                paint_crop_overlay(&painter, doc_screen_rect, crop_screen_rect);
            } else {
                // Waiting for first crop draw (or click to select full image): dim entire canvas
                painter.rect_filled(
                    doc_screen_rect,
                    CornerRadius::ZERO,
                    Color32::from_rgba_unmultiplied(0, 0, 0, 145),
                );
            }
        }

        // Free Transform / Skew / Distort / Perspective / Warp overlay
        if let Some(ft) = self.free_transform.as_ref()
            && ft.session.doc_id() == doc.id
        {
            if let Some(grid) = ft.session.warp_grid {
                paint_warp_overlay(&painter, &tf, &grid, p.accent);
            } else {
                let doc_corners = ft.session.current_corners();
                let screen_corners = doc_corners.map(|[x, y]| tf.map_to_widget(Pos2::new(x, y)));
                let cx =
                    (doc_corners[0][0] + doc_corners[1][0] + doc_corners[2][0] + doc_corners[3][0])
                        * 0.25;
                let cy =
                    (doc_corners[0][1] + doc_corners[1][1] + doc_corners[2][1] + doc_corners[3][1])
                        * 0.25;
                let screen_center = tf.map_to_widget(Pos2::new(cx, cy));
                paint_transform_overlay(&painter, screen_corners, screen_center);
            }
        }

        // Canvas Size / Image Size Live Preview overlays (non-destructive)
        if let Some(dlg) = self.active_canvas_size_dialog.as_ref()
            && dlg.doc_id == doc.id
            && dlg.live_preview
        {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            let (ax, ay) = dlg.anchor.factors();
            let (ox, oy) = canvas_anchor_offset(doc.width, doc.height, dst_w, dst_h, ax, ay);
            paint_canvas_size_preview(&painter, &tf, dst_w, dst_h, ox, oy, dlg.target_bg_rgba());
        }
        if let Some(dlg) = self.active_image_size_dialog.as_ref()
            && dlg.doc_id == doc.id
            && dlg.live_preview
        {
            let [dst_w, dst_h] = dlg.binding.pixel_size();
            paint_image_size_preview(
                &painter,
                &tf,
                doc.width,
                doc.height,
                dst_w,
                dst_h,
                dlg.mode,
                dlg.target_bg_rgba(),
            );
        }

        // Live freehand 3-Slice Art Ribbon path guide while dragging
        if let Some((did, _, pts)) = self.active_ribbon_stroke.as_ref()
            && *did == doc.id
            && pts.len() >= 2
        {
            let screen_pts: Vec<Pos2> = pts.iter().map(|&p| tf.map_to_widget(p)).collect();
            for pair in screen_pts.windows(2) {
                painter.line_segment(
                    [pair[0], pair[1]],
                    Stroke::new(3.0, Color32::from_rgba_unmultiplied(0, 0, 0, 140)),
                );
                painter.line_segment(
                    [pair[0], pair[1]],
                    Stroke::new(1.5, Color32::from_rgb(56, 189, 248)),
                );
            }
        }

        // Shift+Click straight-line preview when holding Shift with Brush/Eraser
        if is_paint_tool
            && shift_down
            && !ctrl_down
            && !nav_chord
            && brush_resize_preview.is_none()
            && resp.hovered()
            && let (Some(pointer), Some((prev_doc_id, prev_pt))) =
                (hover_screen_pt, self.last_brush_end_pt)
            && prev_doc_id == doc.id
        {
            let a = tf.map_to_widget(prev_pt);
            painter.line_segment(
                [a, pointer],
                Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 140)),
            );
            painter.line_segment(
                [a, pointer],
                Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 200)),
            );
        }

        // Live Footprint Brush Cursor Outline (round / ellipse / square + center +)
        let quick_sampler_held = (ctrl_down && is_quick_sampler_host_tool(state.active_tool))
            || (alt_down && is_alt_quick_sampler_host_tool(state.active_tool));
        if is_paint_tool
            && !nav_chord
            && !quick_sampler_held
            && can_paint_active
            && brush_resize_preview.is_none()
            && resp.hovered()
            && let Some(pointer) = hover_screen_pt
        {
            paint_brush_cursor_outline(
                &painter,
                pointer,
                state.brush_size as f32,
                tf.zoom() as f32,
                state.brush_tip_shape == BrushTipShape::Square,
                state.brush_roundness_pct,
                state.brush_angle_deg as f32,
                view_angle_deg as f32,
                is_eraser_active,
            );
        }

        // Compass HUD while dragging Rotate View
        if self.rotate_drag_active {
            paint_compass_hud(&painter, viewport_rect, view_angle_deg, p);
        }

        // Clone Stamp source crosshair overlay
        if state.active_tool == ToolId::Clone
            && let Some(src_pt) = self
                .clone_tool
                .live_source_pos
                .or(self.clone_tool.source_pos)
        {
            paint_clone_source_overlay(&painter, &tf, src_pt, state.brush_size as f32);
        }

        // Text Tool live preview overlay + floating sharp inline text editor
        if state.active_tool == ToolId::Text && self.text_tool.has_draft(doc.id) {
            self.text_tool
                .ensure_preview(&ctx, state.fg_color, state.bg_color);
            if let Some(box_rect) = paint_text_draft_overlay(&painter, &tf, &self.text_tool) {
                let mut do_commit = false;
                let mut do_cancel = false;
                let editor_pos = Pos2::new(
                    box_rect.left().clamp(
                        viewport_rect.left() + 8.0,
                        (viewport_rect.right() - 260.0).max(viewport_rect.left() + 8.0),
                    ),
                    (box_rect.bottom() + 6.0).clamp(
                        viewport_rect.top() + 8.0,
                        (viewport_rect.bottom() - 104.0).max(viewport_rect.top() + 8.0),
                    ),
                );
                egui::Area::new(ui.scope_id().with("text_tool_inline_editor"))
                    .fixed_pos(editor_pos)
                    .order(egui::Order::Foreground)
                    .show(&ctx, |ui| {
                        Frame::NONE
                            .fill(p.bg_surface)
                            .stroke(Stroke::new(1.0, p.accent))
                            .inner_margin(Margin::same(6))
                            .show(ui, |ui| {
                                ui.set_width(248.0);
                                let te = egui::TextEdit::multiline(&mut self.text_tool.content)
                                    .desired_rows(2)
                                    .desired_width(236.0);
                                let te_resp = ui.add(te);
                                if te_resp.changed() {
                                    self.text_tool.invalidate_cache();
                                }
                                if ui.input(|i| {
                                    i.modifiers.command && i.key_pressed(egui::Key::Enter)
                                }) {
                                    do_commit = true;
                                } else if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                                    do_cancel = true;
                                }
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    if sharp_button(
                                        ui,
                                        s.dialog_ok,
                                        None,
                                        ButtonVariant::Primary,
                                        Vec2::new(68.0, 22.0),
                                    )
                                    .clicked()
                                    {
                                        do_commit = true;
                                    }
                                    ui.add_space(4.0);
                                    if sharp_button(
                                        ui,
                                        s.dialog_cancel,
                                        None,
                                        ButtonVariant::Secondary,
                                        Vec2::new(68.0, 22.0),
                                    )
                                    .clicked()
                                    {
                                        do_cancel = true;
                                    }
                                });
                            });
                    });
                if do_commit {
                    self.text_tool
                        .ensure_preview(&ctx, state.fg_color, state.bg_color);
                    self.commit_text_draft(doc, state, s);
                } else if do_cancel {
                    self.cancel_text_draft(doc);
                }
            }
        }

        // Gradient Tool interactive vector line & handles preview
        if let Some(draft) = self.gradient_tool.live_draft.as_ref()
            && draft.doc_id == doc.id
        {
            paint_gradient_drag_preview(&painter, &tf, draft.start, draft.end);
        }

        // Shape Tool live vector preview polyline
        if self.shape_tool.drag_start.is_some()
            && let Some(preview_item) =
                self.shape_tool
                    .build_item(0, state.fg_color, state.bg_color)
        {
            paint_vector_item_preview(&painter, &tf, &preview_item, p.accent);
        }

        // Pen Tool live draft curve or Vector Node Edit overlay
        if state.active_tool == ToolId::Pen {
            match self.pen_tool.mode {
                PenToolMode::DrawCurve => {
                    if !self.pen_tool.draft_nodes.is_empty() {
                        paint_pen_draft_overlay(
                            &painter,
                            &tf,
                            &self.pen_tool.draft_nodes,
                            self.cursor_canvas_pos,
                            p.accent,
                        );
                    }
                }
                PenToolMode::EditNodes => {
                    if let Ok(lid) = self.check_vector_edit_target(doc)
                        && let Some(items) = self.vector_layers.get(&lid)
                    {
                        paint_vector_edit_overlay(
                            &painter,
                            &tf,
                            items,
                            self.pen_tool.selected_item_idx,
                            self.pen_tool.selected_node_idx,
                            p.accent,
                        );
                    }
                }
            }
        }

        // Unified Move Tool (`V`) overlays: Hover outline, Marquee multi-layer select,
        // Passive Show Transform Controls, and Right-Click layers-under-pointer popup.
        if state.active_tool == ToolId::Move && self.free_transform.is_none() {
            if let Some((_, a, b, _)) = self.move_tool.marquee_drag {
                let previews: Vec<[f32; 4]> = self
                    .collect_move_marquee_matches(doc, a, b)
                    .into_iter()
                    .map(|(_, bounds)| bounds)
                    .collect();
                paint_move_marquee_overlay(&painter, &tf, a, b, &previews, p.accent);
            } else {
                if let Some((_, hover_bounds)) = self.move_tool.hover_outline {
                    paint_move_hover_outline(&painter, &tf, hover_bounds, p.accent);
                }
                if self.move_tool.show_transform_controls
                    && self.move_tool.multi_drag.is_none()
                    && self.select_shape_drag.is_none()
                    && let Some(bounds) = self.move_passive_transform_bounds(doc)
                {
                    paint_passive_transform_controls(&painter, &tf, bounds, p.accent);
                }
            }

            if let Some((menu_pos, entries)) = self.move_tool.context_menu.clone() {
                let mut close_menu = false;
                let area_resp = egui::Area::new(ui.scope_id().with("move_layers_context_menu"))
                    .fixed_pos(menu_pos)
                    .order(egui::Order::Foreground)
                    .show(&ctx, |ui| {
                        Frame::NONE
                            .fill(p.bg_surface)
                            .stroke(Stroke::new(1.0, p.border_strong))
                            .inner_margin(Margin::same(4))
                            .show(ui, |ui| {
                                ui.set_min_width(176.0);
                                for (target, label) in &entries {
                                    let selected = self.move_tool.selected_targets.contains(target);
                                    let icon = selected.then_some(PainterIcon::Check);
                                    if sharp_button(
                                        ui,
                                        label,
                                        icon,
                                        ButtonVariant::Ghost,
                                        Vec2::new(168.0, 22.0),
                                    )
                                    .clicked()
                                    {
                                        self.move_tool.set_targets(vec![*target]);
                                        self.dispatch(AppCommand::SelectLayer {
                                            id: target.layer_id(),
                                        });
                                        close_menu = true;
                                    }
                                }
                                if entries.len() >= 2 {
                                    ui.add_space(2.0);
                                    if sharp_button(
                                        ui,
                                        "Select All Objects Here",
                                        None,
                                        ButtonVariant::Secondary,
                                        Vec2::new(168.0, 22.0),
                                    )
                                    .clicked()
                                    {
                                        self.move_tool
                                            .set_targets(entries.iter().map(|(t, _)| *t).collect());
                                        self.dispatch(AppCommand::SelectLayer {
                                            id: entries[0].0.layer_id(),
                                        });
                                        close_menu = true;
                                    }
                                }
                            });
                    });
                if close_menu
                    || ctx.input(|i| i.key_pressed(Key::Escape))
                    || (ctx.input(|i| i.pointer.any_click())
                        && !area_resp.response.rect.contains(
                            ctx.input(|i| i.pointer.interact_pos().unwrap_or(Pos2::ZERO)),
                        )
                        && !resp.secondary_clicked())
                {
                    self.move_tool.context_menu = None;
                }
            }
        }

        // Path Selection / Direct Selection overlay
        if (state.active_tool == ToolId::SelectShape
            || (state.active_tool == ToolId::Move
                && !self.select_shape_tool.selected_ids.is_empty()))
            && let Ok(lid) = self.check_vector_edit_target(doc)
            && let Some(items) = self.vector_layers.get(&lid)
        {
            if state.active_tool == ToolId::SelectShape
                && self.select_shape_tool.mode == PathSelectMode::DirectSelection
            {
                paint_direct_select_overlay(
                    &painter,
                    &tf,
                    items,
                    &self.select_shape_tool.selected_nodes,
                    self.select_shape_tool.direct_hover_target,
                    self.select_shape_tool.direct_marquee,
                    p.accent,
                );
            } else {
                let marquee = self
                    .select_shape_drag
                    .as_ref()
                    .filter(|sess| sess.mode == SelectShapeDragMode::MarqueeSelect)
                    .and_then(|sess| sess.marquee);
                paint_select_shape_overlay(
                    &painter,
                    &tf,
                    items,
                    &self.select_shape_tool.selected_ids,
                    marquee,
                    p.accent,
                );
            }
        }

        // Right-click context menu for Vector Node Edit (Split Segment / Delete Node)
        if let Some((menu_item_idx, menu_node_idx, menu_pos)) = self.pen_tool.node_menu {
            let mut close_menu = false;
            let mut do_split = false;
            let mut do_delete = false;
            let can_delete = self
                .check_vector_edit_target(doc)
                .ok()
                .and_then(|lid| self.vector_layers.get(&lid))
                .and_then(|items| items.get(menu_item_idx))
                .is_some_and(|it| it.nodes.len() > 2);
            egui::Area::new(ui.scope_id().with("pen_node_ctx_menu"))
                .fixed_pos(menu_pos)
                .order(egui::Order::Foreground)
                .show(&ctx, |ui| {
                    Frame::popup(ui.style()).show(ui, |ui| {
                        ui.set_width(148.0);
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        if sharp_menu_item(ui, "Split Segment", None) {
                            do_split = true;
                            close_menu = true;
                        }
                        ui.add_enabled_ui(can_delete, |ui| {
                            if sharp_menu_item(ui, "Delete Node", Some("Del")) {
                                do_delete = true;
                                close_menu = true;
                            }
                        });
                    });
                });
            if (do_split || do_delete)
                && let Ok(lid) = self.check_vector_edit_target(doc)
            {
                let before = self.snapshot_vector_items(lid);
                if do_split {
                    if let Some(items) = self.vector_layers.get_mut(&lid)
                        && let Some(item) = items.get_mut(menu_item_idx)
                    {
                        split_segment_at_midpoint(item, menu_node_idx);
                    }
                    self.rerender_vector_layer(
                        doc,
                        lid,
                        Some(before),
                        Some("Split Vector Segment"),
                    );
                } else if do_delete && can_delete {
                    if let Some(items) = self.vector_layers.get_mut(&lid)
                        && let Some(item) = items.get_mut(menu_item_idx)
                        && menu_node_idx < item.nodes.len()
                    {
                        item.nodes.remove(menu_node_idx);
                        let next_sel = menu_node_idx.min(item.nodes.len().saturating_sub(1));
                        self.pen_tool.selected_node_idx = Some(next_sel);
                    }
                    self.rerender_vector_layer(doc, lid, Some(before), Some("Delete Vector Node"));
                }
            }
            if close_menu {
                self.pen_tool.node_menu = None;
            }
        }

        // Krita Quick Color Sampler / Eyedropper live comparison ring HUD
        if let Some((center, sampled_rgb)) = self.eyedropper_tool.active_sample {
            paint_eyedropper_ring(&painter, center, sampled_rgb, state.fg_color);
        }

        // Krita Shift+Drag live brush size HUD
        if let Some((center, radius, size_doc_px)) = brush_resize_preview {
            paint_brush_size_hud(&painter, center, radius, size_doc_px);
        }

        // Dynamic Rulers with live cursor highlight
        if state.show_rulers {
            paint_dynamic_rulers(
                ui.painter(),
                avail,
                ruler_top_h,
                ruler_left_w,
                &tf,
                self.cursor_canvas_pos,
                p,
            );
        }
    }

    fn render_preferences_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.pref_open {
            return;
        }
        let spec = SharpDialogSpec {
            id: "preferences_dialog",
            title: s.pref_title,
            ok_label: s.dialog_ok,
            cancel_label: s.dialog_cancel,
            reset_label: Some(s.dialog_reset),
            live_preview_label: Some(s.dialog_live_preview),
            dim_backdrop: true,
        };

        let mut tab = self.pref_tab;
        let mut draft = self.pref_draft.clone();
        let mut live_preview = self.pref_live_preview;

        let outcome = sharp_modal_dialog(
            ctx,
            &mut self.pref_dialog_state,
            &spec,
            Some(&mut live_preview),
            |ui| {
                // Tab Switcher
                let prev_tab = tab;
                sharp_segmented_control(
                    ui,
                    &mut tab,
                    &[
                        (PrefTab::Appearance, s.pref_tab_appearance),
                        (PrefTab::Workspace, s.pref_tab_workspace),
                    ],
                    26.0,
                );
                if tab != prev_tab {
                    // Caller triggers height auto-fit after closure
                }
                ui.add_space(10.0);

                match tab {
                    PrefTab::Appearance => {
                        setting_row(ui, s.pref_theme, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.theme,
                                &[
                                    (ThemePref::System, s.theme_system),
                                    (ThemePref::Dark, s.theme_dark),
                                    (ThemePref::Light, s.theme_light),
                                ],
                                24.0,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_language, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.locale,
                                &[
                                    (Locale::En, Locale::En.native_label()),
                                    (Locale::Vi, Locale::Vi.native_label()),
                                ],
                                24.0,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_font, |ui| {
                            let w = ui.available_width();
                            sharp_dropdown(
                                ui,
                                "pref_font_dropdown",
                                &mut draft.font,
                                &[
                                    (FontPreset::NotoSans, FontPreset::NotoSans.label()),
                                    (FontPreset::Roboto, FontPreset::Roboto.label()),
                                    (
                                        FontPreset::RobotoCondensed,
                                        FontPreset::RobotoCondensed.label(),
                                    ),
                                    (FontPreset::NotoSerif, FontPreset::NotoSerif.label()),
                                    (
                                        FontPreset::NotoSerifDisplay,
                                        FontPreset::NotoSerifDisplay.label(),
                                    ),
                                    (
                                        FontPreset::LiberationSerif,
                                        FontPreset::LiberationSerif.label(),
                                    ),
                                    (FontPreset::NotoSansMono, FontPreset::NotoSansMono.label()),
                                ],
                                w,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_ui_scale, |ui| {
                            if let Some(pct) = &mut draft.ui_scale_pct {
                                let mut v = *pct as f32;
                                if sharp_scrubber(ui, "", &mut v, 75.0..=200.0, "%", 110.0) {
                                    *pct = v.round() as u16;
                                }
                                ui.add_space(8.0);
                            }
                            let mut use_system = draft.ui_scale_pct.is_none();
                            if sharp_checkbox(ui, &mut use_system, s.pref_ui_scale_system).changed()
                            {
                                draft.ui_scale_pct = if use_system { None } else { Some(100) };
                            }
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_font_scale, |ui| {
                            let w = ui.available_width();
                            let mut v = draft.font_scale_pct as f32;
                            if sharp_scrubber(ui, "", &mut v, 80.0..=150.0, "%", w) {
                                draft.font_scale_pct = v.round() as u16;
                            }
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_anti_aliasing, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.anti_aliasing,
                                &[
                                    (AntiAliasingPref::Off, s.pref_aa_off),
                                    (AntiAliasingPref::Smooth, s.pref_aa_smooth),
                                    (AntiAliasingPref::HighQuality, s.pref_aa_hq),
                                ],
                                24.0,
                            );
                        });
                        ui.add_space(8.0);
                        ui.label(
                            egui::RichText::new(s.pref_platform_hint)
                                .color(sharp_palette(ui.ctx()).text_muted),
                        );
                    }
                    PrefTab::Workspace => {
                        setting_row(ui, s.pref_tool_rail_cols, |ui| {
                            sharp_segmented_control(
                                ui,
                                &mut draft.tool_rail_two_columns,
                                &[(false, s.pref_one_col), (true, s.pref_two_cols)],
                                24.0,
                            );
                        });
                        ui.add_space(6.0);

                        setting_row(ui, s.pref_show_panel_titles, |ui| {
                            sharp_checkbox(ui, &mut draft.show_panel_titles, "");
                        });
                    }
                }
            },
        );

        if tab != self.pref_tab {
            self.pref_tab = tab;
            self.pref_dialog_state.request_auto_fit();
        }
        self.pref_draft = draft;
        self.pref_live_preview = live_preview;

        if outcome.reset {
            self.pref_draft = PreferencesState::default();
        } else if outcome.ok {
            self.pref_draft.live_preview_default = self.pref_live_preview;
            self.dispatch(AppCommand::UpdatePreferences {
                preferences: self.pref_draft.clone(),
            });
            self.pref_open = false;
        } else if outcome.cancel {
            self.pref_open = false;
        }
    }

    fn render_new_document_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.new_doc_open {
            return;
        }
        let outcome = show_new_document_dialog(
            ctx,
            &mut self.new_doc_state,
            &mut self.new_doc_persistence,
            s,
        );
        if outcome.persistence_dirty {
            save_new_doc_persistence(&self.host.paths.config_dir, &self.new_doc_persistence);
        }
        if let Some(draft) = outcome.create {
            self.dispatch_new_document_draft(&draft);
            self.new_doc_open = false;
        } else if outcome.cancel {
            self.new_doc_open = false;
        }
    }

    fn render_color_picker_dialog(&mut self, ctx: &Context, s: &Strings) {
        if let Some(pick) = self.screen_color_pick.poll()
            && let Some(rgb) = pick.rgb
        {
            if let Some(custom_target) = self.custom_color_target {
                self.color_picker_state.set_rgb(rgb);
                match custom_target {
                    SizeDialogColorTarget::CanvasSize => {
                        if let Some(dlg) = self.active_canvas_size_dialog.as_mut() {
                            dlg.custom_rgb = rgb;
                        }
                    }
                    SizeDialogColorTarget::ImageSize => {
                        if let Some(dlg) = self.active_image_size_dialog.as_mut() {
                            dlg.custom_rgb = rgb;
                        }
                    }
                    SizeDialogColorTarget::GradientStop => {
                        if let Some(dlg) = self.active_gradient_editor.as_mut() {
                            dlg.set_selected_stop_color(rgb);
                        }
                    }
                }
            } else if pick.for_background {
                self.dispatch(AppCommand::SetBackgroundColor { rgb });
            } else {
                self.color_picker_state.set_rgb(rgb);
                match self.color_picker_target {
                    ColorPickTarget::Foreground => {
                        self.dispatch(AppCommand::SetForegroundColor { rgb });
                    }
                    ColorPickTarget::Background => {
                        self.dispatch(AppCommand::SetBackgroundColor { rgb });
                    }
                }
            }
        }

        if !self.color_picker_open {
            self.custom_color_target = None;
            return;
        }
        let title = match self.custom_color_target {
            Some(SizeDialogColorTarget::GradientStop) => "Gradient Stop Color",
            Some(_) => s.size_background,
            None => match self.color_picker_target {
                ColorPickTarget::Foreground => s.picker_fg_title,
                ColorPickTarget::Background => s.picker_bg_title,
            },
        };
        let mut open = self.color_picker_open;
        let out = show_color_picker_dialog(
            ctx,
            &mut open,
            title,
            &mut self.color_picker_state,
            &self.custom_swatches,
            s,
        );
        self.color_picker_open = open;

        if out.pick_screen_color && !self.screen_color_pick.is_busy() {
            self.screen_color_pick.trigger(ctx, out.pick_screen_for_bg);
        }

        if let Some(custom_target) = self.custom_color_target {
            let apply_custom = |this: &mut Self, rgb: [u8; 3]| match custom_target {
                SizeDialogColorTarget::CanvasSize => {
                    if let Some(dlg) = this.active_canvas_size_dialog.as_mut() {
                        dlg.custom_rgb = rgb;
                    }
                }
                SizeDialogColorTarget::ImageSize => {
                    if let Some(dlg) = this.active_image_size_dialog.as_mut() {
                        dlg.custom_rgb = rgb;
                    }
                }
                SizeDialogColorTarget::GradientStop => {
                    if let Some(dlg) = this.active_gradient_editor.as_mut() {
                        dlg.set_selected_stop_color(rgb);
                    }
                }
            };
            if out.cancelled {
                let init = self.color_picker_state.initial_rgb;
                apply_custom(self, init);
                self.custom_color_target = None;
            } else if let Some(rgb) = out.accepted {
                apply_custom(self, rgb);
                self.custom_color_target = None;
            } else if let Some(rgb) = out.live_rgb {
                apply_custom(self, rgb);
            }
            if !self.color_picker_open {
                self.custom_color_target = None;
            }
            return;
        }

        let apply_target = |this: &Self, rgb: [u8; 3]| match this.color_picker_target {
            ColorPickTarget::Foreground => this.dispatch(AppCommand::SetForegroundColor { rgb }),
            ColorPickTarget::Background => this.dispatch(AppCommand::SetBackgroundColor { rgb }),
        };

        if let Some(bg) = out.background_pick {
            self.dispatch(AppCommand::SetBackgroundColor { rgb: bg });
        }
        if out.cancelled {
            apply_target(self, self.color_picker_state.initial_rgb);
        } else if let Some(rgb) = out.accepted.or(out.live_rgb) {
            apply_target(self, rgb);
        }
    }

    fn render_shortcuts_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.shortcuts_open {
            return;
        }
        let groups: &[(&str, &[(&str, &str)])] = &[
            (
                s.menu_file,
                &[
                    ("Ctrl+N", s.new_document),
                    ("Ctrl+Alt+N", s.menu_new_from_clipboard),
                    ("Ctrl+O", s.open_file),
                    ("Ctrl+S / Ctrl+Shift+S", s.save),
                    ("Ctrl+Shift+E", s.export),
                    ("Ctrl+W / Ctrl+Alt+W", s.close_tab),
                    ("Ctrl+Q", s.quit),
                ],
            ),
            (
                s.menu_edit,
                &[
                    ("Ctrl+Z / Ctrl+Y", s.undo),
                    ("Ctrl+X / Ctrl+C / Ctrl+V", s.menu_paste),
                    ("Ctrl+Shift+C", s.menu_copy_merged),
                    ("Ctrl+Shift+V", s.menu_paste_into_selection),
                    (
                        "Alt+Bksp / Ctrl+Bksp / Shift+F5",
                        "Fill FG / BG / Fill Dialog",
                    ),
                    ("Ctrl+T", s.menu_free_transform),
                    (
                        "1-5 / Alt+H,V,R / Enter / Esc",
                        "Transform Mode / Flip / Commit",
                    ),
                    ("Del", s.menu_clear),
                    ("Ctrl+K", s.preferences),
                ],
            ),
            (
                s.menu_layer,
                &[
                    ("Ctrl+Shift+N", s.new_layer),
                    ("Ctrl+J / Ctrl+G", s.menu_duplicate_layer),
                    ("Ctrl+E / Ctrl+Alt+E", s.menu_merge_down),
                    ("Alt+[ / Alt+]", "Select Layer Below / Above"),
                    ("/", s.menu_toggle_alpha_lock),
                    ("F2", s.menu_rename_layer),
                ],
            ),
            (
                s.menu_select,
                &[
                    ("Ctrl+A / Ctrl+D", s.sel_select_all),
                    ("Ctrl+Shift+D / Ctrl+Shift+I", s.menu_reselect),
                    ("Ctrl+Alt+J", s.menu_sel_to_new_layer),
                    ("Shift+F6", s.menu_sel_feather),
                    ("Ctrl+H / Q", s.menu_sel_show_edges),
                    ("Arrows / Shift+Arrows", "Nudge 1px / 10px"),
                ],
            ),
            (
                s.menu_filter,
                &[
                    ("Ctrl+U / Ctrl+L / Ctrl+M", s.menu_hsl),
                    ("Ctrl+I / Ctrl+Shift+U", s.menu_invert),
                    ("Ctrl+Shift+X", s.menu_liquify),
                ],
            ),
            (
                s.menu_view,
                &[
                    ("+ / - / Ctrl+0 / Ctrl+1", s.zoom_in),
                    ("1 / 2 / 3 / Ctrl+Alt+0", s.fit_canvas),
                    ("4 / 5 / 6 / M", s.menu_mirror_view),
                    ("Ctrl+R / Ctrl+' / Ctrl+;", s.show_rulers),
                    ("Ctrl+Shift+; / Ctrl+Alt+;", "Snap / Lock Guides"),
                    ("Ctrl+Shift+H", s.show_extras),
                    ("Space+Drag / Tab / F11", s.menu_canvas_only),
                ],
            ),
            (
                "Tools",
                &[
                    ("V / Shift+M / L / W / C", s.tool_move),
                    ("I / B / E / G / Shift+G", s.tool_brush),
                    ("S / Shift+R / O", s.tool_clone),
                    ("A / P / T / U", s.tool_select_shape),
                    ("H / R / Z", s.tool_hand),
                    ("[ / ] / Shift+[ / Shift+]", "Brush Size / Hardness"),
                    ("X / D", "Swap / Reset FG & BG Colors"),
                ],
            ),
        ];
        if show_shortcuts_dialog(ctx, &mut self.shortcuts_dialog_state, groups, s) {
            self.shortcuts_open = false;
        }
    }

    fn render_crash_log_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.crash_log_open {
            return;
        }
        let log_path = crash::crash_log_path();
        let tail = crash::read_crash_log_tail(32 * 1024);
        let path_str = format!("File: {}", log_path.display());
        let out = show_crash_log_dialog(ctx, &mut self.crash_log_dialog_state, &path_str, &tail, s);
        if out.copy {
            ctx.copy_text(tail);
        }
        if out.clear {
            crash::clear_crash_log();
            self.last_recovered_panic = None;
        }
        if out.closed {
            self.crash_log_open = false;
        }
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
        self.blur_tool.active_session = None;
        self.dodge_tool.active_session = None;
        self.marquee_drag = None;
        self.lasso_points.clear();
        self.polygonal_lasso_points.clear();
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

    fn render_frame(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        if *self.host.quit_rx.borrow() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        let state = self.host.core.latest_snapshot();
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
        self.render_new_document_dialog(&ctx, &strings);
        self.render_color_picker_dialog(&ctx, &strings);
        self.render_preferences_dialog(&ctx, &strings);
        self.render_shortcuts_dialog(&ctx, &strings);
        self.render_crash_log_dialog(&ctx, &strings);
        self.render_about_dialog(&ctx, &strings);
        self.render_tab_context_menu(&ctx, &state, &strings);
        self.render_unsaved_close_dialog(&ctx, &state, &strings);

        // 6. Poll photon-framework automation & debug hooks (screenshot, ui_tree, window, gui_action)
        let latest = self.host.core.latest_snapshot();
        self.poll_debug_hooks(&ctx, &latest, &strings);

        self.host.milestones.mark_gui_frame_ready();
    }

    fn request_close_documents(
        &mut self,
        ctx: &Context,
        state: &AppState,
        ids: Vec<u64>,
        quit_after: bool,
    ) {
        self.unsaved_dialog_state.request_auto_fit();
        self.pending_close_queue = ids;
        self.pending_close_quit = quit_after;
        self.pending_save_then_close_doc_id = None;
        self.advance_pending_close_queue(ctx, state);
    }

    fn advance_pending_close_queue(&mut self, ctx: &Context, state: &AppState) {
        while let Some(id) = self.pending_close_queue.first().copied() {
            let Some(doc) = state.documents.iter().find(|d| d.id == id) else {
                self.pending_close_queue.remove(0);
                continue;
            };
            if !doc.dirty {
                self.pending_close_queue.remove(0);
                self.dispatch(AppCommand::CloseDocument { id });
                continue;
            }
            // Dirty document — stop and let `render_unsaved_close_dialog` prompt the user.
            break;
        }
        if self.pending_close_queue.is_empty() && self.pending_close_quit {
            self.pending_close_quit = false;
            self.confirmed_quit = true;
            let _ = self.host.quit_tx.send(true);
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn render_tab_context_menu(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        let Some((target_id, menu_pos)) = self.tab_context_menu else {
            return;
        };
        let Some(target_idx) = state.documents.iter().position(|d| d.id == target_id) else {
            self.tab_context_menu = None;
            return;
        };

        let has_others = state.documents.len() > 1;
        let has_right = target_idx + 1 < state.documents.len();
        let has_saved = state.documents.iter().any(|d| !d.dirty);

        let mut close_menu = ctx.input(|i| i.key_pressed(Key::Escape));
        let mut ids_to_close: Option<Vec<u64>> = None;

        let area_resp = egui::Area::new(egui::Id::unique("doc_tab_ctx_menu"))
            .fixed_pos(menu_pos)
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(184.0);
                    ui.spacing_mut().item_spacing = Vec2::ZERO;
                    if sharp_menu_item(ui, s.close_tab, Some("Ctrl+W")) {
                        ids_to_close = Some(vec![target_id]);
                        close_menu = true;
                    }
                    ui.add_enabled_ui(has_others, |ui| {
                        if sharp_menu_item(ui, s.tab_close_others, None) {
                            ids_to_close = Some(
                                state
                                    .documents
                                    .iter()
                                    .filter(|d| d.id != target_id)
                                    .map(|d| d.id)
                                    .collect(),
                            );
                            close_menu = true;
                        }
                    });
                    ui.add_enabled_ui(has_right, |ui| {
                        if sharp_menu_item(ui, s.tab_close_right, None) {
                            ids_to_close = Some(
                                state.documents[target_idx + 1..]
                                    .iter()
                                    .map(|d| d.id)
                                    .collect(),
                            );
                            close_menu = true;
                        }
                    });
                    sharp_menu_separator(ui);
                    ui.add_enabled_ui(has_saved, |ui| {
                        if sharp_menu_item(ui, s.tab_close_saved, None) {
                            ids_to_close = Some(
                                state
                                    .documents
                                    .iter()
                                    .filter(|d| !d.dirty)
                                    .map(|d| d.id)
                                    .collect(),
                            );
                            close_menu = true;
                        }
                    });
                    if sharp_menu_item(ui, s.menu_close_all, Some("Ctrl+Alt+W")) {
                        ids_to_close = Some(state.documents.iter().map(|d| d.id).collect());
                        close_menu = true;
                    }
                });
            });

        if !close_menu
            && ctx.input(|i| i.pointer.any_pressed())
            && ctx
                .input(|i| i.pointer.interact_pos())
                .is_some_and(|p| !area_resp.response.rect.contains(p))
        {
            close_menu = true;
        }

        if close_menu {
            self.tab_context_menu = None;
        }
        if let Some(ids) = ids_to_close
            && !ids.is_empty()
        {
            self.request_close_documents(ctx, state, ids, false);
        }
    }

    fn render_unsaved_close_dialog(&mut self, ctx: &Context, state: &AppState, s: &Strings) {
        if self.pending_save_then_close_doc_id.is_some() {
            return;
        }
        let Some(doc_id) = self.pending_close_queue.first().copied() else {
            return;
        };
        let Some(doc) = state.documents.iter().find(|d| d.id == doc_id && d.dirty) else {
            self.advance_pending_close_queue(ctx, state);
            return;
        };

        let dirty_remaining = self
            .pending_close_queue
            .iter()
            .filter(|&&id| state.documents.iter().any(|d| d.id == id && d.dirty))
            .count();

        let out = show_unsaved_close_dialog(
            ctx,
            &mut self.unsaved_dialog_state,
            &doc.title,
            dirty_remaining,
            s,
        );

        let action_cancel = out.cancel;
        let action_save = out.save;
        let action_discard = out.discard;
        let action_discard_all = out.discard_all;

        if action_cancel {
            self.pending_close_queue.clear();
            self.pending_close_quit = false;
            self.pending_save_then_close_doc_id = None;
        } else if action_discard_all {
            let ids = std::mem::take(&mut self.pending_close_queue);
            for id in ids {
                self.dispatch(AppCommand::CloseDocument { id });
            }
            if self.pending_close_quit {
                self.pending_close_quit = false;
                self.confirmed_quit = true;
                let _ = self.host.quit_tx.send(true);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        } else if action_discard {
            self.pending_close_queue.remove(0);
            self.dispatch(AppCommand::CloseDocument { id: doc_id });
            self.advance_pending_close_queue(ctx, state);
        } else if action_save {
            if let Some(p) = doc.file_path.as_deref() {
                self.save_document_to_ora(doc, Path::new(p));
                self.pending_close_queue.remove(0);
                self.dispatch(AppCommand::CloseDocument { id: doc_id });
                self.advance_pending_close_queue(ctx, state);
            } else {
                self.pending_save_then_close_doc_id = Some(doc_id);
                self.trigger_save_ora_dialog(ctx, doc);
            }
        }
    }

    fn render_about_dialog(&mut self, ctx: &Context, s: &Strings) {
        if !self.about_open {
            return;
        }
        if show_about_dialog(
            ctx,
            &mut self.about_dialog_state,
            env!("CARGO_PKG_VERSION"),
            s,
        ) {
            self.about_open = false;
        }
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

fn parse_hex_rgb(input: &str) -> Option<[u8; 3]> {
    let s = input.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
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

fn map_tool_icon(tool: ToolId) -> PainterIcon {
    match tool {
        ToolId::Move => PainterIcon::Move,
        ToolId::MarqueeRect => PainterIcon::MarqueeRect,
        ToolId::Lasso => PainterIcon::Lasso,
        ToolId::MagicWand => PainterIcon::MagicWand,
        ToolId::Crop => PainterIcon::Crop,
        ToolId::Eyedropper => PainterIcon::Eyedropper,
        ToolId::Brush => PainterIcon::Brush,
        ToolId::Eraser => PainterIcon::Eraser,
        ToolId::Fill => PainterIcon::FillBucket,
        ToolId::Gradient => PainterIcon::Gradient,
        ToolId::Clone => PainterIcon::CloneStamp,
        ToolId::Blur => PainterIcon::BlurDrop,
        ToolId::Dodge => PainterIcon::DodgeSun,
        ToolId::SelectShape => PainterIcon::SelectShape,
        ToolId::Pen => PainterIcon::PenTool,
        ToolId::Text => PainterIcon::TextTool,
        ToolId::Shape => PainterIcon::ShapeTool,
        ToolId::Hand => PainterIcon::HandPan,
        ToolId::RotateView => PainterIcon::RotateView,
        ToolId::Zoom => PainterIcon::ZoomLens,
    }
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

fn rgb_to_cmyk(rgb: [u8; 3]) -> [f32; 4] {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
    let k = 1.0 - r.max(g).max(b);
    if k >= 0.9999 {
        return [0.0, 0.0, 0.0, 100.0];
    }
    let inv = 1.0 - k;
    let c = ((1.0 - r - k) / inv * 100.0).round().clamp(0.0, 100.0);
    let m = ((1.0 - g - k) / inv * 100.0).round().clamp(0.0, 100.0);
    let y = ((1.0 - b - k) / inv * 100.0).round().clamp(0.0, 100.0);
    [c, m, y, (k * 100.0).round().clamp(0.0, 100.0)]
}

fn cmyk_to_rgb(c_pct: f32, m_pct: f32, y_pct: f32, k_pct: f32) -> [u8; 3] {
    let c = (c_pct / 100.0).clamp(0.0, 1.0);
    let m = (m_pct / 100.0).clamp(0.0, 1.0);
    let y = (y_pct / 100.0).clamp(0.0, 1.0);
    let k = (k_pct / 100.0).clamp(0.0, 1.0);
    let r = ((1.0 - c) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
    let g = ((1.0 - m) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
    let b = ((1.0 - y) * (1.0 - k) * 255.0).round().clamp(0.0, 255.0) as u8;
    [r, g, b]
}

fn map_layer_kind_icon(kind: LayerNodeKind) -> PainterIcon {
    match kind {
        LayerNodeKind::Paint => PainterIcon::Brush,
        LayerNodeKind::Vector => PainterIcon::PenTool,
        LayerNodeKind::Group => PainterIcon::Folder,
        LayerNodeKind::Fill => PainterIcon::FillBucket,
        LayerNodeKind::Clone => PainterIcon::CloneStamp,
        LayerNodeKind::Filter => PainterIcon::Sliders,
        LayerNodeKind::File => PainterIcon::OpenFile,
        LayerNodeKind::TransparencyMask
        | LayerNodeKind::FilterMask
        | LayerNodeKind::TransformMask
        | LayerNodeKind::SelectionMask => PainterIcon::Mask,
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

/// Composite the fully-evaluated `source` RGBA over the raw `target` layer buffer.
///
/// The target's masks/effects have already been baked into `target`; its opacity/blend stay in
/// the merged layer metadata. `clip_alpha` applies a clipped source's inherited alpha, and
/// `blend_mode` is the source layer's blend mode against the target (not transparency).
fn composite_layers_below_with_source(
    target: &[u8],
    source: &[u8],
    clip_alpha: Option<&[u8]>,
    blend_mode: BlendMode,
) -> Vec<u8> {
    use painter_core::engine::blend::composite_stroke_pixel;

    let mut merged = target.to_vec();
    for (index, (dst, src)) in merged
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(source.as_chunks::<4>().0)
        .enumerate()
    {
        let mut sa = f32::from(src[3]) / 255.0;
        if let Some(clip) = clip_alpha {
            sa *= f32::from(clip.get(index * 4 + 3).copied().unwrap_or(0)) / 255.0;
        }
        if sa <= 0.0001 {
            continue;
        }
        *dst = composite_stroke_pixel(*dst, [src[0], src[1], src[2]], sa, blend_mode, false, false);
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use fw_observe::DebugRouter;
    use painter_host::{default_identity, start_host};

    #[test]
    fn flatten_and_rasterize_restore_layers_in_one_undo_step() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let tmp = std::env::temp_dir().join(format!("photon-layer-stack-{}", std::process::id()));
        let (identity, paths) =
            default_identity(Some("sandbox"), Some(tmp.clone()), Some("layer-stack")).unwrap();
        let host =
            start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
        let ctx = Context::default();
        let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);
        let mut vector = LayerItem::new_of_kind(1, LayerNodeKind::Vector, "Vector", None);
        vector.opacity_pct = 75;
        let mask = LayerItem::new_of_kind(2, LayerNodeKind::TransparencyMask, "Mask", Some(1));
        let mut hidden = LayerItem::new_of_kind(3, LayerNodeKind::Paint, "Hidden", None);
        hidden.visible = false;
        app.dispatch(AppCommand::OpenDocument {
            title: "Layer operations".into(),
            width: 8,
            height: 8,
            dpi: 144,
            file_path: None,
            import_path: None,
            background_rgba: Some([0; 4]),
            layers: vec![vector, mask, hidden],
        });
        let original = app.host.core.latest_snapshot();
        let doc = original.active_document().unwrap();
        let id = doc.layers[0].id;
        app.dispatch(AppCommand::SelectLayer { id });
        let original = app.host.core.latest_snapshot();
        let doc = original.active_document().unwrap();
        let item = VectorShapeItem::from_rect(
            1,
            1.0,
            1.0,
            6.0,
            6.0,
            0.0,
            Some([255, 0, 0, 255]),
            None,
            0.0,
        );
        app.restore_vector_layer_snapshot(id, 8, 8, vec![item.clone()]);
        app.layer_pixels
            .insert(doc.layers[1].id, (8, 8, [128, 128, 128, 255].repeat(64)));
        app.layer_pixels
            .insert(doc.layers[2].id, (8, 8, [0, 255, 0, 255].repeat(64)));
        let original_composite = app.layer_effect_composite(doc);
        assert_eq!(
            &original_composite[(3 * 8 + 3) * 4..][..4],
            &[255, 0, 0, 96]
        );

        app.rasterize_layer(doc, "Rasterize Layer");
        let rasterized = app.host.core.latest_snapshot();
        let paint = rasterized.active_document().unwrap();
        assert_eq!(paint.layers[0].kind, LayerNodeKind::Paint);
        assert_eq!(paint.layers[1..], doc.layers[1..]);
        assert_eq!(app.layer_effect_composite(paint), original_composite);
        assert!(!app.vector_layers.contains_key(&id));
        app.undo_active_doc(&rasterized);
        let restored = app.host.core.latest_snapshot();
        assert_eq!(restored.active_document().unwrap().layers, doc.layers);
        assert_eq!(app.vector_layers[&id], vec![item]);
        app.redo_active_doc(&restored);
        let rasterized = app.host.core.latest_snapshot();
        assert_eq!(rasterized.active_document().unwrap().layers, paint.layers);
        app.undo_active_doc(&rasterized);

        app.flatten_image(doc, "Flatten Image", "Flattened");
        let flattened = app.host.core.latest_snapshot();
        let flat = flattened.active_document().unwrap();
        assert_eq!((flat.width, flat.height, flat.dpi), (8, 8, 144));
        assert_eq!(flat.layers.len(), 1);
        assert_eq!(app.layer_pixels[&id].2, original_composite);
        assert!(!app.layer_pixels.contains_key(&doc.layers[1].id));
        app.undo_active_doc(&flattened);
        let restored = app.host.core.latest_snapshot();
        assert_eq!(restored.active_document().unwrap().layers, doc.layers);
        assert_eq!(
            app.layer_effect_composite(restored.active_document().unwrap()),
            original_composite
        );
        app.redo_active_doc(&restored);
        assert_eq!(
            app.host
                .core
                .latest_snapshot()
                .active_document()
                .unwrap()
                .layers,
            flat.layers
        );
        assert_eq!(app.layer_pixels[&id].2, original_composite);
        drop(app);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn flatten_clears_mask_badge_and_is_single_undo() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let tmp = std::env::temp_dir().join(format!(
            "photon_painter_flatten_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let (identity, paths) =
            default_identity(Some("sandbox"), Some(tmp.clone()), Some("flatten")).unwrap();
        let host =
            start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
        let ctx = Context::default();
        let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

        let mut base = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Base", None);
        base.has_mask = true;
        let mask = LayerItem::new_of_kind(2, LayerNodeKind::TransparencyMask, "Mask", Some(1));
        app.dispatch(AppCommand::OpenDocument {
            title: "Flatten".into(),
            width: 8,
            height: 8,
            dpi: 72,
            file_path: None,
            import_path: None,
            background_rgba: Some([0; 4]),
            layers: vec![base, mask],
        });
        let state = app.host.core.latest_snapshot();
        let doc = state.active_document().unwrap();
        let [base, mask] = &doc.layers[..] else {
            panic!("expected base and mask");
        };
        app.layer_pixels
            .insert(base.id, (8, 8, [10, 20, 30, 255].repeat(64)));
        app.layer_pixels
            .insert(mask.id, (8, 8, [128, 128, 128, 255].repeat(64)));
        let expected = app.layer_effect_composite(doc);

        app.flatten_image(doc, "Flatten Image", "Flattened");
        let flat_state = app.host.core.latest_snapshot();
        let flat = flat_state.active_document().unwrap();
        assert_eq!(flat.layers.len(), 1);
        assert_eq!(flat.layers[0].kind, LayerNodeKind::Paint);
        assert!(!flat.layers[0].has_mask);
        assert!(flat.layers[0].mask_effect.is_none());
        assert_eq!(app.layer_pixels[&flat.layers[0].id].2, expected);

        app.undo_active_doc(&flat_state);
        let restored = app.host.core.latest_snapshot();
        assert_eq!(restored.active_document().unwrap().layers, doc.layers);
        assert!(restored.active_document().unwrap().layers[0].has_mask);
        drop(app);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn merge_down_rasterizes_vector_sources_and_round_trips_history() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let tmp = std::env::temp_dir().join(format!(
            "photon_painter_merge_down_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let (identity, paths) =
            default_identity(Some("sandbox"), Some(tmp.clone()), Some("merge-down")).unwrap();
        let host =
            start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
        let ctx = Context::default();
        let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

        let mut target = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Base", None);
        target.opacity_pct = 80;
        target.has_mask = true;
        target.blend_mode = BlendMode::Multiply;
        let mut mask = LayerItem::new_of_kind(2, LayerNodeKind::TransparencyMask, "Mask", Some(1));
        mask.opacity_pct = 50;
        let vector = LayerItem::new_of_kind(3, LayerNodeKind::Vector, "Vector", None);
        app.dispatch(AppCommand::OpenDocument {
            title: "Merge down".into(),
            width: 8,
            height: 8,
            dpi: 72,
            file_path: None,
            import_path: None,
            background_rgba: Some([0; 4]),
            layers: vec![vector, target, mask],
        });
        let state = app.host.core.latest_snapshot();
        let doc = state.active_document().unwrap();
        let [vector, target, mask] = &doc.layers[..] else {
            panic!("expected vector, target and mask");
        };
        let shape = VectorShapeItem::from_rect(
            9,
            1.0,
            1.0,
            6.0,
            6.0,
            0.0,
            Some([255, 0, 0, 255]),
            None,
            0.0,
        );
        // Target shows a mask badge while the mask row exists; merging bakes the mask into the
        // target pixels and removes the mask row, so the badge must not linger as a phantom.
        app.restore_vector_layer_snapshot(vector.id, 8, 8, vec![shape.clone()]);
        app.layer_pixels
            .insert(target.id, (8, 8, [0, 0, 255, 255].repeat(64)));
        app.layer_pixels
            .insert(mask.id, (8, 8, [128, 128, 128, 255].repeat(64)));
        let expected = app.layer_effect_composite(doc);
        assert_eq!(&expected[(3 * 8 + 3) * 4..][..4], &[255, 0, 0, 255]);
        assert_eq!(&expected[(7 * 8 + 7) * 4..][..4], &[0, 0, 255, 154]);

        app.merge_layer_down_with_pixels(&state, vector.id);
        let merged_state = app.host.core.latest_snapshot();
        let merged = merged_state.active_document().unwrap();
        // The target's mask row is baked into the merged pixels and removed with the source.
        assert_eq!(merged.layers.len(), 1);
        assert_eq!(merged.layers[0].id, target.id);
        assert_eq!(merged.layers[0].kind, LayerNodeKind::Paint);
        assert_eq!(merged.layers[0].name, "Base");
        assert_eq!(merged.layers[0].opacity_pct, 80);
        assert_eq!(merged.layers[0].blend_mode, BlendMode::Multiply);
        assert!(!merged.layers[0].has_mask);
        assert_eq!(merged.active_layer_id, target.id);
        let merged_composite = app.layer_effect_composite(merged);
        // The source is no longer masked by the target's mask; it only inherits the target's
        // opacity (80%), which stays on the merged layer.
        assert_eq!(&merged_composite[(3 * 8 + 3) * 4..][..4], &[255, 0, 0, 204]);
        assert_eq!(&merged_composite[(7 * 8 + 7) * 4..][..4], &[0, 0, 255, 154]);
        assert!(!app.vector_layers.contains_key(&vector.id));
        assert!(!app.layer_pixels.contains_key(&mask.id));

        app.undo_active_doc(&merged_state);
        let restored = app.host.core.latest_snapshot();
        assert_eq!(restored.active_document().unwrap().layers, doc.layers);
        assert_eq!(app.vector_layers[&vector.id], vec![shape]);
        assert_eq!(
            app.layer_effect_composite(restored.active_document().unwrap()),
            expected
        );

        app.redo_active_doc(&restored);
        let redone = app.host.core.latest_snapshot();
        assert_eq!(redone.active_document().unwrap().layers, merged.layers);
        assert_eq!(
            app.layer_effect_composite(redone.active_document().unwrap()),
            merged_composite
        );
        drop(app);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn merge_visible_is_one_undoable_step_and_keeps_vectors() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let tmp = std::env::temp_dir().join(format!(
            "photon_painter_merge_visible_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let (identity, paths) =
            default_identity(Some("sandbox"), Some(tmp.clone()), Some("merge-visible")).unwrap();
        let host =
            start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
        let ctx = Context::default();
        let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);
        let paint = LayerItem::new_of_kind(1, LayerNodeKind::Paint, "Bars", None);
        let hidden = {
            let mut layer = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Hidden", None);
            layer.visible = false;
            layer
        };
        let vector = LayerItem::new_of_kind(3, LayerNodeKind::Vector, "Shapes", None);
        app.dispatch(AppCommand::OpenDocument {
            title: "Merge visible".into(),
            width: 8,
            height: 8,
            dpi: 72,
            file_path: None,
            import_path: None,
            background_rgba: Some([0; 4]),
            layers: vec![paint, hidden, vector],
        });
        let state = app.host.core.latest_snapshot();
        let doc = state.active_document().unwrap();
        let [paint, hidden, vector] = &doc.layers[..] else {
            panic!("expected three source layers");
        };
        let mut bars = vec![0u8; 8 * 8 * 4];
        for y in 0..8 {
            for x in 0..4 {
                let off = (y * 8 + x) * 4;
                bars[off..off + 4].copy_from_slice(&[0, 200, 0, 255]);
            }
        }
        app.layer_pixels.insert(paint.id, (8, 8, bars));
        app.layer_pixels
            .insert(hidden.id, (8, 8, [255, 255, 0, 255].repeat(64)));
        let shape = VectorShapeItem::from_rect(
            5,
            5.0,
            5.0,
            2.0,
            2.0,
            0.0,
            Some([255, 0, 0, 255]),
            None,
            0.0,
        );
        app.restore_vector_layer_snapshot(vector.id, 8, 8, vec![shape.clone()]);
        let expected = app.layer_effect_composite(doc);
        assert_eq!(&expected[..4], &[0, 200, 0, 255]);

        app.merge_visible_layers(&state);
        let merged_state = app.host.core.latest_snapshot();
        let merged = merged_state.active_document().unwrap();
        // Hidden layers survive Merge Visible; only the visible roots are collapsed.
        assert_eq!(merged.layers.len(), 2);
        assert_eq!(merged.layers[0].id, paint.id);
        assert_eq!(merged.layers[0].kind, LayerNodeKind::Paint);
        assert_eq!(merged.layers[0].name, "Merged Visible");
        assert_eq!(merged.layers[1].id, hidden.id);
        assert_eq!(merged.active_layer_id, merged.layers[0].id);
        assert_eq!(app.layer_pixels[&merged.layers[0].id].2, expected);
        assert_eq!(
            app.layer_pixels[&hidden.id].2,
            [255, 255, 0, 255].repeat(64)
        );
        assert!(!app.vector_layers.contains_key(&vector.id));

        app.undo_active_doc(&merged_state);
        let restored = app.host.core.latest_snapshot();
        assert_eq!(restored.active_document().unwrap().layers, doc.layers);
        assert_eq!(app.vector_layers[&vector.id], vec![shape]);
        assert_eq!(
            app.layer_effect_composite(restored.active_document().unwrap()),
            expected
        );

        app.redo_active_doc(&restored);
        let redone = app.host.core.latest_snapshot();
        assert_eq!(redone.active_document().unwrap().layers, merged.layers);
        assert_eq!(app.layer_pixels[&merged.layers[0].id].2, expected);
        drop(app);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn merge_down_handles_nested_group_fill_and_group_targets() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let tmp = std::env::temp_dir().join(format!(
            "photon_painter_merge_down_targets_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let (identity, paths) = default_identity(
            Some("sandbox"),
            Some(tmp.clone()),
            Some("merge-down-targets"),
        )
        .unwrap();
        let host =
            start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
        let ctx = Context::default();
        let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

        // 1) Nested group: the source's Multiply blend is applied against the target, not lost
        //    against transparency, and the merged layer stays inside the group.
        let group = LayerItem::new_of_kind(1, LayerNodeKind::Group, "Group", None);
        let mut source = LayerItem::new_of_kind(3, LayerNodeKind::Paint, "Source", Some(1));
        source.blend_mode = BlendMode::Multiply;
        let target = LayerItem::new_of_kind(2, LayerNodeKind::Paint, "Target", Some(1));
        app.dispatch(AppCommand::OpenDocument {
            title: "Nested".into(),
            width: 8,
            height: 8,
            dpi: 72,
            file_path: None,
            import_path: None,
            background_rgba: Some([0; 4]),
            layers: vec![group, source, target],
        });
        let state = app.host.core.latest_snapshot();
        let doc = state.active_document().unwrap();
        let [group, source, target] = &doc.layers[..] else {
            panic!("expected group, source and target");
        };
        app.layer_pixels
            .insert(source.id, (8, 8, [255, 0, 0, 255].repeat(64)));
        app.layer_pixels
            .insert(target.id, (8, 8, [0, 0, 255, 255].repeat(64)));
        assert_eq!(&app.layer_effect_composite(doc)[..4], &[0, 0, 0, 255]);

        app.merge_layer_down_with_pixels(&state, source.id);
        let merged_state = app.host.core.latest_snapshot();
        let merged_doc = merged_state.active_document().unwrap();
        assert_eq!(merged_doc.layers.len(), 2);
        assert_eq!(merged_doc.layers[0].id, group.id);
        let merged = &merged_doc.layers[1];
        assert_eq!(merged.id, target.id);
        assert_eq!(merged.parent_id, Some(group.id));
        assert_eq!(merged.kind, LayerNodeKind::Paint);
        assert_eq!(&app.layer_pixels[&merged.id].2[..4], &[0, 0, 0, 255]);
        assert!(!app.layer_pixels.contains_key(&source.id));

        // 2) Fill target: its generated pixels are rasterized instead of being read as transparent.
        let mut fill = LayerItem::new_of_kind(10, LayerNodeKind::Fill, "Fill", None);
        fill.fill_rgba = Some([0, 255, 0, 255]);
        let src = LayerItem::new_of_kind(11, LayerNodeKind::Paint, "Src", None);
        app.dispatch(AppCommand::OpenDocument {
            title: "Fill".into(),
            width: 8,
            height: 8,
            dpi: 72,
            file_path: None,
            import_path: None,
            background_rgba: Some([0; 4]),
            layers: vec![src, fill],
        });
        let state = app.host.core.latest_snapshot();
        let doc = state.active_document().unwrap();
        let [src, _fill] = &doc.layers[..] else {
            panic!("expected src and fill");
        };
        app.layer_pixels
            .insert(src.id, (8, 8, [255, 0, 0, 255].repeat(64)));
        app.merge_layer_down_with_pixels(&state, src.id);
        let merged_state = app.host.core.latest_snapshot();
        let merged_doc = merged_state.active_document().unwrap();
        assert_eq!(merged_doc.layers.len(), 1);
        assert_eq!(merged_doc.layers[0].kind, LayerNodeKind::Paint);
        assert!(merged_doc.layers[0].fill_rgba.is_none());
        assert_eq!(
            &app.layer_pixels[&merged_doc.layers[0].id].2[..4],
            &[255, 0, 0, 255]
        );

        // 3) Group target: the group's children are rasterized with the source instead of lost.
        let group = LayerItem::new_of_kind(20, LayerNodeKind::Group, "Target Group", None);
        let child = LayerItem::new_of_kind(21, LayerNodeKind::Paint, "Child", Some(20));
        let src = LayerItem::new_of_kind(22, LayerNodeKind::Paint, "Src", None);
        app.dispatch(AppCommand::OpenDocument {
            title: "Group target".into(),
            width: 8,
            height: 8,
            dpi: 72,
            file_path: None,
            import_path: None,
            background_rgba: Some([0; 4]),
            layers: vec![src, group, child],
        });
        let state = app.host.core.latest_snapshot();
        let doc = state.active_document().unwrap();
        let [src, _group, child] = &doc.layers[..] else {
            panic!("expected src, group and child");
        };
        app.layer_pixels
            .insert(src.id, (8, 8, [255, 0, 0, 255].repeat(64)));
        app.layer_pixels
            .insert(child.id, (8, 8, [0, 0, 255, 255].repeat(64)));
        app.merge_layer_down_with_pixels(&state, src.id);
        let merged_state = app.host.core.latest_snapshot();
        let merged_doc = merged_state.active_document().unwrap();
        assert_eq!(merged_doc.layers.len(), 1);
        assert_eq!(merged_doc.layers[0].kind, LayerNodeKind::Paint);
        assert_eq!(
            &app.layer_pixels[&merged_doc.layers[0].id].2[..4],
            &[255, 0, 0, 255]
        );
        drop(app);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn duplicate_group_copies_raster_vectors_and_masks_and_round_trips_history() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let tmp = std::env::temp_dir().join(format!(
            "photon_painter_duplicate_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let (identity, paths) =
            default_identity(Some("sandbox"), Some(tmp.clone()), Some("duplicate")).unwrap();
        let host =
            start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
        let ctx = Context::default();
        let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);
        let mut shape = VectorShapeItem::from_rect(
            20,
            2.0,
            2.0,
            4.0,
            4.0,
            0.0,
            Some([12, 34, 56, 255]),
            None,
            0.0,
        );
        shape.opacity_pct = 64;
        let source = [
            LayerItem::new_of_kind(101, LayerNodeKind::Group, "Group", None),
            LayerItem::new_of_kind(102, LayerNodeKind::Paint, "Paint", Some(101)),
            LayerItem::new_of_kind(103, LayerNodeKind::FilterMask, "Blur", Some(102)),
            LayerItem::new_of_kind(104, LayerNodeKind::Vector, "Vector", Some(101)),
        ];
        app.dispatch(AppCommand::OpenDocument {
            title: "Duplication".into(),
            width: 8,
            height: 8,
            dpi: 72,
            file_path: None,
            import_path: None,
            background_rgba: None,
            layers: source.into(),
        });
        let state = app.host.core.latest_snapshot();
        let doc = state.active_document().unwrap();
        let [group, paint, mask, vector] = &doc.layers[..] else {
            panic!("expected four source layers");
        };
        assert_eq!(mask.parent_id, Some(paint.id));
        let original_pixels = [5, 10, 20, 255].repeat(64);
        app.layer_pixels
            .insert(paint.id, (8, 8, original_pixels.clone()));
        app.next_vector_item_id = 21;
        app.restore_vector_layer_snapshot(vector.id, 8, 8, vec![shape.clone()]);

        let copy_id = app.duplicate_layer_with_pixels(group.id).unwrap();
        let duplicated = app.host.core.latest_snapshot();
        let copied = duplicated.active_document().unwrap();
        let [copied_group, copied_paint, copied_mask, copied_vector] = &copied.layers[..4] else {
            unreachable!();
        };
        assert_eq!(copied_group.id, copy_id);
        assert_eq!(copied_mask.parent_id, Some(copied_paint.id));
        assert_eq!(app.layer_pixels[&copied_paint.id].2, original_pixels);
        let copy_shape = &app.vector_layers[&copied_vector.id][0];
        assert_ne!(copy_shape.id, shape.id);
        assert_eq!(copy_shape.opacity_pct, shape.opacity_pct);

        app.undo_active_doc(&duplicated);
        let undone = app.host.core.latest_snapshot();
        assert_eq!(undone.active_document().unwrap().layers, doc.layers);
        assert!(!app.vector_layers.contains_key(&copied_vector.id));

        app.redo_active_doc(&undone);
        let redone = app.host.core.latest_snapshot();
        let reopened = redone.active_document().unwrap();
        assert_eq!(reopened.layers, copied.layers);
        assert_eq!(app.layer_pixels[&copied_paint.id].2, original_pixels);

        let path = tmp.join("layers.ora");
        app.save_document_to_ora(reopened, &path);
        app.open_path_into_workspace(&path);
        let loaded = app.host.core.latest_snapshot();
        let recent_path = path.canonicalize().unwrap();
        assert_eq!(
            load_recent_files(&app.host.paths.config_dir),
            vec![recent_path.clone()]
        );
        app.open_recent_file(&recent_path, &Strings::for_locale(UiLocale::En));
        let focused = app.host.core.latest_snapshot();
        assert_eq!(focused.documents.len(), loaded.documents.len());
        assert_eq!(focused.active_doc_id, loaded.active_doc_id);
        let loaded_doc = loaded.active_document().unwrap();
        assert_eq!(loaded_doc.layers.len(), 8);
        assert_eq!(
            loaded_doc.layers[2].parent_id,
            Some(loaded_doc.layers[1].id)
        );
        assert_eq!(loaded_doc.layers[2].mask_effect, copied_mask.mask_effect);
        assert_eq!(
            app.vector_layers[&loaded_doc.layers[3].id][0].opacity_pct,
            64
        );
        let vector_id = loaded_doc.layers[3].id;
        let mut frame = ctx.run_ui(egui::RawInput::default(), |_ui| {
            app.apply_image_size(
                &ctx,
                &loaded,
                16,
                16,
                ResampleFilter::Nearest,
                ImageResizeMode::Exact,
                [0; 4],
            );
        });
        frame.textures_delta.clear();
        let resized = app.host.core.latest_snapshot();
        assert_eq!(app.vector_layers[&vector_id][0].nodes[0].pos, [4.0, 4.0]);
        assert_eq!(
            (
                app.layer_pixels[&vector_id].0,
                app.layer_pixels[&vector_id].1
            ),
            (16, 16)
        );
        app.undo_active_doc(&resized);
        let restored = app.host.core.latest_snapshot();
        assert_eq!(app.vector_layers[&vector_id][0].nodes[0].pos, [2.0, 2.0]);
        assert_eq!(app.layer_pixels[&vector_id].0, 8);
        app.redo_active_doc(&restored);
        assert_eq!(app.vector_layers[&vector_id][0].nodes[0].pos, [4.0, 4.0]);
        drop(app);
        let _ = std::fs::remove_dir_all(tmp);
    }

    #[test]
    fn crop_apply_and_enter_do_not_panic() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let tmp =
            std::env::temp_dir().join(format!("photon_painter_crop_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (identity, paths) =
            default_identity(Some("sandbox"), Some(tmp.clone()), Some("crop1")).unwrap();
        let host =
            start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
        let ctx = Context::default();
        let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

        app.dispatch(AppCommand::SelectTool { tool: ToolId::Crop });
        let state = app.host.core.latest_snapshot();
        let doc = state.active_document().unwrap();
        app.crop_tool.ensure_doc(doc.id);
        app.crop_tool.rect = Some(PixelRect {
            x0: 100,
            y0: 100,
            x1: 500,
            y1: 400,
        });

        // 1. Test Apply path inside a full egui frame
        let mut out1 = ctx.run_ui(egui::RawInput::default(), |ui| {
            let s = Strings::for_locale(UiLocale::En);
            let st = app.host.core.latest_snapshot();
            let rect = app.crop_tool.rect.unwrap();
            app.apply_document_crop(ui.ctx(), &st, rect, "Crop");
            app.render_toolbar(ui, &st, &s);
            app.render_central_area(ui, &st, &s);
        });
        out1.textures_delta.clear();

        // 2. Test Enter shortcut path inside handle_shortcuts (ctx.input)
        let state2 = app.host.core.latest_snapshot();
        let doc2 = state2.active_document().unwrap();
        assert_eq!((doc2.width, doc2.height), (400, 300));
        app.crop_tool.ensure_doc(doc2.id);
        app.crop_tool.rect = Some(PixelRect {
            x0: 10,
            y0: 10,
            x1: 210,
            y1: 160,
        });
        let mut raw = egui::RawInput::default();
        raw.events.push(egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut out2 = ctx.run_ui(raw, |ui| {
            let s = Strings::for_locale(UiLocale::En);
            let st = app.host.core.latest_snapshot();
            app.handle_shortcuts(ui.ctx(), &st, &s);
            app.render_toolbar(ui, &st, &s);
            app.render_central_area(ui, &st, &s);
        });
        out2.textures_delta.clear();

        let state3 = app.host.core.latest_snapshot();
        let doc3 = state3.active_document().unwrap();
        assert_eq!((doc3.width, doc3.height), (200, 150));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn polygonal_lasso_with_space_pan_and_recovery_do_not_panic() {
        use fw_observe::DebugRouter;
        use painter_host::{default_identity, start_host};

        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let tmp = std::env::temp_dir().join(format!(
            "photon_painter_poly_space_test_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&tmp);
        let (identity, paths) =
            default_identity(Some("sandbox"), Some(tmp.clone()), Some("poly1")).unwrap();
        let host =
            start_host(rt.handle(), identity, paths, "gui", DebugRouter::headless()).unwrap();
        let ctx = Context::default();
        let mut app = PainterGuiApp::from_ctx(&ctx, rt.handle().clone(), host, true);

        app.lasso_polygonal_mode = true;
        app.dispatch(AppCommand::SelectTool {
            tool: ToolId::Lasso,
        });
        app.polygonal_lasso_points
            .extend([(100.0, 100.0), (220.0, 110.0), (180.0, 220.0)]);

        // Frame 1: press Space while polygonal lasso has active points
        let mut raw = egui::RawInput::default();
        raw.events.push(egui::Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut out1 = ctx.run_ui(raw, |ui| {
            app.render_frame(ui);
        });
        out1.textures_delta.clear();
        // Polygon points must survive Space press intact!
        assert_eq!(app.polygonal_lasso_points.len(), 3);

        // Frame 2: release Space and commit polygon cleanly
        let mut raw2 = egui::RawInput::default();
        raw2.events.push(egui::Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        raw2.events.push(egui::Event::Key {
            key: Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        });
        let mut out2 = ctx.run_ui(raw2, |ui| {
            app.render_frame(ui);
        });
        out2.textures_delta.clear();
        assert!(app.polygonal_lasso_points.is_empty());

        // Verify panic recovery helper resets transient state cleanly without losing documents
        app.polygonal_lasso_points.push((10.0, 10.0));
        app.recover_from_ui_panic("synthetic test panic".to_owned());
        assert!(app.polygonal_lasso_points.is_empty());
        assert!(!app.host.core.latest_snapshot().documents.is_empty());

        let _ = std::fs::remove_dir_all(&tmp);
    }
}
