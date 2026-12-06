//! Tier 2: Unified Sharp Studio UI Component Kit for Photon Painter.
//!
//! Pure UI primitives (`0%` `fw-*`, `0%` app-core):
//! - [`theme`]: Sharp (`CornerRadius::ZERO`) Studio Dark/Light/System theme
//! - [`fonts`]: Single-active embedded font manager (Noto Sans / Serif / Mono, 0 OS font scan)
//! - [`icons`]: 100% SVG icon registry with DPI-aware `resvg` rasterization & caching
//! - [`i18n`]: English & Vietnamese typed string catalog
//! - [`button`]: Unified sharp buttons, tool buttons, icon buttons & segmented controls
//! - [`dialog`]: Centered-title, draggable, bottom-right resizable, `%`-anchored, height-first modal dialog
//! - [`panel`]: Collapsible & tabbed seamless dock panels
//! - [`sidebar`]: Left Tool Rail & resizable right Dock Sidebar
//! - [`chrome`]: Menubar, Options Toolbar, Tab Bar, Status Bar, Scrubber, Color Cube, Swatches, Layer Row

pub mod blend_ui;
pub mod bottom_panel;
pub mod brush_studio;
pub mod brush_ui;
pub mod button;
pub mod canvas_view;
pub mod chrome;
pub mod color_panel;
pub mod color_picker;
pub mod color_range_ui;
pub mod dialog;
pub mod filter_ui;
pub mod fonts;
pub mod gradient_ui;
pub mod guides_ui;
pub mod i18n;
pub mod icons;
pub mod intent;
pub mod layer_style_ui;
pub mod liquify_ui;
pub mod menubar;
pub mod new_document;
pub mod options_toolbar_ui;
pub mod panel;
pub mod pattern_fill_ui;
pub mod plugin_canvas;
pub mod plugin_ui;
pub mod preferences_ui;
pub mod selection_modify_ui;
pub mod shortcuts;
pub mod sidebar;
pub mod size_ui;
pub mod status_bar;
pub mod stroke_selection_ui;
pub mod studio_dialogs;
pub mod theme;
pub mod tool_rail;
pub mod transform_each_ui;

pub use blend_ui::{
    BlendOptionsDialogState, BlendOptionsOutcome, UiBlendOrientation, UiBlendSpacingKind,
    show_blend_options_dialog,
};
pub use bottom_panel::{BottomDocInfo, BottomPanelProps, render_studio_bottom_panel};
pub use brush_studio::{
    BrushManagerDialogState, BrushManagerOutcome, BrushPresetEntry, BrushPresetRef,
    BrushStyleDialogState, BrushStyleModule, BrushStyleOutcome, UiArtRibbonBodyMode,
    UiArtRibbonImage, UiBrushBlendMode, UiBrushColorSource, UiBrushCustomTip, UiBrushSmoothing,
    UiBrushSpec, UiBrushTipShape, UserBrushPreset, brush_preset_dropdown,
    show_brush_manager_dialog, show_brush_style_dialog,
};
pub use brush_ui::{
    BrushPresetUiItem, brush_preset_picker, paint_brush_cursor_outline, paint_brush_tip_preview,
    paint_selection_marching_ants,
};
pub use button::{
    ButtonVariant, sharp_button, sharp_icon_button, sharp_segmented_control, sharp_tool_button,
    sharp_tool_button_flyout,
};
pub use canvas_view::{
    CanvasViewState, CanvasViewTransform, FIT_MARGIN_PX, PIXEL_GRID_MIN_ZOOM_PCT,
    StatusZoomOutcome, ZOOM_CLICK_SLOP_PX, ZOOM_DRAG_FACTOR_PER_PX, display_texture_filter,
    format_zoom_pct, next_zoom_ladder_step, normalized_angle, paint_compass_hud, paint_doc_quad,
    paint_dynamic_rulers, paint_full_texture_mesh, paint_pixel_grid, status_zoom_control,
};
pub use chrome::{
    ColorPickResult, ColorPickTarget, ColorWellOutcome, DocTabItem, KritaLayerRowOutcome,
    KritaLayerRowSpec, LayerRowOutcome, QuickBrushPopoverOutcome, QuickBrushPresetItem,
    TabBarOutcome, TabContextMenuOutcome, TabContextMenuProps, VectorSwatchOutcome,
    background_layer_row, color_channel_slider, color_cube_picker, document_tab_bar,
    fg_bg_swatch_pair, hsv_to_rgb, krita_layer_row, layer_row, layer_row_tinted,
    layer_row_tinted_resp, menubar_strip, rgb_to_hsv, sharp_dropdown, sharp_dropdown_tipped,
    sharp_inline_slider_row, sharp_menu, sharp_menu_item, sharp_menu_selectable_item,
    sharp_menu_selectable_item_shortcut, sharp_menu_separator, sharp_popup_frame, sharp_scrubber,
    sharp_section_frame, sharp_text_input, sharp_titled_section, sharp_toggle_section,
    sharp_value_toggle_button, show_quick_brush_popover_contents, show_tab_context_menu,
    status_bar_strip, toolbar_divider, toolbar_strip, vector_style_swatch_popup,
};
pub use color_panel::{
    ColorPanelProps, ColorPanelState, ColorPanelViewMode, cmyk_to_rgb, render_studio_color_panel,
    rgb_to_cmyk,
};
pub use color_picker::{
    ColorPickerDialogState, ColorPickerOutcome, ColorPickerPalette, ColorPickerTab,
    PATCHY_BASIC_COLORS, parse_picker_hex, show_color_picker_dialog,
};
pub use color_range_ui::{
    ColorRangeDialogOutcome, ColorRangeDialogState, ColorRangeLabels, show_color_range_dialog,
};
pub use dialog::{
    SharpDialogOutcome, SharpDialogSpec, SharpDialogState, setting_row, sharp_checkbox,
    sharp_modal_dialog, sharp_modal_dialog_with_left_footer,
    sharp_modal_dialog_with_left_footer_enabled,
};
pub use filter_ui::{
    ApplyTargetLabels, UiApplyTarget, UiChannelTarget, apply_target_bar, curves_editor_widget,
    levels_histogram_widget,
};
pub use fonts::{EmbeddedFont, EmbeddedFontManager, single_embedded_font_definitions};
pub use gradient_ui::{
    GradientEditorDialogState, GradientEditorOutcome, GradientManagerDialogState,
    GradientManagerOutcome, GradientPresetEntry, GradientPresetRef, UiGradientStop,
    UserGradientPreset, gradient_preset_dropdown, gradient_ramp_editor, gradient_swatch_button,
    paint_brush_size_hud, paint_eyedropper_ring, paint_gradient_swatch, paint_vector_nodes_overlay,
    show_gradient_editor_dialog, show_gradient_manager_dialog, sort_gradient_stops,
};
pub use guides_ui::{
    GridSnapDialogOutcome, GridSnapDialogState, NewGuideDialogOutcome, NewGuideDialogState,
    NewGuideTab, UiGridConfig, UiGridStyle, UiGuideLine, UiGuideOrientation, UiSmartGuideKind,
    UiSmartGuideSegment, UiSnapConfig, paint_configurable_grid, paint_smart_guides,
    paint_user_guides, show_grid_snap_dialog, show_new_guide_dialog,
};
pub use i18n::{Strings, UiLocale};
pub use icons::{PainterIcon, enable_svg_icons, paint_svg_icon, rasterize_svg_rgba};
pub use intent::{
    UiBlendPathOp, UiBlurMode, UiCloneMode, UiDocTransform, UiDodgeMode, UiEditPathSubMode,
    UiEyedropperSubMode, UiFilterKind, UiIntent, UiLassoMode, UiMagicWandMode, UiMaskKind,
    UiOneClickFilter, UiPanelKind, UiPathBooleanOp, UiPathMutation, UiPathOrderOp,
    UiPathSelectMode, UiSelectionModifyKind, UiShapeKind, UiThemeChoice, UiToolId, UiTransformMode,
};
pub use layer_style_ui::{
    LAYER_BLEND_MODE_LABELS, LayerStyleDialogState, LayerStyleOutcome, LayerStyleTab,
    UiBlendIfRange, show_layer_style_dialog,
};
pub use liquify_ui::{
    LiquifyAction, LiquifyCanvasEvent, LiquifyMeshGrid, LiquifyUiOutcome, LiquifyUiProps,
    LiquifyUiState, UiLiquifyTool, show_liquify_dialog,
};
pub use menubar::{
    MenuBarDocItem, MenuBarPluginAction, MenuBarPluginGroup, MenuBarProps, render_studio_menubar,
};
pub use new_document::{
    DocBgMode, DocBgPreset, DocBitDepth, DocColorModel, DocColorProfile, DocUnit,
    NewDocumentDialogState, NewDocumentDraft, NewDocumentOutcome, NewDocumentPersistence,
    PresetCategory, SavedDocumentPreset, format_bytes_human, format_size_label,
    preset_matches_search, show_new_document_dialog,
};
pub use options_toolbar_ui::{
    BrushScalarsOutcome, BrushScalarsUiProps, FillToolUiParams, MeasureMetrics, MeasureUnitUi,
    NavOptionsOutcome, SelectionOptionsUiState, SelectionToolbarOutcome, UiSelectionOp,
    UiSelectionToolKind, UiSymmetryMode, compute_measure_metrics,
    render_brush_scalars_and_symmetry_bar, render_eyedropper_options_bar, render_fill_options_bar,
    render_hand_options_bar, render_measure_options_bar, render_rotate_view_options_bar,
    render_selection_options_bar, render_zoom_options_bar,
};
pub use panel::{
    PanelTabSpec, dock_panel, dock_panel_flex, dock_panel_with_header_action, horizontal_spring,
    vertical_spring, vertical_spring_reserved,
};
pub use pattern_fill_ui::{
    DefinePatternDialogState, DefinePatternOutcome, EditFillDialogState, EditFillOutcome,
    UiEditFillContent, UiPatternEntry, show_define_pattern_dialog, show_edit_fill_dialog,
};
pub use plugin_canvas::{
    MaskTool, PREVIEW_MIN_INTERVAL, PluginCanvasOutcome, PluginCanvasState,
    show_plugin_canvas_dialog,
};
pub use preferences_ui::{
    PreferencesDialogOutcome, PreferencesDraft, UiAntiAliasingChoice, UiPrefTab,
    show_preferences_dialog,
};
pub use selection_modify_ui::{
    SelectionModifyDialogState, SelectionModifyOutcome, show_selection_modify_dialog,
};
pub use shortcuts::{
    ShortcutAction, ShortcutBinding, ShortcutContext, UiShortcutPreset, shortcut_label,
    shortcut_table, shortcut_triggered,
};
pub use sidebar::{
    dock_sidebar_right, dock_tool_rail_left, dock_tool_rail_left_with_toggle,
    tool_rail_group_divider,
};
pub use size_ui::{
    LORA_768_PRESETS, LORA_1024_PRESETS, PAPER_PRESETS, RATIO_PRESETS, STANDARD_SIZE_PRESETS,
    SizeBinding, SizeField, SizePresetItem, SizeUnit, TransformRotateHud, UiAnchor3x3, UiBgChoice,
    anchor_3x3_grid, color_preset_dropdown, compact_anchor_3x3, fit_ratio_to_grid, format_ratio,
    paint_crop_overlay, paint_transform_overlay, paint_transform_overlay_ex, parse_ratio_text,
    width_height_ratio_ui,
};
pub use status_bar::{StatusBarDocProps, StatusBarProps, render_studio_status_bar};
pub use stroke_selection_ui::{
    StrokeSelectionDialogState, StrokeSelectionOutcome, UiStrokeColorSource, UiStrokeDrawMode,
    UiStrokeFillMode, UiStrokePosition, show_stroke_selection_dialog,
};
pub use studio_dialogs::{
    CrashLogOutcome, UnsavedCloseOutcome, show_about_dialog, show_crash_log_dialog,
    show_shortcuts_dialog, show_unsaved_close_dialog,
};
pub use theme::{
    CONTROL_RADIUS, ICON_BTN_SIZE, SECTION_PAD_X, SECTION_PAD_Y, SharpThemeController, TOOLBAR_GAP,
    TOOLBAR_HEIGHT, sharp_palette,
};
pub use tool_rail::{ToolRailProps, render_studio_tool_rail, ui_shape_kind_label, ui_tool_icon};
pub use transform_each_ui::{
    TransformEachDialogState, TransformEachOutcome, show_transform_each_dialog,
};
