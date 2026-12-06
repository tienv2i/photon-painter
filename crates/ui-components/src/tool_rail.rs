//! Pure Tier 2 Connected Left Tool Rail Component (`ToolRailProps -> Vec<UiIntent>`).
//!
//! 0% `painter-core`, 0% `fw-*`, 100% pure UI props and intents.

use egui::{Ui, Vec2};

use crate::button::{sharp_icon_button, sharp_tool_button_flyout};
use crate::chrome::{fg_bg_swatch_pair, sharp_menu_selectable_item};
use crate::i18n::Strings;
use crate::icons::PainterIcon;
use crate::intent::{
    UiBlurMode, UiCloneMode, UiDodgeMode, UiEditPathSubMode, UiEyedropperSubMode, UiIntent,
    UiLassoMode, UiMagicWandMode, UiPathSelectMode, UiShapeKind, UiToolId, UiTransformMode,
};
use crate::sidebar::{dock_tool_rail_left_with_toggle, tool_rail_group_divider};

#[derive(Debug, Clone)]
pub struct ToolRailProps {
    pub active_tool: UiToolId,
    pub two_columns: bool,
    pub is_free_transform: bool,
    pub quick_mask: bool,
    pub fg_color: [u8; 3],
    pub bg_color: [u8; 3],
    pub marquee_ellipse_mode: bool,
    pub lasso_mode: UiLassoMode,
    pub magic_wand_mode: UiMagicWandMode,
    pub clone_mode: UiCloneMode,
    pub blur_mode: UiBlurMode,
    pub dodge_mode: UiDodgeMode,
    pub shape_kind: UiShapeKind,
    pub path_select_mode: UiPathSelectMode,
    pub edit_path_sub_mode: UiEditPathSubMode,
    pub eyedropper_sub_mode: UiEyedropperSubMode,
}

/// Canonical icon for each primary [`UiToolId`].
pub const fn ui_tool_icon(tool: UiToolId) -> PainterIcon {
    match tool {
        UiToolId::Move => PainterIcon::Move,
        UiToolId::MarqueeRect => PainterIcon::MarqueeRect,
        UiToolId::Lasso => PainterIcon::Lasso,
        UiToolId::MagicWand => PainterIcon::MagicWand,
        UiToolId::Crop => PainterIcon::Crop,
        UiToolId::Eyedropper => PainterIcon::Eyedropper,
        UiToolId::Brush => PainterIcon::Brush,
        UiToolId::Eraser => PainterIcon::Eraser,
        UiToolId::Fill => PainterIcon::FillBucket,
        UiToolId::Gradient => PainterIcon::Gradient,
        UiToolId::Clone => PainterIcon::CloneStamp,
        UiToolId::Blur => PainterIcon::BlurDrop,
        UiToolId::Dodge => PainterIcon::DodgeSun,
        UiToolId::SelectShape => PainterIcon::SelectShape,
        UiToolId::Pen => PainterIcon::PenTool,
        UiToolId::Text => PainterIcon::TextTool,
        UiToolId::Shape => PainterIcon::ShapeTool,
        UiToolId::Hand => PainterIcon::HandPan,
        UiToolId::RotateView => PainterIcon::RotateView,
        UiToolId::Zoom => PainterIcon::ZoomLens,
    }
}

pub fn ui_shape_kind_label(s: &Strings, kind: UiShapeKind) -> &'static str {
    match kind {
        UiShapeKind::Line => s.shape_line,
        UiShapeKind::Rectangle => s.shape_rect,
        UiShapeKind::RoundedRect => s.shape_rounded_rect,
        UiShapeKind::Ellipse => s.shape_ellipse,
        UiShapeKind::Polygon => s.shape_polygon,
        UiShapeKind::Star => s.shape_star,
    }
}

fn tool_tooltip(props: &ToolRailProps, tool: UiToolId, s: &Strings) -> String {
    if tool == UiToolId::SelectShape {
        return format!("{} (A)", s.tool_select_shape);
    }
    if tool == UiToolId::Eyedropper && props.eyedropper_sub_mode == UiEyedropperSubMode::Measure {
        return format!("{} (I)", s.tool_measure);
    }
    let label = match tool {
        UiToolId::Move => s.tool_move,
        UiToolId::MarqueeRect => {
            if props.marquee_ellipse_mode {
                s.tool_marquee_ellipse
            } else {
                s.tool_marquee_rect
            }
        }
        UiToolId::Lasso => match props.lasso_mode {
            UiLassoMode::Freehand => s.tool_lasso,
            UiLassoMode::Polygonal => s.tool_lasso_poly,
            UiLassoMode::Magnetic => s.tool_lasso_magnetic,
            UiLassoMode::Bezier => s.tool_lasso_bezier,
        },
        UiToolId::MagicWand => match props.magic_wand_mode {
            UiMagicWandMode::MagicWand => s.tool_magic_wand,
            UiMagicWandMode::SimilarColor => s.tool_similar_color,
            UiMagicWandMode::QuickSelection => s.tool_quick_selection,
        },
        UiToolId::Crop => s.tool_crop,
        UiToolId::Eyedropper => s.tool_eyedropper,
        UiToolId::Brush => s.tool_brush,
        UiToolId::Eraser => s.tool_eraser,
        UiToolId::Fill => s.tool_fill,
        UiToolId::Gradient => s.tool_gradient,
        UiToolId::Clone => match props.clone_mode {
            UiCloneMode::CloneStamp => s.tool_clone,
            UiCloneMode::PatternStamp => s.tool_pattern_stamp,
            UiCloneMode::SpotHealing => s.tool_spot_healing,
        },
        UiToolId::Blur => match props.blur_mode {
            UiBlurBrush::Blur => s.tool_blur,
            UiBlurBrush::Sharpen => s.tool_sharpen,
            UiBlurBrush::Smudge => s.tool_smudge,
        },
        UiToolId::Dodge => match props.dodge_mode {
            UiDodgeMode::Dodge => s.tool_dodge,
            UiDodgeMode::Burn => s.tool_burn,
            UiDodgeMode::Sponge => s.tool_sponge,
        },
        UiToolId::SelectShape => s.tool_select_shape,
        UiToolId::Pen => s.tool_pen,
        UiToolId::Text => s.tool_text,
        UiToolId::Shape => s.tool_shape,
        UiToolId::Hand => s.tool_hand,
        UiToolId::RotateView => s.tool_rotate_view,
        UiToolId::Zoom => s.tool_zoom,
    };
    format!("{label} ({})", tool.shortcut())
}

use UiBlurMode as UiBlurBrush;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RailEntry {
    Tool(UiToolId),
    Transform,
    EditPath,
}

const RAIL_GROUPS: &[&[RailEntry]] = &[
    &[
        RailEntry::Tool(UiToolId::Move),
        RailEntry::Transform,
        RailEntry::Tool(UiToolId::MarqueeRect),
        RailEntry::Tool(UiToolId::Lasso),
        RailEntry::Tool(UiToolId::MagicWand),
        RailEntry::Tool(UiToolId::Crop),
    ],
    &[
        RailEntry::Tool(UiToolId::Eyedropper),
        RailEntry::Tool(UiToolId::Brush),
        RailEntry::Tool(UiToolId::Eraser),
        RailEntry::Tool(UiToolId::Fill),
        RailEntry::Tool(UiToolId::Gradient),
        RailEntry::Tool(UiToolId::Clone),
        RailEntry::Tool(UiToolId::Blur),
        RailEntry::Tool(UiToolId::Dodge),
    ],
    &[
        RailEntry::Tool(UiToolId::SelectShape),
        RailEntry::EditPath,
        RailEntry::Tool(UiToolId::Pen),
        RailEntry::Tool(UiToolId::Text),
        RailEntry::Tool(UiToolId::Shape),
    ],
    &[
        RailEntry::Tool(UiToolId::Hand),
        RailEntry::Tool(UiToolId::RotateView),
        RailEntry::Tool(UiToolId::Zoom),
    ],
];

fn render_flyout_context_menu(
    r: &egui::Response,
    tool: UiToolId,
    props: &ToolRailProps,
    s: &Strings,
    intents: &mut Vec<UiIntent>,
) {
    match tool {
        UiToolId::MarqueeRect => {
            r.context_menu(|ui| {
                ui.set_width(196.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                if sharp_menu_selectable_item(ui, s.tool_marquee_rect, !props.marquee_ellipse_mode)
                {
                    intents.push(UiIntent::SetMarqueeEllipseMode(false));
                    intents.push(UiIntent::SelectTool(UiToolId::MarqueeRect));
                    ui.close();
                }
                if sharp_menu_selectable_item(
                    ui,
                    s.tool_marquee_ellipse,
                    props.marquee_ellipse_mode,
                ) {
                    intents.push(UiIntent::SetMarqueeEllipseMode(true));
                    intents.push(UiIntent::SelectTool(UiToolId::MarqueeRect));
                    ui.close();
                }
                ui.add_space(4.0);
            });
        }
        UiToolId::Lasso => {
            r.context_menu(|ui| {
                ui.set_width(210.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                for (mode, label) in [
                    (UiLassoMode::Freehand, s.tool_lasso),
                    (UiLassoMode::Polygonal, s.tool_lasso_poly),
                    (UiLassoMode::Magnetic, s.tool_lasso_magnetic),
                    (UiLassoMode::Bezier, s.tool_lasso_bezier),
                ] {
                    if sharp_menu_selectable_item(ui, label, props.lasso_mode == mode) {
                        intents.push(UiIntent::SetLassoMode(mode));
                        intents.push(UiIntent::SelectTool(UiToolId::Lasso));
                        ui.close();
                    }
                }
                ui.add_space(4.0);
            });
        }
        UiToolId::MagicWand => {
            r.context_menu(|ui| {
                ui.set_width(220.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                for (mode, label) in [
                    (UiMagicWandMode::MagicWand, s.tool_magic_wand),
                    (UiMagicWandMode::SimilarColor, s.tool_similar_color),
                    (UiMagicWandMode::QuickSelection, s.tool_quick_selection),
                ] {
                    if sharp_menu_selectable_item(ui, label, props.magic_wand_mode == mode) {
                        intents.push(UiIntent::SetMagicWandMode(mode));
                        intents.push(UiIntent::SelectTool(UiToolId::MagicWand));
                        ui.close();
                    }
                }
                ui.add_space(4.0);
            });
        }
        UiToolId::Clone => {
            r.context_menu(|ui| {
                ui.set_width(210.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                for (mode, label) in [
                    (UiCloneMode::CloneStamp, s.tool_clone),
                    (UiCloneMode::PatternStamp, s.tool_pattern_stamp),
                    (UiCloneMode::SpotHealing, s.tool_spot_healing),
                ] {
                    if sharp_menu_selectable_item(ui, label, props.clone_mode == mode) {
                        intents.push(UiIntent::SetCloneMode(mode));
                        intents.push(UiIntent::SelectTool(UiToolId::Clone));
                        ui.close();
                    }
                }
                ui.add_space(4.0);
            });
        }
        UiToolId::Blur => {
            r.context_menu(|ui| {
                ui.set_width(196.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                for (mode, label) in [
                    (UiBlurMode::Blur, s.tool_blur),
                    (UiBlurMode::Sharpen, s.tool_sharpen),
                    (UiBlurMode::Smudge, s.tool_smudge),
                ] {
                    if sharp_menu_selectable_item(ui, label, props.blur_mode == mode) {
                        intents.push(UiIntent::SetBlurMode(mode));
                        intents.push(UiIntent::SelectTool(UiToolId::Blur));
                        ui.close();
                    }
                }
                ui.add_space(4.0);
            });
        }
        UiToolId::Dodge => {
            r.context_menu(|ui| {
                ui.set_width(196.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                for (mode, label) in [
                    (UiDodgeMode::Dodge, s.tool_dodge),
                    (UiDodgeMode::Burn, s.tool_burn),
                    (UiDodgeMode::Sponge, s.tool_sponge),
                ] {
                    if sharp_menu_selectable_item(ui, label, props.dodge_mode == mode) {
                        intents.push(UiIntent::SetDodgeMode(mode));
                        intents.push(UiIntent::SelectTool(UiToolId::Dodge));
                        ui.close();
                    }
                }
                ui.add_space(4.0);
            });
        }
        UiToolId::SelectShape => {
            r.context_menu(|ui| {
                ui.set_width(196.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                if sharp_menu_selectable_item(
                    ui,
                    "Path Selection (A)",
                    props.path_select_mode == UiPathSelectMode::PathSelection,
                ) {
                    intents.push(UiIntent::SetPathSelectMode(UiPathSelectMode::PathSelection));
                    intents.push(UiIntent::SelectTool(UiToolId::SelectShape));
                    ui.close();
                }
                if sharp_menu_selectable_item(
                    ui,
                    "Direct Selection (Shift+A)",
                    props.path_select_mode == UiPathSelectMode::DirectSelection,
                ) {
                    intents.push(UiIntent::SetPathSelectMode(
                        UiPathSelectMode::DirectSelection,
                    ));
                    intents.push(UiIntent::SelectTool(UiToolId::SelectShape));
                    ui.close();
                }
                ui.add_space(4.0);
            });
        }
        UiToolId::Eyedropper => {
            r.context_menu(|ui| {
                ui.set_width(196.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                if sharp_menu_selectable_item(
                    ui,
                    s.tool_eyedropper,
                    props.eyedropper_sub_mode == UiEyedropperSubMode::Eyedropper,
                ) {
                    intents.push(UiIntent::SetEyedropperSubMode(
                        UiEyedropperSubMode::Eyedropper,
                    ));
                    intents.push(UiIntent::SelectTool(UiToolId::Eyedropper));
                    ui.close();
                }
                if sharp_menu_selectable_item(
                    ui,
                    s.tool_measure,
                    props.eyedropper_sub_mode == UiEyedropperSubMode::Measure,
                ) {
                    intents.push(UiIntent::SetEyedropperSubMode(UiEyedropperSubMode::Measure));
                    intents.push(UiIntent::SelectTool(UiToolId::Eyedropper));
                    ui.close();
                }
                ui.add_space(4.0);
            });
        }
        UiToolId::Shape => {
            r.context_menu(|ui| {
                ui.set_width(196.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                for kind in UiShapeKind::ALL {
                    if sharp_menu_selectable_item(
                        ui,
                        ui_shape_kind_label(s, kind),
                        props.shape_kind == kind,
                    ) {
                        intents.push(UiIntent::SetShapeKind(kind));
                        intents.push(UiIntent::SelectTool(UiToolId::Shape));
                        ui.close();
                    }
                }
                ui.add_space(4.0);
            });
        }
        _ => {}
    }
}

fn render_rail_entry(
    ui: &mut Ui,
    entry: RailEntry,
    btn_size: Vec2,
    props: &ToolRailProps,
    s: &Strings,
    intents: &mut Vec<UiIntent>,
) {
    match entry {
        RailEntry::Transform => {
            let tip = format!("{} (Ctrl+T)", s.tool_transform);
            let r = sharp_tool_button_flyout(
                ui,
                PainterIcon::Transform,
                btn_size,
                props.is_free_transform,
                true,
                &tip,
            );
            if r.clicked() {
                intents.push(UiIntent::BeginTransformInMode(UiTransformMode::Free));
            }
            r.context_menu(|ui| {
                ui.set_width(196.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                for (mode, lbl) in [
                    (UiTransformMode::Free, s.menu_free_transform),
                    (UiTransformMode::Skew, s.tip_transform_skew),
                    (UiTransformMode::Distort, s.tip_transform_distort),
                    (UiTransformMode::Perspective, s.tip_transform_perspective),
                    (UiTransformMode::Warp, s.tip_transform_warp),
                ] {
                    if sharp_menu_selectable_item(ui, lbl, false) {
                        intents.push(UiIntent::BeginTransformInMode(mode));
                        ui.close();
                    }
                }
                ui.add_space(4.0);
            });
        }
        RailEntry::EditPath => {
            let (ep_icon, ep_label) = match props.edit_path_sub_mode {
                UiEditPathSubMode::Select => (PainterIcon::DirectSelect, s.tool_edit_path),
                UiEditPathSubMode::AddNode => (PainterIcon::NodeAdd, s.tool_edit_path_add),
                UiEditPathSubMode::DeleteNode => (PainterIcon::NodeDelete, s.tool_edit_path_delete),
                UiEditPathSubMode::SlicePath => (PainterIcon::PathSlice, s.tool_edit_path_slice),
                UiEditPathSubMode::ConvertPoint => {
                    (PainterIcon::NodeCusp, s.tool_edit_path_convert)
                }
            };
            let tip = format!("{ep_label} (Shift+A)");
            let active = !props.is_free_transform
                && props.active_tool == UiToolId::SelectShape
                && props.path_select_mode == UiPathSelectMode::DirectSelection;
            let r = sharp_tool_button_flyout(ui, ep_icon, btn_size, active, true, &tip);
            if r.clicked() {
                intents.push(UiIntent::SetPathSelectMode(
                    UiPathSelectMode::DirectSelection,
                ));
                intents.push(UiIntent::SelectTool(UiToolId::SelectShape));
            }
            r.context_menu(|ui| {
                ui.set_width(216.0);
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(4.0);
                for (sub, lbl) in [
                    (UiEditPathSubMode::Select, s.tool_edit_path),
                    (UiEditPathSubMode::AddNode, s.tool_edit_path_add),
                    (UiEditPathSubMode::DeleteNode, s.tool_edit_path_delete),
                    (UiEditPathSubMode::SlicePath, s.tool_edit_path_slice),
                    (UiEditPathSubMode::ConvertPoint, s.tool_edit_path_convert),
                ] {
                    if sharp_menu_selectable_item(ui, lbl, props.edit_path_sub_mode == sub) {
                        intents.push(UiIntent::SetEditPathSubMode(sub));
                        intents.push(UiIntent::SetPathSelectMode(
                            UiPathSelectMode::DirectSelection,
                        ));
                        intents.push(UiIntent::SelectTool(UiToolId::SelectShape));
                        ui.close();
                    }
                }
                ui.add_space(4.0);
            });
        }
        RailEntry::Tool(tool) => {
            let has_flyout = matches!(
                tool,
                UiToolId::MarqueeRect
                    | UiToolId::Lasso
                    | UiToolId::MagicWand
                    | UiToolId::Eyedropper
                    | UiToolId::Clone
                    | UiToolId::Blur
                    | UiToolId::Dodge
                    | UiToolId::Shape
            );
            let tip = tool_tooltip(props, tool, s);
            let icon = match tool {
                UiToolId::MarqueeRect if props.marquee_ellipse_mode => PainterIcon::MarqueeEllipse,
                UiToolId::Lasso => match props.lasso_mode {
                    UiLassoMode::Freehand => PainterIcon::Lasso,
                    UiLassoMode::Polygonal => PainterIcon::LassoPolygonal,
                    UiLassoMode::Magnetic => PainterIcon::LassoMagnetic,
                    UiLassoMode::Bezier => PainterIcon::LassoBezier,
                },
                UiToolId::MagicWand => match props.magic_wand_mode {
                    UiMagicWandMode::MagicWand => PainterIcon::MagicWand,
                    UiMagicWandMode::SimilarColor => PainterIcon::SimilarColor,
                    UiMagicWandMode::QuickSelection => PainterIcon::QuickSelect,
                },
                UiToolId::Eyedropper => match props.eyedropper_sub_mode {
                    UiEyedropperSubMode::Eyedropper => PainterIcon::Eyedropper,
                    UiEyedropperSubMode::Measure => PainterIcon::Ruler,
                },
                UiToolId::Clone => match props.clone_mode {
                    UiCloneMode::CloneStamp => PainterIcon::CloneStamp,
                    UiCloneMode::PatternStamp => PainterIcon::PatternStamp,
                    UiCloneMode::SpotHealing => PainterIcon::SpotHealing,
                },
                UiToolId::Blur => match props.blur_mode {
                    UiBlurMode::Blur => PainterIcon::BlurDrop,
                    UiBlurMode::Sharpen => PainterIcon::SharpenTriangle,
                    UiBlurMode::Smudge => PainterIcon::SmudgeFinger,
                },
                UiToolId::Dodge => match props.dodge_mode {
                    UiDodgeMode::Dodge => PainterIcon::DodgeSun,
                    UiDodgeMode::Burn => PainterIcon::BurnMoon,
                    UiDodgeMode::Sponge => PainterIcon::Sponge,
                },
                UiToolId::Shape => match props.shape_kind {
                    UiShapeKind::Ellipse => PainterIcon::ShapeEllipse,
                    UiShapeKind::Line => PainterIcon::ShapeLine,
                    UiShapeKind::Polygon | UiShapeKind::Star => PainterIcon::ShapePolygon,
                    UiShapeKind::Rectangle | UiShapeKind::RoundedRect => PainterIcon::ShapeTool,
                },
                other => ui_tool_icon(other),
            };
            let is_active = !props.is_free_transform
                && props.active_tool == tool
                && (tool != UiToolId::SelectShape
                    || props.path_select_mode == UiPathSelectMode::PathSelection);
            let r = sharp_tool_button_flyout(ui, icon, btn_size, is_active, has_flyout, &tip);
            if r.double_clicked() {
                intents.push(UiIntent::DoubleClickTool(tool));
            } else if r.clicked() {
                if tool == UiToolId::SelectShape {
                    intents.push(UiIntent::SetPathSelectMode(UiPathSelectMode::PathSelection));
                }
                intents.push(UiIntent::SelectTool(tool));
            }
            if has_flyout || tool == UiToolId::SelectShape {
                render_flyout_context_menu(&r, tool, props, s, intents);
            }
        }
    }
}

/// Render the left Tool Rail and emit pure [`UiIntent`] actions.
pub fn render_studio_tool_rail(ui: &mut Ui, props: &ToolRailProps, s: &Strings) -> Vec<UiIntent> {
    let mut intents = Vec::new();
    let mut bottom_intents = Vec::new();
    let bottom_reserved = if props.two_columns { 88.0 } else { 78.0 };
    let toggled_cols = dock_tool_rail_left_with_toggle(
        ui,
        props.two_columns,
        s.tool_rail_toggle_cols,
        bottom_reserved,
        |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(2.0, 2.0);
            let btn_size = Vec2::splat(30.0);
            for (g_idx, group) in RAIL_GROUPS.iter().enumerate() {
                if g_idx > 0 {
                    tool_rail_group_divider(ui);
                }
                if props.two_columns {
                    for pair in group.chunks(2) {
                        ui.horizontal(|ui| {
                            for &entry in pair {
                                render_rail_entry(ui, entry, btn_size, props, s, &mut intents);
                            }
                        });
                    }
                } else {
                    for &entry in *group {
                        render_rail_entry(ui, entry, btn_size, props, s, &mut intents);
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
                    props.fg_color,
                    props.bg_color,
                    !props.two_columns,
                    s.fg_swatch_tip,
                    s.bg_swatch_tip,
                    s.fg_bg_swap,
                    s.fg_bg_reset,
                );
                if well.clicked_fg {
                    bottom_intents.push(UiIntent::OpenColorPickerTarget { foreground: true });
                } else if well.clicked_bg {
                    bottom_intents.push(UiIntent::OpenColorPickerTarget { foreground: false });
                } else if well.swapped {
                    bottom_intents.push(UiIntent::SwapColors);
                } else if well.reset {
                    bottom_intents.push(UiIntent::ResetColors);
                }
                if sharp_icon_button(
                    ui,
                    PainterIcon::QuickMask,
                    Vec2::splat(28.0),
                    props.quick_mask,
                    s.opt_quick_mask,
                )
                .clicked()
                {
                    bottom_intents.push(UiIntent::ToggleQuickMask);
                }
            });
        },
    );
    intents.extend(bottom_intents);
    if toggled_cols {
        intents.push(UiIntent::ToggleToolRailTwoColumns);
    }
    intents
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::UiLocale;

    #[test]
    fn tool_rail_renders_single_and_two_column_modes_cleanly() {
        let ctx = egui::Context::default();
        for two_cols in [false, true] {
            let props = ToolRailProps {
                active_tool: UiToolId::Brush,
                two_columns: two_cols,
                is_free_transform: false,
                quick_mask: false,
                fg_color: [240, 20, 40],
                bg_color: [255, 255, 255],
                marquee_ellipse_mode: false,
                lasso_mode: UiLassoMode::Freehand,
                magic_wand_mode: UiMagicWandMode::MagicWand,
                clone_mode: UiCloneMode::CloneStamp,
                blur_mode: UiBlurMode::Blur,
                dodge_mode: UiDodgeMode::Dodge,
                shape_kind: UiShapeKind::Rectangle,
                path_select_mode: UiPathSelectMode::PathSelection,
                edit_path_sub_mode: UiEditPathSubMode::Select,
                eyedropper_sub_mode: UiEyedropperSubMode::Eyedropper,
            };
            for loc in [UiLocale::En, UiLocale::Vi] {
                let s = Strings::for_locale(loc);
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    let intents = render_studio_tool_rail(ui, &props, &s);
                    assert!(intents.is_empty());
                });
                out.textures_delta.clear();
            }
        }
    }
}
