//! Iced's button handles pointing devices. Add it to the same focus traversal as text inputs.
use super::Msg;
use iced::{
    Border, Color, Element, Event, Length, Rectangle, Renderer, Size, Theme,
    advanced::{
        Clipboard, Layout, Renderer as _, Shell, Widget, layout, renderer,
        widget::{Operation, Tree, operation::Focusable, tree},
    },
    keyboard, mouse,
    widget::Button,
};

#[derive(Default)]
struct Focus(bool);
impl Focusable for Focus {
    fn focus(&mut self) {
        self.0 = true;
    }
    fn unfocus(&mut self) {
        self.0 = false;
    }
    fn is_focused(&self) -> bool {
        self.0
    }
}
struct KeyboardButton<'a> {
    inner: Element<'a, Msg>,
    action: Msg,
}
pub fn action<'a>(button: Button<'a, Msg>, action: Option<Msg>) -> Element<'a, Msg> {
    if let Some(action) = action {
        Element::new(KeyboardButton {
            inner: button.on_press(action.clone()).into(),
            action,
        })
    } else {
        button.into()
    }
}
impl Widget<Msg, Theme, Renderer> for KeyboardButton<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Focus>()
    }
    fn state(&self) -> tree::State {
        tree::State::new(Focus::default())
    }
    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }
    fn diff(&self, t: &mut Tree) {
        t.diff_children(std::slice::from_ref(&self.inner));
    }
    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }
    fn layout(&mut self, t: &mut Tree, r: &Renderer, limits: &layout::Limits) -> layout::Node {
        self.inner
            .as_widget_mut()
            .layout(&mut t.children[0], r, limits)
    }
    fn operate(&mut self, t: &mut Tree, l: Layout<'_>, _: &Renderer, op: &mut dyn Operation) {
        op.focusable(None, l.bounds(), t.state.downcast_mut::<Focus>());
    }
    fn update(
        &mut self,
        t: &mut Tree,
        event: &Event,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        r: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Msg>,
        viewport: &Rectangle,
    ) {
        let focus = t.state.downcast_mut::<Focus>();
        if let Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) = event {
            focus.0 = cursor.is_over(l.bounds());
        }
        if focus.0
            && let Event::Keyboard(keyboard::Event::KeyPressed {
                key: keyboard::Key::Named(keyboard::key::Named::Enter | keyboard::key::Named::Space),
                repeat: false,
                ..
            }) = event
        {
            shell.publish(self.action.clone());
            shell.capture_event();
            return;
        }
        self.inner.as_widget_mut().update(
            &mut t.children[0],
            event,
            l,
            cursor,
            r,
            clipboard,
            shell,
            viewport,
        );
    }
    fn draw(
        &self,
        t: &Tree,
        r: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.inner
            .as_widget()
            .draw(&t.children[0], r, theme, style, l, cursor, viewport);
        if t.state.downcast_ref::<Focus>().0 {
            r.fill_quad(
                renderer::Quad {
                    bounds: l.bounds(),
                    border: Border::default()
                        .color(iced::color!(0xa878ec))
                        .width(3)
                        .rounded(6),
                    ..Default::default()
                },
                Color::TRANSPARENT,
            );
        }
    }
    fn mouse_interaction(
        &self,
        t: &Tree,
        l: Layout<'_>,
        cursor: mouse::Cursor,
        v: &Rectangle,
        r: &Renderer,
    ) -> mouse::Interaction {
        self.inner
            .as_widget()
            .mouse_interaction(&t.children[0], l, cursor, v, r)
    }
}
