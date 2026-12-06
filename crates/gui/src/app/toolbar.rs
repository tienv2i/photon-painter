use std::sync::OnceLock;

use crate::retouch_text_tools::TextAlign;
use painter_core::engine::{ToneRange, VectorFillRule, VectorStrokeAlign};
use painter_protocol::{GradientKind, GradientRepeat};
use painter_ui_components::options_toolbar_ui::*;

use super::*;

macro_rules! bi_map {
    ($to_ui:ident, $from_ui:ident, $Core:ty, $Ui:ty, { $($c:ident <=> $u:ident),* $(,)? }) => {
        fn $to_ui(v: $Core) -> $Ui {
            match v { $(<$Core>::$c => <$Ui>::$u,)* }
        }
        fn $from_ui(v: $Ui) -> $Core {
            match v { $(<$Ui>::$u => <$Core>::$c,)* }
        }
    };
}

bi_map!(crop_aspect_to_ui, crop_aspect_from_ui, CropAspectMode, UiCropAspectMode, {
    Free <=> Free, Original <=> Original, Square1x1 <=> Square1x1,
    Ratio4x3 <=> Ratio4x3, Ratio16x9 <=> Ratio16x9,
});
bi_map!(grad_kind_to_ui, grad_kind_from_ui, GradientKind, UiGradientKind, {
    Linear <=> Linear, Bilinear <=> Bilinear, Radial <=> Radial,
    Square <=> Square, Conical <=> Conical, Spiral <=> Spiral,
});
bi_map!(grad_repeat_to_ui, grad_repeat_from_ui, GradientRepeat, UiGradientRepeat, {
    None <=> None, Forwards <=> Forwards, Alternating <=> Alternating,
});
bi_map!(blend_to_ui, blend_from_ui, BlendMode, UiGradientBlendMode, {
    Normal <=> Normal, Darken <=> Darken, Multiply <=> Multiply, ColorBurn <=> ColorBurn,
    LinearBurn <=> LinearBurn, Lighten <=> Lighten, Screen <=> Screen, ColorDodge <=> ColorDodge,
    LinearDodge <=> LinearDodge, Overlay <=> Overlay, SoftLight <=> SoftLight,
    HardLight <=> HardLight, Difference <=> Difference, Exclusion <=> Exclusion,
    Hue <=> Hue, Saturation <=> Saturation, Color <=> Color, Luminosity <=> Luminosity,
});
bi_map!(draw_target_to_ui, draw_target_from_ui, VectorDrawTarget, UiVectorDrawTarget, {
    VectorLayer <=> VectorLayer, FlattenToLayer <=> FlattenToLayer,
});
bi_map!(shape_kind_to_ui, shape_kind_from_ui, ShapeKind, UiShapeKind, {
    Rectangle <=> Rectangle, RoundedRect <=> RoundedRect, Ellipse <=> Ellipse,
    Polygon <=> Polygon, Star <=> Star, Line <=> Line,
});
bi_map!(pen_mode_to_ui, pen_mode_from_ui, PenToolMode, UiPenMode, {
    DrawCurve <=> DrawCurve, EditNodes <=> EditNodes,
});
bi_map!(clone_mode_to_ui, clone_mode_from_ui, CloneToolMode, UiCloneMode, {
    CloneStamp <=> CloneStamp, PatternStamp <=> PatternStamp, SpotHealing <=> SpotHealing,
});
bi_map!(blur_mode_to_ui, blur_mode_from_ui, BlurBrushMode, UiBlurMode, {
    Blur <=> Blur, Sharpen <=> Sharpen, Smudge <=> Smudge,
});
bi_map!(dodge_mode_to_ui, dodge_mode_from_ui, DodgeBurnMode, UiDodgeToolMode, {
    Dodge <=> Dodge, Burn <=> Burn,
    SpongeSaturate <=> SpongeSaturate, SpongeDesaturate <=> SpongeDesaturate,
});
bi_map!(tone_range_to_ui, tone_range_from_ui, ToneRange, UiToneRange, {
    Shadows <=> Shadows, Midtones <=> Midtones, Highlights <=> Highlights,
});
bi_map!(text_align_to_ui, text_align_from_ui, TextAlign, UiTextAlign, {
    Left <=> Left, Center <=> Center, Right <=> Right,
});
bi_map!(edit_path_to_ui, edit_path_from_ui, EditPathSubMode, UiEditPathSubMode, {
    Select <=> Select, AddNode <=> AddNode, DeleteNode <=> DeleteNode,
    SlicePath <=> SlicePath, ConvertPoint <=> ConvertPoint,
});

fn builtin_pattern_options() -> &'static [(usize, &'static str)] {
    static OPTS: OnceLock<Vec<(usize, &'static str)>> = OnceLock::new();
    OPTS.get_or_init(|| {
        builtin_patterns()
            .into_iter()
            .enumerate()
            .map(|(i, p)| {
                let name: &'static str = Box::leak(p.name.into_boxed_str());
                (i, name)
            })
            .collect()
    })
}

fn summarize_vector_style(selected: &[&VectorShapeItem]) -> Option<UiVectorStyleSummary> {
    let first = selected.first()?;
    Some(UiVectorStyleSummary {
        fill_on: selected
            .iter()
            .all(|item| item.fill.is_some() || item.fill_gradient.is_some()),
        current_fill: selected.iter().find_map(|item| item.fill),
        current_grad: selected
            .iter()
            .find_map(|item| item.fill_gradient.map(|g| (g.start_color, g.end_color))),
        stroke_on: selected.iter().all(|item| item.stroke.is_some()),
        current_stroke: selected.iter().find_map(|item| item.stroke),
        stroke_width: first.stroke_width.clamp(1.0, 64.0),
        dash_preset: if first.stroke_dash.is_empty() {
            0
        } else if first.stroke_dash[0] <= 3.5 {
            2
        } else {
            1
        },
        stroke_align: match first.stroke_align {
            VectorStrokeAlign::Center => UiVectorStrokeAlign::Center,
            VectorStrokeAlign::Inside => UiVectorStrokeAlign::Inside,
            VectorStrokeAlign::Outside => UiVectorStrokeAlign::Outside,
        },
        fill_rule: match first.fill_rule {
            VectorFillRule::NonZero => UiVectorFillRule::NonZero,
            VectorFillRule::EvenOdd => UiVectorFillRule::EvenOdd,
        },
    })
}

fn map_select_shape_action(action: UiSelectShapeAction) -> SelectShapeInspectorAction {
    match action {
        UiSelectShapeAction::SetFill(v) => SelectShapeInspectorAction::SetFill(v),
        UiSelectShapeAction::ToggleGradientFill(a, b) => {
            SelectShapeInspectorAction::ToggleGradientFill(a, b)
        }
        UiSelectShapeAction::SetStroke(v) => SelectShapeInspectorAction::SetStroke(v),
        UiSelectShapeAction::SetStrokeWidth(w) => SelectShapeInspectorAction::SetStrokeWidth(w),
        UiSelectShapeAction::SetStrokeDashPreset(p) => {
            SelectShapeInspectorAction::SetStrokeDashPreset(p)
        }
        UiSelectShapeAction::SetStrokeAlign(a) => {
            SelectShapeInspectorAction::SetStrokeAlign(match a {
                UiVectorStrokeAlign::Center => VectorStrokeAlign::Center,
                UiVectorStrokeAlign::Inside => VectorStrokeAlign::Inside,
                UiVectorStrokeAlign::Outside => VectorStrokeAlign::Outside,
            })
        }
        UiSelectShapeAction::SetFillRule(r) => SelectShapeInspectorAction::SetFillRule(match r {
            UiVectorFillRule::NonZero => VectorFillRule::NonZero,
            UiVectorFillRule::EvenOdd => VectorFillRule::EvenOdd,
        }),
        UiSelectShapeAction::BringToFront => SelectShapeInspectorAction::BringToFront,
        UiSelectShapeAction::Raise => SelectShapeInspectorAction::Raise,
        UiSelectShapeAction::Lower => SelectShapeInspectorAction::Lower,
        UiSelectShapeAction::SendToBack => SelectShapeInspectorAction::SendToBack,
        UiSelectShapeAction::Duplicate => SelectShapeInspectorAction::Duplicate,
        UiSelectShapeAction::Delete => SelectShapeInspectorAction::Delete,
        UiSelectShapeAction::ToSelection => SelectShapeInspectorAction::ToSelection,
        UiSelectShapeAction::TransformEach => SelectShapeInspectorAction::TransformEach,
    }
}

fn map_direct_select_action(action: UiDirectSelectAction) -> DirectSelectInspectorAction {
    match action {
        UiDirectSelectAction::SetNodeCorner => DirectSelectInspectorAction::SetNodeCorner,
        UiDirectSelectAction::SetNodeCusp => DirectSelectInspectorAction::SetNodeCusp,
        UiDirectSelectAction::SetNodeSmooth => DirectSelectInspectorAction::SetNodeSmooth,
        UiDirectSelectAction::CutAtNode => DirectSelectInspectorAction::CutAtNode,
        UiDirectSelectAction::SplitSegment => DirectSelectInspectorAction::SplitSegment,
        UiDirectSelectAction::SegmentToLine => DirectSelectInspectorAction::SegmentToLine,
        UiDirectSelectAction::SegmentToCurve => DirectSelectInspectorAction::SegmentToCurve,
        UiDirectSelectAction::BreakSegment => DirectSelectInspectorAction::BreakSegment,
        UiDirectSelectAction::DetachSegment => DirectSelectInspectorAction::DetachSegment,
        UiDirectSelectAction::JoinEndpoints => DirectSelectInspectorAction::JoinEndpoints,
        UiDirectSelectAction::DeleteNodes => DirectSelectInspectorAction::DeleteNodes,
        UiDirectSelectAction::ToggleClosed => DirectSelectInspectorAction::ToggleClosed,
    }
}

impl PainterGuiApp {
    pub(super) fn render_toolbar(&mut self, ui: &mut Ui, state: &AppState, s: &Strings) {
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
                    // Move + 5 checkable transform-type mode buttons matching the Move toolbar.
                    // Clicking Move commits the active transform and returns to Pure Move mode.
                    let move_tip = format!("{} (V)", s.tool_move);
                    if sharp_icon_button(ui, PainterIcon::Move, ICON_BTN_SIZE, false, &move_tip)
                        .clicked()
                    {
                        do_apply = true;
                    }
                    let mode_specs = [
                        (
                            PainterIcon::Transform,
                            s.tip_transform_free,
                            TransformMode::Free,
                        ),
                        (
                            PainterIcon::TransformSkew,
                            s.tip_transform_skew,
                            TransformMode::Skew,
                        ),
                        (
                            PainterIcon::TransformDistort,
                            s.tip_transform_distort,
                            TransformMode::Distort,
                        ),
                        (
                            PainterIcon::TransformPerspective,
                            s.tip_transform_perspective,
                            TransformMode::Perspective,
                        ),
                        (
                            PainterIcon::TransformWarp,
                            s.tip_transform_warp,
                            TransformMode::Warp,
                        ),
                    ];
                    for (icon, tip, mode) in mode_specs {
                        if sharp_icon_button(ui, icon, ICON_BTN_SIZE, ft.mode == mode, tip)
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
                            s.tip_warp_preset,
                        );
                        if ft.warp_preset != prev_preset {
                            ft.apply_warp_preset();
                            changed = true;
                        }
                        if ft.warp_preset != WarpPreset::Custom {
                            ui.add_space(TOOLBAR_GAP);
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
                        ui.add_space(TOOLBAR_GAP);
                        if sharp_button(
                            ui,
                            s.btn_reset,
                            None,
                            ButtonVariant::Secondary,
                            Vec2::new(54.0, 22.0),
                        )
                        .on_hover_text(s.tip_warp_reset)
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

                        if let Some(anchor) = compact_anchor_3x3(
                            ui,
                            "ft_pivot_anchor",
                            ft.pivot_anchor,
                            s.tip_transform_pivot,
                        ) {
                            ft.set_pivot_anchor(anchor);
                        }
                        ui.add_space(2.0);
                        let prev_x = cur_x;
                        if sharp_scrubber(ui, "X", &mut cur_x, -cw..=(cw * 2.0), "", 58.0) {
                            ft.translate_by(cur_x - prev_x, 0.0);
                            changed = true;
                        }
                        let prev_y = cur_y;
                        if sharp_scrubber(ui, "Y", &mut cur_y, -ch..=(ch * 2.0), "", 58.0) {
                            ft.translate_by(0.0, cur_y - prev_y);
                            changed = true;
                        }
                        if sharp_scrubber(ui, "W", &mut cur_w, 1.0..=(cw * 4.0), "", 62.0) {
                            let new_sx = (cur_w / base_w).clamp(0.02, 32.0);
                            if ft.aspect_lock {
                                let ratio = ft.session.transform.scale_y.max(1e-4)
                                    / ft.session.transform.scale_x.max(1e-4);
                                ft.session.transform.scale_y = (new_sx * ratio).clamp(0.02, 32.0);
                            }
                            ft.session.transform.scale_x = new_sx;
                            ft.session.custom_quad = None;
                            ft.sync_pivot_to_anchor();
                            changed = true;
                        }
                        if sharp_icon_button(
                            ui,
                            PainterIcon::LinkChain,
                            Vec2::new(22.0, 22.0),
                            ft.aspect_lock,
                            s.tip_transform_aspect,
                        )
                        .clicked()
                        {
                            ft.aspect_lock = !ft.aspect_lock;
                        }
                        if sharp_scrubber(ui, "H", &mut cur_h, 1.0..=(ch * 4.0), "", 62.0) {
                            let new_sy = (cur_h / base_h).clamp(0.02, 32.0);
                            if ft.aspect_lock {
                                let ratio = ft.session.transform.scale_x.max(1e-4)
                                    / ft.session.transform.scale_y.max(1e-4);
                                ft.session.transform.scale_x = (new_sy * ratio).clamp(0.02, 32.0);
                            }
                            ft.session.transform.scale_y = new_sy;
                            ft.session.custom_quad = None;
                            ft.sync_pivot_to_anchor();
                            changed = true;
                        }
                        let prev_ang = ang;
                        if sharp_scrubber(
                            ui,
                            s.transform_angle,
                            &mut ang,
                            -180.0..=180.0,
                            "°",
                            68.0,
                        ) {
                            ft.rotate_by((ang - prev_ang).to_radians());
                            changed = true;
                        }
                        toolbar_divider(ui);
                        if sharp_icon_button(
                            ui,
                            PainterIcon::FlipHorizontal,
                            ICON_BTN_SIZE,
                            ft.session.transform.flip_h,
                            s.tip_transform_flip_h,
                        )
                        .clicked()
                        {
                            ft.session.transform.flip_h = !ft.session.transform.flip_h;
                            changed = true;
                        }
                        if sharp_icon_button(
                            ui,
                            PainterIcon::FlipVertical,
                            ICON_BTN_SIZE,
                            ft.session.transform.flip_v,
                            s.tip_transform_flip_v,
                        )
                        .clicked()
                        {
                            ft.session.transform.flip_v = !ft.session.transform.flip_v;
                            changed = true;
                        }
                        if sharp_icon_button(
                            ui,
                            PainterIcon::RotateClockwise,
                            ICON_BTN_SIZE,
                            false,
                            s.tip_transform_rot90,
                        )
                        .clicked()
                        {
                            ft.rotate_by(std::f32::consts::FRAC_PI_2);
                            changed = true;
                        }
                    }

                    if ft.vector_target.is_none() {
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
                            116.0,
                            s.tip_transform_interp,
                        );
                        if ft.session.filter != prev_filter {
                            changed = true;
                        }
                    }
                    toolbar_divider(ui);
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Layers,
                        ICON_BTN_SIZE,
                        false,
                        s.tip_transform_to_layer,
                    )
                    .clicked()
                    {
                        do_to_new_layer = true;
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::Check,
                        ICON_BTN_SIZE,
                        true,
                        s.tip_transform_apply,
                    )
                    .clicked()
                    {
                        do_apply = true;
                    }
                    if sharp_icon_button(
                        ui,
                        PainterIcon::CancelCircle,
                        ICON_BTN_SIZE,
                        false,
                        s.tip_transform_cancel,
                    )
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

            let tool_icon = match state.active_tool {
                ToolId::SelectShape
                    if self.select_shape_tool.mode == PathSelectMode::DirectSelection =>
                {
                    PainterIcon::DirectSelect
                }
                ToolId::Eyedropper
                    if self.eyedropper_tool.sub_mode == EyedropperSubMode::Measure =>
                {
                    PainterIcon::Ruler
                }
                other => map_tool_icon(other),
            };
            let tool_tip = if state.active_tool == ToolId::SelectShape
                && self.select_shape_tool.mode == PathSelectMode::DirectSelection
            {
                format!("{} (Shift+A)", s.tool_edit_path)
            } else {
                tool_display_name_full(
                    s,
                    state.active_tool,
                    self.marquee_ellipse_mode,
                    self.lasso_mode,
                    self.magic_wand_mode,
                    self.clone_tool.mode,
                    self.blur_tool.mode,
                    self.dodge_tool.mode,
                )
            };
            let (ic_rect, ic_resp) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            paint_svg_icon(ui.painter(), ic_rect.shrink(2.0), tool_icon, p.accent_hover);
            ic_resp.on_hover_text(tool_tip);
            toolbar_divider(ui);

            match state.active_tool {
                ToolId::Crop => {
                    if let Some((doc_id, dw, dh)) =
                        state.active_document().map(|d| (d.id, d.width, d.height))
                    {
                        self.crop_tool.ensure_doc(doc_id);
                        let crop_out = render_crop_options_bar(
                            ui,
                            CropOptionsProps {
                                doc_width: dw,
                                doc_height: dh,
                                aspect_mode: crop_aspect_to_ui(self.crop_tool.aspect_mode),
                                delete_cropped_pixels: self.crop_tool.delete_cropped_pixels,
                                rect: self.crop_tool.rect.map(|r| [r.x0, r.y0, r.x1, r.y1]),
                            },
                            s,
                        );
                        if let Some(m) = crop_out.aspect_mode_changed {
                            self.crop_tool.aspect_mode = crop_aspect_from_ui(m);
                        }
                        if let Some(del) = crop_out.delete_cropped_changed {
                            self.crop_tool.delete_cropped_pixels = del;
                        }
                        if let Some([x0, y0, x1, y1]) = crop_out.rect_changed {
                            self.crop_tool.rect = Some(PixelRect { x0, y0, x1, y1 });
                        }
                        if crop_out.apply
                            && let Some(rect) = self.crop_tool.rect
                        {
                            self.apply_document_crop(&ctx, state, rect, "Crop");
                        }
                        if crop_out.cancel {
                            self.crop_tool.clear();
                        }
                    }
                }
                ToolId::Move => {
                    let unit_count = if let Some(doc) = state.active_document() {
                        self.sync_move_tool_scope(doc);
                        self.move_alignment_units(doc).len()
                    } else {
                        0
                    };
                    let mv = render_move_options_bar(
                        ui,
                        MoveOptionsProps {
                            unit_count,
                            align_to_canvas: self.move_tool.align_to_canvas,
                        },
                        s,
                    );
                    if let Some(align_to_canvas) = mv.align_to_canvas_changed {
                        self.move_tool.align_to_canvas = align_to_canvas;
                    }
                    if let Some(mode) = mv.start_transform {
                        let m = match mode {
                            UiTransformMode::Free => TransformMode::Free,
                            UiTransformMode::Skew => TransformMode::Skew,
                            UiTransformMode::Distort => TransformMode::Distort,
                            UiTransformMode::Perspective => TransformMode::Perspective,
                            UiTransformMode::Warp => TransformMode::Warp,
                        };
                        self.begin_free_transform_in_mode(state, s, m);
                    }
                    if mv.flip_horizontal {
                        self.commit_move_floating_selection();
                        self.apply_layer_quick_transform(
                            state,
                            s,
                            QuickTransformKind::FlipHorizontal,
                        );
                    }
                    if mv.flip_vertical {
                        self.commit_move_floating_selection();
                        self.apply_layer_quick_transform(
                            state,
                            s,
                            QuickTransformKind::FlipVertical,
                        );
                    }
                    if mv.rotate_90_cw {
                        self.commit_move_floating_selection();
                        self.apply_layer_quick_transform(state, s, QuickTransformKind::Rotate90Cw);
                    }
                    if let Some(edge) = mv.align {
                        self.commit_move_floating_selection();
                        if let Some(doc) = state.active_document() {
                            self.apply_move_align(
                                doc,
                                match edge {
                                    UiAlignEdge::Left => AlignEdge::Left,
                                    UiAlignEdge::CenterH => AlignEdge::CenterH,
                                    UiAlignEdge::Right => AlignEdge::Right,
                                    UiAlignEdge::Top => AlignEdge::Top,
                                    UiAlignEdge::CenterV => AlignEdge::CenterV,
                                    UiAlignEdge::Bottom => AlignEdge::Bottom,
                                },
                            );
                        }
                    }
                    if let Some(mode) = mv.distribute {
                        self.commit_move_floating_selection();
                        if let Some(doc) = state.active_document() {
                            self.apply_move_distribute(
                                doc,
                                match mode {
                                    UiDistributeMode::Top => DistributeMode::Top,
                                    UiDistributeMode::CenterV => DistributeMode::CenterV,
                                    UiDistributeMode::Bottom => DistributeMode::Bottom,
                                    UiDistributeMode::Left => DistributeMode::Left,
                                    UiDistributeMode::CenterH => DistributeMode::CenterH,
                                    UiDistributeMode::Right => DistributeMode::Right,
                                    UiDistributeMode::SpacingH => DistributeMode::SpacingH,
                                    UiDistributeMode::SpacingV => DistributeMode::SpacingV,
                                },
                            );
                        }
                    }
                }
                ToolId::Zoom | ToolId::Hand | ToolId::RotateView => {
                    let nav = match state.active_tool {
                        ToolId::Zoom => render_zoom_options_bar(
                            ui,
                            state.zoom_tool_zooms_out,
                            state.zoom_scrubby,
                            s,
                        ),
                        ToolId::Hand => render_hand_options_bar(ui, s),
                        ToolId::RotateView => {
                            let cur_angle = state
                                .active_doc_id
                                .and_then(|id| self.views_by_doc.get(&id))
                                .map(|v| v.angle_deg)
                                .unwrap_or(0.0);
                            render_rotate_view_options_bar(ui, cur_angle, s)
                        }
                        _ => NavOptionsOutcome::default(),
                    };
                    if nav.set_zooms_out.is_some() || nav.set_scrubby.is_some() {
                        self.dispatch(AppCommand::SetZoomToolOptions {
                            zooms_out: nav.set_zooms_out,
                            scrubby: nav.set_scrubby,
                        });
                    }
                    if nav.zoom_actual {
                        self.set_active_zoom_pct(&ctx, state, 100.0);
                    }
                    if nav.zoom_fit {
                        self.fit_active_doc(&ctx, state);
                    }
                    if nav.zoom_fill {
                        self.fill_active_doc(&ctx, state);
                    }
                    if let Some(ang) = nav.set_angle_deg {
                        self.set_active_rotation(state, ang);
                    }
                }
                ToolId::MarqueeRect | ToolId::Lasso | ToolId::MagicWand => {
                    let sel_kind = match state.active_tool {
                        ToolId::MarqueeRect => UiSelectionToolKind::MarqueeRect,
                        ToolId::Lasso => UiSelectionToolKind::Lasso,
                        _ => UiSelectionToolKind::MagicWand,
                    };
                    let mut sel_ui = SelectionOptionsUiState {
                        marquee_ellipse_mode: self.marquee_ellipse_mode,
                        lasso_mode: match self.lasso_mode {
                            LassoToolMode::Freehand => UiLassoMode::Freehand,
                            LassoToolMode::Polygonal => UiLassoMode::Polygonal,
                            LassoToolMode::Magnetic => UiLassoMode::Magnetic,
                            LassoToolMode::Bezier => UiLassoMode::Bezier,
                        },
                        magnetic_width_px: self.magnetic_width_px,
                        magic_wand_mode: match self.magic_wand_mode {
                            MagicWandToolMode::MagicWand => UiMagicWandMode::MagicWand,
                            MagicWandToolMode::SimilarColor => UiMagicWandMode::SimilarColor,
                            MagicWandToolMode::QuickSelection => UiMagicWandMode::QuickSelection,
                        },
                        selection_op: match state.selection_op {
                            SelectionOp::Replace => UiSelectionOp::Replace,
                            SelectionOp::Add => UiSelectionOp::Add,
                            SelectionOp::Subtract => UiSelectionOp::Subtract,
                            SelectionOp::Intersect => UiSelectionOp::Intersect,
                        },
                        wand_tolerance: state.wand_tolerance,
                        wand_contiguous: self.wand_contiguous,
                        wand_sample_all_layers: self.wand_sample_all_layers,
                        anti_alias: self.selection_anti_alias,
                        feather_px: self.selection_feather_px,
                        quick_select_radius: self.quick_select_radius,
                        quick_select_tolerance: self.quick_select_tolerance,
                        quick_select_edge_sensitivity: self.quick_select_edge_sensitivity,
                    };
                    let out = render_selection_options_bar(ui, sel_kind, &mut sel_ui, s);
                    self.marquee_ellipse_mode = sel_ui.marquee_ellipse_mode;
                    self.lasso_mode = match sel_ui.lasso_mode {
                        UiLassoMode::Freehand => LassoToolMode::Freehand,
                        UiLassoMode::Polygonal => LassoToolMode::Polygonal,
                        UiLassoMode::Magnetic => LassoToolMode::Magnetic,
                        UiLassoMode::Bezier => LassoToolMode::Bezier,
                    };
                    self.magnetic_width_px = sel_ui.magnetic_width_px;
                    self.magic_wand_mode = match sel_ui.magic_wand_mode {
                        UiMagicWandMode::MagicWand => MagicWandToolMode::MagicWand,
                        UiMagicWandMode::SimilarColor => MagicWandToolMode::SimilarColor,
                        UiMagicWandMode::QuickSelection => MagicWandToolMode::QuickSelection,
                    };
                    self.wand_contiguous = sel_ui.wand_contiguous;
                    self.wand_sample_all_layers = sel_ui.wand_sample_all_layers;
                    self.selection_anti_alias = sel_ui.anti_alias;
                    self.selection_feather_px = sel_ui.feather_px;
                    self.quick_select_radius = sel_ui.quick_select_radius;
                    self.quick_select_tolerance = sel_ui.quick_select_tolerance;
                    self.quick_select_edge_sensitivity = sel_ui.quick_select_edge_sensitivity;
                    if out.lasso_mode_changed {
                        self.polygonal_lasso_points.clear();
                        self.lasso_points.clear();
                        self.bezier_sel_nodes.clear();
                        self.bezier_sel_dragging = false;
                        self.magnetic_edge_map = None;
                    }
                    if out.magic_wand_mode_changed {
                        match self.magic_wand_mode {
                            MagicWandToolMode::MagicWand => self.wand_contiguous = true,
                            MagicWandToolMode::SimilarColor => self.wand_contiguous = false,
                            MagicWandToolMode::QuickSelection => {}
                        }
                    }
                    if out.wand_contiguous_changed {
                        self.magic_wand_mode = if self.wand_contiguous {
                            MagicWandToolMode::MagicWand
                        } else {
                            MagicWandToolMode::SimilarColor
                        };
                    }
                    if out.selection_op_changed.is_some() || out.wand_tolerance_changed.is_some() {
                        self.dispatch(AppCommand::SetSelectionOptions {
                            op: out.selection_op_changed.map(|o| match o {
                                UiSelectionOp::Replace => SelectionOp::Replace,
                                UiSelectionOp::Add => SelectionOp::Add,
                                UiSelectionOp::Subtract => SelectionOp::Subtract,
                                UiSelectionOp::Intersect => SelectionOp::Intersect,
                            }),
                            wand_tolerance: out.wand_tolerance_changed,
                        });
                    }
                    if out.deselect {
                        self.deselect_active(state);
                    }
                }
                ToolId::Eyedropper => {
                    if self.eyedropper_tool.sub_mode == EyedropperSubMode::Measure {
                        let dpi = state
                            .active_document()
                            .map(|d| d.dpi as f32)
                            .unwrap_or(72.0);
                        render_measure_options(ui, &mut self.eyedropper_tool, dpi, s);
                    } else {
                        render_eyedropper_options(ui, &mut self.eyedropper_tool, s);
                    }
                }
                ToolId::Fill => {
                    render_fill_options(ui, &mut self.fill_tool, s);
                }
                ToolId::Gradient => {
                    let mut params_changed = self
                        .gradient_tool
                        .sync_dynamic_colors(state.fg_color, state.bg_color);
                    let builtins = builtin_gradient_entries(state.fg_color, state.bg_color, s);
                    let active_label = self.gradient_tool.active_preset_label(s);
                    let out = render_gradient_options_bar(
                        ui,
                        GradientOptionsProps {
                            stops: &self.gradient_tool.stops,
                            active_label: &active_label,
                            active_preset: self.gradient_tool.active_preset,
                            builtins: &builtins,
                            customs: &self.gradient_tool.custom_presets,
                            kind: grad_kind_to_ui(self.gradient_tool.kind),
                            repeat: grad_repeat_to_ui(self.gradient_tool.repeat),
                            blend_mode: blend_to_ui(self.gradient_tool.blend_mode),
                            opacity_pct: self.gradient_tool.opacity_pct,
                            reverse: self.gradient_tool.reverse,
                            dither: self.gradient_tool.dither,
                            editor_open: self.active_gradient_editor.is_some(),
                            manager_open: self.active_gradient_manager.is_some(),
                            has_live_draft: self.gradient_tool.live_draft.is_some(),
                        },
                        s,
                    );
                    if let Some(picked) = out.picked_preset {
                        match picked {
                            GradientPresetRef::BuiltIn(idx) => {
                                self.gradient_tool.apply_builtin_preset(
                                    idx,
                                    state.fg_color,
                                    state.bg_color,
                                    s,
                                );
                                params_changed = true;
                            }
                            GradientPresetRef::Custom(idx) => {
                                self.gradient_tool.apply_custom_preset(idx);
                                params_changed = true;
                            }
                            GradientPresetRef::Detached => {}
                        }
                    }
                    if let Some(kind) = out.kind_changed {
                        self.gradient_tool.kind = grad_kind_from_ui(kind);
                        params_changed = true;
                    }
                    if let Some(repeat) = out.repeat_changed {
                        self.gradient_tool.repeat = grad_repeat_from_ui(repeat);
                        params_changed = true;
                    }
                    if let Some(bm) = out.blend_mode_changed {
                        self.gradient_tool.blend_mode = blend_from_ui(bm);
                        params_changed = true;
                    }
                    if let Some(op) = out.opacity_pct_changed {
                        self.gradient_tool.opacity_pct = op;
                        params_changed = true;
                    }
                    if let Some(rev) = out.reverse_changed {
                        self.gradient_tool.reverse = rev;
                        params_changed = true;
                    }
                    if let Some(dit) = out.dither_changed {
                        self.gradient_tool.dither = dit;
                        params_changed = true;
                    }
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
                    } else if params_changed && self.gradient_tool.live_draft.is_some() {
                        self.update_gradient_live_preview(state);
                    }
                }
                ToolId::Shape => {
                    let shape_out = render_shape_options_bar(
                        ui,
                        ShapeOptionsProps {
                            target: draw_target_to_ui(self.vector_draw_target),
                            kind: shape_kind_to_ui(self.shape_tool.kind),
                            fill_enabled: self.shape_tool.fill_enabled,
                            stroke_enabled: self.shape_tool.stroke_enabled,
                            stroke_width: self.shape_tool.stroke_width,
                            corner_radius: self.shape_tool.corner_radius,
                            sides: self.shape_tool.sides,
                        },
                        s,
                    );
                    if let Some(t) = shape_out.target_changed {
                        self.vector_draw_target = draw_target_from_ui(t);
                    }
                    if let Some(k) = shape_out.kind_changed {
                        self.shape_tool.kind = shape_kind_from_ui(k);
                    }
                    if let Some(v) = shape_out.fill_enabled_changed {
                        self.shape_tool.fill_enabled = v;
                    }
                    if let Some(v) = shape_out.stroke_enabled_changed {
                        self.shape_tool.stroke_enabled = v;
                    }
                    if let Some(w) = shape_out.stroke_width_changed {
                        self.shape_tool.stroke_width = w;
                    }
                    if let Some(r) = shape_out.corner_radius_changed {
                        self.shape_tool.corner_radius = r;
                    }
                    if let Some(sides) = shape_out.sides_changed {
                        self.shape_tool.sides = sides;
                    }
                }
                ToolId::Pen => {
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
                    let pen_out = render_pen_options_bar(
                        ui,
                        PenOptionsProps {
                            target: draw_target_to_ui(self.vector_draw_target),
                            mode: pen_mode_to_ui(self.pen_tool.mode),
                            fill_enabled: self.pen_tool.fill_enabled,
                            stroke_enabled: self.pen_tool.stroke_enabled,
                            stroke_width: self.pen_tool.stroke_width,
                            can_finish_draft: self.pen_tool.draft_nodes.len() >= 2,
                            has_vector_paths: has_vec_paths,
                        },
                        s,
                    );
                    if let Some(t) = pen_out.target_changed {
                        self.vector_draw_target = draw_target_from_ui(t);
                    }
                    if let Some(next_mode) = pen_out.mode_changed {
                        self.pen_tool.mode = pen_mode_from_ui(next_mode);
                        if !pen_out.commit_draft {
                            self.pen_tool.clear_draft();
                        }
                        self.pen_tool.drag_target = PenNodeDragTarget::None;
                        self.pen_tool.node_menu = None;
                    }
                    if let Some(v) = pen_out.fill_enabled_changed {
                        self.pen_tool.fill_enabled = v;
                    }
                    if let Some(v) = pen_out.stroke_enabled_changed {
                        self.pen_tool.stroke_enabled = v;
                    }
                    if let Some(w) = pen_out.stroke_width_changed {
                        self.pen_tool.stroke_width = w;
                    }
                    if pen_out.commit_draft {
                        if let Some(doc) = state.active_document() {
                            let closed =
                                self.pen_tool.draft_nodes.len() >= 3 && self.pen_tool.fill_enabled;
                            self.commit_pen_draft(doc, state, closed, s);
                        } else {
                            self.pen_tool.clear_draft();
                        }
                    } else if pen_out.cancel_draft {
                        self.pen_tool.clear_draft();
                    }
                    if pen_out.stroke_brush {
                        self.stroke_vector_paths_with_brush(state);
                    }
                }
                ToolId::Clone => {
                    let clone_out = render_clone_options_bar(
                        ui,
                        CloneOptionsProps {
                            mode: clone_mode_to_ui(self.clone_tool.mode),
                            brush_size: state.brush_size,
                            brush_hardness: state.brush_hardness,
                            brush_opacity: state.brush_opacity,
                            aligned: self.clone_tool.aligned,
                            sample_all_layers: self.clone_tool.sample_all_layers,
                            source_pos: self.clone_tool.source_pos,
                            pattern_index: self.clone_tool.pattern_index,
                            pattern_options: builtin_pattern_options(),
                            pattern_scale_pct: self.clone_tool.pattern_scale_pct,
                        },
                        s,
                    );
                    if let Some(m) = clone_out.mode_changed {
                        self.clone_tool.mode = clone_mode_from_ui(m);
                    }
                    if let Some(v) = clone_out.aligned_changed {
                        self.clone_tool.aligned = v;
                    }
                    if let Some(v) = clone_out.sample_all_layers_changed {
                        self.clone_tool.sample_all_layers = v;
                    }
                    if let Some(idx) = clone_out.pattern_index_changed {
                        self.clone_tool.pattern_index = idx;
                    }
                    if let Some(scale) = clone_out.pattern_scale_pct_changed {
                        self.clone_tool.pattern_scale_pct = scale;
                    }
                    if clone_out.brush_size_changed.is_some()
                        || clone_out.brush_hardness_changed.is_some()
                        || clone_out.brush_opacity_changed.is_some()
                    {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: clone_out.brush_size_changed,
                            hardness: clone_out.brush_hardness_changed,
                            opacity: clone_out.brush_opacity_changed,
                            flow: None,
                        });
                    }
                }
                ToolId::Blur => {
                    let blur_out = render_blur_options_bar(
                        ui,
                        BlurOptionsProps {
                            mode: blur_mode_to_ui(self.blur_tool.mode),
                            brush_size: state.brush_size,
                            brush_hardness: state.brush_hardness,
                            strength: self.blur_tool.strength,
                        },
                        s,
                    );
                    if let Some(m) = blur_out.mode_changed {
                        self.blur_tool.mode = blur_mode_from_ui(m);
                    }
                    if let Some(st) = blur_out.strength_changed {
                        self.blur_tool.strength = st;
                    }
                    if blur_out.brush_size_changed.is_some()
                        || blur_out.brush_hardness_changed.is_some()
                    {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: blur_out.brush_size_changed,
                            hardness: blur_out.brush_hardness_changed,
                            opacity: None,
                            flow: None,
                        });
                    }
                }
                ToolId::Dodge => {
                    let dodge_out = render_dodge_options_bar(
                        ui,
                        DodgeOptionsProps {
                            mode: dodge_mode_to_ui(self.dodge_tool.mode),
                            range: tone_range_to_ui(self.dodge_tool.range),
                            brush_size: state.brush_size,
                            brush_hardness: state.brush_hardness,
                            exposure: self.dodge_tool.exposure,
                        },
                        s,
                    );
                    if let Some(m) = dodge_out.mode_changed {
                        self.dodge_tool.mode = dodge_mode_from_ui(m);
                    }
                    if let Some(r) = dodge_out.range_changed {
                        self.dodge_tool.range = tone_range_from_ui(r);
                    }
                    if let Some(exp) = dodge_out.exposure_changed {
                        self.dodge_tool.exposure = exp;
                    }
                    if dodge_out.brush_size_changed.is_some()
                        || dodge_out.brush_hardness_changed.is_some()
                    {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: dodge_out.brush_size_changed,
                            hardness: dodge_out.brush_hardness_changed,
                            opacity: None,
                            flow: None,
                        });
                    }
                }
                ToolId::Text => {
                    self.text_tool.ensure_system_fonts_started(ui.ctx());
                    self.text_tool
                        .sync_palette_colors(state.fg_color, state.bg_color);
                    let font_options = self.text_tool.font_options();
                    let has_draft = state
                        .active_doc_id
                        .is_some_and(|did| self.text_tool.has_draft(did));
                    let out = render_text_options_bar(
                        ui,
                        TextOptionsProps {
                            font_key: &self.text_tool.font_key,
                            font_options: &font_options,
                            system_fonts_loading: self.text_tool.is_system_fonts_loading(),
                            font_size: self.text_tool.font_size,
                            bold: self.text_tool.bold,
                            italic: self.text_tool.italic,
                            fill_color: self.text_tool.effective_fg(state.fg_color),
                            outline_enabled: self.text_tool.outline_enabled,
                            outline_color: self.text_tool.effective_outline_rgb(state.bg_color),
                            outline_width: self.text_tool.outline_width,
                            fg_color: state.fg_color,
                            bg_color: state.bg_color,
                            align: text_align_to_ui(self.text_tool.align),
                            has_draft,
                        },
                        s,
                    );
                    if let Some(font_key) = out.font_key_changed {
                        self.text_tool.set_font_key(font_key);
                    }
                    if let Some(sz) = out.font_size_changed {
                        self.text_tool.font_size = sz;
                    }
                    if let Some(b) = out.bold_changed {
                        self.text_tool.bold = b;
                    }
                    if let Some(it) = out.italic_changed {
                        self.text_tool.italic = it;
                    }
                    if let Some(fill_rgb) = out.fill_color_changed {
                        self.text_tool.set_fill_color(fill_rgb);
                    }
                    if let Some(oe) = out.outline_enabled_changed {
                        self.text_tool.outline_enabled = oe;
                    }
                    if let Some(oc_rgb) = out.outline_color_changed {
                        self.text_tool.set_outline_color(oc_rgb);
                    }
                    if let Some(ow) = out.outline_width_changed {
                        self.text_tool.outline_width = ow;
                    }
                    if let Some(align) = out.align_changed {
                        self.text_tool.align = text_align_from_ui(align);
                    }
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
                    if let Some(doc) = state.active_document() {
                        self.sync_select_shape_scope(doc);
                    }
                    let (items, selected_ids) = if is_vector {
                        let layer_id = active_layer.map(|layer| layer.id).unwrap_or_default();
                        let items = self
                            .vector_layers
                            .get(&layer_id)
                            .cloned()
                            .unwrap_or_default();
                        (
                            items,
                            self.select_shape_tool.selected_ids_for_layer(layer_id),
                        )
                    } else {
                        (Vec::new(), Vec::new())
                    };
                    let show_stroke_brush =
                        is_vector && !items.is_empty() || self.select_shape_tool.has_objects();
                    if self.select_shape_tool.mode == PathSelectMode::DirectSelection {
                        self.select_shape_tool.prune_nodes(&items);
                        let sel_nodes = self.select_shape_tool.selected_nodes.clone();
                        let sel_seg = self.select_shape_tool.selected_segment;
                        let single_node_pos = if sel_nodes.len() == 1 && sel_seg.is_none() {
                            let (iid, nidx) = sel_nodes[0];
                            items
                                .iter()
                                .find(|it| it.id == iid)
                                .and_then(|it| it.nodes.get(nidx))
                                .map(|n| n.pos)
                        } else {
                            None
                        };
                        let mut style_ids: Vec<u64> = Vec::new();
                        if let Some((sid, _, _)) = sel_seg {
                            style_ids.push(sid);
                        }
                        for &(iid, _) in &sel_nodes {
                            if !style_ids.contains(&iid) {
                                style_ids.push(iid);
                            }
                        }
                        if style_ids.is_empty() {
                            style_ids = selected_ids.clone();
                        }
                        if style_ids.is_empty() && items.len() == 1 {
                            style_ids.push(items[0].id);
                        }
                        let style_targets: Vec<&VectorShapeItem> = items
                            .iter()
                            .filter(|it| !it.is_text() && style_ids.contains(&it.id))
                            .collect();
                        let direct_out = render_direct_select_options_bar(
                            ui,
                            DirectSelectOptionsProps {
                                sub_mode: edit_path_to_ui(
                                    self.select_shape_tool.edit_path_sub_mode,
                                ),
                                selected_node_count: sel_nodes.len(),
                                single_node_pos,
                                has_segment: sel_seg.is_some(),
                                style_summary: summarize_vector_style(&style_targets),
                                fg_color: state.fg_color,
                                bg_color: state.bg_color,
                                show_stroke_brush,
                            },
                            s,
                        );
                        if let Some(sub) = direct_out.sub_mode_changed {
                            self.select_shape_tool.edit_path_sub_mode = edit_path_from_ui(sub);
                        }
                        if let Some(action) = direct_out.action {
                            self.apply_direct_select_inspector_action(
                                state,
                                map_direct_select_action(action),
                            );
                        }
                        if let Some(style_action) = direct_out.style_action {
                            let layer_id = active_layer.map(|layer| layer.id).unwrap_or_default();
                            let doc_id = state.active_document().map(|d| d.id).unwrap_or_default();
                            let prev_objs = self.select_shape_tool.selected_objects.clone();
                            let prev_layer = self.select_shape_tool.active_layer_id;
                            let temp_objs: Vec<(u64, u64)> =
                                style_ids.iter().map(|&id| (layer_id, id)).collect();
                            self.select_shape_tool
                                .set_objects(doc_id, layer_id, temp_objs);
                            self.apply_select_shape_inspector_action(
                                state,
                                s,
                                map_select_shape_action(style_action),
                            );
                            if !prev_objs.is_empty() {
                                self.select_shape_tool.set_objects(
                                    doc_id,
                                    prev_layer.unwrap_or(layer_id),
                                    prev_objs,
                                );
                            }
                        }
                        if direct_out.stroke_brush {
                            self.stroke_vector_paths_with_brush(state);
                        }
                    } else {
                        let (sel_items, sel_uids) = self.collect_selected_vector_items_for_bounds();
                        let selected: Vec<&VectorShapeItem> = sel_items
                            .iter()
                            .filter(|item| sel_uids.contains(&item.id))
                            .collect();
                        let sel_out = render_select_shape_options_bar(
                            ui,
                            SelectShapeOptionsProps {
                                style: summarize_vector_style(&selected),
                                fg_color: state.fg_color,
                                bg_color: state.bg_color,
                                show_stroke_brush,
                            },
                            s,
                        );
                        if let Some(action) = sel_out.action {
                            self.apply_select_shape_inspector_action(
                                state,
                                s,
                                map_select_shape_action(action),
                            );
                        }
                        if sel_out.stroke_brush {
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
                                    save_active_brush_style(
                                        &self.host.paths.config_dir,
                                        &self.brush_style,
                                    );
                                    self.active_brush_custom_tip = None;
                                    self.active_art_ribbon = None;
                                    self.apply_builtin_preset(bp.id);
                                }
                            }
                            BrushPresetRef::Custom(idx) => {
                                if let Some(cp) = self.custom_brush_presets.get(idx).cloned() {
                                    self.active_brush_preset = BrushPresetRef::Custom(idx);
                                    self.brush_style = style_config_from_ui_spec(&cp.spec);
                                    save_active_brush_style(
                                        &self.host.paths.config_dir,
                                        &self.brush_style,
                                    );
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
                    let brush_out = render_brush_scalars_and_symmetry_bar(
                        ui,
                        BrushScalarsUiProps {
                            eraser_active: state.eraser_mode || state.active_tool == ToolId::Eraser,
                            brush_size: state.brush_size,
                            hardness: state.brush_hardness,
                            opacity: state.brush_opacity,
                            flow: state.brush_flow,
                            smoothing_pct: state.brush_smoothing_pct,
                            symmetry_mode: match self.brush_symmetry.mode {
                                SymmetryMode::Off => UiSymmetryMode::Off,
                                SymmetryMode::Vertical => UiSymmetryMode::Vertical,
                                SymmetryMode::Horizontal => UiSymmetryMode::Horizontal,
                                SymmetryMode::DualAxis => UiSymmetryMode::DualAxis,
                                SymmetryMode::Radial => UiSymmetryMode::Radial,
                            },
                            radial_segments: self.brush_symmetry.clamped_radial_segments(),
                            has_active_doc: state.active_document().is_some(),
                        },
                        s,
                    );
                    if brush_out.toggle_eraser {
                        self.dispatch(AppCommand::ToggleEraserMode);
                    }
                    if brush_out.size_changed.is_some()
                        || brush_out.hardness_changed.is_some()
                        || brush_out.opacity_changed.is_some()
                        || brush_out.flow_changed.is_some()
                    {
                        self.dispatch(AppCommand::SetBrushOptions {
                            size: brush_out.size_changed,
                            hardness: brush_out.hardness_changed,
                            opacity: brush_out.opacity_changed,
                            flow: brush_out.flow_changed,
                        });
                    }
                    if let Some(sm) = brush_out.smoothing_changed {
                        self.dispatch(AppCommand::SetBrushTipOptions {
                            tip_shape: None,
                            spacing_pct: None,
                            roundness_pct: None,
                            angle_deg: None,
                            smoothing_mode: None,
                            smoothing_pct: Some(sm),
                        });
                    }
                    if let Some(next_sym) = brush_out.symmetry_mode_changed {
                        let prev_was_off = self.brush_symmetry.mode == SymmetryMode::Off;
                        self.brush_symmetry.mode = match next_sym {
                            UiSymmetryMode::Off => SymmetryMode::Off,
                            UiSymmetryMode::Vertical => SymmetryMode::Vertical,
                            UiSymmetryMode::Horizontal => SymmetryMode::Horizontal,
                            UiSymmetryMode::DualAxis => SymmetryMode::DualAxis,
                            UiSymmetryMode::Radial => SymmetryMode::Radial,
                        };
                        if prev_was_off
                            && self.brush_symmetry.is_active()
                            && let Some(doc) = state.active_document()
                        {
                            self.brush_symmetry.axis_x = doc.width as f32 * 0.5;
                            self.brush_symmetry.axis_y = doc.height as f32 * 0.5;
                        }
                    }
                    if let Some(segs) = brush_out.radial_segments_changed {
                        self.brush_symmetry.radial_segments = segs;
                    }
                    if brush_out.reset_symmetry_axis
                        && let Some(doc) = state.active_document()
                    {
                        self.brush_symmetry.axis_x = doc.width as f32 * 0.5;
                        self.brush_symmetry.axis_y = doc.height as f32 * 0.5;
                    }
                }
            }
        });
    }

    pub(super) fn render_tool_rail(
        &mut self,
        ui: &mut Ui,
        state: &AppState,
        prefs: &PreferencesState,
        s: &Strings,
    ) {
        let ctx = ui.ctx().clone();
        let props = ToolRailProps {
            active_tool: proto_to_ui_tool(state.active_tool),
            two_columns: prefs.tool_rail_two_columns,
            is_free_transform: self.free_transform.is_some(),
            quick_mask: state.quick_mask,
            fg_color: state.fg_color,
            bg_color: state.bg_color,
            marquee_ellipse_mode: self.marquee_ellipse_mode,
            lasso_mode: match self.lasso_mode {
                LassoToolMode::Freehand => UiLassoMode::Freehand,
                LassoToolMode::Polygonal => UiLassoMode::Polygonal,
                LassoToolMode::Magnetic => UiLassoMode::Magnetic,
                LassoToolMode::Bezier => UiLassoMode::Bezier,
            },
            magic_wand_mode: match self.magic_wand_mode {
                MagicWandToolMode::MagicWand => UiMagicWandMode::MagicWand,
                MagicWandToolMode::SimilarColor => UiMagicWandMode::SimilarColor,
                MagicWandToolMode::QuickSelection => UiMagicWandMode::QuickSelection,
            },
            clone_mode: match self.clone_tool.mode {
                CloneToolMode::CloneStamp => UiCloneMode::CloneStamp,
                CloneToolMode::PatternStamp => UiCloneMode::PatternStamp,
                CloneToolMode::SpotHealing => UiCloneMode::SpotHealing,
            },
            blur_mode: match self.blur_tool.mode {
                BlurBrushMode::Blur => UiBlurMode::Blur,
                BlurBrushMode::Sharpen => UiBlurMode::Sharpen,
                BlurBrushMode::Smudge => UiBlurMode::Smudge,
            },
            dodge_mode: match self.dodge_tool.mode {
                DodgeBurnMode::Dodge => UiDodgeMode::Dodge,
                DodgeBurnMode::Burn => UiDodgeMode::Burn,
                DodgeBurnMode::SpongeSaturate | DodgeBurnMode::SpongeDesaturate => {
                    UiDodgeMode::Sponge
                }
            },
            shape_kind: match self.shape_tool.kind {
                ShapeKind::Rectangle => UiShapeKind::Rectangle,
                ShapeKind::RoundedRect => UiShapeKind::RoundedRect,
                ShapeKind::Ellipse => UiShapeKind::Ellipse,
                ShapeKind::Polygon => UiShapeKind::Polygon,
                ShapeKind::Star => UiShapeKind::Star,
                ShapeKind::Line => UiShapeKind::Line,
            },
            path_select_mode: match self.select_shape_tool.mode {
                PathSelectMode::PathSelection => UiPathSelectMode::PathSelection,
                PathSelectMode::DirectSelection => UiPathSelectMode::DirectSelection,
            },
            edit_path_sub_mode: match self.select_shape_tool.edit_path_sub_mode {
                EditPathSubMode::Select => UiEditPathSubMode::Select,
                EditPathSubMode::AddNode => UiEditPathSubMode::AddNode,
                EditPathSubMode::DeleteNode => UiEditPathSubMode::DeleteNode,
                EditPathSubMode::SlicePath => UiEditPathSubMode::SlicePath,
                EditPathSubMode::ConvertPoint => UiEditPathSubMode::ConvertPoint,
            },
            eyedropper_sub_mode: match self.eyedropper_tool.sub_mode {
                EyedropperSubMode::Eyedropper => UiEyedropperSubMode::Eyedropper,
                EyedropperSubMode::Measure => UiEyedropperSubMode::Measure,
            },
        };
        let intents = render_studio_tool_rail(ui, &props, s);
        let mut flyout_changed = false;
        for intent in intents {
            match intent {
                UiIntent::ToggleToolRailTwoColumns => {
                    let mut updated = prefs.clone();
                    updated.tool_rail_two_columns = !updated.tool_rail_two_columns;
                    self.dispatch(AppCommand::UpdatePreferences {
                        preferences: updated,
                    });
                }
                UiIntent::SetMarqueeEllipseMode(v) => {
                    if self.marquee_ellipse_mode != v {
                        self.marquee_ellipse_mode = v;
                        flyout_changed = true;
                    }
                }
                UiIntent::SetLassoMode(m) => {
                    let next = match m {
                        UiLassoMode::Freehand => LassoToolMode::Freehand,
                        UiLassoMode::Polygonal => LassoToolMode::Polygonal,
                        UiLassoMode::Magnetic => LassoToolMode::Magnetic,
                        UiLassoMode::Bezier => LassoToolMode::Bezier,
                    };
                    if self.lasso_mode != next {
                        self.lasso_mode = next;
                        self.polygonal_lasso_points.clear();
                        self.lasso_points.clear();
                        self.bezier_sel_nodes.clear();
                        self.bezier_sel_dragging = false;
                        self.magnetic_edge_map = None;
                        flyout_changed = true;
                    }
                }
                UiIntent::SetMagicWandMode(m) => {
                    let next = match m {
                        UiMagicWandMode::MagicWand => MagicWandToolMode::MagicWand,
                        UiMagicWandMode::SimilarColor => MagicWandToolMode::SimilarColor,
                        UiMagicWandMode::QuickSelection => MagicWandToolMode::QuickSelection,
                    };
                    if self.magic_wand_mode != next {
                        self.magic_wand_mode = next;
                        match next {
                            MagicWandToolMode::MagicWand => self.wand_contiguous = true,
                            MagicWandToolMode::SimilarColor => self.wand_contiguous = false,
                            MagicWandToolMode::QuickSelection => {}
                        }
                        flyout_changed = true;
                    }
                }
                UiIntent::SetCloneMode(m) => {
                    let next = match m {
                        UiCloneMode::CloneStamp => CloneToolMode::CloneStamp,
                        UiCloneMode::PatternStamp => CloneToolMode::PatternStamp,
                        UiCloneMode::SpotHealing => CloneToolMode::SpotHealing,
                    };
                    if self.clone_tool.mode != next {
                        self.clone_tool.mode = next;
                        flyout_changed = true;
                    }
                }
                UiIntent::SetBlurMode(m) => {
                    let next = match m {
                        UiBlurMode::Blur => BlurBrushMode::Blur,
                        UiBlurMode::Sharpen => BlurBrushMode::Sharpen,
                        UiBlurMode::Smudge => BlurBrushMode::Smudge,
                    };
                    if self.blur_tool.mode != next {
                        self.blur_tool.mode = next;
                        flyout_changed = true;
                    }
                }
                UiIntent::SetDodgeMode(m) => {
                    let next = match m {
                        UiDodgeMode::Dodge => DodgeBurnMode::Dodge,
                        UiDodgeMode::Burn => DodgeBurnMode::Burn,
                        UiDodgeMode::Sponge => DodgeBurnMode::SpongeSaturate,
                    };
                    if self.dodge_tool.mode != next {
                        self.dodge_tool.mode = next;
                        flyout_changed = true;
                    }
                }
                UiIntent::SetShapeKind(k) => {
                    let next = match k {
                        UiShapeKind::Rectangle => ShapeKind::Rectangle,
                        UiShapeKind::RoundedRect => ShapeKind::RoundedRect,
                        UiShapeKind::Ellipse => ShapeKind::Ellipse,
                        UiShapeKind::Polygon => ShapeKind::Polygon,
                        UiShapeKind::Star => ShapeKind::Star,
                        UiShapeKind::Line => ShapeKind::Line,
                    };
                    if self.shape_tool.kind != next {
                        self.shape_tool.kind = next;
                        flyout_changed = true;
                    }
                }
                UiIntent::SetPathSelectMode(m) => {
                    let next = match m {
                        UiPathSelectMode::PathSelection => PathSelectMode::PathSelection,
                        UiPathSelectMode::DirectSelection => PathSelectMode::DirectSelection,
                    };
                    if self.select_shape_tool.mode != next {
                        self.select_shape_tool.mode = next;
                        flyout_changed = true;
                    }
                }
                UiIntent::SetEditPathSubMode(sub) => {
                    self.select_shape_tool.edit_path_sub_mode = match sub {
                        UiEditPathSubMode::Select => EditPathSubMode::Select,
                        UiEditPathSubMode::AddNode => EditPathSubMode::AddNode,
                        UiEditPathSubMode::DeleteNode => EditPathSubMode::DeleteNode,
                        UiEditPathSubMode::SlicePath => EditPathSubMode::SlicePath,
                        UiEditPathSubMode::ConvertPoint => EditPathSubMode::ConvertPoint,
                    };
                }
                UiIntent::SetEyedropperSubMode(sub) => {
                    let next = match sub {
                        UiEyedropperSubMode::Eyedropper => EyedropperSubMode::Eyedropper,
                        UiEyedropperSubMode::Measure => EyedropperSubMode::Measure,
                    };
                    if self.eyedropper_tool.sub_mode != next {
                        self.eyedropper_tool.sub_mode = next;
                        flyout_changed = true;
                    }
                }
                UiIntent::BeginTransformInMode(m) => {
                    let mode = match m {
                        UiTransformMode::Free => TransformMode::Free,
                        UiTransformMode::Skew => TransformMode::Skew,
                        UiTransformMode::Distort => TransformMode::Distort,
                        UiTransformMode::Perspective => TransformMode::Perspective,
                        UiTransformMode::Warp => TransformMode::Warp,
                    };
                    self.begin_free_transform_in_mode(state, s, mode);
                }
                UiIntent::SelectTool(ut) => {
                    let tool = ui_to_proto_tool(ut);
                    if self.free_transform.is_some() {
                        self.commit_free_transform();
                    }
                    if tool != ToolId::Lasso {
                        self.polygonal_lasso_points.clear();
                        self.bezier_sel_nodes.clear();
                        self.bezier_sel_dragging = false;
                        self.magnetic_edge_map = None;
                    }
                    if tool == ToolId::Crop {
                        self.activate_crop_tool(state);
                    } else {
                        self.dispatch(AppCommand::SelectTool { tool });
                    }
                }
                UiIntent::DoubleClickTool(ut) => match ui_to_proto_tool(ut) {
                    ToolId::Hand => self.fit_active_doc(&ctx, state),
                    ToolId::Zoom => self.set_active_zoom_pct(&ctx, state, 100.0),
                    ToolId::RotateView => self.set_active_rotation(state, 0.0),
                    _ => {}
                },
                UiIntent::OpenColorPickerTarget { foreground } => {
                    let target = if foreground {
                        ColorPickTarget::Foreground
                    } else {
                        ColorPickTarget::Background
                    };
                    self.open_color_picker(target, state);
                }
                UiIntent::SwapColors => self.dispatch(AppCommand::SwapColors),
                UiIntent::ResetColors => self.dispatch(AppCommand::ResetColors),
                UiIntent::ToggleQuickMask => self.dispatch(AppCommand::ToggleQuickMask),
                _ => {}
            }
        }
        if flyout_changed {
            self.save_tool_flyouts();
        }
    }
}
