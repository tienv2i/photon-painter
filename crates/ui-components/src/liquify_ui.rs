//! Pure Tier 2 Manual Liquify Workspace UI (`0% painter-core`, `0% fw-*`).
//!
//! Renders the 3-column Liquify modal (`Tool Rail | Interactive Proxy Canvas | Controls Panel`),
//! handles modal keyboard shortcuts, and emits pure UI actions + proxy pointer events.

use egui::{
    Color32, Context, CornerRadius, Frame, Key, Margin, Pos2, Rect, Sense, Stroke, StrokeKind,
    TextureId, Vec2,
};

use crate::button::{ButtonVariant, sharp_button};
use crate::chrome::sharp_scrubber;
use crate::dialog::{SharpDialogSpec, SharpDialogState, sharp_checkbox, sharp_modal_dialog};
use crate::i18n::Strings;
use crate::theme::sharp_palette;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiLiquifyTool {
    ForwardWarp,
    Reconstruct,
    Smooth,
    TwirlClockwise,
    TwirlCounterClockwise,
    Pucker,
    Bloat,
    FreezeMask,
    ThawMask,
}

impl UiLiquifyTool {
    pub const WORKSPACE_TOOLS: [Self; 8] = [
        Self::ForwardWarp,
        Self::Reconstruct,
        Self::Smooth,
        Self::TwirlClockwise,
        Self::Pucker,
        Self::Bloat,
        Self::FreezeMask,
        Self::ThawMask,
    ];

    pub const fn shortcut(self) -> &'static str {
        match self {
            Self::ForwardWarp => "W",
            Self::Reconstruct => "R",
            Self::Smooth => "E",
            Self::TwirlClockwise | Self::TwirlCounterClockwise => "C",
            Self::Pucker => "S",
            Self::Bloat => "B",
            Self::FreezeMask => "F",
            Self::ThawMask => "D",
        }
    }

    pub fn label(self, s: &Strings) -> &'static str {
        match self {
            Self::ForwardWarp => s.liq_warp,
            Self::Reconstruct => s.liq_reconstruct,
            Self::Smooth => s.liq_smooth,
            Self::TwirlClockwise | Self::TwirlCounterClockwise => s.liq_twirl,
            Self::Pucker => s.liq_pucker,
            Self::Bloat => s.liq_bloat,
            Self::FreezeMask => s.liq_freeze,
            Self::ThawMask => s.liq_thaw,
        }
    }
}

#[derive(Debug, Clone)]
pub struct LiquifyUiState {
    pub tool: UiLiquifyTool,
    /// Brush diameter in document pixels (`5..=2000`).
    pub brush_size: f32,
    pub pressure: f32,
    pub density: f32,
    pub rate: f32,
    pub show_mesh: bool,
    pub preview: bool,
    pub reconstruct_amount: f32,
    pub reconstructing: bool,
    pub dialog_state: SharpDialogState,
}

impl LiquifyUiState {
    pub fn new(default_brush: f32) -> Self {
        Self {
            tool: UiLiquifyTool::ForwardWarp,
            brush_size: default_brush,
            pressure: 50.0,
            density: 50.0,
            rate: 80.0,
            show_mesh: false,
            preview: true,
            reconstruct_amount: 0.0,
            reconstructing: false,
            dialog_state: SharpDialogState::new(Vec2::new(980.0, 680.0), Vec2::new(720.0, 520.0))
                .with_viewport_height(),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LiquifyMeshGrid<'a> {
    pub columns: usize,
    pub rows: usize,
    /// Row-major grid of deformed display positions in proxy pixel space (`rows * columns`).
    pub nodes: &'a [[f32; 2]],
}

#[derive(Debug, Clone)]
pub struct LiquifyUiProps<'a> {
    pub proxy_w: u32,
    pub proxy_h: u32,
    pub proxy_scale: f64,
    pub texture: Option<TextureId>,
    pub mesh_grid: Option<LiquifyMeshGrid<'a>>,
    pub can_undo: bool,
    pub can_redo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LiquifyCanvasEvent {
    pub proxy_pos: [f64; 2],
    pub drag_started: bool,
    pub clicked_only: bool,
    pub dragged: bool,
    pub alt_down: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LiquifyAction {
    Undo,
    Redo,
    ReconstructChanged(f32),
    CommitReconstruct,
    CancelReconstruct,
    RestoreAll,
    CanvasDragEnded,
    BrushSizeStep { increase: bool },
}

#[derive(Debug, Default, Clone)]
pub struct LiquifyUiOutcome {
    /// `Some(true)` = OK/Apply, `Some(false)` = Cancel, `None` = still open.
    pub dialog: Option<bool>,
    pub canvas_event: Option<LiquifyCanvasEvent>,
    pub actions: Vec<LiquifyAction>,
}

fn handle_modal_keys(ctx: &Context, state: &mut LiquifyUiState, actions: &mut Vec<LiquifyAction>) {
    if ctx.egui_wants_keyboard_input() {
        return;
    }
    ctx.input(|i| {
        let ctrl = i.modifiers.command || i.modifiers.ctrl;
        if ctrl && i.modifiers.shift && i.key_pressed(Key::Z) || ctrl && i.key_pressed(Key::Y) {
            actions.push(LiquifyAction::Redo);
            return;
        }
        if ctrl && i.key_pressed(Key::Z) {
            actions.push(LiquifyAction::Undo);
            return;
        }
        if ctrl {
            return;
        }
        if i.key_pressed(Key::W) {
            state.tool = UiLiquifyTool::ForwardWarp;
        } else if i.key_pressed(Key::R) {
            state.tool = UiLiquifyTool::Reconstruct;
        } else if i.key_pressed(Key::E) {
            state.tool = UiLiquifyTool::Smooth;
        } else if i.key_pressed(Key::C) {
            state.tool = UiLiquifyTool::TwirlClockwise;
        } else if i.key_pressed(Key::S) {
            state.tool = UiLiquifyTool::Pucker;
        } else if i.key_pressed(Key::B) {
            state.tool = UiLiquifyTool::Bloat;
        } else if i.key_pressed(Key::F) {
            state.tool = UiLiquifyTool::FreezeMask;
        } else if i.key_pressed(Key::D) {
            state.tool = UiLiquifyTool::ThawMask;
        }
        if i.key_pressed(Key::P) {
            state.preview = !state.preview;
        }
        if i.key_pressed(Key::OpenBracket) {
            actions.push(LiquifyAction::BrushSizeStep { increase: false });
        }
        if i.key_pressed(Key::CloseBracket) {
            actions.push(LiquifyAction::BrushSizeStep { increase: true });
        }
    });
}

fn paint_mesh_overlay(
    painter: &egui::Painter,
    img_rect: Rect,
    proxy_w: u32,
    proxy_h: u32,
    grid: LiquifyMeshGrid<'_>,
) {
    if grid.columns == 0 || grid.rows == 0 || grid.nodes.len() < grid.columns * grid.rows {
        return;
    }
    let sx = img_rect.width() / (proxy_w.max(1) as f32);
    let sy = img_rect.height() / (proxy_h.max(1) as f32);
    let step_c = ((grid.columns as f32 * 16.0 / img_rect.width().max(1.0)).ceil() as usize).max(1);
    let step_r = ((grid.rows as f32 * 16.0 / img_rect.height().max(1.0)).ceil() as usize).max(1);
    let dark_s = Stroke::new(1.5, Color32::from_rgba_unmultiplied(0, 0, 0, 120));
    let light_s = Stroke::new(1.0, Color32::from_rgba_unmultiplied(255, 255, 255, 160));
    let to_scr = |c: usize, r: usize| {
        let p = grid.nodes[r * grid.columns + c];
        Pos2::new(img_rect.left() + p[0] * sx, img_rect.top() + p[1] * sy)
    };
    for r in (0..grid.rows).step_by(step_r) {
        for c in 0..grid.columns.saturating_sub(1) {
            let a = to_scr(c, r);
            let b = to_scr(c + 1, r);
            painter.line_segment([a, b], dark_s);
            painter.line_segment([a, b], light_s);
        }
    }
    for c in (0..grid.columns).step_by(step_c) {
        for r in 0..grid.rows.saturating_sub(1) {
            let a = to_scr(c, r);
            let b = to_scr(c, r + 1);
            painter.line_segment([a, b], dark_s);
            painter.line_segment([a, b], light_s);
        }
    }
}

/// Render the full 3-column Liquify modal workspace dialog (`0% painter-core`).
pub fn show_liquify_dialog(
    ctx: &Context,
    state: &mut LiquifyUiState,
    props: &LiquifyUiProps<'_>,
    s: &Strings,
) -> LiquifyUiOutcome {
    let mut actions = Vec::new();
    handle_modal_keys(ctx, state, &mut actions);
    let mut canvas_event = None;

    let p = sharp_palette(ctx);
    let spec = SharpDialogSpec {
        id: "liquify_workspace_dialog",
        title: s.menu_liquify,
        ok_label: s.dialog_ok,
        cancel_label: s.dialog_cancel,
        reset_label: None,
        live_preview_label: None,
        dim_backdrop: true,
    };

    let mut dialog_state = std::mem::take(&mut state.dialog_state);
    let out = sharp_modal_dialog(ctx, &mut dialog_state, &spec, None, |ui| {
        let total_h = ui.available_height().floor().max(0.0);
        ui.horizontal_top(|ui| {
            let gap = 8.0;
            ui.spacing_mut().item_spacing.x = gap;
            let left_btn_w = 132.0;
            let right_w = 216.0;

            // 1. Left Tool Rail (8 manual Liquify tools)
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width(left_btn_w);
                    ui.set_min_height((total_h - 12.0).max(0.0));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(0.0, 3.0);
                        for &t in &UiLiquifyTool::WORKSPACE_TOOLS {
                            let active = state.tool == t;
                            let lbl = format!("{} ({})", t.label(s), t.shortcut());
                            let variant = if active {
                                ButtonVariant::Primary
                            } else {
                                ButtonVariant::Secondary
                            };
                            let mut resp =
                                sharp_button(ui, &lbl, None, variant, Vec2::new(left_btn_w, 26.0));
                            if matches!(
                                t,
                                UiLiquifyTool::TwirlClockwise
                                    | UiLiquifyTool::TwirlCounterClockwise
                            ) {
                                resp = resp.on_hover_text(s.liq_twirl_tip);
                            }
                            if resp.clicked() {
                                state.tool = t;
                            }
                        }
                    });
                });

            // 2. Center Interactive Proxy Preview Canvas
            let canvas_w = (ui.available_width() - right_w - gap).max(220.0);
            let canvas_h = total_h;
            let (canvas_rect, resp) =
                ui.allocate_exact_size(Vec2::new(canvas_w, canvas_h), Sense::click_and_drag());
            let painter = ui.painter_at(canvas_rect);
            painter.rect_filled(canvas_rect, CornerRadius::ZERO, p.bg_app);
            painter.rect_stroke(
                canvas_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0, p.border),
                StrokeKind::Inside,
            );

            let pad = 12.0;
            let avail = Vec2::new(
                (canvas_rect.width() - pad * 2.0).max(16.0),
                (canvas_rect.height() - pad * 2.0).max(16.0),
            );
            let img_aspect = (props.proxy_w as f32) / (props.proxy_h.max(1) as f32);
            let (disp_w, disp_h) = if avail.x / avail.y > img_aspect {
                (avail.y * img_aspect, avail.y)
            } else {
                (avail.x, avail.x / img_aspect)
            };
            let img_rect = Rect::from_center_size(canvas_rect.center(), Vec2::new(disp_w, disp_h));

            let cell = 8.0;
            let cols_c = (img_rect.width() / cell).ceil() as i32;
            let rows_c = (img_rect.height() / cell).ceil() as i32;
            for cy in 0..rows_c {
                for cx in 0..cols_c {
                    let c = if (cx + cy) % 2 == 0 {
                        Color32::from_gray(200)
                    } else {
                        Color32::from_gray(165)
                    };
                    let r = Rect::from_min_max(
                        Pos2::new(
                            img_rect.left() + cx as f32 * cell,
                            img_rect.top() + cy as f32 * cell,
                        ),
                        Pos2::new(
                            (img_rect.left() + (cx + 1) as f32 * cell).min(img_rect.right()),
                            (img_rect.top() + (cy + 1) as f32 * cell).min(img_rect.bottom()),
                        ),
                    );
                    painter.rect_filled(r, CornerRadius::ZERO, c);
                }
            }

            if let Some(tex_id) = props.texture {
                painter.image(
                    tex_id,
                    img_rect,
                    Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                    Color32::WHITE,
                );
            }

            if state.show_mesh
                && state.preview
                && let Some(grid) = props.mesh_grid
            {
                paint_mesh_overlay(&painter, img_rect, props.proxy_w, props.proxy_h, grid);
            }

            let alt_down = ctx.input(|i| i.modifiers.alt);
            let proxy_w_f = props.proxy_w as f32;
            let proxy_h_f = props.proxy_h as f32;
            let proxy_brush_size = (state.brush_size as f64 * props.proxy_scale).max(2.0);
            let to_proxy = |pos: Pos2| -> [f64; 2] {
                [
                    ((pos.x - img_rect.left()) / img_rect.width().max(1.0) * proxy_w_f) as f64,
                    ((pos.y - img_rect.top()) / img_rect.height().max(1.0) * proxy_h_f) as f64,
                ]
            };

            if resp.drag_started() || resp.clicked() {
                if let Some(pos) = resp.interact_pointer_pos() {
                    canvas_event = Some(LiquifyCanvasEvent {
                        proxy_pos: to_proxy(pos),
                        drag_started: true,
                        clicked_only: resp.clicked() && !resp.dragged(),
                        dragged: false,
                        alt_down,
                    });
                }
            } else if resp.dragged()
                && let Some(pos) = resp.interact_pointer_pos()
            {
                canvas_event = Some(LiquifyCanvasEvent {
                    proxy_pos: to_proxy(pos),
                    drag_started: false,
                    clicked_only: false,
                    dragged: true,
                    alt_down,
                });
            }
            if resp.drag_stopped() {
                actions.push(LiquifyAction::CanvasDragEnded);
            }

            if let Some(hover_pos) = resp.hover_pos()
                && canvas_rect.contains(hover_pos)
            {
                let screen_radius = ((proxy_brush_size * 0.5) as f32
                    * (img_rect.width() / props.proxy_w.max(1) as f32))
                    .max(3.0);
                painter.circle_stroke(
                    hover_pos,
                    screen_radius,
                    Stroke::new(2.0, Color32::from_rgba_unmultiplied(0, 0, 0, 180)),
                );
                painter.circle_stroke(hover_pos, screen_radius, Stroke::new(1.0, Color32::WHITE));
            }

            // 3. Right Controls Panel
            Frame::NONE
                .fill(p.bg_surface)
                .stroke(Stroke::new(1.0, p.border))
                .inner_margin(Margin::same(8))
                .show(ui, |ui| {
                    let inner_w = right_w - 16.0;
                    ui.set_width(inner_w);
                    ui.set_min_height((total_h - 16.0).max(0.0));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(4.0, 6.0);
                        let w_ctrl = inner_w;
                        sharp_scrubber(
                            ui,
                            s.opt_size,
                            &mut state.brush_size,
                            5.0..=2000.0,
                            " px",
                            w_ctrl,
                        );
                        sharp_scrubber(
                            ui,
                            s.liq_pressure,
                            &mut state.pressure,
                            1.0..=100.0,
                            "%",
                            w_ctrl,
                        );
                        sharp_scrubber(
                            ui,
                            s.liq_density,
                            &mut state.density,
                            1.0..=100.0,
                            "%",
                            w_ctrl,
                        );
                        sharp_scrubber(ui, s.liq_rate, &mut state.rate, 1.0..=100.0, "%", w_ctrl);

                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            let hw = (w_ctrl - 4.0) * 0.5;
                            ui.add_enabled_ui(props.can_undo, |ui| {
                                if sharp_button(
                                    ui,
                                    s.undo,
                                    None,
                                    ButtonVariant::Secondary,
                                    Vec2::new(hw, 24.0),
                                )
                                .clicked()
                                {
                                    actions.push(LiquifyAction::Undo);
                                }
                            });
                            ui.add_enabled_ui(props.can_redo, |ui| {
                                if sharp_button(
                                    ui,
                                    s.redo,
                                    None,
                                    ButtonVariant::Secondary,
                                    Vec2::new(hw, 24.0),
                                )
                                .clicked()
                                {
                                    actions.push(LiquifyAction::Redo);
                                }
                            });
                        });

                        ui.add_space(4.0);
                        let mut amt = state.reconstruct_amount;
                        if sharp_scrubber(
                            ui,
                            s.liq_reconstruct_amt,
                            &mut amt,
                            0.0..=100.0,
                            "%",
                            w_ctrl,
                        ) {
                            state.reconstruct_amount = amt;
                            actions.push(LiquifyAction::ReconstructChanged(amt));
                        }
                        if state.reconstructing {
                            ui.horizontal(|ui| {
                                let hw = (w_ctrl - 4.0) * 0.5;
                                if sharp_button(
                                    ui,
                                    s.dialog_ok,
                                    None,
                                    ButtonVariant::Primary,
                                    Vec2::new(hw, 22.0),
                                )
                                .clicked()
                                {
                                    actions.push(LiquifyAction::CommitReconstruct);
                                }
                                if sharp_button(
                                    ui,
                                    s.dialog_cancel,
                                    None,
                                    ButtonVariant::Secondary,
                                    Vec2::new(hw, 22.0),
                                )
                                .clicked()
                                {
                                    actions.push(LiquifyAction::CancelReconstruct);
                                }
                            });
                        }

                        ui.add_space(4.0);
                        if sharp_button(
                            ui,
                            s.liq_restore_all,
                            None,
                            ButtonVariant::Secondary,
                            Vec2::new(w_ctrl, 24.0),
                        )
                        .clicked()
                        {
                            actions.push(LiquifyAction::RestoreAll);
                        }

                        ui.add_space(8.0);
                        sharp_checkbox(ui, &mut state.show_mesh, s.liq_show_mesh);
                        sharp_checkbox(ui, &mut state.preview, s.liq_preview);
                    });
                });
        });
    });

    state.dialog_state = dialog_state;
    let dialog = if out.ok {
        Some(true)
    } else if out.cancel {
        Some(false)
    } else {
        None
    };

    LiquifyUiOutcome {
        dialog,
        canvas_event,
        actions,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{Strings, UiLocale};

    #[test]
    fn liquify_dialog_renders_and_handles_shortcuts_in_en_and_vi() {
        let ctx = egui::Context::default();
        for locale in [UiLocale::En, UiLocale::Vi] {
            let s = Strings::for_locale(locale);
            let mut state = LiquifyUiState::new(64.0);
            state.reconstructing = true;
            state.show_mesh = true;
            let grid_pts = [[0.0, 0.0], [100.0, 0.0], [0.0, 100.0], [100.0, 100.0]];
            let props = LiquifyUiProps {
                proxy_w: 100,
                proxy_h: 100,
                proxy_scale: 1.0,
                texture: None,
                mesh_grid: Some(LiquifyMeshGrid {
                    columns: 2,
                    rows: 2,
                    nodes: &grid_pts,
                }),
                can_undo: true,
                can_redo: false,
            };
            let mut raw = egui::RawInput::default();
            raw.events.push(egui::Event::Key {
                key: Key::B,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            raw.events.push(egui::Event::Key {
                key: Key::CloseBracket,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
            let mut out_outcome = LiquifyUiOutcome::default();
            let mut out = ctx.run_ui(raw, |_ui| {
                out_outcome = show_liquify_dialog(&ctx, &mut state, &props, &s);
            });
            out.textures_delta.clear();
            assert!(out_outcome.dialog.is_none());
            assert_eq!(state.tool, UiLiquifyTool::Bloat);
            assert!(
                out_outcome
                    .actions
                    .contains(&LiquifyAction::BrushSizeStep { increase: true })
            );
        }
    }
}
