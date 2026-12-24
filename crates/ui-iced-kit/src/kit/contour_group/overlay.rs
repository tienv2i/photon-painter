//! Root overlay hosting the anchored Contour popover card (`L5`).
//!
//! Captures all pointer/touch events over the card so base dialog controls (and lower layers)
//! never receive them, and dismisses on Escape or a press outside the card.

use iced::advanced::layout::{self, Limits, Node};
use iced::advanced::widget::Operation;
use iced::advanced::widget::Tree;
use iced::advanced::{Clipboard, Layout, Shell, overlay};
use iced::keyboard;
use iced::{Element, Event, Point, Rectangle, Size, Theme, mouse};
use photon_painter_ui_kit::compute_toolbar_popover_origin;

use crate::KitEvent;

const POPOVER_VIEWPORT_MARGIN: f32 = 24.0;

pub(super) struct ContourPopoverOverlay<'a, 'b> {
    pub(super) content: Element<'a, KitEvent>,
    pub(super) tree: &'b mut Tree,
    pub(super) open: &'b mut bool,
    pub(super) anchor: Rectangle,
}

impl<'a, 'b> ContourPopoverOverlay<'a, 'b> {
    fn card_layout(layout: Layout<'_>) -> Option<Layout<'_>> {
        layout.children().next()
    }

    fn dismiss(&mut self, shell: &mut Shell<'_, KitEvent>) {
        *self.open = false;
        shell.capture_event();
        shell.request_redraw();
    }
}

impl overlay::Overlay<KitEvent, Theme, iced::Renderer> for ContourPopoverOverlay<'_, '_> {
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> Node {
        let max_w = (bounds.width - POPOVER_VIEWPORT_MARGIN).max(160.0);
        let max_h = (bounds.height - POPOVER_VIEWPORT_MARGIN).max(100.0);
        let limits = Limits::new(Size::ZERO, Size::new(max_w, max_h));
        let node = self.content.as_widget_mut().layout(self.tree, renderer, &limits);
        let size = node.size();
        let [x, y] = compute_toolbar_popover_origin(
            [self.anchor.x, self.anchor.y],
            self.anchor.height,
            [size.width, size.height],
            [bounds.width, bounds.height],
        );
        let card = node.move_to(Point::new(x, y));
        layout::Node::with_children(bounds, vec![card])
    }

    fn update(
        &mut self,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, KitEvent>,
    ) {
        let Some(card_layout) = Self::card_layout(layout) else {
            return;
        };
        let card_bounds = card_layout.bounds();
        let escape = matches!(
            event,
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Escape),
                ..
            })
        );
        let press = matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Touch(iced::touch::Event::FingerPressed { .. })
        );
        if escape || (press && !cursor.is_over(card_bounds)) {
            self.dismiss(shell);
            return;
        }
        self.content.as_widget_mut().update(
            self.tree,
            event,
            card_layout,
            cursor,
            renderer,
            clipboard,
            shell,
            &card_bounds,
        );
        if !shell.is_event_captured()
            && ((cursor.is_over(card_bounds) && matches!(event, Event::Mouse(_) | Event::Touch(_)))
                || matches!(event, Event::Keyboard(_)))
        {
            // Keep pointer input over the card and keyboard shortcuts (Enter confirms the parent
            // dialog, tool hotkeys, etc.) from leaking to the dialog/canvas while the popover is open.
            shell.capture_event();
        }
    }

    fn mouse_interaction(
        &self,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if let Some(card_layout) = Self::card_layout(layout)
            && cursor.is_over(card_layout.bounds())
        {
            let interaction = self.content.as_widget().mouse_interaction(
                self.tree,
                card_layout,
                cursor,
                &card_layout.bounds(),
                renderer,
            );
            return if interaction == mouse::Interaction::None { mouse::Interaction::Idle } else { interaction };
        }
        mouse::Interaction::None
    }

    fn draw(
        &self,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &iced::advanced::renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
    ) {
        if let Some(card_layout) = Self::card_layout(layout) {
            self.content.as_widget().draw(
                self.tree,
                renderer,
                theme,
                style,
                card_layout,
                cursor,
                &card_layout.bounds(),
            );
        }
    }

    fn operate(&mut self, layout: Layout<'_>, renderer: &iced::Renderer, operation: &mut dyn Operation) {
        if let Some(card_layout) = Self::card_layout(layout) {
            self.content.as_widget_mut().operate(self.tree, card_layout, renderer, operation);
        }
    }

    fn index(&self) -> f32 {
        2.0
    }
}
