//! A dropdown whose entries can be anything (a pick_list's are text
//! alone): a head, and while it's open a list under it, drawn over
//! whatever is below.

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::{self, Tree, Widget};
use iced::advanced::{overlay, renderer, Clipboard, Shell};
use iced::{mouse, touch, Element, Event, Length, Point, Rectangle, Size, Vector};

/// Between the head and its list.
const GAP: f32 = 4.0;

/// `head` with `list` under it while there is one. A press anywhere else
/// sends `dismiss` (and does nothing more: it only closes the list).
pub fn dropdown<'a, M: Clone + 'a>(head: impl Into<Element<'a, M>>, list: Option<Element<'a, M>>, dismiss: M) -> Element<'a, M> {
    Element::new(Dropdown { head: head.into(), list, dismiss })
}

struct Dropdown<'a, M> {
    head: Element<'a, M>,
    list: Option<Element<'a, M>>,
    dismiss: M,
}

impl<M: Clone> Widget<M, iced::Theme, iced::Renderer> for Dropdown<'_, M> {
    fn children(&self) -> Vec<Tree> {
        std::iter::once(&self.head).chain(&self.list).map(Tree::new).collect()
    }

    fn diff(&self, tree: &mut Tree) {
        let children: Vec<&Element<'_, M>> = std::iter::once(&self.head).chain(&self.list).collect();
        tree.diff_children(&children);
    }

    fn size(&self) -> Size<Length> {
        self.head.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.head.as_widget().size_hint()
    }

    // The head alone takes room: the list is laid out when it's drawn,
    // over the rest.
    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        self.head.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn update(&mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &iced::Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, M>, viewport: &Rectangle) {
        self.head.as_widget_mut().update(&mut tree.children[0], event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn draw(&self, tree: &Tree, renderer: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle) {
        self.head.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &iced::Renderer) -> mouse::Interaction {
        self.head.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &iced::Renderer, operation: &mut dyn widget::Operation) {
        self.head.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn overlay<'a>(&'a mut self, tree: &'a mut Tree, layout: Layout<'a>, renderer: &iced::Renderer, viewport: &Rectangle, offset: Vector) -> Option<overlay::Element<'a, M, iced::Theme, iced::Renderer>> {
        let (head, rest) = tree.children.split_at_mut(1);
        match (&mut self.list, rest.first_mut()) {
            (Some(list), Some(state)) => Some(overlay::Element::new(Box::new(Open { list, state, head: layout.bounds() + offset, dismiss: self.dismiss.clone() }))),
            _ => self.head.as_widget_mut().overlay(&mut head[0], layout, renderer, viewport, offset),
        }
    }
}

/// The open list, over the window.
struct Open<'a, 'b, M> {
    list: &'a mut Element<'b, M>,
    state: &'a mut Tree,
    /// Where the head is in the window.
    head: Rectangle,
    dismiss: M,
}

impl<M: Clone> Open<'_, '_, M> {
    fn inner<'l>(layout: Layout<'l>) -> Layout<'l> {
        layout.children().next().unwrap_or(layout)
    }
}

impl<M: Clone> overlay::Overlay<M, iced::Theme, iced::Renderer> for Open<'_, '_, M> {
    // As wide as the head, under it; over it where the window ends first.
    fn layout(&mut self, renderer: &iced::Renderer, bounds: Size) -> layout::Node {
        let limits = layout::Limits::new(Size::new(self.head.width, 0.0), Size::new(self.head.width, bounds.height));
        let node = self.list.as_widget_mut().layout(self.state, renderer, &limits);
        let size = node.size();
        let (under, over) = (self.head.y + self.head.height + GAP, self.head.y - GAP - size.height);
        let y = if under + size.height <= bounds.height || over < 0.0 { under } else { over };
        layout::Node::with_children(size, vec![node]).move_to(Point::new(self.head.x, y))
    }

    fn update(&mut self, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &iced::Renderer, clipboard: &mut dyn Clipboard, shell: &mut Shell<'_, M>) {
        let bounds = layout.bounds();
        self.list.as_widget_mut().update(self.state, event, Self::inner(layout), cursor, renderer, clipboard, shell, &bounds);
        let pressed = matches!(event, Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Touch(touch::Event::FingerPressed { .. }));
        if pressed && !cursor.is_over(bounds) {
            // Closed, and the press goes no further (not to the head,
            // which would open it again).
            shell.publish(self.dismiss.clone());
            shell.capture_event();
        }
    }

    fn draw(&self, renderer: &mut iced::Renderer, theme: &iced::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor) {
        self.list.as_widget().draw(self.state, renderer, theme, style, Self::inner(layout), cursor, &layout.bounds());
    }

    // Something everywhere over the list: what is under it is then out
    // of the pointer's reach (it isn't pointed at or pressed through it).
    fn mouse_interaction(&self, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &iced::Renderer) -> mouse::Interaction {
        if !cursor.is_over(layout.bounds()) {
            return mouse::Interaction::None;
        }
        match self.list.as_widget().mouse_interaction(self.state, Self::inner(layout), cursor, &layout.bounds(), renderer) {
            mouse::Interaction::None => mouse::Interaction::Idle,
            other => other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::widget::{button, column, text};

    #[derive(Debug, Clone, PartialEq)]
    enum Msg {
        Head,
        Pick(u8),
        Under,
        Dismiss,
    }

    /// A head 200 x 30 with two entries of 30 under it while `open`, and
    /// a button right under the head (so under the open list).
    fn view<'a>(open: bool) -> Element<'a, Msg> {
        let entry = |i| button(text("entry")).width(Length::Fill).height(30).on_press(Msg::Pick(i));
        let list = open.then(|| column![entry(0), entry(1)].into());
        let head = button(text("head")).width(200).height(30).on_press(Msg::Head);
        column![dropdown(head, list, Msg::Dismiss), button(text("under")).width(200).height(120).on_press(Msg::Under)].into()
    }

    fn click(open: bool, x: f32, y: f32) -> Vec<Msg> {
        use iced::mouse::{Button, Event as M};
        let events = [iced::Event::Mouse(M::CursorMoved { position: Point::new(x, y) }), iced::Event::Mouse(M::ButtonPressed(Button::Left)), iced::Event::Mouse(M::ButtonReleased(Button::Left))];
        crate::export::overlay::Painter::new().unwrap().interact(view(open), Size::new(300.0, 300.0), &events)
    }

    #[test]
    fn the_list_opens_over_what_is_under_the_head() {
        // Closed: the head and what is under it answer as ever.
        assert_eq!(click(false, 50.0, 15.0), [Msg::Head]);
        assert_eq!(click(false, 50.0, 50.0), [Msg::Under]);
        // Open: the entries are under the head (a gap of 4), over the
        // button there, which isn't pressed through them.
        assert_eq!(click(true, 50.0, 50.0), [Msg::Pick(0)]);
        assert_eq!(click(true, 50.0, 80.0), [Msg::Pick(1)]);
        assert_eq!(click(true, 50.0, 110.0), [Msg::Dismiss]);
        // A press anywhere else closes it and does nothing more: not on
        // the head either, which would open it again.
        assert_eq!(click(true, 250.0, 250.0), [Msg::Dismiss]);
        assert_eq!(click(true, 50.0, 15.0), [Msg::Dismiss]);
    }
}
