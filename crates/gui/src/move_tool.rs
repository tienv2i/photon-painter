//! Unified Move Tool (`V`) state, contextual Options Bar (Auto-Select Layer/Group,
//! Show Transform Controls, Align & Distribute, Free Transform), and canvas overlays
//! modeled after Patchy / Photoshop's Move tool.

use egui::{Color32, CornerRadius, Painter, Pos2, Rect, Stroke, StrokeKind, Ui, Vec2};
use painter_core::engine::{
    AlignEdge, DistributeMode, FloatingTransformSession, RectF, TransformMode, VectorShapeItem,
};
use painter_ui_components::{
    CanvasViewTransform, PainterIcon, Strings, sharp_checkbox, sharp_icon_button, sharp_menu_item,
    sharp_palette, sharp_popup_frame, toolbar_divider,
};

#[allow(dead_code)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum MoveAutoSelectTarget {
    /// Select individual Vector/Text objects or whole Raster layers across layers (transparent areas pass through).
    #[default]
    Object,
    /// Select entire clicked layer (moves all items on a Vector layer together).
    Layer,
    /// Climb to outermost ancestor Group.
    Group,
}

/// Unified selectable object for the Move Tool (`V`):
/// - A whole Raster/Paint layer (when no pixel selection is active)
/// - An individual Vector/Text object inside a Vector layer
/// - A whole Layer or Group (under `Layer` / `Group` auto-select modes)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MoveTarget {
    Layer(u64),
    VectorObject { layer_id: u64, item_id: u64 },
}

impl MoveTarget {
    pub const fn layer_id(self) -> u64 {
        match self {
            Self::Layer(id) | Self::VectorObject { layer_id: id, .. } => id,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MoveToolbarAction {
    None,
    StartTransform(TransformMode),
    FlipHorizontal,
    FlipVertical,
    Rotate90Cw,
    Align(AlignEdge),
    Distribute(DistributeMode),
}

/// Active multi-target Move drag session supporting simultaneous Paint layers (via
/// `FloatingTransformSession`) and Vector/Text layers or individual Vector objects
/// (`(layer_id, before_all_items, selected_item_ids)` — empty `selected_item_ids` moves all items).
pub struct MultiLayerMoveDrag {
    pub doc_id: u64,
    pub start_doc: Pos2,
    pub paint_sessions: Vec<(FloatingTransformSession, (f32, f32))>,
    /// Unbounded Paint layers translated losslessly via `TiledSurface` offset:
    /// `(layer_id, start_offset, start_bounds_doc)`.
    pub unbounded_paint_layers: Vec<(u64, (i32, i32), [f32; 4])>,
    pub vector_layers: Vec<(u64, Vec<VectorShapeItem>, Vec<u64>)>,
    /// Precomputed sibling layer bounds for Smart Guides (cached once on drag start).
    pub cached_sibling_rects: Vec<RectF>,
    /// Last applied integer pixel delta for paint sessions to avoid redundant redraws.
    pub last_paint_offset: Option<(i32, i32)>,
    /// True once pointer moved past drag threshold (prevents bare click from emitting no-op undo).
    pub moved: bool,
}

pub struct MoveToolState {
    #[allow(dead_code)]
    pub auto_select: bool,
    pub auto_select_target: MoveAutoSelectTarget,
    pub align_to_canvas: bool,
    /// Document scope for `selected_targets` / `selected_layer_ids`.
    pub active_doc_id: Option<u64>,
    /// Unified cross-layer selection of Raster layers and individual Vector/Text objects.
    pub selected_targets: Vec<MoveTarget>,
    /// Distinct layer IDs derived from `selected_targets` (keeps Align/Distribute/Layer panel synced).
    pub selected_layer_ids: Vec<u64>,
    /// Hovered `(target, doc_bounds)` previewed when moving cursor over canvas.
    pub hover_outline: Option<(MoveTarget, [f32; 4])>,
    /// Active rubber-band multi-object selection `(doc_id, anchor_doc, current_doc, additive)`.
    pub marquee_drag: Option<(u64, Pos2, Pos2, bool)>,
    /// Right-click popup listing all visible objects/layers under the pointer `(screen_pos, [(target, label)])`.
    pub context_menu: Option<(Pos2, Vec<(MoveTarget, String)>)>,
    /// When clicking a target that is already part of a multi-selection, delay collapsing
    /// the selection until mouse-up if the user did not drag (Patchy/Photoshop behavior).
    pub pending_collapse_target: Option<MoveTarget>,
    /// Active multi-target drag session (Paint layers + individual Vector objects together).
    pub multi_drag: Option<MultiLayerMoveDrag>,
    /// Persistent non-destructive floating pixel selection session for the Move Tool (`V`).
    /// Kept alive across repeated drags / nudges until the user deselects, switches tools/layers,
    /// starts Free Transform, or commits explicitly.
    pub floating_selection: Option<FloatingTransformSession>,
}

impl Default for MoveToolState {
    fn default() -> Self {
        Self {
            auto_select: false,
            auto_select_target: MoveAutoSelectTarget::Object,
            align_to_canvas: false,
            active_doc_id: None,
            selected_targets: Vec::new(),
            selected_layer_ids: Vec::new(),
            hover_outline: None,
            marquee_drag: None,
            context_menu: None,
            pending_collapse_target: None,
            multi_drag: None,
            floating_selection: None,
        }
    }
}

impl MoveToolState {
    pub fn clear_transient(&mut self) {
        self.hover_outline = None;
        self.marquee_drag = None;
        self.context_menu = None;
        self.pending_collapse_target = None;
        self.multi_drag = None;
    }

    pub fn sync_layer_ids_from_targets(&mut self) {
        self.selected_layer_ids.clear();
        for t in &self.selected_targets {
            let lid = t.layer_id();
            if !self.selected_layer_ids.contains(&lid) {
                self.selected_layer_ids.push(lid);
            }
        }
    }

    pub fn set_targets(&mut self, targets: Vec<MoveTarget>) {
        self.selected_targets = targets;
        self.sync_layer_ids_from_targets();
    }

    pub fn set_single_layer(&mut self, layer_id: u64) {
        self.set_targets(vec![MoveTarget::Layer(layer_id)]);
    }

    pub fn sync_doc(&mut self, doc_id: u64, active_layer_id: u64, valid_ids: &[u64]) {
        if self.active_doc_id != Some(doc_id) {
            self.active_doc_id = Some(doc_id);
            self.set_single_layer(active_layer_id);
            self.hover_outline = None;
            self.marquee_drag = None;
            self.context_menu = None;
            self.pending_collapse_target = None;
            return;
        }
        self.selected_targets
            .retain(|t| valid_ids.contains(&t.layer_id()));
        if self.selected_targets.is_empty() && valid_ids.contains(&active_layer_id) {
            self.selected_targets
                .push(MoveTarget::Layer(active_layer_id));
        }
        self.sync_layer_ids_from_targets();
    }
}

fn toolbar_icon_btn(ui: &mut Ui, icon: PainterIcon, tooltip: &str, enabled: bool) -> bool {
    ui.add_enabled_ui(enabled, |ui| {
        sharp_icon_button(ui, icon, Vec2::new(24.0, 22.0), false, tooltip).clicked()
    })
    .inner
}

/// Render the unified Move Tool (`V`) contextual options bar (Pure Move & Transform mode:
/// `[Move][Transform][Skew][Distort][Perspective][Warp] | [Flip H][Flip V][Rot 90°] | [6 Align] | [6 Distribute][•••]`).
pub fn render_move_toolbar(
    ui: &mut Ui,
    s: &Strings,
    state: &mut MoveToolState,
    unit_count: usize,
) -> MoveToolbarAction {
    let mut action = MoveToolbarAction::None;

    // 1. Move & Transform Mode Strip (Move is active when not in Free Transform)
    let move_tip = format!("{} (V)", s.tool_move);
    let _ = sharp_icon_button(
        ui,
        PainterIcon::Move,
        Vec2::new(24.0, 22.0),
        true,
        &move_tip,
    );
    let ft_tip = format!("{} (Ctrl+T)", s.menu_free_transform);
    if toolbar_icon_btn(ui, PainterIcon::Transform, &ft_tip, true) {
        action = MoveToolbarAction::StartTransform(TransformMode::Free);
    }
    if toolbar_icon_btn(ui, PainterIcon::TransformSkew, s.tip_transform_skew, true) {
        action = MoveToolbarAction::StartTransform(TransformMode::Skew);
    }
    if toolbar_icon_btn(
        ui,
        PainterIcon::TransformDistort,
        s.tip_transform_distort,
        true,
    ) {
        action = MoveToolbarAction::StartTransform(TransformMode::Distort);
    }
    if toolbar_icon_btn(
        ui,
        PainterIcon::TransformPerspective,
        s.tip_transform_perspective,
        true,
    ) {
        action = MoveToolbarAction::StartTransform(TransformMode::Perspective);
    }
    if toolbar_icon_btn(ui, PainterIcon::TransformWarp, s.tip_transform_warp, true) {
        action = MoveToolbarAction::StartTransform(TransformMode::Warp);
    }

    toolbar_divider(ui);

    // Quick Flip / Rotate 90° CW
    if toolbar_icon_btn(
        ui,
        PainterIcon::FlipHorizontal,
        s.tip_transform_flip_h,
        true,
    ) {
        action = MoveToolbarAction::FlipHorizontal;
    }
    if toolbar_icon_btn(ui, PainterIcon::FlipVertical, s.tip_transform_flip_v, true) {
        action = MoveToolbarAction::FlipVertical;
    }
    if toolbar_icon_btn(
        ui,
        PainterIcon::RotateClockwise,
        s.tip_transform_rot90,
        true,
    ) {
        action = MoveToolbarAction::Rotate90Cw;
    }

    toolbar_divider(ui);

    // 3. Six Align icon buttons (Patchy's exact 18x18 pixel-grid glyphs)
    let can_align = unit_count >= 1;
    let align_specs = [
        (PainterIcon::AlignLeft, "Align Left Edges", AlignEdge::Left),
        (
            PainterIcon::AlignCenterH,
            "Align Horizontal Centers",
            AlignEdge::CenterH,
        ),
        (
            PainterIcon::AlignRight,
            "Align Right Edges",
            AlignEdge::Right,
        ),
        (PainterIcon::AlignTop, "Align Top Edges", AlignEdge::Top),
        (
            PainterIcon::AlignCenterV,
            "Align Vertical Centers",
            AlignEdge::CenterV,
        ),
        (
            PainterIcon::AlignBottom,
            "Align Bottom Edges",
            AlignEdge::Bottom,
        ),
    ];
    for (icon, tip, edge) in align_specs {
        if toolbar_icon_btn(ui, icon, tip, can_align) {
            action = MoveToolbarAction::Align(edge);
        }
    }

    toolbar_divider(ui);

    // 4. Six Distribute icon buttons (Patchy/Photoshop order: vertical first, then horizontal)
    let can_dist = unit_count >= 3;
    let dist_specs = [
        (
            PainterIcon::DistributeTop,
            "Distribute Top Edges (3+ items)",
            DistributeMode::Top,
        ),
        (
            PainterIcon::DistributeCenterV,
            "Distribute Vertical Centers (3+ items)",
            DistributeMode::CenterV,
        ),
        (
            PainterIcon::DistributeBottom,
            "Distribute Bottom Edges (3+ items)",
            DistributeMode::Bottom,
        ),
        (
            PainterIcon::DistributeLeft,
            "Distribute Left Edges (3+ items)",
            DistributeMode::Left,
        ),
        (
            PainterIcon::DistributeCenterH,
            "Distribute Horizontal Centers (3+ items)",
            DistributeMode::CenterH,
        ),
        (
            PainterIcon::DistributeRight,
            "Distribute Right Edges (3+ items)",
            DistributeMode::Right,
        ),
    ];
    for (icon, tip, mode) in dist_specs {
        if toolbar_icon_btn(ui, icon, tip, can_dist) {
            action = MoveToolbarAction::Distribute(mode);
        }
    }

    // 5. Patchy's `•••` More menu (Distribute Spacing H/V + Align To Selection / Canvas)
    let more_resp = sharp_icon_button(
        ui,
        PainterIcon::MoreHorizontal,
        Vec2::new(22.0, 22.0),
        false,
        "Distribute spacing and choose what to align to",
    );
    egui::Popup::menu(&more_resp)
        .id(ui.make_persistent_id("move_align_more_popup"))
        .frame(sharp_popup_frame(ui.ctx()))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(204.0);
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.add_enabled_ui(can_dist, |ui| {
                if sharp_menu_item(ui, "Distribute Horizontal Spacing", None) {
                    action = MoveToolbarAction::Distribute(DistributeMode::SpacingH);
                    ui.close();
                }
                if sharp_menu_item(ui, "Distribute Vertical Spacing", None) {
                    action = MoveToolbarAction::Distribute(DistributeMode::SpacingV);
                    ui.close();
                }
            });
            ui.add_space(2.0);
            ui.separator();
            ui.add_space(2.0);
            let mut align_sel = !state.align_to_canvas;
            if sharp_checkbox(ui, &mut align_sel, "Align to Selection / Auto").changed()
                && align_sel
            {
                state.align_to_canvas = false;
                ui.close();
            }
            let mut align_canvas = state.align_to_canvas;
            if sharp_checkbox(ui, &mut align_canvas, "Align to Canvas").changed() && align_canvas {
                state.align_to_canvas = true;
                ui.close();
            }
        });

    if state.selected_targets.len() >= 2 {
        let p = sharp_palette(ui.ctx());
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(format!("{} selected", state.selected_targets.len()))
                .small()
                .color(p.text_secondary),
        );
    }

    action
}

/// Convert a document-space AABB `[min_x, min_y, max_x, max_y]` into 4 screen-space corners
/// `[TL, TR, BR, BL]` compatible with `hit_test_transform_handle`.
pub fn passive_transform_screen_corners(tf: &CanvasViewTransform, bounds: [f32; 4]) -> [Pos2; 4] {
    [
        tf.map_to_widget(Pos2::new(bounds[0], bounds[1])),
        tf.map_to_widget(Pos2::new(bounds[2], bounds[1])),
        tf.map_to_widget(Pos2::new(bounds[2], bounds[3])),
        tf.map_to_widget(Pos2::new(bounds[0], bounds[3])),
    ]
}

/// Paint the Move Tool hover outline around the layer/group that clicking will pick.
pub fn paint_move_hover_outline(
    painter: &Painter,
    tf: &CanvasViewTransform,
    bounds: [f32; 4],
    accent: Color32,
) {
    let corners = passive_transform_screen_corners(tf, bounds);
    let hover_color = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 190);
    let stroke = Stroke::new(1.25, hover_color);
    for i in 0..4 {
        painter.line_segment([corners[i], corners[(i + 1) % 4]], stroke);
    }
}

/// Paint the Move Tool rubber-band marquee selection rectangle + live outlines on matching layers.
pub fn paint_move_marquee_overlay(
    painter: &Painter,
    tf: &CanvasViewTransform,
    a_doc: Pos2,
    b_doc: Pos2,
    preview_bounds: &[[f32; 4]],
    accent: Color32,
) {
    for &b in preview_bounds {
        paint_move_hover_outline(painter, tf, b, accent);
    }
    let pa = tf.map_to_widget(a_doc);
    let pb = tf.map_to_widget(b_doc);
    let rect = Rect::from_two_pos(pa, pb);
    let fill = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 36);
    painter.rect_filled(rect, CornerRadius::ZERO, fill);
    painter.rect_stroke(
        rect,
        CornerRadius::ZERO,
        Stroke::new(1.0, accent),
        StrokeKind::Inside,
    );
}
