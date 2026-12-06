//! Sharp (zero corner-radius) Studio Dark/Light/System theme built on `comp-egui-kit`.
//!
//! Enforces `CornerRadius::ZERO` across all egui widgets, windows, menus, and popups
//! for a seamless 1px-divider studio aesthetic consistent across GNOME, KDE, and Windows.

use comp_egui_kit::{
    AntiAliasingMode, PaletteTokens, ThemeController, ThemeMode, apply_anti_aliasing,
};
use egui::{Context, CornerRadius, FontFamily, Margin, Stroke, Theme, Vec2};

/// Standard Options Toolbar height in logical pixels.
pub const TOOLBAR_HEIGHT: f32 = 22.0;
/// Standard icon-only button size inside Options Toolbars.
pub const ICON_BTN_SIZE: Vec2 = Vec2::new(24.0, 22.0);
/// Standard gap between related controls inside an Options Toolbar.
pub const TOOLBAR_GAP: f32 = 4.0;
/// Standard horizontal padding inside section cards and dialog panels.
pub const SECTION_PAD_X: i8 = 10;
/// Standard vertical padding inside section cards and dialog panels.
pub const SECTION_PAD_Y: i8 = 8;
/// Subtle, consistent corner radius token for refined floating HUDs & compact selectors.
pub const CONTROL_RADIUS: u8 = 2;

/// Apply `CornerRadius::ZERO` and crisp seamless spacing to an `egui::Style`.
fn enforce_sharp_style(style: &mut egui::Style, palette: PaletteTokens) {
    let zero = CornerRadius::ZERO;
    style.visuals.window_corner_radius = zero;
    style.visuals.menu_corner_radius = zero;
    style.visuals.window_shadow = egui::Shadow::NONE;
    style.visuals.popup_shadow = egui::Shadow::NONE;
    style.visuals.window_stroke = Stroke::new(1.0, palette.border_strong);

    style.visuals.widgets.noninteractive.corner_radius = zero;
    style.visuals.widgets.inactive.corner_radius = zero;
    style.visuals.widgets.hovered.corner_radius = zero;
    style.visuals.widgets.active.corner_radius = zero;
    style.visuals.widgets.open.corner_radius = zero;

    style.spacing.item_spacing = Vec2::new(6.0, 4.0);
    style.spacing.button_padding = Vec2::new(8.0, 4.0);
    style.spacing.window_margin = Margin::same(0);
    style.spacing.menu_margin = Margin::same(0);
    style.spacing.menu_spacing = 0.0;
    style.spacing.interact_size = Vec2::new(28.0, 24.0);

    // Refined thin studio scrollbars instead of thick default scrollbars
    let mut scroll = egui::style::ScrollStyle::thin();
    scroll.bar_width = 6.0;
    scroll.handle_min_length = 24.0;
    scroll.bar_inner_margin = 2.0;
    scroll.bar_outer_margin = 1.0;
    scroll.floating = false;
    style.spacing.scroll = scroll;
}

#[derive(Default)]
pub struct SharpThemeController {
    inner: ThemeController,
    applied_key: Option<(ThemeMode, i32, FontFamily, AntiAliasingMode)>,
}

impl SharpThemeController {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn sync(
        &mut self,
        ctx: &Context,
        mode: ThemeMode,
        effective_font_scale: f32,
        primary_family: &FontFamily,
        aa_mode: AntiAliasingMode,
    ) {
        apply_anti_aliasing(ctx, aa_mode);
        let scale_milli = (effective_font_scale * 1000.0).round() as i32;
        let key = (mode, scale_milli, primary_family.clone(), aa_mode);
        if self.applied_key.as_ref() == Some(&key) {
            return;
        }

        self.inner
            .sync(ctx, mode, effective_font_scale, primary_family);

        let mut dark_style = (*ctx.style_of(Theme::Dark)).clone();
        enforce_sharp_style(&mut dark_style, PaletteTokens::DARK);
        ctx.set_style_of(Theme::Dark, dark_style);

        let mut light_style = (*ctx.style_of(Theme::Light)).clone();
        enforce_sharp_style(&mut light_style, PaletteTokens::LIGHT);
        ctx.set_style_of(Theme::Light, light_style);

        self.applied_key = Some(key);
    }
}

pub fn sharp_palette(ctx: &Context) -> PaletteTokens {
    comp_egui_kit::active_palette(ctx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sharp_theme_enforces_zero_corner_radius() {
        let ctx = Context::default();
        let mut controller = SharpThemeController::new();
        controller.sync(
            &ctx,
            ThemeMode::Dark,
            1.0,
            &FontFamily::Proportional,
            AntiAliasingMode::Smooth,
        );
        let dark = ctx.style_of(Theme::Dark);
        assert_eq!(dark.visuals.window_corner_radius, CornerRadius::ZERO);
        assert_eq!(dark.visuals.menu_corner_radius, CornerRadius::ZERO);
        assert_eq!(
            dark.visuals.widgets.inactive.corner_radius,
            CornerRadius::ZERO
        );
        assert_eq!(
            dark.visuals.widgets.hovered.corner_radius,
            CornerRadius::ZERO
        );
        assert_eq!(
            dark.visuals.widgets.active.corner_radius,
            CornerRadius::ZERO
        );
    }
}
