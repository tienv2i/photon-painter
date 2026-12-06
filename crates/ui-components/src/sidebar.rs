//! Seamless left Tool Rail and resizable right Dock Sidebar with 1px edge-to-edge dividers.

use egui::{
    Color32, CornerRadius, Frame, Margin, Painter, Panel, Pos2, Rect, Sense, Stroke, StrokeKind,
    Ui, Vec2,
};

use crate::button::sharp_icon_button;
use crate::chrome::{
    KritaLayerRowSpec, MaskEffectControls, VectorRowAction, background_layer_row,
    color_cube_picker, krita_layer_row, layer_mask_controls, layer_row_tinted_resp,
    sharp_dropdown_tipped, sharp_inline_slider_row, sharp_menu_item, sharp_menu_selectable_item,
    sharp_menu_separator, sharp_popup_frame, sharp_scrubber, sharp_text_input,
    sharp_value_toggle_button, vector_shape_row_menu,
};
use crate::color_picker::parse_picker_hex;
use crate::i18n::Strings;
use crate::icons::PainterIcon;
use crate::panel::vertical_spring_reserved;
use crate::theme::sharp_palette;

/// Render the seamless left vertical Tool Rail (1-column or 2-column width).
pub fn dock_tool_rail_left(ui: &mut Ui, two_columns: bool, add_contents: impl FnOnce(&mut Ui)) {
    let p = sharp_palette(ui.ctx());
    let width = if two_columns { 66.0 } else { 36.0 };
    Panel::left("painter_tool_rail")
        .resizable(false)
        .exact_size(width)
        .show_separator_line(false)
        .frame(
            Frame::NONE
                .fill(p.bg_surface)
                .inner_margin(Margin::symmetric(2, 3)),
        )
        .show(ui, |ui| {
            add_contents(ui);
            let clip = ui.clip_rect();
            let rx = ui.max_rect().right() + 2.0;
            ui.painter().line_segment(
                [
                    Pos2::new(rx - 0.5, clip.top()),
                    Pos2::new(rx - 0.5, clip.bottom()),
                ],
                Stroke::new(1.0, p.border),
            );
        });
}

fn paint_double_chevrons(painter: &Painter, center: Pos2, collapse: bool, color: egui::Color32) {
    let stroke = Stroke::new(1.25, color);
    for offset_x in [-2.5_f32, 2.5_f32] {
        let (tail_x, tip_x) = if collapse {
            (center.x + offset_x + 1.5, center.x + offset_x - 1.5)
        } else {
            (center.x + offset_x - 1.5, center.x + offset_x + 1.5)
        };
        painter.line_segment(
            [
                Pos2::new(tail_x, center.y - 3.0),
                Pos2::new(tip_x, center.y),
            ],
            stroke,
        );
        painter.line_segment(
            [
                Pos2::new(tip_x, center.y),
                Pos2::new(tail_x, center.y + 3.0),
            ],
            stroke,
        );
    }
}

/// Render the seamless left vertical Tool Rail with a top `18px` 1-col / 2-col toggle strip,
/// a scrollable middle tool list, and a pinned bottom section separated by a `1px` divider.
/// Returns `true` when the top toggle button is clicked.
pub fn dock_tool_rail_left_with_toggle(
    ui: &mut Ui,
    two_columns: bool,
    toggle_tooltip: &str,
    bottom_reserved_height: f32,
    add_tools: impl FnOnce(&mut Ui),
    add_bottom: impl FnOnce(&mut Ui),
) -> bool {
    let p = sharp_palette(ui.ctx());
    let width = if two_columns { 66.0 } else { 36.0 };
    let mut toggled = false;

    Panel::left("painter_tool_rail")
        .resizable(false)
        .exact_size(width)
        .show_separator_line(false)
        .frame(Frame::NONE.fill(p.bg_surface).inner_margin(Margin::ZERO))
        .show(ui, |ui| {
            let full_rect = ui.max_rect();
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            // Top 18px full-width sharp strip with vector-drawn double chevrons + 1px divider
            let (toggle_rect, toggle_resp) =
                ui.allocate_exact_size(Vec2::new(full_rect.width(), 18.0), Sense::click());
            if ui.is_rect_visible(toggle_rect) {
                let bg = if toggle_resp.is_pointer_button_down_on() {
                    p.bg_pressed
                } else if toggle_resp.hovered() {
                    p.bg_hover
                } else {
                    p.bg_elevated
                };
                let fg = if toggle_resp.hovered() || toggle_resp.is_pointer_button_down_on() {
                    p.text_primary
                } else {
                    p.text_secondary
                };
                ui.painter()
                    .rect_filled(toggle_rect, CornerRadius::ZERO, bg);
                paint_double_chevrons(ui.painter(), toggle_rect.center(), two_columns, fg);
                let div_y = toggle_rect.bottom() - 0.5;
                ui.painter().line_segment(
                    [
                        Pos2::new(full_rect.left(), div_y),
                        Pos2::new(full_rect.right(), div_y),
                    ],
                    Stroke::new(1.0, p.border),
                );
            }
            let toggle_resp = if toggle_tooltip.is_empty() {
                toggle_resp
            } else {
                toggle_resp.on_hover_text(toggle_tooltip)
            };
            if toggle_resp.clicked() {
                toggled = true;
            }

            // Middle scrollable tool area (never collides with pinned bottom section)
            let reserved = bottom_reserved_height.max(0.0);
            let available_height = ui.available_height();
            let scroll_max_h = (available_height - reserved).max(40.0);
            let inner_w = (full_rect.width() - 4.0).max(1.0);

            egui::ScrollArea::vertical()
                .id_salt("tool_rail_scroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .max_height(scroll_max_h)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    Frame::NONE
                        .inner_margin(Margin::symmetric(2, 3))
                        .show(ui, |ui| {
                            ui.set_width(inner_w);
                            add_tools(ui);
                        });
                });

            // Bottom pinned section separated by a 1px divider
            let sep_y = ui.cursor().top() + 0.5;
            ui.painter().line_segment(
                [
                    Pos2::new(full_rect.left(), sep_y),
                    Pos2::new(full_rect.right(), sep_y),
                ],
                Stroke::new(1.0, p.border),
            );
            Frame::NONE
                .inner_margin(Margin {
                    left: 2,
                    right: 2,
                    top: 4,
                    bottom: 3,
                })
                .show(ui, |ui| {
                    ui.set_width(inner_w);
                    add_bottom(ui);
                });

            // Right edge 1px border
            let rx = full_rect.right() - 0.5;
            ui.painter().line_segment(
                [
                    Pos2::new(rx, full_rect.top()),
                    Pos2::new(rx, full_rect.bottom()),
                ],
                Stroke::new(1.0, p.border),
            );
        });

    toggled
}

/// Draw a crisp `1px` horizontal divider across the tool rail between tool groups.
pub fn tool_rail_group_divider(ui: &mut Ui) {
    let p = sharp_palette(ui.ctx());
    let w = ui.available_width().max(1.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 5.0), Sense::hover());
    if ui.is_rect_visible(rect) {
        let y = rect.center().y.round() + 0.5;
        ui.painter().line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0, p.border),
        );
    }
}

/// Render the seamless right Dock Sidebar with a sharp 1px interactive resize splitter.
/// Returns `Some(new_width)` when the user drags the left edge splitter.
pub fn dock_sidebar_right(
    ui: &mut Ui,
    width: f32,
    min_width: f32,
    max_width: f32,
    add_contents: impl FnOnce(&mut Ui),
) -> Option<f32> {
    let p = sharp_palette(ui.ctx());
    let mut resized_width = None;

    Panel::right("painter_right_sidebar")
        .resizable(false)
        .exact_size(width.clamp(min_width, max_width))
        .show_separator_line(false)
        .frame(Frame::NONE.fill(p.bg_surface).inner_margin(Margin::ZERO))
        .show(ui, |ui| {
            let full_rect = ui.max_rect();
            let splitter_rect = Rect::from_min_max(
                Pos2::new(full_rect.left() - 2.0, full_rect.top()),
                Pos2::new(full_rect.left() + 3.0, full_rect.bottom()),
            );
            let split_resp = ui.interact(
                splitter_rect,
                ui.scope_id().with("right_sidebar_splitter"),
                Sense::drag(),
            );
            if split_resp.hovered() || split_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
            if split_resp.dragged() {
                let next_w = (width - split_resp.drag_delta().x).clamp(min_width, max_width);
                resized_width = Some(next_w);
            }

            let divider_color = if split_resp.hovered() || split_resp.dragged() {
                p.accent
            } else {
                p.border
            };
            ui.painter().line_segment(
                [
                    Pos2::new(full_rect.left() + 0.5, full_rect.top()),
                    Pos2::new(full_rect.left() + 0.5, full_rect.bottom()),
                ],
                Stroke::new(1.0, divider_color),
            );

            let inner_rect = Rect::from_min_max(
                Pos2::new(full_rect.left() + 1.0, full_rect.top()),
                full_rect.right_bottom(),
            );
            ui.scope_builder(egui::UiBuilder::new().max_rect(inner_rect), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("right_sidebar_scroll")
                    .scroll_bar_visibility(
                        egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded,
                    )
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.spacing_mut().item_spacing = Vec2::ZERO;
                        add_contents(ui);
                    });
            });
        });

    resized_width
}

// ============================================================================
// Right Sidebar Tabs: Channels & Paths (Pure Tier 2 Props -> Outcome)
// ============================================================================

/// Selection boolean operation requested from the Channels panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelSelectionOp {
    Replace,
    Add,
    Subtract,
    Intersect,
}

/// Display metadata for a saved alpha channel row in the Channels tab.
#[derive(Debug, Clone, Copy)]
pub struct SavedChannelItem<'a> {
    pub id: u64,
    pub name: &'a str,
    pub overlay_color: [u8; 3],
    pub visible: bool,
}

/// Pure immutable props for [`render_channels_tab`].
#[derive(Debug, Clone)]
pub struct ChannelsTabProps<'a> {
    pub channel_visible: [bool; 4],
    pub channel_locked: [bool; 4],
    pub channel_solo: Option<usize>,
    pub active_channel_idx: usize,
    pub active_saved_channel_id: Option<u64>,
    pub saved_channels: &'a [SavedChannelItem<'a>],
}

/// User intent emitted by [`render_channels_tab`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChannelsTabAction {
    ActivateBuiltinChannel {
        row_idx: usize,
        channel: Option<usize>,
    },
    SoloBuiltinChannel {
        row_idx: usize,
        channel: usize,
    },
    ToggleBuiltinVisibility {
        channel: Option<usize>,
        currently_visible: bool,
    },
    ToggleBuiltinLock {
        channel: Option<usize>,
        currently_locked: bool,
    },
    SelectBuiltinForAction(usize),
    SelectSavedChannel(u64),
    ToggleSavedChannelVisibility(u64),
    LoadSelection {
        channel: Option<usize>,
        saved_id: Option<u64>,
        op: ChannelSelectionOp,
    },
    SaveSelectionAsChannel,
    NewEmptyAlphaChannel,
    DuplicateChannel {
        channel: Option<usize>,
        saved_id: Option<u64>,
    },
    InvertSavedChannel(u64),
    FillSavedChannel {
        id: u64,
        value: u8,
    },
    NewLayerFromActiveChannel,
    ResetRgbView,
    DeleteActiveSavedChannel,
}

/// Outcome returned by [`render_channels_tab`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ChannelsTabOutcome {
    pub actions: Vec<ChannelsTabAction>,
}

/// Display metadata for a vector path/shape row in the Paths tab.
#[derive(Debug, Clone)]
pub struct PathRowItem<'a> {
    pub layer_id: u64,
    pub item_id: u64,
    pub name: &'a str,
    pub tint: Option<Color32>,
    pub visible: bool,
    pub locked: bool,
    pub selected: bool,
}

/// Pure immutable props for [`render_paths_tab`].
#[derive(Debug, Clone)]
pub struct PathsTabProps<'a> {
    pub entries: &'a [PathRowItem<'a>],
    pub has_vector_target: bool,
    pub has_selection: bool,
}

/// User intent emitted by [`render_paths_tab`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathsTabAction {
    SelectPath {
        layer_id: u64,
        item_id: u64,
        toggle_multi: bool,
    },
    ToggleVisibility {
        layer_id: u64,
        item_id: u64,
    },
    ToggleLock {
        layer_id: u64,
        item_id: u64,
    },
    FillPath(Option<(u64, u64)>),
    StrokePathBrush(Option<(u64, u64)>),
    StrokePathPressure(Option<(u64, u64)>),
    PathToSelection(Option<(u64, u64)>),
    SelectionToPath,
    NewVectorLayer,
    DuplicatePath(Option<(u64, u64)>),
    DeletePath(Option<(u64, u64)>),
}

/// Outcome returned by [`render_paths_tab`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct PathsTabOutcome {
    pub actions: Vec<PathsTabAction>,
}

// ============================================================================
// Right Sidebar Tab: Layers (Pure Tier 2 Props -> Outcome)
// ============================================================================

/// Pure UI blend mode choices matching `painter_protocol::BlendMode` by index `0..18`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiLayerBlendMode {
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

impl UiLayerBlendMode {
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
}

/// Pure UI layer node kind matching `painter_protocol::LayerNodeKind`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiLayerNodeKind {
    #[default]
    Paint,
    Vector,
    Group,
    Fill,
    Clone,
    Filter,
    File,
    TransparencyMask,
    FilterMask,
    TransformMask,
    SelectionMask,
}

impl UiLayerNodeKind {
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

    pub const fn icon(self) -> PainterIcon {
        match self {
            Self::Paint => PainterIcon::Brush,
            Self::Vector => PainterIcon::PenTool,
            Self::Group => PainterIcon::Folder,
            Self::Fill => PainterIcon::FillBucket,
            Self::Clone => PainterIcon::CloneStamp,
            Self::Filter => PainterIcon::Sliders,
            Self::File => PainterIcon::OpenFile,
            Self::TransparencyMask
            | Self::FilterMask
            | Self::TransformMask
            | Self::SelectionMask => PainterIcon::Mask,
        }
    }
}

/// Pure UI 8-color layer label tags matching `painter_protocol::LayerColorLabel`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum UiLayerColorLabel {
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

impl UiLayerColorLabel {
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

/// Inline slider drawer state for the Layers tab top quick row.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum UiLayerSliderDrawer {
    #[default]
    None,
    Opacity,
    Fill,
}

/// Selection boolean operation triggered by Ctrl+clicking a layer thumbnail.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LayerSelectionOp {
    Replace,
    Add,
    Subtract,
    Intersect,
}

/// Active drag-and-drop payload inside the Layers tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLayerDragPayload {
    Layer(u64),
    VectorItem { layer_id: u64, item_id: u64 },
}

/// Pure UI mask effect parameters for active mask layers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLayerMaskEffect {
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

/// Vector child row context-menu action emitted from an expanded vector layer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiVectorChildMenuAction {
    Copy,
    Duplicate,
    Rename,
    Delete,
    Front,
    Back,
    Up,
    Down,
    Extract,
    Rasterize,
    MoveToLayer(u64),
}

impl From<VectorRowAction> for UiVectorChildMenuAction {
    fn from(action: VectorRowAction) -> Self {
        match action {
            VectorRowAction::Copy => Self::Copy,
            VectorRowAction::Duplicate => Self::Duplicate,
            VectorRowAction::Rename => Self::Rename,
            VectorRowAction::Delete => Self::Delete,
            VectorRowAction::Front => Self::Front,
            VectorRowAction::Back => Self::Back,
            VectorRowAction::Up => Self::Up,
            VectorRowAction::Down => Self::Down,
            VectorRowAction::Extract => Self::Extract,
            VectorRowAction::Rasterize => Self::Rasterize,
            VectorRowAction::MoveToLayer(id) => Self::MoveToLayer(id),
        }
    }
}

/// Short fallback labels and shortcut badges for [`render_layers_tab`].
#[derive(Debug, Clone, Copy)]
pub struct LayersTabLabels<'a> {
    pub opacity_short: &'a str,
    pub fill_short: &'a str,
    pub fx_badge: &'a str,
    pub duplicate_shortcut: &'a str,
    pub merge_down_shortcut: &'a str,
    pub merge_visible_shortcut: &'a str,
    pub group_shortcut: &'a str,
    pub clipping_group_shortcut: &'a str,
    pub rename_shortcut: &'a str,
    pub clear_shortcut: &'a str,
}

impl Default for LayersTabLabels<'static> {
    fn default() -> Self {
        Self {
            opacity_short: "Op",
            fill_short: "Fl",
            fx_badge: "fx",
            duplicate_shortcut: "Ctrl+J",
            merge_down_shortcut: "Ctrl+E",
            merge_visible_shortcut: "Ctrl+Alt+E",
            group_shortcut: "Ctrl+G",
            clipping_group_shortcut: "Ctrl+Shift+G",
            rename_shortcut: "F2",
            clear_shortcut: "Del",
        }
    }
}

/// Compact hierarchy metadata for every layer in the active document.
#[derive(Debug, Clone, Copy)]
pub struct LayerHierarchyItem<'a> {
    pub id: u64,
    pub name: &'a str,
    pub kind: UiLayerNodeKind,
    pub parent_id: Option<u64>,
    pub effectively_locked: bool,
}

/// Display metadata for a vector shape/path child row under an expanded vector layer.
#[derive(Debug, Clone, Copy)]
pub struct VectorChildRowProps<'a> {
    pub id: u64,
    pub source_index: usize,
    pub name: &'a str,
    pub kind_icon: PainterIcon,
    pub visible: bool,
    pub locked: bool,
    pub editable: bool,
    pub selected: bool,
    pub is_renaming: bool,
}

/// Display metadata for a single visible row in the Layers tree.
#[derive(Debug, Clone)]
pub struct LayerTreeRowProps<'a> {
    pub id: u64,
    pub name: &'a str,
    pub kind: UiLayerNodeKind,
    pub depth: usize,
    pub parent_id: Option<u64>,
    pub can_expand: bool,
    pub expanded: bool,
    pub visible: bool,
    pub locked: bool,
    pub effectively_locked: bool,
    pub alpha_locked: bool,
    pub inherit_alpha: bool,
    pub selected: bool,
    pub multi_selected: bool,
    pub color_label: UiLayerColorLabel,
    pub thumb_fill: Option<Color32>,
    pub thumb_tex: Option<(egui::TextureId, [u32; 2])>,
    pub has_fx: bool,
    pub has_any_style: bool,
    pub has_text: bool,
    pub is_renaming: bool,
    pub vector_children_editable: bool,
    pub vector_children: &'a [VectorChildRowProps<'a>],
}

/// Selected vector shape quick controls shown in place of layer blend/opacity/fill.
#[derive(Debug, Clone, Copy)]
pub struct SelectedShapeQuickProps {
    pub shape_id: u64,
    pub blend_mode: UiLayerBlendMode,
    pub opacity_pct: u8,
    pub enabled: bool,
}

/// Active layer quick controls and mask effect inspector props.
#[derive(Debug, Clone, Copy)]
pub struct ActiveLayerQuickProps {
    pub id: u64,
    pub blend_mode: UiLayerBlendMode,
    pub opacity_pct: u8,
    pub fill_pct: u8,
    pub locked: bool,
    pub mask_effect: Option<UiLayerMaskEffect>,
    pub mask_max_offset: [f32; 2],
}

/// Active document slice needed by [`render_layers_tab`].
#[derive(Debug, Clone)]
pub struct LayersDocProps<'a> {
    pub active_layer_id: u64,
    pub background_rgba: [u8; 4],
    pub fg_color: [u8; 3],
    pub selected_shape: Option<SelectedShapeQuickProps>,
    pub active_layer: Option<ActiveLayerQuickProps>,
    pub visible_layers: &'a [LayerTreeRowProps<'a>],
    pub all_layers: &'a [LayerHierarchyItem<'a>],
    pub has_copied_layer_style: bool,
}

/// Pure immutable props for [`render_layers_tab`].
#[derive(Debug, Clone)]
pub struct LayersTabProps<'a> {
    pub filter_text: &'a str,
    pub slider_drawer: UiLayerSliderDrawer,
    pub renaming_buf: &'a str,
    pub bg_hex_input: &'a str,
    pub drag_payload: Option<UiLayerDragPayload>,
    pub doc: Option<LayersDocProps<'a>>,
    pub labels: LayersTabLabels<'a>,
}

/// User intent emitted by [`render_layers_tab`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LayersTabAction {
    SetFilterText(String),
    SetSelectedShapeBlendMode(UiLayerBlendMode),
    SetSelectedShapeOpacity(u8),
    SetLayerBlendMode {
        id: u64,
        blend_mode: UiLayerBlendMode,
    },
    SetSliderDrawer(UiLayerSliderDrawer),
    SetLayerOpacity {
        id: u64,
        opacity_pct: u8,
    },
    SetLayerFill {
        id: u64,
        fill_pct: u8,
    },
    SetLayerMaskEffect {
        id: u64,
        effect: UiLayerMaskEffect,
    },
    StartDrag(UiLayerDragPayload),
    MoveVectorItemsToLayer {
        src_layer_id: u64,
        src_item_id: u64,
        dst_layer_id: u64,
        insert_at: Option<usize>,
    },
    ReparentLayer {
        id: u64,
        new_parent_id: Option<u64>,
        insert_before_id: Option<u64>,
        insert_at_bottom: bool,
    },
    UpdateRenameBuf(String),
    CommitRenameLayer {
        id: u64,
        name: String,
    },
    BeginRenameLayer {
        id: u64,
        current_name: String,
    },
    OpenLayerStyle(u64),
    SelectLayerAlpha {
        id: u64,
        op: LayerSelectionOp,
    },
    ToggleLayerSelection(u64),
    SelectLayerRange {
        to_id: u64,
    },
    SelectLayer(u64),
    ToggleGroupExpanded(u64),
    ToggleLayerVisibility(u64),
    ToggleLayerAlphaLock(u64),
    ToggleLayerInheritAlpha(u64),
    ToggleLayerLock(u64),
    ExportVectorSvg(u64),
    CopyLayerStyle(u64),
    PasteLayerStyle(u64),
    ClearLayerStyle(u64),
    AddDefaultLayer,
    AddLayerOfKind {
        kind: UiLayerNodeKind,
        parent_id: Option<u64>,
    },
    DuplicateLayer(u64),
    MergeLayerDown(u64),
    MergeVisible,
    FlattenImage,
    RasterizeLayer(u64),
    RasterizeLayerText(u64),
    CropLayerToCanvas(u64),
    GroupSelectedLayer {
        id: u64,
        clipping: bool,
    },
    MoveLayerOrder {
        id: u64,
        up: bool,
    },
    ClearLayer(u64),
    SetLayerColorLabel {
        id: u64,
        label: UiLayerColorLabel,
    },
    RemoveLayer(u64),
    SetBgHexInput(String),
    SetDocumentBackground([u8; 4]),
    CloneBackgroundToLayer,
    BeginRenameVectorChild {
        layer_id: u64,
        item_id: u64,
        current_name: String,
    },
    CommitRenameVectorChild {
        layer_id: u64,
        item_id: u64,
        source_index: usize,
        name: String,
    },
    ToggleVectorChildVisibility {
        layer_id: u64,
        source_index: usize,
    },
    ToggleVectorChildLock {
        layer_id: u64,
        source_index: usize,
    },
    SelectVectorChild {
        layer_id: u64,
        item_id: u64,
        shift: bool,
        cmd_or_ctrl: bool,
    },
    VectorChildMenu {
        layer_id: u64,
        item_id: u64,
        source_index: usize,
        action: UiVectorChildMenuAction,
    },
}

/// Outcome returned by [`render_layers_tab`].
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct LayersTabOutcome {
    pub actions: Vec<LayersTabAction>,
}

fn render_panel_bottom_bar(
    ui: &mut Ui,
    toolbar_h: f32,
    border: Color32,
    add_buttons: impl FnOnce(&mut Ui),
) {
    vertical_spring_reserved(ui, toolbar_h, 0.0);
    let div_y = ui.cursor().top();
    ui.painter().line_segment(
        [
            Pos2::new(ui.max_rect().left(), div_y),
            Pos2::new(ui.max_rect().right(), div_y),
        ],
        Stroke::new(1.0, border),
    );
    ui.add_space(4.0);
    ui.horizontal(add_buttons);
}

fn render_channel_selection_menu_items(
    ui: &mut Ui,
    s: &Strings,
    channel: Option<usize>,
    saved_id: Option<u64>,
    actions: &mut Vec<ChannelsTabAction>,
) {
    let items = [
        (s.chan_load_selection, ChannelSelectionOp::Replace),
        (s.chan_add_selection, ChannelSelectionOp::Add),
        (s.chan_sub_selection, ChannelSelectionOp::Subtract),
        (s.chan_intersect_selection, ChannelSelectionOp::Intersect),
    ];
    for (label, op) in items {
        if sharp_menu_item(ui, label, None) {
            actions.push(ChannelsTabAction::LoadSelection {
                channel,
                saved_id,
                op,
            });
            ui.close();
        }
    }
}

/// Render the Channels tab (built-in RGBA/composite rows, saved alpha channels, context menus,
/// and bottom action bar) as a pure Tier 2 component.
pub fn render_channels_tab(
    ui: &mut Ui,
    props: &ChannelsTabProps<'_>,
    s: &Strings,
) -> ChannelsTabOutcome {
    let mut outcome = ChannelsTabOutcome::default();
    let p = sharp_palette(ui.ctx());
    let toolbar_h = 30.0;
    let ctrl_down = ui.ctx().input(|i| i.modifiers.command || i.modifiers.ctrl);
    let shift_down = ui.ctx().input(|i| i.modifiers.shift);
    let alt_down = ui.ctx().input(|i| i.modifiers.alt);
    let sel_op_mod = if shift_down && alt_down {
        ChannelSelectionOp::Intersect
    } else if shift_down {
        ChannelSelectionOp::Add
    } else if alt_down {
        ChannelSelectionOp::Subtract
    } else {
        ChannelSelectionOp::Replace
    };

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
            for (row_idx, (name, tint, idx_opt)) in channels.iter().enumerate() {
                let visible = match (props.channel_solo, idx_opt) {
                    (Some(solo), Some(i)) => solo == *i,
                    (Some(_), None) => false,
                    (None, Some(i)) => props.channel_visible[*i],
                    (None, None) => {
                        props.channel_visible[0]
                            && props.channel_visible[1]
                            && props.channel_visible[2]
                    }
                };
                let locked = match idx_opt {
                    Some(i) => props.channel_locked[*i],
                    None => {
                        props.channel_locked[0]
                            && props.channel_locked[1]
                            && props.channel_locked[2]
                    }
                };
                let is_selected =
                    props.active_saved_channel_id.is_none() && props.active_channel_idx == row_idx;
                let (out, row_resp) = layer_row_tinted_resp(
                    ui,
                    "channel",
                    row_idx as u64,
                    name,
                    Some(*tint),
                    visible,
                    locked,
                    is_selected,
                );
                egui::Popup::context_menu(&row_resp)
                    .frame(sharp_popup_frame(ui.ctx()))
                    .show(|ui| {
                        ui.set_min_width(185.0);
                        render_channel_selection_menu_items(
                            ui,
                            s,
                            *idx_opt,
                            None,
                            &mut outcome.actions,
                        );
                        sharp_menu_separator(ui);
                        if let Some(i) = idx_opt
                            && sharp_menu_item(ui, s.chan_solo, None)
                        {
                            outcome.actions.push(ChannelsTabAction::SoloBuiltinChannel {
                                row_idx,
                                channel: *i,
                            });
                            ui.close();
                        }
                        if sharp_menu_item(ui, s.chan_reset_rgb, None) {
                            outcome.actions.push(ChannelsTabAction::ResetRgbView);
                            ui.close();
                        }
                        sharp_menu_separator(ui);
                        if sharp_menu_item(ui, s.chan_duplicate, None) {
                            outcome.actions.push(ChannelsTabAction::DuplicateChannel {
                                channel: *idx_opt,
                                saved_id: None,
                            });
                            ui.close();
                        }
                        if sharp_menu_item(ui, s.chan_new_layer, None) {
                            outcome
                                .actions
                                .push(ChannelsTabAction::SelectBuiltinForAction(row_idx));
                            outcome
                                .actions
                                .push(ChannelsTabAction::NewLayerFromActiveChannel);
                            ui.close();
                        }
                    });
                if out.selected {
                    if ctrl_down {
                        outcome.actions.push(ChannelsTabAction::LoadSelection {
                            channel: *idx_opt,
                            saved_id: None,
                            op: sel_op_mod,
                        });
                    } else {
                        outcome
                            .actions
                            .push(ChannelsTabAction::ActivateBuiltinChannel {
                                row_idx,
                                channel: *idx_opt,
                            });
                    }
                }
                if out.toggle_visible {
                    outcome
                        .actions
                        .push(ChannelsTabAction::ToggleBuiltinVisibility {
                            channel: *idx_opt,
                            currently_visible: visible,
                        });
                }
                if out.toggle_lock {
                    outcome.actions.push(ChannelsTabAction::ToggleBuiltinLock {
                        channel: *idx_opt,
                        currently_locked: locked,
                    });
                }
            }

            if !props.saved_channels.is_empty() {
                ui.add_space(4.0);
                for ch in props.saved_channels {
                    let is_sel = props.active_saved_channel_id == Some(ch.id);
                    let (out, row_resp) = layer_row_tinted_resp(
                        ui,
                        "saved_channel",
                        ch.id,
                        ch.name,
                        Some(Color32::from_rgb(
                            ch.overlay_color[0],
                            ch.overlay_color[1],
                            ch.overlay_color[2],
                        )),
                        ch.visible,
                        false,
                        is_sel,
                    );
                    egui::Popup::context_menu(&row_resp)
                        .frame(sharp_popup_frame(ui.ctx()))
                        .show(|ui| {
                            ui.set_min_width(185.0);
                            render_channel_selection_menu_items(
                                ui,
                                s,
                                None,
                                Some(ch.id),
                                &mut outcome.actions,
                            );
                            sharp_menu_separator(ui);
                            if sharp_menu_item(ui, s.chan_duplicate, None) {
                                outcome.actions.push(ChannelsTabAction::DuplicateChannel {
                                    channel: None,
                                    saved_id: Some(ch.id),
                                });
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.chan_invert, None) {
                                outcome
                                    .actions
                                    .push(ChannelsTabAction::InvertSavedChannel(ch.id));
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.chan_fill_white, None) {
                                outcome.actions.push(ChannelsTabAction::FillSavedChannel {
                                    id: ch.id,
                                    value: 255,
                                });
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.chan_clear_black, None) {
                                outcome.actions.push(ChannelsTabAction::FillSavedChannel {
                                    id: ch.id,
                                    value: 0,
                                });
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.chan_new_layer, None) {
                                outcome
                                    .actions
                                    .push(ChannelsTabAction::SelectSavedChannel(ch.id));
                                outcome
                                    .actions
                                    .push(ChannelsTabAction::NewLayerFromActiveChannel);
                                ui.close();
                            }
                            sharp_menu_separator(ui);
                            if sharp_menu_item(ui, s.chan_delete, None) {
                                outcome
                                    .actions
                                    .push(ChannelsTabAction::SelectSavedChannel(ch.id));
                                outcome
                                    .actions
                                    .push(ChannelsTabAction::DeleteActiveSavedChannel);
                                ui.close();
                            }
                        });
                    if out.selected {
                        if ctrl_down {
                            outcome.actions.push(ChannelsTabAction::LoadSelection {
                                channel: None,
                                saved_id: Some(ch.id),
                                op: sel_op_mod,
                            });
                        } else {
                            outcome
                                .actions
                                .push(ChannelsTabAction::SelectSavedChannel(ch.id));
                        }
                    }
                    if out.toggle_visible {
                        outcome
                            .actions
                            .push(ChannelsTabAction::ToggleSavedChannelVisibility(ch.id));
                    }
                }
            }
        });

    render_panel_bottom_bar(ui, toolbar_h, p.border, |ui| {
        let active_ch_opt = match props.active_channel_idx {
            1 => Some(0),
            2 => Some(1),
            3 => Some(2),
            4 => Some(3),
            _ => None,
        };
        if sharp_icon_button(
            ui,
            PainterIcon::MarqueeRect,
            Vec2::splat(24.0),
            false,
            s.chan_load_selection,
        )
        .clicked()
        {
            outcome.actions.push(ChannelsTabAction::LoadSelection {
                channel: active_ch_opt,
                saved_id: props.active_saved_channel_id,
                op: ChannelSelectionOp::Replace,
            });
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
            outcome
                .actions
                .push(ChannelsTabAction::SaveSelectionAsChannel);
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
            outcome
                .actions
                .push(ChannelsTabAction::NewEmptyAlphaChannel);
        }
        if sharp_icon_button(
            ui,
            PainterIcon::NewFile,
            Vec2::splat(24.0),
            false,
            s.chan_duplicate,
        )
        .clicked()
        {
            outcome.actions.push(ChannelsTabAction::DuplicateChannel {
                channel: active_ch_opt,
                saved_id: props.active_saved_channel_id,
            });
        }
        ui.add_enabled_ui(props.active_saved_channel_id.is_some(), |ui| {
            if sharp_icon_button(
                ui,
                PainterIcon::SwapColors,
                Vec2::splat(24.0),
                false,
                s.chan_invert,
            )
            .clicked()
                && let Some(sid) = props.active_saved_channel_id
            {
                outcome
                    .actions
                    .push(ChannelsTabAction::InvertSavedChannel(sid));
            }
        });
        if sharp_icon_button(
            ui,
            PainterIcon::Layers,
            Vec2::splat(24.0),
            false,
            s.chan_new_layer,
        )
        .clicked()
        {
            outcome
                .actions
                .push(ChannelsTabAction::NewLayerFromActiveChannel);
        }
        let is_filtered_rgb =
            props.channel_solo.is_some() || props.channel_visible.iter().any(|&v| !v);
        if sharp_icon_button(
            ui,
            PainterIcon::Eye,
            Vec2::splat(24.0),
            is_filtered_rgb,
            s.chan_reset_rgb,
        )
        .clicked()
        {
            outcome.actions.push(ChannelsTabAction::ResetRgbView);
        }
        ui.add_enabled_ui(props.active_saved_channel_id.is_some(), |ui| {
            if sharp_icon_button(
                ui,
                PainterIcon::Trash,
                Vec2::splat(24.0),
                false,
                s.chan_delete,
            )
            .clicked()
            {
                outcome
                    .actions
                    .push(ChannelsTabAction::DeleteActiveSavedChannel);
            }
        });
    });

    outcome
}

/// Render the Paths tab (vector path/shape rows, context menus, and bottom action bar)
/// as a pure Tier 2 component.
pub fn render_paths_tab(ui: &mut Ui, props: &PathsTabProps<'_>, s: &Strings) -> PathsTabOutcome {
    let mut outcome = PathsTabOutcome::default();
    let p = sharp_palette(ui.ctx());
    let toolbar_h = 30.0;
    let list_max_h = (ui.available_height() - toolbar_h).max(36.0);
    let multi_mod = ui.input(|i| i.modifiers.command || i.modifiers.shift);

    egui::ScrollArea::vertical()
        .id_salt("paths_list_scroll")
        .max_height(list_max_h)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            if props.entries.is_empty() {
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(s.path_empty_hint)
                            .small()
                            .color(p.text_muted),
                    );
                });
            } else {
                for entry in props.entries {
                    let target = (entry.layer_id, entry.item_id);
                    let (out, row_resp) = layer_row_tinted_resp(
                        ui,
                        "vec_path",
                        entry.item_id,
                        entry.name,
                        entry.tint,
                        entry.visible,
                        entry.locked,
                        entry.selected,
                    );
                    egui::Popup::context_menu(&row_resp)
                        .frame(sharp_popup_frame(ui.ctx()))
                        .show(|ui| {
                            ui.set_min_width(200.0);
                            if sharp_menu_item(ui, s.menu_fill_path, None) {
                                outcome.actions.push(PathsTabAction::FillPath(Some(target)));
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.menu_stroke_path_brush, None) {
                                outcome
                                    .actions
                                    .push(PathsTabAction::StrokePathBrush(Some(target)));
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.menu_stroke_path_pressure, None) {
                                outcome
                                    .actions
                                    .push(PathsTabAction::StrokePathPressure(Some(target)));
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.menu_path_to_selection, None) {
                                outcome
                                    .actions
                                    .push(PathsTabAction::PathToSelection(Some(target)));
                                ui.close();
                            }
                            sharp_menu_separator(ui);
                            if sharp_menu_item(ui, s.path_duplicate, None) {
                                outcome
                                    .actions
                                    .push(PathsTabAction::DuplicatePath(Some(target)));
                                ui.close();
                            }
                            if sharp_menu_item(ui, s.path_delete, None) {
                                outcome
                                    .actions
                                    .push(PathsTabAction::DeletePath(Some(target)));
                                ui.close();
                            }
                        });
                    if out.selected {
                        outcome.actions.push(PathsTabAction::SelectPath {
                            layer_id: entry.layer_id,
                            item_id: entry.item_id,
                            toggle_multi: multi_mod,
                        });
                    }
                    if out.toggle_visible {
                        outcome.actions.push(PathsTabAction::ToggleVisibility {
                            layer_id: entry.layer_id,
                            item_id: entry.item_id,
                        });
                    }
                    if out.toggle_lock {
                        outcome.actions.push(PathsTabAction::ToggleLock {
                            layer_id: entry.layer_id,
                            item_id: entry.item_id,
                        });
                    }
                }
            }
        });

    render_panel_bottom_bar(ui, toolbar_h, p.border, |ui| {
        ui.add_enabled_ui(props.has_vector_target, |ui| {
            if sharp_icon_button(
                ui,
                PainterIcon::FillBucket,
                Vec2::splat(24.0),
                false,
                s.menu_fill_path,
            )
            .clicked()
            {
                outcome.actions.push(PathsTabAction::FillPath(None));
            }
            if sharp_icon_button(
                ui,
                PainterIcon::Brush,
                Vec2::splat(24.0),
                false,
                s.menu_stroke_path_brush,
            )
            .clicked()
            {
                outcome.actions.push(PathsTabAction::StrokePathBrush(None));
            }
            if sharp_icon_button(
                ui,
                PainterIcon::PenTool,
                Vec2::splat(24.0),
                false,
                s.menu_stroke_path_pressure,
            )
            .clicked()
            {
                outcome
                    .actions
                    .push(PathsTabAction::StrokePathPressure(None));
            }
            if sharp_icon_button(
                ui,
                PainterIcon::MarqueeRect,
                Vec2::splat(24.0),
                false,
                s.menu_path_to_selection,
            )
            .clicked()
            {
                outcome.actions.push(PathsTabAction::PathToSelection(None));
            }
        });
        ui.add_enabled_ui(props.has_selection, |ui| {
            if sharp_icon_button(
                ui,
                PainterIcon::Lasso,
                Vec2::splat(24.0),
                false,
                s.menu_selection_to_path,
            )
            .clicked()
            {
                outcome.actions.push(PathsTabAction::SelectionToPath);
            }
        });
        if sharp_icon_button(
            ui,
            PainterIcon::Plus,
            Vec2::splat(24.0),
            false,
            s.path_new_vector_layer,
        )
        .clicked()
        {
            outcome.actions.push(PathsTabAction::NewVectorLayer);
        }
        ui.add_enabled_ui(props.has_vector_target, |ui| {
            if sharp_icon_button(
                ui,
                PainterIcon::NewFile,
                Vec2::splat(24.0),
                false,
                s.path_duplicate,
            )
            .clicked()
            {
                outcome.actions.push(PathsTabAction::DuplicatePath(None));
            }
            if sharp_icon_button(
                ui,
                PainterIcon::Trash,
                Vec2::splat(24.0),
                false,
                s.path_delete,
            )
            .clicked()
            {
                outcome.actions.push(PathsTabAction::DeletePath(None));
            }
        });
    });

    outcome
}

fn compute_layer_subtree_ids(layers: &[LayerHierarchyItem<'_>], root: u64) -> Vec<u64> {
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

fn render_layers_top_controls(
    ui: &mut Ui,
    doc: &LayersDocProps<'_>,
    slider_drawer: UiLayerSliderDrawer,
    labels: LayersTabLabels<'_>,
    s: &Strings,
    actions: &mut Vec<LayersTabAction>,
) {
    let modes = UiLayerBlendMode::ALL.map(|mode| (mode, mode.label()));
    if let Some(shape) = doc.selected_shape {
        let mut blend = shape.blend_mode;
        let mut opacity = f32::from(shape.opacity_pct);
        let (blend_changed, opacity_changed) = ui
            .add_enabled_ui(shape.enabled, |ui| {
                let width = (ui.available_width() - 4.0).max(0.0) * 0.5;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    let b = sharp_dropdown_tipped(
                        ui,
                        ("shape_blend", shape.shape_id),
                        &mut blend,
                        &modes,
                        width,
                        s.layer_blend_mode,
                    );
                    let o =
                        sharp_scrubber(ui, s.layer_opacity, &mut opacity, 0.0..=100.0, "%", width);
                    (b, o)
                })
                .inner
            })
            .inner;
        if blend_changed {
            actions.push(LayersTabAction::SetSelectedShapeBlendMode(blend));
        }
        if opacity_changed {
            actions.push(LayersTabAction::SetSelectedShapeOpacity(
                opacity.round() as u8
            ));
        }
    } else if let Some(active) = doc.active_layer {
        let mut blend = active.blend_mode;
        let mut opacity = f32::from(active.opacity_pct);
        let mut fill = f32::from(active.fill_pct);
        let lid = active.id;
        let row_w = ui.available_width();
        let blend_w = (row_w * 0.36).clamp(72.0, 108.0);
        let rem_w = (row_w - blend_w - 8.0).max(80.0);
        let op_w = (rem_w * 0.54).floor();
        let fill_w = (rem_w - op_w - 4.0).floor().max(36.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if sharp_dropdown_tipped(
                ui,
                "layer_blend_mode",
                &mut blend,
                &modes,
                blend_w,
                s.layer_blend_mode,
            ) {
                actions.push(LayersTabAction::SetLayerBlendMode {
                    id: lid,
                    blend_mode: blend,
                });
            }
            if sharp_value_toggle_button(
                ui,
                if op_w >= 82.0 {
                    s.layer_opacity
                } else {
                    labels.opacity_short
                },
                opacity,
                0.0..=100.0,
                "%",
                slider_drawer == UiLayerSliderDrawer::Opacity,
                op_w,
            ) {
                actions.push(LayersTabAction::SetSliderDrawer(
                    if slider_drawer == UiLayerSliderDrawer::Opacity {
                        UiLayerSliderDrawer::None
                    } else {
                        UiLayerSliderDrawer::Opacity
                    },
                ));
            }
            if sharp_value_toggle_button(
                ui,
                if fill_w >= 68.0 {
                    s.layer_fill
                } else {
                    labels.fill_short
                },
                fill,
                0.0..=100.0,
                "%",
                slider_drawer == UiLayerSliderDrawer::Fill,
                fill_w,
            ) {
                actions.push(LayersTabAction::SetSliderDrawer(
                    if slider_drawer == UiLayerSliderDrawer::Fill {
                        UiLayerSliderDrawer::None
                    } else {
                        UiLayerSliderDrawer::Fill
                    },
                ));
            }
        });
        ui.add_space(4.0);

        match slider_drawer {
            UiLayerSliderDrawer::Opacity => {
                let (ch, close) = sharp_inline_slider_row(
                    ui,
                    "layer_opacity_inline",
                    &mut opacity,
                    0.0..=100.0,
                    "%",
                );
                if ch {
                    actions.push(LayersTabAction::SetLayerOpacity {
                        id: lid,
                        opacity_pct: opacity.round() as u8,
                    });
                }
                if close {
                    actions.push(LayersTabAction::SetSliderDrawer(UiLayerSliderDrawer::None));
                }
                ui.add_space(4.0);
            }
            UiLayerSliderDrawer::Fill => {
                let (ch, close) =
                    sharp_inline_slider_row(ui, "layer_fill_inline", &mut fill, 0.0..=100.0, "%");
                if ch {
                    actions.push(LayersTabAction::SetLayerFill {
                        id: lid,
                        fill_pct: fill.round() as u8,
                    });
                }
                if close {
                    actions.push(LayersTabAction::SetSliderDrawer(UiLayerSliderDrawer::None));
                }
                ui.add_space(4.0);
            }
            UiLayerSliderDrawer::None => {}
        }
    }

    if let Some(active) = doc.active_layer
        && let Some(effect) = active.mask_effect
    {
        let mut values = match effect {
            UiLayerMaskEffect::GaussianBlur { radius } => MaskEffectControls::Blur {
                radius: f32::from(radius),
            },
            UiLayerMaskEffect::Transform {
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
                max_offset: active.mask_max_offset,
            },
        };
        if ui
            .add_enabled_ui(!active.locked, |ui| layer_mask_controls(ui, &mut values, s))
            .inner
        {
            let updated = match values {
                MaskEffectControls::Blur { radius } => UiLayerMaskEffect::GaussianBlur {
                    radius: radius.round() as u16,
                },
                MaskEffectControls::Transform {
                    values: [x, y, scale, rotation],
                    ..
                } => UiLayerMaskEffect::Transform {
                    x: x.round() as i32,
                    y: y.round() as i32,
                    scale_pct: scale.round() as u16,
                    rotation_deg: rotation.round() as i16,
                },
            };
            actions.push(LayersTabAction::SetLayerMaskEffect {
                id: active.id,
                effect: updated,
            });
        }
        ui.add_space(4.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn render_layer_drag_target(
    ui: &mut Ui,
    doc: &LayersDocProps<'_>,
    layer: &LayerTreeRowProps<'_>,
    row_rect: Rect,
    drag_payload: Option<UiLayerDragPayload>,
    drag_pointer_down: bool,
    drag_pointer_pos: Option<Pos2>,
    accent: Color32,
    actions: &mut Vec<LayersTabAction>,
) {
    let (Some(payload), Some(ppos)) = (drag_payload, drag_pointer_pos) else {
        return;
    };
    if !row_rect.contains(ppos) {
        return;
    }

    match payload {
        UiLayerDragPayload::VectorItem {
            layer_id: src_lid,
            item_id: src_item_id,
        } => {
            if layer.kind == UiLayerNodeKind::Vector
                && layer.id != src_lid
                && !layer.effectively_locked
            {
                ui.painter().rect_stroke(
                    row_rect,
                    CornerRadius::ZERO,
                    Stroke::new(1.5, accent),
                    StrokeKind::Inside,
                );
                if !drag_pointer_down {
                    actions.push(LayersTabAction::MoveVectorItemsToLayer {
                        src_layer_id: src_lid,
                        src_item_id,
                        dst_layer_id: layer.id,
                        insert_at: None,
                    });
                }
            }
        }
        UiLayerDragPayload::Layer(src_id) => {
            let src_sub = compute_layer_subtree_ids(doc.all_layers, src_id);
            if src_id == layer.id || src_sub.contains(&layer.id) {
                return;
            }
            let src_is_mask = doc
                .all_layers
                .iter()
                .find(|l| l.id == src_id)
                .is_some_and(|l| l.kind.is_mask());
            if src_is_mask {
                if !layer.kind.is_mask() {
                    ui.painter().rect_stroke(
                        row_rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.5, accent),
                        StrokeKind::Inside,
                    );
                    if !drag_pointer_down {
                        actions.push(LayersTabAction::ReparentLayer {
                            id: src_id,
                            new_parent_id: Some(layer.id),
                            insert_before_id: None,
                            insert_at_bottom: false,
                        });
                    }
                }
            } else if !layer.kind.is_mask() {
                let rel_y =
                    ((ppos.y - row_rect.top()) / row_rect.height().max(1.0)).clamp(0.0, 1.0);
                let target_sub = compute_layer_subtree_ids(doc.all_layers, layer.id);
                let after_sub_id = doc
                    .all_layers
                    .iter()
                    .rposition(|l| target_sub.contains(&l.id))
                    .and_then(|end_i| {
                        doc.all_layers[end_i + 1..]
                            .iter()
                            .find(|l| !src_sub.contains(&l.id))
                            .map(|l| l.id)
                    });
                if layer.kind.is_group() && (0.25..=0.75).contains(&rel_y) {
                    ui.painter().rect_stroke(
                        row_rect,
                        CornerRadius::ZERO,
                        Stroke::new(1.5, accent),
                        StrokeKind::Inside,
                    );
                    if !drag_pointer_down {
                        actions.push(LayersTabAction::ReparentLayer {
                            id: src_id,
                            new_parent_id: Some(layer.id),
                            insert_before_id: None,
                            insert_at_bottom: false,
                        });
                    }
                } else {
                    let insert_above = if layer.kind.is_group() {
                        rel_y < 0.25
                    } else {
                        rel_y < 0.5
                    };
                    let line_y = if insert_above {
                        row_rect.top()
                    } else {
                        row_rect.bottom()
                    };
                    ui.painter().line_segment(
                        [
                            Pos2::new(row_rect.left(), line_y),
                            Pos2::new(row_rect.right(), line_y),
                        ],
                        Stroke::new(2.0, accent),
                    );
                    if !drag_pointer_down {
                        let (bid, at_bot) = if insert_above {
                            (Some(layer.id), false)
                        } else {
                            (after_sub_id, after_sub_id.is_none())
                        };
                        actions.push(LayersTabAction::ReparentLayer {
                            id: src_id,
                            new_parent_id: layer.parent_id,
                            insert_before_id: bid,
                            insert_at_bottom: at_bot,
                        });
                    }
                }
            }
        }
    }
}

fn render_layer_fx_badge(
    ui: &mut Ui,
    layer_id: u64,
    row_rect: Rect,
    badge_label: &str,
    tooltip: &str,
    actions: &mut Vec<LayersTabAction>,
) {
    let badge_rect = Rect::from_min_size(
        Pos2::new(row_rect.right() - 26.0, row_rect.center().y - 7.5),
        Vec2::new(20.0, 15.0),
    );
    let badge_resp = ui
        .interact(
            badge_rect,
            ui.scope_id().with(("fx_badge", layer_id)),
            Sense::click(),
        )
        .on_hover_text(tooltip);
    let pal = sharp_palette(ui.ctx());
    ui.painter().rect_filled(
        badge_rect,
        CornerRadius::same(2),
        if badge_resp.hovered() {
            pal.accent
        } else {
            pal.bg_elevated
        },
    );
    ui.painter().rect_stroke(
        badge_rect,
        CornerRadius::same(2),
        Stroke::new(1.0, pal.accent),
        StrokeKind::Inside,
    );
    let g = ui.painter().layout_no_wrap(
        badge_label.to_owned(),
        egui::FontId::proportional(9.5),
        if badge_resp.hovered() {
            Color32::WHITE
        } else {
            pal.accent
        },
    );
    ui.painter().galley(
        Pos2::new(
            badge_rect.center().x - g.size().x * 0.5,
            badge_rect.center().y - g.size().y * 0.5,
        ),
        g,
        pal.accent,
    );
    if badge_resp.clicked() {
        actions.push(LayersTabAction::OpenLayerStyle(layer_id));
    }
}

fn render_layer_context_menu(
    row_resp: &egui::Response,
    doc: &LayersDocProps<'_>,
    layer: &LayerTreeRowProps<'_>,
    labels: LayersTabLabels<'_>,
    s: &Strings,
    actions: &mut Vec<LayersTabAction>,
) {
    let p = sharp_palette(&row_resp.ctx);
    egui::Popup::context_menu(row_resp)
        .frame(sharp_popup_frame(&row_resp.ctx))
        .show(|ui| {
            ui.set_width(224.0);
            ui.set_max_width(224.0);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(4.0);
            if !layer.kind.is_mask() {
                if sharp_menu_item(ui, s.ls_blending_options, None) {
                    actions.push(LayersTabAction::OpenLayerStyle(layer.id));
                    ui.close();
                }
                if sharp_menu_item(ui, s.ls_copy_style, None) {
                    actions.push(LayersTabAction::CopyLayerStyle(layer.id));
                    ui.close();
                }
                if doc.has_copied_layer_style && sharp_menu_item(ui, s.ls_paste_style, None) {
                    actions.push(LayersTabAction::PasteLayerStyle(layer.id));
                    ui.close();
                }
                if layer.has_any_style && sharp_menu_item(ui, s.ls_clear_style, None) {
                    actions.push(LayersTabAction::ClearLayerStyle(layer.id));
                    ui.close();
                }
                sharp_menu_separator(ui);
                if layer.kind == UiLayerNodeKind::Vector
                    && sharp_menu_item(ui, s.export_vector_svg, None)
                {
                    actions.push(LayersTabAction::ExportVectorSvg(layer.id));
                    ui.close();
                }
                if !layer.kind.is_raster_paintable()
                    && !layer.locked
                    && sharp_menu_item(ui, s.menu_rasterize_layer, None)
                {
                    actions.push(LayersTabAction::RasterizeLayer(layer.id));
                    ui.close();
                }
                if layer.has_text
                    && !layer.locked
                    && sharp_menu_item(ui, s.menu_rasterize_text, None)
                {
                    actions.push(LayersTabAction::RasterizeLayerText(layer.id));
                    ui.close();
                }
                for (kind, label) in [
                    (UiLayerNodeKind::FilterMask, s.layer_kind_effect_filter_mask),
                    (
                        UiLayerNodeKind::TransformMask,
                        s.layer_kind_effect_transform_mask,
                    ),
                ] {
                    if sharp_menu_item(ui, label, None) {
                        actions.push(LayersTabAction::AddLayerOfKind {
                            kind,
                            parent_id: Some(layer.id),
                        });
                        ui.close();
                    }
                }
                sharp_menu_separator(ui);
            }
            if sharp_menu_item(ui, s.layer_ctx_duplicate, Some(labels.duplicate_shortcut)) {
                actions.push(LayersTabAction::DuplicateLayer(layer.id));
                ui.close();
            }
            if sharp_menu_item(ui, s.layer_ctx_merge_down, Some(labels.merge_down_shortcut)) {
                actions.push(LayersTabAction::MergeLayerDown(layer.id));
                ui.close();
            }
            if sharp_menu_item(
                ui,
                s.menu_merge_visible,
                Some(labels.merge_visible_shortcut),
            ) {
                actions.push(LayersTabAction::MergeVisible);
                ui.close();
            }
            if sharp_menu_item(ui, s.menu_flatten_image, None) {
                actions.push(LayersTabAction::FlattenImage);
                ui.close();
            }
            if layer.kind == UiLayerNodeKind::Paint
                && !layer.locked
                && sharp_menu_item(ui, s.menu_crop_layer_to_canvas, None)
            {
                actions.push(LayersTabAction::CropLayerToCanvas(layer.id));
                ui.close();
            }
            if sharp_menu_item(ui, s.layer_ctx_group, Some(labels.group_shortcut)) {
                actions.push(LayersTabAction::GroupSelectedLayer {
                    id: layer.id,
                    clipping: false,
                });
                ui.close();
            }
            if sharp_menu_item(
                ui,
                s.layer_ctx_clipping_group,
                Some(labels.clipping_group_shortcut),
            ) {
                actions.push(LayersTabAction::GroupSelectedLayer {
                    id: layer.id,
                    clipping: true,
                });
                ui.close();
            }
            sharp_menu_separator(ui);
            if sharp_menu_item(ui, s.layer_ctx_rename, Some(labels.rename_shortcut)) {
                actions.push(LayersTabAction::BeginRenameLayer {
                    id: layer.id,
                    current_name: layer.name.to_owned(),
                });
                ui.close();
            }
            if sharp_menu_item(ui, s.layer_ctx_move_up, None) {
                actions.push(LayersTabAction::MoveLayerOrder {
                    id: layer.id,
                    up: true,
                });
                ui.close();
            }
            if sharp_menu_item(ui, s.layer_ctx_move_down, None) {
                actions.push(LayersTabAction::MoveLayerOrder {
                    id: layer.id,
                    up: false,
                });
                ui.close();
            }
            if !layer.kind.is_mask() {
                let self_sub = compute_layer_subtree_ids(doc.all_layers, layer.id);
                let group_targets: Vec<(u64, &str)> = doc
                    .all_layers
                    .iter()
                    .filter(|g| {
                        g.kind.is_group()
                            && g.id != layer.id
                            && !self_sub.contains(&g.id)
                            && Some(g.id) != layer.parent_id
                    })
                    .map(|g| (g.id, g.name))
                    .collect();
                if layer.parent_id.is_some() || !group_targets.is_empty() {
                    ui.menu_button(s.layer_ctx_move_to_group, |ui| {
                        ui.set_min_width(156.0);
                        if layer.parent_id.is_some()
                            && sharp_menu_item(ui, s.layer_ctx_move_to_root, None)
                        {
                            actions.push(LayersTabAction::ReparentLayer {
                                id: layer.id,
                                new_parent_id: None,
                                insert_before_id: None,
                                insert_at_bottom: false,
                            });
                            ui.close();
                        }
                        for (gid, gname) in group_targets {
                            if sharp_menu_item(ui, gname, None) {
                                actions.push(LayersTabAction::ReparentLayer {
                                    id: layer.id,
                                    new_parent_id: Some(gid),
                                    insert_before_id: None,
                                    insert_at_bottom: false,
                                });
                                ui.close();
                            }
                        }
                    });
                }
            }
            if layer.kind.is_raster_paintable()
                && sharp_menu_item(ui, s.layer_ctx_clear, Some(labels.clear_shortcut))
            {
                actions.push(LayersTabAction::ClearLayer(layer.id));
                ui.close();
            }
            sharp_menu_separator(ui);
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(s.layer_ctx_color_label)
                            .small()
                            .color(p.text_muted),
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        for lbl in UiLayerColorLabel::ALL {
                            let (r, lr) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
                            let fill = match lbl.rgb() {
                                Some([cr, cg, cb]) => Color32::from_rgb(cr, cg, cb),
                                None => p.bg_app,
                            };
                            ui.painter().rect_filled(r, CornerRadius::ZERO, fill);
                            ui.painter().rect_stroke(
                                r,
                                CornerRadius::ZERO,
                                Stroke::new(
                                    if layer.color_label == lbl { 1.5 } else { 1.0 },
                                    if layer.color_label == lbl || lr.hovered() {
                                        p.accent
                                    } else {
                                        p.border_strong
                                    },
                                ),
                                StrokeKind::Inside,
                            );
                            if lr.clicked() {
                                actions.push(LayersTabAction::SetLayerColorLabel {
                                    id: layer.id,
                                    label: lbl,
                                });
                                ui.close();
                            }
                        }
                    });
                });
            sharp_menu_separator(ui);
            if sharp_menu_item(ui, s.delete_layer, None) {
                actions.push(LayersTabAction::RemoveLayer(layer.id));
                ui.close();
            }
            ui.add_space(4.0);
        });
}

#[allow(clippy::too_many_arguments)]
fn render_vector_children_rows(
    ui: &mut Ui,
    doc: &LayersDocProps<'_>,
    layer: &LayerTreeRowProps<'_>,
    props: &LayersTabProps<'_>,
    drag_pointer_down: bool,
    drag_pointer_pos: Option<Pos2>,
    accent: Color32,
    s: &Strings,
    actions: &mut Vec<LayersTabAction>,
) {
    let move_targets: Vec<(u64, String)> = doc
        .all_layers
        .iter()
        .filter(|l| l.kind == UiLayerNodeKind::Vector && l.id != layer.id && !l.effectively_locked)
        .map(|l| (l.id, l.name.to_owned()))
        .collect();

    for child in layer.vector_children {
        let spec = KritaLayerRowSpec {
            id: child.id,
            name: child.name,
            kind_icon: child.kind_icon,
            show_kind_badge: false,
            depth: layer.depth + 1,
            can_expand: false,
            vector_child: true,
            expanded: false,
            visible: child.visible,
            locked: child.locked,
            alpha_locked: false,
            inherit_alpha: false,
            selected: child.selected,
            multi_selected: false,
            color_label: None,
            thumb_fill: None,
            thumb_tex: None,
            alpha_lock_tip: "",
            inherit_alpha_tip: "",
        };
        let mut rename_buf = if child.is_renaming {
            props.renaming_buf.to_owned()
        } else {
            String::new()
        };
        let (out, row, commit_rename) = ui
            .push_id((layer.id, child.id), |ui| {
                ui.add_enabled_ui(layer.vector_children_editable, |ui| {
                    krita_layer_row(
                        ui,
                        &spec,
                        if child.is_renaming {
                            Some(&mut rename_buf)
                        } else {
                            None
                        },
                    )
                })
                .inner
            })
            .inner;
        if child.is_renaming && !commit_rename && rename_buf != props.renaming_buf {
            actions.push(LayersTabAction::UpdateRenameBuf(rename_buf.clone()));
        }
        if layer.vector_children_editable && child.editable && row.drag_started() {
            actions.push(LayersTabAction::StartDrag(UiLayerDragPayload::VectorItem {
                layer_id: layer.id,
                item_id: child.id,
            }));
        }
        if layer.vector_children_editable
            && let Some(UiLayerDragPayload::VectorItem {
                layer_id: src_lid,
                item_id: src_item_id,
            }) = props.drag_payload
            && (src_lid != layer.id || src_item_id != child.id)
            && let Some(ppos) = drag_pointer_pos
            && row.rect.contains(ppos)
        {
            let top_half = ppos.y < row.rect.center().y;
            let line_y = if top_half {
                row.rect.top()
            } else {
                row.rect.bottom()
            };
            ui.painter().line_segment(
                [
                    Pos2::new(row.rect.left(), line_y),
                    Pos2::new(row.rect.right(), line_y),
                ],
                Stroke::new(2.0, accent),
            );
            if !drag_pointer_down {
                let insert_idx = if top_half {
                    child.source_index + 1
                } else {
                    child.source_index
                };
                actions.push(LayersTabAction::MoveVectorItemsToLayer {
                    src_layer_id: src_lid,
                    src_item_id,
                    dst_layer_id: layer.id,
                    insert_at: Some(insert_idx),
                });
            }
        }
        if commit_rename {
            actions.push(LayersTabAction::CommitRenameVectorChild {
                layer_id: layer.id,
                item_id: child.id,
                source_index: child.source_index,
                name: rename_buf,
            });
        }
        if out.double_clicked && !child.locked {
            actions.push(LayersTabAction::BeginRenameVectorChild {
                layer_id: layer.id,
                item_id: child.id,
                current_name: child.name.to_owned(),
            });
        }
        if out.toggle_visible {
            actions.push(LayersTabAction::ToggleVectorChildVisibility {
                layer_id: layer.id,
                source_index: child.source_index,
            });
        }
        if out.toggle_lock {
            actions.push(LayersTabAction::ToggleVectorChildLock {
                layer_id: layer.id,
                source_index: child.source_index,
            });
        }
        if out.selected && child.editable {
            let (shift, cmd_or_ctrl) =
                ui.input(|i| (i.modifiers.shift, i.modifiers.command || i.modifiers.ctrl));
            actions.push(LayersTabAction::SelectVectorChild {
                layer_id: layer.id,
                item_id: child.id,
                shift,
                cmd_or_ctrl,
            });
        }
        if layer.vector_children_editable
            && let Some(action) = vector_shape_row_menu(&row, s, child.editable, &move_targets)
        {
            actions.push(LayersTabAction::VectorChildMenu {
                layer_id: layer.id,
                item_id: child.id,
                source_index: child.source_index,
                action: UiVectorChildMenuAction::from(action),
            });
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_layers_empty_context_menu(
    anchor_resp: &egui::Response,
    id_salt: &str,
    labels: LayersTabLabels<'_>,
    s: &Strings,
    actions: &mut Vec<LayersTabAction>,
) {
    egui::Popup::context_menu(anchor_resp)
        .id(anchor_resp.id.with(id_salt))
        .frame(sharp_popup_frame(&anchor_resp.ctx))
        .show(|ui| {
            ui.set_width(224.0);
            ui.set_max_width(224.0);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            ui.add_space(4.0);
            if sharp_menu_item(ui, s.new_layer, None) {
                actions.push(LayersTabAction::AddDefaultLayer);
                ui.close();
            }
            sharp_menu_separator(ui);
            if sharp_menu_item(
                ui,
                s.menu_merge_visible,
                Some(labels.merge_visible_shortcut),
            ) {
                actions.push(LayersTabAction::MergeVisible);
                ui.close();
            }
            if sharp_menu_item(ui, s.menu_flatten_image, None) {
                actions.push(LayersTabAction::FlattenImage);
                ui.close();
            }
            ui.add_space(4.0);
        });
}

#[allow(clippy::too_many_arguments)]
fn render_background_layer_row_and_popup(
    ui: &mut Ui,
    doc: &LayersDocProps<'_>,
    bg_hex_input: &str,
    drag_payload: Option<UiLayerDragPayload>,
    drag_pointer_down: bool,
    drag_pointer_pos: Option<Pos2>,
    labels: LayersTabLabels<'_>,
    s: &Strings,
    actions: &mut Vec<LayersTabAction>,
) {
    let p = sharp_palette(ui.ctx());
    let bg_rgba = doc.background_rgba;
    let bg_tag = if bg_rgba[3] == 0 {
        s.new_doc_bg_transparent.to_owned()
    } else if bg_rgba == [255, 255, 255, 255] {
        s.new_doc_bg_white.to_owned()
    } else if bg_rgba == [0, 0, 0, 255] {
        s.new_doc_bg_black.to_owned()
    } else {
        format!("#{:02X}{:02X}{:02X}", bg_rgba[0], bg_rgba[1], bg_rgba[2])
    };
    let bg_resp = background_layer_row(ui, s.bg_layer_label, &bg_tag, bg_rgba);
    if let (Some(UiLayerDragPayload::Layer(src_id)), Some(ppos)) = (drag_payload, drag_pointer_pos)
        && bg_resp.rect.contains(ppos)
        && !doc
            .all_layers
            .iter()
            .find(|l| l.id == src_id)
            .is_some_and(|l| l.kind.is_mask())
    {
        ui.painter().line_segment(
            [
                Pos2::new(bg_resp.rect.left(), bg_resp.rect.top()),
                Pos2::new(bg_resp.rect.right(), bg_resp.rect.top()),
            ],
            Stroke::new(2.0, p.accent),
        );
        if !drag_pointer_down {
            actions.push(LayersTabAction::ReparentLayer {
                id: src_id,
                new_parent_id: None,
                insert_before_id: None,
                insert_at_bottom: true,
            });
        }
    }
    if bg_resp.clicked() && bg_rgba[3] > 0 {
        actions.push(LayersTabAction::SetBgHexInput(format!(
            "{:02X}{:02X}{:02X}",
            bg_rgba[0], bg_rgba[1], bg_rgba[2]
        )));
    }
    egui::Popup::menu(&bg_resp)
        .id(ui.scope_id().with("bg_layer_popup"))
        .frame(sharp_popup_frame(ui.ctx()))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(224.0);
            ui.set_max_width(224.0);
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            if sharp_menu_selectable_item(ui, s.new_doc_bg_transparent, bg_rgba[3] == 0) {
                actions.push(LayersTabAction::SetDocumentBackground([0, 0, 0, 0]));
                ui.close();
            }
            if sharp_menu_selectable_item(ui, s.new_doc_bg_white, bg_rgba == [255, 255, 255, 255]) {
                actions.push(LayersTabAction::SetDocumentBackground([255, 255, 255, 255]));
                ui.close();
            }
            if sharp_menu_selectable_item(ui, s.new_doc_bg_black, bg_rgba == [0, 0, 0, 255]) {
                actions.push(LayersTabAction::SetDocumentBackground([0, 0, 0, 255]));
                ui.close();
            }
            let fg_rgba = [doc.fg_color[0], doc.fg_color[1], doc.fg_color[2], 255];
            if sharp_menu_item(ui, s.bg_use_fg, None) {
                actions.push(LayersTabAction::SetDocumentBackground(fg_rgba));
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
                    if let Some(pick) = color_cube_picker(ui, cur_rgb, 76.0) {
                        actions.push(LayersTabAction::SetBgHexInput(format!(
                            "{:02X}{:02X}{:02X}",
                            pick.rgb[0], pick.rgb[1], pick.rgb[2]
                        )));
                        actions.push(LayersTabAction::SetDocumentBackground([
                            pick.rgb[0],
                            pick.rgb[1],
                            pick.rgb[2],
                            255,
                        ]));
                    }
                    ui.horizontal(|ui| {
                        ui.label("#");
                        let mut hex_buf = bg_hex_input.to_owned();
                        let resp =
                            sharp_text_input(ui, &mut hex_buf, "RRGGBB", Vec2::new(72.0, 22.0));
                        if resp.changed() {
                            actions.push(LayersTabAction::SetBgHexInput(hex_buf.clone()));
                            if let Some(rgb) = parse_picker_hex(&hex_buf) {
                                actions.push(LayersTabAction::SetDocumentBackground([
                                    rgb[0], rgb[1], rgb[2], 255,
                                ]));
                            }
                        }
                    });
                });
            sharp_menu_separator(ui);
            if sharp_menu_item(ui, s.bg_clone_to_layer, None) {
                actions.push(LayersTabAction::CloneBackgroundToLayer);
                ui.close();
            }
            ui.add_space(4.0);
        });
    render_layers_empty_context_menu(&bg_resp, "bg_layer_context_menu", labels, s, actions);
}

fn render_layers_bottom_bar(
    ui: &mut Ui,
    active_layer_id: u64,
    border: Color32,
    s: &Strings,
    actions: &mut Vec<LayersTabAction>,
) {
    let div_y = ui.cursor().top();
    ui.painter().line_segment(
        [
            Pos2::new(ui.max_rect().left(), div_y),
            Pos2::new(ui.max_rect().right(), div_y),
        ],
        Stroke::new(1.0, border),
    );
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        if sharp_icon_button(ui, PainterIcon::Plus, Vec2::splat(24.0), false, s.new_layer).clicked()
        {
            actions.push(LayersTabAction::AddDefaultLayer);
        }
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
                    (UiLayerNodeKind::Paint, s.layer_kind_paint),
                    (UiLayerNodeKind::Vector, s.layer_kind_vector),
                    (UiLayerNodeKind::Group, s.layer_kind_group),
                    (UiLayerNodeKind::Fill, s.layer_kind_fill),
                    (UiLayerNodeKind::Clone, s.layer_kind_clone),
                    (UiLayerNodeKind::Filter, s.layer_kind_filter),
                    (UiLayerNodeKind::File, s.layer_kind_file),
                    (UiLayerNodeKind::TransparencyMask, s.layer_kind_trans_mask),
                    (UiLayerNodeKind::FilterMask, s.layer_kind_effect_filter_mask),
                    (
                        UiLayerNodeKind::TransformMask,
                        s.layer_kind_effect_transform_mask,
                    ),
                ] {
                    if sharp_menu_item(ui, lbl, None) {
                        actions.push(LayersTabAction::AddLayerOfKind {
                            kind,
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
            actions.push(LayersTabAction::AddLayerOfKind {
                kind: UiLayerNodeKind::Group,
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
            actions.push(LayersTabAction::AddLayerOfKind {
                kind: UiLayerNodeKind::TransparencyMask,
                parent_id: Some(active_layer_id),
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
            actions.push(LayersTabAction::RemoveLayer(active_layer_id));
        }
    });
}

/// Render the Layers tab (filter input, blend/opacity/fill quick row, mask effect inspector,
/// scrollable layer tree with vector children, drag-and-drop, context menu, background row,
/// and bottom action bar) as a pure Tier 2 component.
pub fn render_layers_tab(ui: &mut Ui, props: &LayersTabProps<'_>, s: &Strings) -> LayersTabOutcome {
    let mut outcome = LayersTabOutcome::default();
    let p = sharp_palette(ui.ctx());
    let toolbar_h = 30.0;

    let mut filter_buf = props.filter_text.to_owned();
    if sharp_text_input(
        ui,
        &mut filter_buf,
        s.layer_filter_hint,
        Vec2::new(ui.available_width(), 22.0),
    )
    .changed()
    {
        outcome
            .actions
            .push(LayersTabAction::SetFilterText(filter_buf.clone()));
    }
    ui.add_space(4.0);

    let Some(doc) = &props.doc else {
        return outcome;
    };

    render_layers_top_controls(
        ui,
        doc,
        props.slider_drawer,
        props.labels,
        s,
        &mut outcome.actions,
    );

    let bg_row_h = 32.0;
    let bottom_fixed_h = bg_row_h + toolbar_h;
    let list_max_h = (ui.available_height() - bottom_fixed_h).max(36.0);
    let q = filter_buf.trim().to_ascii_lowercase();
    let drag_pointer_down = ui.input(|i| i.pointer.primary_down());
    let drag_pointer_pos = ui.input(|i| i.pointer.interact_pos().or(i.pointer.hover_pos()));

    egui::ScrollArea::vertical()
        .id_salt("layers_list_scroll")
        .max_height(list_max_h)
        .auto_shrink([false, true])
        .show(ui, |ui| {
            for layer in doc.visible_layers {
                if !q.is_empty() && !layer.name.to_ascii_lowercase().contains(&q) {
                    continue;
                }
                let spec = KritaLayerRowSpec {
                    id: layer.id,
                    name: layer.name,
                    kind_icon: layer.kind.icon(),
                    show_kind_badge: layer.kind != UiLayerNodeKind::Paint
                        && layer.kind != UiLayerNodeKind::Fill,
                    depth: layer.depth,
                    can_expand: layer.can_expand,
                    vector_child: false,
                    expanded: layer.expanded,
                    visible: layer.visible,
                    locked: layer.locked,
                    alpha_locked: layer.alpha_locked,
                    inherit_alpha: layer.inherit_alpha,
                    selected: layer.selected,
                    multi_selected: layer.multi_selected,
                    color_label: layer.color_label.rgb(),
                    thumb_fill: layer.thumb_fill,
                    thumb_tex: layer.thumb_tex,
                    alpha_lock_tip: s.layer_alpha_lock_tip,
                    inherit_alpha_tip: s.layer_inherit_alpha_tip,
                };
                let mut rename_buf = if layer.is_renaming {
                    props.renaming_buf.to_owned()
                } else {
                    String::new()
                };
                let (out, row_resp, commit_rename) = krita_layer_row(
                    ui,
                    &spec,
                    if layer.is_renaming {
                        Some(&mut rename_buf)
                    } else {
                        None
                    },
                );
                if layer.is_renaming && !commit_rename && rename_buf != props.renaming_buf {
                    outcome
                        .actions
                        .push(LayersTabAction::UpdateRenameBuf(rename_buf.clone()));
                }
                if row_resp.drag_started() {
                    outcome
                        .actions
                        .push(LayersTabAction::StartDrag(UiLayerDragPayload::Layer(
                            layer.id,
                        )));
                }
                render_layer_drag_target(
                    ui,
                    doc,
                    layer,
                    row_resp.rect,
                    props.drag_payload,
                    drag_pointer_down,
                    drag_pointer_pos,
                    p.accent,
                    &mut outcome.actions,
                );
                if commit_rename {
                    outcome.actions.push(LayersTabAction::CommitRenameLayer {
                        id: layer.id,
                        name: rename_buf,
                    });
                }
                if out.double_clicked {
                    outcome.actions.push(LayersTabAction::BeginRenameLayer {
                        id: layer.id,
                        current_name: layer.name.to_owned(),
                    });
                }
                if layer.has_fx {
                    render_layer_fx_badge(
                        ui,
                        layer.id,
                        row_resp.rect,
                        props.labels.fx_badge,
                        s.ls_blending_options,
                        &mut outcome.actions,
                    );
                }
                if out.selected {
                    let (cmd_down, shift_down, alt_down) = ui.input(|i| {
                        (
                            i.modifiers.command || i.modifiers.ctrl,
                            i.modifiers.shift,
                            i.modifiers.alt,
                        )
                    });
                    if cmd_down && out.thumb_clicked {
                        let op = if shift_down && alt_down {
                            LayerSelectionOp::Intersect
                        } else if shift_down {
                            LayerSelectionOp::Add
                        } else if alt_down {
                            LayerSelectionOp::Subtract
                        } else {
                            LayerSelectionOp::Replace
                        };
                        outcome
                            .actions
                            .push(LayersTabAction::SelectLayerAlpha { id: layer.id, op });
                    } else if cmd_down {
                        outcome
                            .actions
                            .push(LayersTabAction::ToggleLayerSelection(layer.id));
                    } else if shift_down {
                        outcome
                            .actions
                            .push(LayersTabAction::SelectLayerRange { to_id: layer.id });
                    } else {
                        outcome.actions.push(LayersTabAction::SelectLayer(layer.id));
                    }
                }
                if out.toggle_expand {
                    outcome
                        .actions
                        .push(LayersTabAction::ToggleGroupExpanded(layer.id));
                }
                if out.toggle_visible {
                    outcome
                        .actions
                        .push(LayersTabAction::ToggleLayerVisibility(layer.id));
                }
                if out.toggle_alpha_lock {
                    outcome
                        .actions
                        .push(LayersTabAction::ToggleLayerAlphaLock(layer.id));
                }
                if out.toggle_inherit_alpha {
                    outcome
                        .actions
                        .push(LayersTabAction::ToggleLayerInheritAlpha(layer.id));
                }
                if out.toggle_lock {
                    outcome
                        .actions
                        .push(LayersTabAction::ToggleLayerLock(layer.id));
                }

                render_layer_context_menu(
                    &row_resp,
                    doc,
                    layer,
                    props.labels,
                    s,
                    &mut outcome.actions,
                );

                if layer.kind == UiLayerNodeKind::Vector && layer.expanded {
                    render_vector_children_rows(
                        ui,
                        doc,
                        layer,
                        props,
                        drag_pointer_down,
                        drag_pointer_pos,
                        p.accent,
                        s,
                        &mut outcome.actions,
                    );
                }
            }
        });

    let empty_h = (ui.available_height() - bottom_fixed_h).max(0.0);
    if empty_h > 0.0 {
        let (_rect, empty_resp) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), empty_h), Sense::click());
        render_layers_empty_context_menu(
            &empty_resp,
            "layers_empty_context_menu",
            props.labels,
            s,
            &mut outcome.actions,
        );
    }

    render_background_layer_row_and_popup(
        ui,
        doc,
        props.bg_hex_input,
        props.drag_payload,
        drag_pointer_down,
        drag_pointer_pos,
        props.labels,
        s,
        &mut outcome.actions,
    );

    render_layers_bottom_bar(ui, doc.active_layer_id, p.border, s, &mut outcome.actions);

    outcome
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run_tool_rail_frame(
        ctx: &egui::Context,
        viewport_h: f32,
        two_cols: bool,
        bottom_reserved: f32,
        tool_count: usize,
    ) -> (Rect, Rect, bool) {
        let mut tools_rect = Rect::NOTHING;
        let mut bottom_rect = Rect::NOTHING;
        let mut toggled = false;

        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(
                Pos2::ZERO,
                Vec2::new(800.0, viewport_h),
            )),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            toggled = dock_tool_rail_left_with_toggle(
                ui,
                two_cols,
                "Toggle",
                bottom_reserved,
                |ui| {
                    tools_rect = ui.max_rect();
                    for _ in 0..tool_count {
                        ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
                    }
                    tool_rail_group_divider(ui);
                },
                |ui| {
                    let (r, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), (bottom_reserved - 8.0).max(10.0)),
                        Sense::hover(),
                    );
                    bottom_rect = r;
                },
            );
            egui::CentralPanel::default().show(ui, |_ui| {});
        });
        out.textures_delta.clear();

        (tools_rect, bottom_rect, toggled)
    }

    #[test]
    fn tool_rail_scroll_and_bottom_do_not_collide_on_short_window() {
        let ctx = egui::Context::default();
        // Run two frames so egui settles panel sizes cleanly
        let _ = run_tool_rail_frame(&ctx, 220.0, false, 80.0, 20);
        let (tools_rect, bottom_rect, _) = run_tool_rail_frame(&ctx, 220.0, false, 80.0, 20);
        // Tools start below the 18px toggle strip, bottom is pinned below scroll area
        assert!(tools_rect.top() >= 18.0);
        assert!(bottom_rect.top() >= 130.0);
        assert!(bottom_rect.bottom() <= 220.0 + 0.5);
    }

    #[test]
    fn tool_rail_toggle_click_returns_true() {
        let ctx = egui::Context::default();
        let _ = run_tool_rail_frame(&ctx, 600.0, false, 80.0, 5);
        let mut toggled = false;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 600.0))),
            events: vec![
                egui::Event::PointerMoved(Pos2::new(16.0, 9.0)),
                egui::Event::PointerButton {
                    pos: Pos2::new(16.0, 9.0),
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: Pos2::new(16.0, 9.0),
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            toggled =
                dock_tool_rail_left_with_toggle(ui, false, "Toggle", 80.0, |_ui| {}, |_ui| {});
            egui::CentralPanel::default().show(ui, |_ui| {});
        });
        out.textures_delta.clear();
        assert!(toggled);
    }

    #[test]
    fn channels_tab_renders_and_emits_activate_action_on_row_click() {
        let ctx = egui::Context::default();
        let s = crate::i18n::Strings::for_locale(crate::i18n::UiLocale::En);
        let saved = [SavedChannelItem {
            id: 42,
            name: "Alpha 1",
            overlay_color: [255, 64, 64],
            visible: true,
        }];
        let props = ChannelsTabProps {
            channel_visible: [true; 4],
            channel_locked: [false; 4],
            channel_solo: None,
            active_channel_idx: 0,
            active_saved_channel_id: None,
            saved_channels: &saved,
        };

        let raw_layout = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 320.0))),
            ..Default::default()
        };
        let mut out0 = ctx.run_ui(raw_layout, |ui| {
            dock_sidebar_right(ui, 260.0, 200.0, 400.0, |ui| {
                let _ = render_channels_tab(ui, &props, &s);
            });
            egui::CentralPanel::default().show(ui, |_ui| {});
        });
        out0.textures_delta.clear();

        // Click the Red channel row (row 1, y ~ 45px, inside the body rect between eye & lock)
        let click_pos = Pos2::new(120.0, 45.0);
        let raw_click = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 320.0))),
            events: vec![
                egui::Event::PointerMoved(click_pos),
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: click_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            ..Default::default()
        };
        let mut outcome = ChannelsTabOutcome::default();
        let mut out1 = ctx.run_ui(raw_click, |ui| {
            dock_sidebar_right(ui, 260.0, 200.0, 400.0, |ui| {
                outcome = render_channels_tab(ui, &props, &s);
            });
            egui::CentralPanel::default().show(ui, |_ui| {});
        });
        out1.textures_delta.clear();

        assert_eq!(
            outcome.actions,
            vec![ChannelsTabAction::ActivateBuiltinChannel {
                row_idx: 1,
                channel: Some(0),
            }]
        );
    }

    #[test]
    fn paths_tab_renders_empty_and_entries_and_emits_select_action() {
        let ctx = egui::Context::default();
        let s = crate::i18n::Strings::for_locale(crate::i18n::UiLocale::En);

        // Empty state smoke render
        let empty_props = PathsTabProps {
            entries: &[],
            has_vector_target: false,
            has_selection: false,
        };
        let mut out_empty = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 320.0))),
                ..Default::default()
            },
            |ui| {
                dock_sidebar_right(ui, 260.0, 200.0, 400.0, |ui| {
                    let out = render_paths_tab(ui, &empty_props, &s);
                    assert!(out.actions.is_empty());
                });
                egui::CentralPanel::default().show(ui, |_ui| {});
            },
        );
        out_empty.textures_delta.clear();

        // Populated state + row click
        let entries = [PathRowItem {
            layer_id: 10,
            item_id: 99,
            name: "Path 1",
            tint: Some(Color32::from_rgb(80, 160, 240)),
            visible: true,
            locked: false,
            selected: false,
        }];
        let props = PathsTabProps {
            entries: &entries,
            has_vector_target: true,
            has_selection: true,
        };
        let mut out0 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 320.0))),
                ..Default::default()
            },
            |ui| {
                dock_sidebar_right(ui, 260.0, 200.0, 400.0, |ui| {
                    let _ = render_paths_tab(ui, &props, &s);
                });
                egui::CentralPanel::default().show(ui, |_ui| {});
            },
        );
        out0.textures_delta.clear();

        let click_pos = Pos2::new(120.0, 15.0);
        let mut outcome = PathsTabOutcome::default();
        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 320.0))),
                events: vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                dock_sidebar_right(ui, 260.0, 200.0, 400.0, |ui| {
                    outcome = render_paths_tab(ui, &props, &s);
                });
                egui::CentralPanel::default().show(ui, |_ui| {});
            },
        );
        out1.textures_delta.clear();

        assert_eq!(
            outcome.actions,
            vec![PathsTabAction::SelectPath {
                layer_id: 10,
                item_id: 99,
                toggle_multi: false,
            }]
        );
    }

    fn make_test_layers_props<'a>(
        visible_layers: &'a [LayerTreeRowProps<'a>],
        all_layers: &'a [LayerHierarchyItem<'a>],
        slider_drawer: UiLayerSliderDrawer,
    ) -> LayersTabProps<'a> {
        LayersTabProps {
            filter_text: "",
            slider_drawer,
            renaming_buf: "",
            bg_hex_input: "FFFFFF",
            drag_payload: None,
            doc: Some(LayersDocProps {
                active_layer_id: 1,
                background_rgba: [255, 255, 255, 255],
                fg_color: [0, 0, 0],
                selected_shape: None,
                active_layer: Some(ActiveLayerQuickProps {
                    id: 1,
                    blend_mode: UiLayerBlendMode::Normal,
                    opacity_pct: 100,
                    fill_pct: 100,
                    locked: false,
                    mask_effect: None,
                    mask_max_offset: [800.0, 600.0],
                }),
                visible_layers,
                all_layers,
                has_copied_layer_style: false,
            }),
            labels: LayersTabLabels::default(),
        }
    }

    #[test]
    fn layers_tab_renders_empty_no_doc_cleanly() {
        let ctx = egui::Context::default();
        let s = crate::i18n::Strings::for_locale(crate::i18n::UiLocale::En);
        let props = LayersTabProps {
            filter_text: "",
            slider_drawer: UiLayerSliderDrawer::None,
            renaming_buf: "",
            bg_hex_input: "",
            drag_payload: None,
            doc: None,
            labels: LayersTabLabels::default(),
        };
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 320.0))),
                ..Default::default()
            },
            |ui| {
                dock_sidebar_right(ui, 260.0, 200.0, 400.0, |ui| {
                    let outcome = render_layers_tab(ui, &props, &s);
                    assert!(outcome.actions.is_empty());
                });
                egui::CentralPanel::default().show(ui, |_ui| {});
            },
        );
        out.textures_delta.clear();
    }

    #[test]
    fn layers_tab_renders_rows_and_emits_select_and_bottom_actions() {
        let ctx = egui::Context::default();
        let s = crate::i18n::Strings::for_locale(crate::i18n::UiLocale::En);
        let vec_children = [VectorChildRowProps {
            id: 501,
            source_index: 0,
            name: "Rect 1",
            kind_icon: PainterIcon::ShapeTool,
            visible: true,
            locked: false,
            editable: true,
            selected: false,
            is_renaming: false,
        }];
        let visible_layers = [
            LayerTreeRowProps {
                id: 1,
                name: "Layer 1",
                kind: UiLayerNodeKind::Paint,
                depth: 0,
                parent_id: None,
                can_expand: false,
                expanded: false,
                visible: true,
                locked: false,
                effectively_locked: false,
                alpha_locked: false,
                inherit_alpha: false,
                selected: true,
                multi_selected: false,
                color_label: UiLayerColorLabel::Blue,
                thumb_fill: None,
                thumb_tex: None,
                has_fx: true,
                has_any_style: true,
                has_text: false,
                is_renaming: false,
                vector_children_editable: false,
                vector_children: &[],
            },
            LayerTreeRowProps {
                id: 2,
                name: "Vector 1",
                kind: UiLayerNodeKind::Vector,
                depth: 0,
                parent_id: None,
                can_expand: true,
                expanded: true,
                visible: true,
                locked: false,
                effectively_locked: false,
                alpha_locked: false,
                inherit_alpha: false,
                selected: false,
                multi_selected: false,
                color_label: UiLayerColorLabel::None,
                thumb_fill: None,
                thumb_tex: None,
                has_fx: false,
                has_any_style: false,
                has_text: false,
                is_renaming: false,
                vector_children_editable: true,
                vector_children: &vec_children,
            },
        ];
        let all_layers = [
            LayerHierarchyItem {
                id: 1,
                name: "Layer 1",
                kind: UiLayerNodeKind::Paint,
                parent_id: None,
                effectively_locked: false,
            },
            LayerHierarchyItem {
                id: 2,
                name: "Vector 1",
                kind: UiLayerNodeKind::Vector,
                parent_id: None,
                effectively_locked: false,
            },
        ];
        let props =
            make_test_layers_props(&visible_layers, &all_layers, UiLayerSliderDrawer::Opacity);

        // First frame to settle layout & discover positions
        let mut out0 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 360.0))),
                ..Default::default()
            },
            |ui| {
                dock_sidebar_right(ui, 260.0, 200.0, 400.0, |ui| {
                    let _ = render_layers_tab(ui, &props, &s);
                });
                egui::CentralPanel::default().show(ui, |_ui| {});
            },
        );
        out0.textures_delta.clear();

        // Layout:
        // filter input (22px + 4px) + quick row (22px + 4px) + inline slider (24px + 4px) = ~84px
        // Row 1 ("Layer 1"): ~84..114, Row 2 ("Vector 1"): ~114..144
        // Click body of Row 2 ("Vector 1") around x=120, y=126
        let click_row2 = Pos2::new(120.0, 126.0);
        let mut outcome_select = LayersTabOutcome::default();
        let mut out1 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 360.0))),
                events: vec![
                    egui::Event::PointerMoved(click_row2),
                    egui::Event::PointerButton {
                        pos: click_row2,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: click_row2,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                dock_sidebar_right(ui, 260.0, 200.0, 400.0, |ui| {
                    outcome_select = render_layers_tab(ui, &props, &s);
                });
                egui::CentralPanel::default().show(ui, |_ui| {});
            },
        );
        out1.textures_delta.clear();
        assert_eq!(
            outcome_select.actions,
            vec![LayersTabAction::SelectLayer(2)]
        );

        // Click bottom "+" button (sidebar x ~ 16, y near bottom ~ 344)
        let click_add = Pos2::new(18.0, 344.0);
        let mut outcome_add = LayersTabOutcome::default();
        let mut out2 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(260.0, 360.0))),
                events: vec![
                    egui::Event::PointerMoved(click_add),
                    egui::Event::PointerButton {
                        pos: click_add,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: click_add,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                dock_sidebar_right(ui, 260.0, 200.0, 400.0, |ui| {
                    outcome_add = render_layers_tab(ui, &props, &s);
                });
                egui::CentralPanel::default().show(ui, |_ui| {});
            },
        );
        out2.textures_delta.clear();
        assert_eq!(outcome_add.actions, vec![LayersTabAction::AddDefaultLayer]);
    }

    fn find_text_center(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Pos2> {
        fn walk(shape: &egui::epaint::Shape, needle: &str) -> Option<Pos2> {
            match shape {
                egui::epaint::Shape::Text(text) => {
                    if text.galley.text() == needle {
                        return Some(text.pos + text.galley.size() * 0.5);
                    }
                    None
                }
                egui::epaint::Shape::Vec(vec) => vec.iter().find_map(|s| walk(s, needle)),
                _ => None,
            }
        }
        shapes.iter().find_map(|cs| walk(&cs.shape, needle))
    }

    fn run_layers_frame(
        ctx: &egui::Context,
        size: Vec2,
        events: Vec<egui::Event>,
        props: &LayersTabProps<'_>,
        s: &Strings,
    ) -> (LayersTabOutcome, Vec<egui::epaint::ClippedShape>) {
        let mut outcome = LayersTabOutcome::default();
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ui| {
                dock_sidebar_right(ui, size.x, 200.0, 400.0, |ui| {
                    outcome = render_layers_tab(ui, props, s);
                });
                egui::CentralPanel::default().show(ui, |_ui| {});
            },
        );
        out.textures_delta.clear();
        (outcome, out.shapes)
    }

    fn pointer_click_events(pos: Pos2, button: egui::PointerButton) -> Vec<egui::Event> {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::PointerButton {
                pos,
                button,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn layers_tab_context_menu_emits_blending_rasterize_merge_and_flatten() {
        let ctx = egui::Context::default();
        let s = crate::i18n::Strings::for_locale(crate::i18n::UiLocale::En);
        let size = Vec2::new(260.0, 600.0);
        let visible_layers = [LayerTreeRowProps {
            id: 2,
            name: "Vector 1",
            kind: UiLayerNodeKind::Vector,
            depth: 0,
            parent_id: None,
            can_expand: true,
            expanded: false,
            visible: true,
            locked: false,
            effectively_locked: false,
            alpha_locked: false,
            inherit_alpha: false,
            selected: true,
            multi_selected: false,
            color_label: UiLayerColorLabel::None,
            thumb_fill: None,
            thumb_tex: None,
            has_fx: false,
            has_any_style: false,
            has_text: true,
            is_renaming: false,
            vector_children_editable: true,
            vector_children: &[],
        }];
        let all_layers = [LayerHierarchyItem {
            id: 2,
            name: "Vector 1",
            kind: UiLayerNodeKind::Vector,
            parent_id: None,
            effectively_locked: false,
        }];
        let props = make_test_layers_props(&visible_layers, &all_layers, UiLayerSliderDrawer::None);

        let (_, shapes0) = run_layers_frame(&ctx, size, Vec::new(), &props, &s);
        let row_pos = find_text_center(&shapes0, "Vector 1").expect("Vector 1 row rendered");

        for (menu_label, expected_action) in [
            (s.ls_blending_options, LayersTabAction::OpenLayerStyle(2)),
            (s.menu_rasterize_layer, LayersTabAction::RasterizeLayer(2)),
            (
                s.menu_rasterize_text,
                LayersTabAction::RasterizeLayerText(2),
            ),
            (s.menu_merge_visible, LayersTabAction::MergeVisible),
            (s.menu_flatten_image, LayersTabAction::FlattenImage),
        ] {
            let _ = run_layers_frame(
                &ctx,
                size,
                pointer_click_events(row_pos, egui::PointerButton::Secondary),
                &props,
                &s,
            );
            let (_, shapes_menu) = run_layers_frame(&ctx, size, Vec::new(), &props, &s);
            let item_pos = find_text_center(&shapes_menu, menu_label)
                .unwrap_or_else(|| panic!("menu item '{menu_label}' not rendered"));
            let (outcome, _) = run_layers_frame(
                &ctx,
                size,
                pointer_click_events(item_pos, egui::PointerButton::Primary),
                &props,
                &s,
            );
            assert!(
                outcome.actions.contains(&expected_action),
                "expected {expected_action:?} when clicking '{menu_label}', got {:?}",
                outcome.actions
            );
            let _ = run_layers_frame(&ctx, size, Vec::new(), &props, &s);
        }
    }

    #[test]
    fn layers_tab_background_and_empty_space_context_menus() {
        let ctx = egui::Context::default();
        let s = crate::i18n::Strings::for_locale(crate::i18n::UiLocale::En);
        let size = Vec2::new(260.0, 420.0);
        let visible_layers = [LayerTreeRowProps {
            id: 1,
            name: "Layer 1",
            kind: UiLayerNodeKind::Paint,
            depth: 0,
            parent_id: None,
            can_expand: false,
            expanded: false,
            visible: true,
            locked: false,
            effectively_locked: false,
            alpha_locked: false,
            inherit_alpha: false,
            selected: true,
            multi_selected: false,
            color_label: UiLayerColorLabel::None,
            thumb_fill: None,
            thumb_tex: None,
            has_fx: false,
            has_any_style: false,
            has_text: false,
            is_renaming: false,
            vector_children_editable: false,
            vector_children: &[],
        }];
        let all_layers = [LayerHierarchyItem {
            id: 1,
            name: "Layer 1",
            kind: UiLayerNodeKind::Paint,
            parent_id: None,
            effectively_locked: false,
        }];
        let props = make_test_layers_props(&visible_layers, &all_layers, UiLayerSliderDrawer::None);

        let (_, shapes0) = run_layers_frame(&ctx, size, Vec::new(), &props, &s);
        let row_pos = find_text_center(&shapes0, "Layer 1").expect("Layer 1 row rendered");
        let bg_pos = find_text_center(&shapes0, s.bg_layer_label).expect("Background row rendered");
        let empty_pos = Pos2::new(120.0, (row_pos.y + bg_pos.y) * 0.5);
        assert!(
            bg_pos.y - row_pos.y > 60.0,
            "expected empty area below list"
        );

        // Right-click empty area below the layer list
        for (menu_label, expected_action) in [
            (s.new_layer, LayersTabAction::AddDefaultLayer),
            (s.menu_merge_visible, LayersTabAction::MergeVisible),
            (s.menu_flatten_image, LayersTabAction::FlattenImage),
        ] {
            let _ = run_layers_frame(
                &ctx,
                size,
                pointer_click_events(empty_pos, egui::PointerButton::Secondary),
                &props,
                &s,
            );
            let (_, shapes_menu) = run_layers_frame(&ctx, size, Vec::new(), &props, &s);
            let item_pos = find_text_center(&shapes_menu, menu_label)
                .unwrap_or_else(|| panic!("empty menu item '{menu_label}' not rendered"));
            let (outcome, _) = run_layers_frame(
                &ctx,
                size,
                pointer_click_events(item_pos, egui::PointerButton::Primary),
                &props,
                &s,
            );
            assert!(
                outcome.actions.contains(&expected_action),
                "expected {expected_action:?} from empty space menu '{menu_label}', got {:?}",
                outcome.actions
            );
            let _ = run_layers_frame(&ctx, size, Vec::new(), &props, &s);
        }

        // Right-click Background row -> opens context menu (not left-click color popup)
        let _ = run_layers_frame(
            &ctx,
            size,
            pointer_click_events(bg_pos, egui::PointerButton::Secondary),
            &props,
            &s,
        );
        let (_, shapes_bg_ctx) = run_layers_frame(&ctx, size, Vec::new(), &props, &s);
        let merge_pos = find_text_center(&shapes_bg_ctx, s.menu_merge_visible)
            .expect("Background context menu Merge Visible item rendered");
        let (outcome_bg, _) = run_layers_frame(
            &ctx,
            size,
            pointer_click_events(merge_pos, egui::PointerButton::Primary),
            &props,
            &s,
        );
        assert!(
            outcome_bg.actions.contains(&LayersTabAction::MergeVisible),
            "expected MergeVisible from Background context menu, got {:?}",
            outcome_bg.actions
        );
        let _ = run_layers_frame(&ctx, size, Vec::new(), &props, &s);

        // Left-click Background row -> still opens Background Color popup cleanly
        let _ = run_layers_frame(
            &ctx,
            size,
            pointer_click_events(bg_pos, egui::PointerButton::Primary),
            &props,
            &s,
        );
        let (_, shapes_bg_popup) = run_layers_frame(&ctx, size, Vec::new(), &props, &s);
        assert!(
            find_text_center(&shapes_bg_popup, s.bg_clone_to_layer).is_some(),
            "left-click on Background row should still open Background Color popup"
        );
    }

    #[test]
    fn layers_tab_renders_custom_thumbnail_texture_when_provided() {
        let ctx = egui::Context::default();
        let s = crate::i18n::Strings::for_locale(crate::i18n::UiLocale::En);
        let size = Vec2::new(260.0, 320.0);
        let tex_id = egui::TextureId::Managed(77);
        let visible_layers = [LayerTreeRowProps {
            id: 1,
            name: "Paint 1",
            kind: UiLayerNodeKind::Paint,
            depth: 0,
            parent_id: None,
            can_expand: false,
            expanded: false,
            visible: true,
            locked: false,
            effectively_locked: false,
            alpha_locked: false,
            inherit_alpha: false,
            selected: true,
            multi_selected: false,
            color_label: UiLayerColorLabel::None,
            thumb_fill: None,
            thumb_tex: Some((tex_id, [48, 24])),
            has_fx: false,
            has_any_style: false,
            has_text: false,
            is_renaming: false,
            vector_children_editable: false,
            vector_children: &[],
        }];
        let all_layers = [LayerHierarchyItem {
            id: 1,
            name: "Paint 1",
            kind: UiLayerNodeKind::Paint,
            parent_id: None,
            effectively_locked: false,
        }];
        let props = make_test_layers_props(&visible_layers, &all_layers, UiLayerSliderDrawer::None);
        let (_, shapes) = run_layers_frame(&ctx, size, Vec::new(), &props, &s);

        fn has_texture_mesh(shapes: &[egui::epaint::ClippedShape], id: egui::TextureId) -> bool {
            shapes.iter().any(|cs| match &cs.shape {
                egui::Shape::Mesh(m) => m.texture_id == id,
                egui::Shape::Vec(v) => v.iter().any(|sub| match sub {
                    egui::Shape::Mesh(m) => m.texture_id == id,
                    _ => false,
                }),
                _ => false,
            })
        }
        assert!(
            has_texture_mesh(&shapes, tex_id),
            "expected layer row to render textured quad for thumbnail"
        );
    }
}
