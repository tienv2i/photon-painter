//! Trigger widget owning the Contour popover open state (`L5`).

use iced::advanced::layout::{self, Node};
use iced::advanced::renderer;
use iced::advanced::widget::{Operation, Tree, tree};
use iced::advanced::{Clipboard, Layout, Shell, Widget, overlay};
use iced::{Element, Event, Length, Rectangle, Size, Theme, Vector, mouse};

use super::overlay::ContourPopoverOverlay;
use super::popover::{ContourPopoverData, POPOVER_W};
use crate::KitEvent;

#[derive(Default)]
struct ContourPopoverState {
    open: bool,
    group_id: Option<String>,
    tree: Option<Tree>,
}

pub(super) struct ContourTriggerWidget<'a> {
    pub(super) group_id: String,
    pub(super) content: Element<'a, KitEvent>,
    pub(super) trigger_enabled: bool,
    pub(super) data: ContourPopoverData,
}

impl ContourTriggerWidget<'_> {
    fn is_pointer_press(event: &Event) -> bool {
        matches!(
            event,
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left))
                | Event::Touch(iced::touch::Event::FingerPressed { .. })
        )
    }
}

impl Widget<KitEvent, Theme, iced::Renderer> for ContourTriggerWidget<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<ContourPopoverState>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(ContourPopoverState::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.content.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) -> Node {
        let state = tree.state.downcast_mut::<ContourPopoverState>();
        if state.group_id.as_deref() != Some(self.group_id.as_str()) {
            state.group_id = Some(self.group_id.clone());
            state.open = false;
            state.tree = None;
        }
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &iced::Renderer, op: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, op);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &iced::Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, KitEvent>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<ContourPopoverState>();
        let press = Self::is_pointer_press(event);
        let over_trigger = press && cursor.is_over(layout.bounds());
        if state.open {
            if over_trigger {
                state.open = false;
                shell.capture_event();
                shell.request_redraw();
                return;
            }
            if !press {
                self.content.as_widget_mut().update(
                    &mut tree.children[0],
                    event,
                    layout,
                    cursor,
                    renderer,
                    clipboard,
                    shell,
                    viewport,
                );
            }
            return;
        }
        if self.trigger_enabled && over_trigger {
            state.open = true;
            shell.capture_event();
            shell.request_redraw();
            return;
        }
        self.content.as_widget_mut().update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        if self.trigger_enabled && cursor.is_over(layout.bounds()) {
            mouse::Interaction::Pointer
        } else {
            self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        _renderer: &iced::Renderer,
        _viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, KitEvent, Theme, iced::Renderer>> {
        let state = tree.state.downcast_mut::<ContourPopoverState>();
        if !state.open {
            return None;
        }
        let anchor = layout.bounds() + translation;
        let content = self.data.content(POPOVER_W);
        let ContourPopoverState { open, tree, .. } = state;
        let popover_tree = tree.get_or_insert_with(|| Tree::new(&content));
        popover_tree.diff(&content);
        Some(overlay::Element::new(Box::new(ContourPopoverOverlay { content, tree: popover_tree, open, anchor })))
    }
}
