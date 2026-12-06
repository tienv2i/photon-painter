//! Unified sharp modal dialog component with:
//! - Centered title bar text + right SVG close (`X`) button + drag-to-move
//! - Footer with left controls (`Reset`, optional `Live Preview` toggle) & right `OK` / `Cancel`
//! - Bottom-right resize grip for manual resizing
//! - Proportional (`%`) repositioning when the parent OS window resizes
//! - Automatic `min_height` / `min_width` fit pass (prioritizing height first) to avoid
//!   unnecessary scrollbars while keeping title bar and footer always fixed & visible.

use egui::{
    Area, Context, CornerRadius, Id, Key, Order, Pos2, Rect, ScrollArea, Sense, Stroke, StrokeKind,
    Ui, UiBuilder, Vec2,
};

use crate::button::{ButtonVariant, sharp_button, sharp_icon_button};
use crate::icons::{PainterIcon, paint_svg_icon};
use crate::theme::sharp_palette;

const TITLE_BAR_HEIGHT: f32 = 32.0;
const FOOTER_HEIGHT: f32 = 40.0;
const CONTENT_PAD_X: f32 = 14.0;
const CONTENT_PAD_Y: f32 = 12.0;
const VIEWPORT_MARGIN: f32 = 16.0;
const RESIZE_GRIP_SIZE: f32 = 16.0;

/// Persistent geometry state for a movable, resizable, proportionally anchored dialog.
#[derive(Debug, Clone)]
pub struct SharpDialogState {
    /// Anchored top-left position in logical points (stays fixed during dialog resize).
    pub top_left: Pos2,
    /// Last viewport size used to adjust `top_left` proportionally (`%`) on OS window resize.
    last_viewport_size: Option<Vec2>,
    /// Current dialog size in logical points.
    pub size: Vec2,
    /// Minimum size floor (updated automatically from measured content, prioritizing height).
    pub min_size: Vec2,
    /// Measured natural height of the inner content on the previous frame.
    pub measured_content_height: f32,
    /// Whether the user manually resized the dialog via the bottom-right grip.
    pub user_resized: bool,
    auto_fit_height: bool,
    initialized: bool,
}

impl Default for SharpDialogState {
    fn default() -> Self {
        Self::new(Vec2::new(560.0, 420.0), Vec2::new(420.0, 260.0))
    }
}

impl SharpDialogState {
    pub fn new(initial_size: Vec2, min_size: Vec2) -> Self {
        Self {
            top_left: Pos2::ZERO,
            last_viewport_size: None,
            size: initial_size,
            min_size,
            measured_content_height: 0.0,
            user_resized: false,
            auto_fit_height: true,
            initialized: false,
        }
    }

    /// Let studio content fill the window without feeding its height back into auto-fit.
    pub fn with_viewport_height(mut self) -> Self {
        self.auto_fit_height = false;
        self
    }

    /// Call when switching dialog tabs or opening fresh so height auto-fits cleanly again.
    pub fn request_auto_fit(&mut self) {
        self.user_resized = false;
        self.measured_content_height = 0.0;
    }

    /// Compute dialog rect inside `viewport`:
    /// - Initial placement: horizontally centered, positioned slightly above vertical center (~32%).
    /// - During dialog resize / auto-fit: anchored to top-left (top-left never shifts).
    /// - On parent OS window resize: `top_left` scales proportionally (`%`) and clamps safely.
    pub fn resolve_rect(&mut self, viewport: Rect) -> Rect {
        let max_w = (viewport.width() - VIEWPORT_MARGIN * 2.0).max(240.0);
        let max_h = (viewport.height() - VIEWPORT_MARGIN * 2.0).max(180.0);

        let chrome_h = TITLE_BAR_HEIGHT + FOOTER_HEIGHT + CONTENT_PAD_Y * 2.0 + 4.0;
        let ideal_h = if self.measured_content_height > 1.0 {
            (self.measured_content_height + chrome_h).max(self.min_size.y)
        } else {
            self.size.y.max(self.min_size.y)
        };

        if !self.initialized {
            self.size.x = self.size.x.max(self.min_size.x);
            self.size.y = ideal_h;
            let eff_w = self.size.x.clamp(self.min_size.x.min(max_w), max_w);
            let eff_h = self.size.y.clamp(self.min_size.y.min(max_h), max_h);
            let avail_x = (viewport.width() - eff_w - VIEWPORT_MARGIN * 2.0).max(0.0);
            let avail_y = (viewport.height() - eff_h - VIEWPORT_MARGIN * 2.0).max(0.0);
            // Slightly higher than vertical center (32% from top) for comfortable studio framing.
            self.top_left = Pos2::new(
                viewport.left() + VIEWPORT_MARGIN + avail_x * 0.5,
                viewport.top() + VIEWPORT_MARGIN + avail_y * 0.32,
            );
            self.last_viewport_size = Some(viewport.size());
            self.initialized = true;
        } else {
            if !self.user_resized && self.measured_content_height > 1.0 {
                self.size.y = ideal_h;
            }
            if let Some(prev_vp) = self.last_viewport_size
                && ((prev_vp.x - viewport.width()).abs() > 0.5
                    || (prev_vp.y - viewport.height()).abs() > 0.5)
            {
                let rx = if prev_vp.x > 1.0 {
                    viewport.width() / prev_vp.x
                } else {
                    1.0
                };
                let ry = if prev_vp.y > 1.0 {
                    viewport.height() / prev_vp.y
                } else {
                    1.0
                };
                self.top_left = Pos2::new(
                    viewport.left() + (self.top_left.x - viewport.left()) * rx,
                    viewport.top() + (self.top_left.y - viewport.top()) * ry,
                );
                self.last_viewport_size = Some(viewport.size());
            }
        }

        let effective_w = self.size.x.clamp(self.min_size.x.min(max_w), max_w);
        let effective_h = self.size.y.clamp(self.min_size.y.min(max_h), max_h);

        let max_left = (viewport.right() - VIEWPORT_MARGIN - effective_w)
            .max(viewport.left() + VIEWPORT_MARGIN);
        let max_top = (viewport.bottom() - VIEWPORT_MARGIN - effective_h)
            .max(viewport.top() + VIEWPORT_MARGIN);
        self.top_left.x = self
            .top_left
            .x
            .clamp(viewport.left() + VIEWPORT_MARGIN, max_left);
        self.top_left.y = self
            .top_left
            .y
            .clamp(viewport.top() + VIEWPORT_MARGIN, max_top);

        Rect::from_min_size(self.top_left, Vec2::new(effective_w, effective_h))
    }
}

pub struct SharpDialogSpec<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub ok_label: &'a str,
    pub cancel_label: &'a str,
    pub reset_label: Option<&'a str>,
    pub live_preview_label: Option<&'a str>,
    pub dim_backdrop: bool,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SharpDialogOutcome {
    pub ok: bool,
    pub cancel: bool,
    pub reset: bool,
    pub live_preview_toggled: bool,
}

/// Render a sharp modal dialog with centered title bar, drag-move, bottom-right resize grip,
/// proportional window-resize anchoring, and height-first auto-sizing.
pub fn sharp_modal_dialog(
    ctx: &Context,
    state: &mut SharpDialogState,
    spec: &SharpDialogSpec<'_>,
    live_preview: Option<&mut bool>,
    add_content: impl FnOnce(&mut Ui),
) -> SharpDialogOutcome {
    let mut reset = false;
    let mut live_preview_toggled = false;
    let mut outcome = sharp_modal_dialog_with_left_footer(ctx, state, spec, add_content, |ui| {
        // Left side: Reset + Live Preview
        if let Some(reset_lbl) = spec.reset_label
            && sharp_button(
                ui,
                reset_lbl,
                None,
                ButtonVariant::Secondary,
                Vec2::new(72.0, 26.0),
            )
            .clicked()
        {
            reset = true;
        }
        if let (Some(lp_lbl), Some(lp_val)) = (spec.live_preview_label, live_preview) {
            let cb = sharp_checkbox(ui, lp_val, lp_lbl);
            if cb.changed() {
                live_preview_toggled = true;
            }
        }
    });
    outcome.reset = reset;
    outcome.live_preview_toggled = live_preview_toggled;
    outcome
}

/// Like [`sharp_modal_dialog`], but the caller supplies the footer's left side via
/// `add_footer_left` (OK/Cancel stay pinned to the footer's right side).
pub fn sharp_modal_dialog_with_left_footer(
    ctx: &Context,
    state: &mut SharpDialogState,
    spec: &SharpDialogSpec<'_>,
    add_content: impl FnOnce(&mut Ui),
    add_footer_left: impl FnOnce(&mut Ui),
) -> SharpDialogOutcome {
    sharp_modal_dialog_with_controls(ctx, state, spec, false, add_content, add_footer_left)
}

/// Like [`sharp_modal_dialog_with_left_footer`], with explicit control over whether the primary
/// OK/Apply button is enabled.
pub fn sharp_modal_dialog_with_left_footer_enabled(
    ctx: &Context,
    state: &mut SharpDialogState,
    spec: &SharpDialogSpec<'_>,
    ok_enabled: bool,
    add_content: impl FnOnce(&mut Ui),
    add_footer_left: impl FnOnce(&mut Ui),
) -> SharpDialogOutcome {
    sharp_modal_dialog_impl(
        ctx,
        state,
        spec,
        false,
        ok_enabled,
        add_content,
        add_footer_left,
    )
}

/// Busy dialogs expose cancellation and keep the workspace outside the dialog inert.
pub fn sharp_modal_dialog_with_controls(
    ctx: &Context,
    state: &mut SharpDialogState,
    spec: &SharpDialogSpec<'_>,
    busy: bool,
    add_content: impl FnOnce(&mut Ui),
    add_footer_left: impl FnOnce(&mut Ui),
) -> SharpDialogOutcome {
    sharp_modal_dialog_impl(ctx, state, spec, busy, true, add_content, add_footer_left)
}

fn sharp_modal_dialog_impl(
    ctx: &Context,
    state: &mut SharpDialogState,
    spec: &SharpDialogSpec<'_>,
    busy: bool,
    ok_enabled: bool,
    add_content: impl FnOnce(&mut Ui),
    add_footer_left: impl FnOnce(&mut Ui),
) -> SharpDialogOutcome {
    let mut outcome = SharpDialogOutcome::default();
    let p = sharp_palette(ctx);
    let viewport = ctx.content_rect();

    // Backdrop scrim on Order::Middle blocks clicks to background workspace.
    Area::new(Id::unique((spec.id, "backdrop")))
        .order(Order::Middle)
        .fixed_pos(viewport.min)
        .interactable(true)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(viewport.size(), Sense::click());
            let scrim = if spec.dim_backdrop {
                if ctx.theme() == egui::Theme::Dark {
                    egui::Color32::from_black_alpha(120)
                } else {
                    egui::Color32::from_black_alpha(60)
                }
            } else {
                egui::Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, CornerRadius::ZERO, scrim);
        });

    if ctx.input(|i| i.key_pressed(Key::Escape)) {
        outcome.cancel = true;
    }

    let rect = state.resolve_rect(viewport);

    let window = Area::new(Id::unique((spec.id, "window")))
        .order(Order::Foreground)
        .fixed_pos(rect.min);
    if busy {
        ctx.memory_mut(|memory| memory.set_modal_layer(window.layer()));
    }
    window.show(ctx, |ui| {
        ui.set_min_size(rect.size());
        ui.set_max_size(rect.size());

        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::ZERO, p.bg_elevated);
        painter.rect_stroke(
            rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, p.border_strong),
            StrokeKind::Inside,
        );

        // 1. Title Bar (centered text + right SVG X button + drag to move)
        let title_rect = Rect::from_min_max(
            rect.left_top(),
            Pos2::new(rect.right(), rect.top() + TITLE_BAR_HEIGHT),
        );
        painter.rect_filled(title_rect, CornerRadius::ZERO, p.bg_elevated);
        painter.line_segment(
            [title_rect.left_bottom(), title_rect.right_bottom()],
            Stroke::new(1.0, p.border),
        );

        let close_btn_size = Vec2::splat(TITLE_BAR_HEIGHT - 2.0);
        let drag_rect = Rect::from_min_max(
            title_rect.left_top(),
            Pos2::new(
                title_rect.right() - close_btn_size.x - 2.0,
                title_rect.bottom(),
            ),
        );
        let drag_resp = ui.interact(
            drag_rect,
            Id::unique((spec.id, "title_drag")),
            Sense::drag(),
        );
        if drag_resp.dragged() {
            state.top_left += drag_resp.drag_delta();
        }

        let title_galley = ui.painter().layout_no_wrap(
            spec.title.to_owned(),
            egui::TextStyle::Heading.resolve(ui.style()),
            p.text_primary,
        );
        let title_pos = Pos2::new(
            title_rect.center().x - title_galley.size().x * 0.5,
            title_rect.center().y - title_galley.size().y * 0.5,
        );
        ui.painter().galley(title_pos, title_galley, p.text_primary);

        let close_rect = Rect::from_min_size(
            Pos2::new(
                title_rect.right() - close_btn_size.x - 1.0,
                title_rect.top() + 1.0,
            ),
            close_btn_size,
        );
        ui.scope_builder(UiBuilder::new().max_rect(close_rect), |ui| {
            if sharp_icon_button(
                ui,
                PainterIcon::Close,
                close_btn_size,
                false,
                spec.cancel_label,
            )
            .clicked()
            {
                outcome.cancel = true;
            }
        });

        // 2. Content Area (flexes between title bar & footer; scrolls only for auto-fit form dialogs)
        let content_outer = Rect::from_min_max(
            Pos2::new(rect.left() + 1.0, title_rect.bottom() + 1.0),
            Pos2::new(rect.right() - 1.0, rect.bottom() - FOOTER_HEIGHT - 1.0),
        );
        let content_inner = content_outer.shrink2(Vec2::new(CONTENT_PAD_X, CONTENT_PAD_Y));
        ui.scope_builder(UiBuilder::new().max_rect(content_inner), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(content_inner));
            if state.auto_fit_height {
                let out = ScrollArea::vertical()
                    .id_salt((spec.id, "content_scroll"))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        add_content(ui);
                    });
                let measured_h = out.content_size.y;
                if (measured_h - state.measured_content_height).abs() > 1.0 && measured_h > 1.0 {
                    state.measured_content_height = measured_h;
                    ctx.request_repaint();
                }
            } else {
                ui.set_width(content_inner.width());
                ui.set_min_height(content_inner.height());
                add_content(ui);
            }
        });

        // 3. Footer (left: Reset + Live Preview toggle; right: OK + Cancel; corner: Resize Grip)
        let footer_rect = Rect::from_min_max(
            Pos2::new(rect.left() + 1.0, rect.bottom() - FOOTER_HEIGHT),
            Pos2::new(rect.right() - 1.0, rect.bottom() - 1.0),
        );
        ui.painter()
            .rect_filled(footer_rect, CornerRadius::ZERO, p.bg_elevated);
        ui.painter().line_segment(
            [footer_rect.left_top(), footer_rect.right_top()],
            Stroke::new(1.0, p.border),
        );

        let footer_inner = Rect::from_min_max(
            Pos2::new(footer_rect.left() + 12.0, footer_rect.top() + 6.0),
            Pos2::new(
                footer_rect.right() - RESIZE_GRIP_SIZE - 4.0,
                footer_rect.bottom() - 6.0,
            ),
        );
        ui.scope_builder(UiBuilder::new().max_rect(footer_inner), |ui| {
            ui.horizontal(|ui| {
                // Left side: caller-supplied footer content
                add_footer_left(ui);

                // Right side: OK + Cancel
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if sharp_button(
                        ui,
                        spec.cancel_label,
                        None,
                        ButtonVariant::Secondary,
                        Vec2::new(76.0, 26.0),
                    )
                    .clicked()
                    {
                        outcome.cancel = true;
                    }
                    if !busy {
                        let mut ok_clicked = false;
                        ui.add_enabled_ui(ok_enabled, |ui| {
                            if sharp_button(
                                ui,
                                spec.ok_label,
                                None,
                                ButtonVariant::Primary,
                                Vec2::new(76.0, 26.0),
                            )
                            .clicked()
                            {
                                ok_clicked = true;
                            }
                        });
                        if ok_clicked {
                            outcome.ok = true;
                        }
                    }
                });
            });
        });

        // 4. Bottom-right resize grip
        let grip_rect = Rect::from_min_max(
            Pos2::new(
                rect.right() - RESIZE_GRIP_SIZE,
                rect.bottom() - RESIZE_GRIP_SIZE,
            ),
            rect.right_bottom(),
        );
        let grip_resp = ui.interact(
            grip_rect,
            Id::unique((spec.id, "resize_grip")),
            Sense::drag(),
        );
        if grip_resp.hovered() || grip_resp.dragged() {
            ctx.set_cursor_icon(egui::CursorIcon::ResizeNwSe);
        }
        if grip_resp.dragged() {
            let d = grip_resp.drag_delta();
            let max_w = (viewport.right() - VIEWPORT_MARGIN - rect.left()).max(state.min_size.x);
            let max_h = (viewport.bottom() - VIEWPORT_MARGIN - rect.top()).max(state.min_size.y);
            state.size.x = (rect.width() + d.x).clamp(state.min_size.x, max_w);
            state.size.y = (rect.height() + d.y).clamp(state.min_size.y, max_h);
            state.user_resized = true;
        }
        paint_svg_icon(
            ui.painter(),
            grip_rect.shrink(2.0),
            PainterIcon::ResizeGrip,
            if grip_resp.hovered() || grip_resp.dragged() {
                p.text_primary
            } else {
                p.text_muted
            },
        );
    });

    outcome
}

/// Sharp square checkbox using SVG `Check` icon (0 corner radius, 0 Unicode checkmarks).
pub fn sharp_checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> egui::Response {
    let p = sharp_palette(ui.ctx());
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font_id, p.text_primary);
    let box_side = 15.0;
    let total = Vec2::new(
        box_side + 7.0 + galley.size().x,
        box_side.max(galley.size().y) + 4.0,
    );
    let (rect, mut response) = ui.allocate_exact_size(total, Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let box_rect = Rect::from_center_size(
            Pos2::new(rect.left() + box_side * 0.5, rect.center().y),
            Vec2::splat(box_side),
        );
        let fill = if *checked {
            p.accent
        } else if response.hovered() {
            p.bg_hover
        } else {
            p.bg_surface
        };
        let border = if *checked || response.hovered() {
            p.accent
        } else {
            p.border_strong
        };
        ui.painter().rect_filled(box_rect, CornerRadius::ZERO, fill);
        ui.painter().rect_stroke(
            box_rect,
            CornerRadius::ZERO,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        if *checked {
            paint_svg_icon(
                ui.painter(),
                box_rect.shrink(2.0),
                PainterIcon::Check,
                p.accent_text,
            );
        }
        let text_pos = Pos2::new(
            box_rect.right() + 7.0,
            rect.center().y - galley.size().y * 0.5,
        );
        ui.painter().galley(text_pos, galley, p.text_primary);
    }
    response
}

/// Strictly aligned 2-column setting row:
/// - Left column: label left-aligned at `row_rect.left()`
/// - Right column: fixed-width control area flush to `row_rect.right()`, right-aligned.
pub fn setting_row(ui: &mut Ui, label: &str, add_control: impl FnOnce(&mut Ui)) {
    let p = sharp_palette(ui.ctx());
    let total_w = ui.available_width().floor();
    let control_w = (total_w * 0.56)
        .clamp(180.0, 320.0)
        .min((total_w - 110.0).max(120.0));
    let (row_rect, _) = ui.allocate_exact_size(Vec2::new(total_w, 26.0), Sense::hover());

    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        egui::TextStyle::Body.resolve(ui.style()),
        p.text_primary,
    );
    ui.painter().galley(
        Pos2::new(row_rect.left(), row_rect.center().y - galley.size().y * 0.5),
        galley,
        p.text_primary,
    );

    let control_rect = Rect::from_min_max(
        Pos2::new(row_rect.right() - control_w, row_rect.top()),
        row_rect.right_bottom(),
    );
    ui.push_id(label, |ui| {
        ui.scope_builder(
            UiBuilder::new()
                .max_rect(control_rect)
                .layout(egui::Layout::right_to_left(egui::Align::Center)),
            |ui| {
                ui.set_width(control_w);
                add_control(ui);
            },
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dialog_anchors_top_left_on_resize_and_scales_proportionally_with_window() {
        let mut st = SharpDialogState::new(Vec2::new(500.0, 360.0), Vec2::new(360.0, 240.0));
        let vp_large = Rect::from_min_size(Pos2::ZERO, Vec2::new(1400.0, 900.0));
        let r1 = st.resolve_rect(vp_large);
        // Starts slightly higher than vertical center
        assert!(r1.center().y < vp_large.center().y);

        // Resizing dialog keeps top-left anchored
        st.size = Vec2::new(620.0, 440.0);
        st.user_resized = true;
        let r_resized = st.resolve_rect(vp_large);
        assert!((r_resized.left() - r1.left()).abs() < 0.5);
        assert!((r_resized.top() - r1.top()).abs() < 0.5);

        // Resizing parent OS window scales top-left proportionally & clamps inside viewport
        let vp_small = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 600.0));
        let r2 = st.resolve_rect(vp_small);
        assert!(r2.right() <= vp_small.right() - VIEWPORT_MARGIN + 0.5);
        assert!(r2.bottom() <= vp_small.bottom() - VIEWPORT_MARGIN + 0.5);
    }

    #[test]
    fn dialog_auto_fits_height_before_scrolling() {
        let mut st = SharpDialogState::new(Vec2::new(520.0, 260.0), Vec2::new(360.0, 240.0));
        let vp = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 800.0));
        let _ = st.resolve_rect(vp);
        st.measured_content_height = 380.0;
        let fitted = st.resolve_rect(vp);
        assert!(fitted.height() >= 380.0 + TITLE_BAR_HEIGHT + FOOTER_HEIGHT);
    }

    #[test]
    fn studio_height_stays_stable_across_frames_and_viewport_resize() {
        let ctx = Context::default();
        let mut state = SharpDialogState::new(Vec2::new(640.0, 480.0), Vec2::new(480.0, 360.0))
            .with_viewport_height();
        let spec = SharpDialogSpec {
            id: "studio_height_test",
            title: "Studio",
            ok_label: "Apply",
            cancel_label: "Cancel",
            reset_label: None,
            live_preview_label: None,
            dim_backdrop: false,
        };
        for viewport_height in [900.0, 900.0, 380.0, 720.0, 720.0] {
            let viewport = Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, viewport_height));
            let raw = egui::RawInput {
                screen_rect: Some(viewport),
                ..Default::default()
            };
            let mut output = ctx.run_ui(raw, |_| {
                sharp_modal_dialog(&ctx, &mut state, &spec, None, |ui| {
                    ui.allocate_space(Vec2::new(100.0, ui.available_height() + 10.0));
                });
            });
            output.textures_delta.clear();
            assert_eq!(state.measured_content_height, 0.0);
            let expected = 480.0_f32.min(viewport_height - 2.0 * VIEWPORT_MARGIN);
            assert!((state.resolve_rect(viewport).height() - expected).abs() < 0.01);
        }
    }
}
