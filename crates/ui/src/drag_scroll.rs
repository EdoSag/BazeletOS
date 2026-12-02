//! Lets a finger scroll a list by dragging on its items.
//!
//! The toolkit's scrollable only follows a finger that lands on empty
//! space: a finger that lands on a button is taken by the button, so a
//! list made of buttons cannot be dragged at all. [`DragScroll`] sits
//! around a vertical scrollable and decides what a finger means:
//!
//! - The press goes to the list as usual, so the item shows it is pressed.
//! - While the finger stays within [`TOUCH_SLOP`] of where it landed,
//!   nothing else happens, and a lift there is a tap on the item.
//! - Once the finger has moved further up or down, the gesture is a
//!   scroll: the item is told the finger was lost, so it will not fire,
//!   and from then on the list follows the finger until it lifts.
//!
//! The pointer is left alone: a mouse still uses the wheel and scrollbar.
//! A finger that lands on the scrollbar is left to the scrollbar too.

use iced_core::{
    Clipboard, Event, Layout, Length, Point, Rectangle, Shell, Size, Vector, Widget, layout, mouse,
    overlay, renderer, touch,
    widget::{
        Id, Operation, Tree,
        operation::scrollable::{AbsoluteOffset, Scrollable},
        tree,
    },
};

use crate::{Renderer, Theme, runtime::Element};

/// How far, in logical pixels, a finger may wander up or down and still
/// be a tap. A fingertip rolls a little as it presses, so a tap is rarely
/// perfectly still; much more than this and it is meant as a drag.
pub const TOUCH_SLOP: f32 = 10.0;

/// The width of the scrollable's scrollbar, which [`DragScroll`] leaves to
/// the scrollable. The scrollbar is set to this width where it is built.
pub(crate) const SCROLLBAR_WIDTH: f32 = 10.0;

/// What the finger on the list is doing.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
enum Gesture {
    /// No finger is on the list.
    #[default]
    Idle,
    /// A finger is down and has not moved far: it may still be a tap.
    Pressed { finger: touch::Finger, start: Point },
    /// The finger is scrolling the list. `last` is where it was last seen.
    Scrolling { finger: touch::Finger, last: Point },
    /// The finger landed on the scrollbar, which handles it itself.
    OnScrollbar { finger: touch::Finger },
}

/// Wraps a vertical scrollable so a finger can scroll it by dragging on
/// its items. Build it with [`crate::widget::scroll_list`].
pub(crate) struct DragScroll<'a, M> {
    list: Element<'a, M>,
}

impl<'a, M> DragScroll<'a, M> {
    pub(crate) fn new(list: impl Into<Element<'a, M>>) -> Self {
        Self { list: list.into() }
    }
}

/// Scrolls the first scrollable it meets, and nothing inside it.
struct ScrollFirst {
    by: f32,
    done: bool,
}

impl Operation for ScrollFirst {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation)) {
        if !self.done {
            operate(self);
        }
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content_bounds: Rectangle,
        _translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        if !self.done {
            state.scroll_by(
                AbsoluteOffset { x: 0.0, y: self.by },
                bounds,
                content_bounds,
            );
            self.done = true;
        }
    }
}

/// Whether `position` is on the scrollbar, which runs down the right edge.
fn on_scrollbar(bounds: Rectangle, position: Point) -> bool {
    position.x >= bounds.x + bounds.width - SCROLLBAR_WIDTH
}

impl<M> Widget<M, Theme, Renderer> for DragScroll<'_, M> {
    fn size(&self) -> Size<Length> {
        self.list.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.list.as_widget().size_hint()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.list
            .as_widget_mut()
            .layout(&mut tree.children[0], renderer, limits)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        // While the list is being scrolled, the item under the finger is
        // not being touched, so it is not drawn as hovered.
        let cursor = match tree.state.downcast_ref::<Gesture>() {
            Gesture::Scrolling { .. } => mouse::Cursor::Unavailable,
            _ => cursor,
        };
        self.list.as_widget().draw(
            &tree.children[0],
            renderer,
            theme,
            style,
            layout,
            cursor,
            viewport,
        );
    }

    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<Gesture>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(Gesture::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.list)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.list));
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        self.list
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, M>,
        viewport: &Rectangle,
    ) {
        let gesture = *tree.state.downcast_ref::<Gesture>();
        let mut forward = true;
        let mut next = gesture;

        if let Event::Touch(finger_event) = event {
            match (gesture, *finger_event) {
                (Gesture::Idle, touch::Event::FingerPressed { id, position })
                    if layout.bounds().contains(position) =>
                {
                    next = if on_scrollbar(layout.bounds(), position) {
                        Gesture::OnScrollbar { finger: id }
                    } else {
                        Gesture::Pressed {
                            finger: id,
                            start: position,
                        }
                    };
                }
                (
                    Gesture::Pressed { finger, start },
                    touch::Event::FingerMoved { id, position },
                ) if id == finger => {
                    // Small moves are not passed on: the scrollable would
                    // start following the finger itself if the press
                    // landed between items.
                    forward = false;
                    if (position.y - start.y).abs() > TOUCH_SLOP {
                        // It is a scroll. The item under the finger must
                        // not fire when the finger lifts.
                        let lost = Event::Touch(touch::Event::FingerLost { id, position });
                        self.list.as_widget_mut().update(
                            &mut tree.children[0],
                            &lost,
                            layout,
                            cursor,
                            renderer,
                            clipboard,
                            shell,
                            viewport,
                        );
                        self.scroll(tree, layout, renderer, start.y - position.y);
                        next = Gesture::Scrolling {
                            finger,
                            last: position,
                        };
                    }
                }
                (
                    Gesture::Scrolling { finger, last },
                    touch::Event::FingerMoved { id, position },
                ) if id == finger => {
                    forward = false;
                    self.scroll(tree, layout, renderer, last.y - position.y);
                    next = Gesture::Scrolling {
                        finger,
                        last: position,
                    };
                }
                (
                    Gesture::Scrolling { finger, .. },
                    touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. },
                ) if id == finger => {
                    // The list already heard the finger was lost.
                    forward = false;
                    next = Gesture::Idle;
                }
                (
                    Gesture::Pressed { finger, .. } | Gesture::OnScrollbar { finger },
                    touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. },
                ) if id == finger => {
                    next = Gesture::Idle;
                }
                _ => {}
            }
        }

        *tree.state.downcast_mut::<Gesture>() = next;
        if forward {
            self.list.as_widget_mut().update(
                &mut tree.children[0],
                event,
                layout,
                cursor,
                renderer,
                clipboard,
                shell,
                viewport,
            );
        } else {
            shell.capture_event();
            shell.request_redraw();
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        self.list.as_widget().mouse_interaction(
            &tree.children[0],
            layout,
            cursor,
            viewport,
            renderer,
        )
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, M, Theme, Renderer>> {
        self.list.as_widget_mut().overlay(
            &mut tree.children[0],
            layout,
            renderer,
            viewport,
            translation,
        )
    }
}

impl<M> DragScroll<'_, M> {
    /// Moves the list's content up by `by` pixels (down if negative).
    fn scroll(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &Renderer, by: f32) {
        let mut operation = ScrollFirst { by, done: false };
        self.list
            .as_widget_mut()
            .operate(&mut tree.children[0], layout, renderer, &mut operation);
    }
}

impl<'a, M: 'a> From<DragScroll<'a, M>> for Element<'a, M> {
    fn from(scroll: DragScroll<'a, M>) -> Self {
        Element::new(scroll)
    }
}

#[cfg(test)]
mod tests {
    use iced_core::{Event, Length, Point, mouse, touch};
    use iced_widget::{Column, button, text};

    use crate::{
        runtime::{Element, Input, drag, feed, renderer, tap},
        widget::scroll_list,
    };

    use super::TOUCH_SLOP;

    const SIZE: (u32, u32) = (200, 200);
    /// The height of each row of the test list.
    const ROW: f32 = 50.0;

    /// Twenty buttons, one under the other, each the full width and
    /// [`ROW`] tall, so only four fit on the screen.
    fn list<'a>() -> Element<'a, usize> {
        scroll_list(Column::with_children((0..20).map(|index| {
            button(text(index))
                .width(Length::Fill)
                .height(ROW)
                .on_press(index)
                .into()
        })))
    }

    fn run(input: &[Input]) -> Vec<usize> {
        feed(&mut renderer(), list(), SIZE, input)
    }

    fn at(x: f32, y: f32) -> Point {
        Point::new(x, y)
    }

    #[test]
    fn a_tap_on_an_item_still_activates_it() {
        assert_eq!(run(&tap(at(100.0, 75.0))), vec![1]);
    }

    #[test]
    fn dragging_on_an_item_scrolls_the_list_without_activating_it() {
        // Drag up by two rows, starting on row 2, then tap the top row.
        let mut input = drag(at(100.0, 125.0), at(100.0, 125.0 - 2.0 * ROW), 5);
        input.extend(tap(at(100.0, 25.0)));
        assert_eq!(run(&input), vec![2]);
    }

    #[test]
    fn the_list_follows_the_finger_back_down() {
        // Up by three rows, then down by one, in one drag.
        let finger = touch::Finger(0);
        let mut input = drag(at(100.0, 175.0), at(100.0, 175.0 - 3.0 * ROW), 6);
        input.pop();
        let back = at(100.0, 175.0 - 2.0 * ROW);
        input.push((
            Event::Touch(touch::Event::FingerMoved {
                id: finger,
                position: back,
            }),
            mouse::Cursor::Available(back),
        ));
        input.push((
            Event::Touch(touch::Event::FingerLifted {
                id: finger,
                position: back,
            }),
            mouse::Cursor::Available(back),
        ));
        input.extend(tap(at(100.0, 25.0)));
        assert_eq!(run(&input), vec![2]);
    }

    #[test]
    fn a_small_wobble_is_still_a_tap() {
        let input = drag(at(100.0, 75.0), at(103.0, 75.0 + TOUCH_SLOP - 1.0), 3);
        assert_eq!(run(&input), vec![1]);
    }

    #[test]
    fn a_drag_past_the_slop_is_not_a_tap_even_if_it_comes_back() {
        let mut input = drag(at(100.0, 75.0), at(100.0, 75.0 - TOUCH_SLOP - 5.0), 3);
        let end = input.pop().expect("a drag ends with a lift");
        let (Event::Touch(touch::Event::FingerLifted { id, .. }), _) = end else {
            panic!("a drag ends with a lift");
        };
        let start = at(100.0, 75.0);
        input.push((
            Event::Touch(touch::Event::FingerMoved {
                id,
                position: start,
            }),
            mouse::Cursor::Available(start),
        ));
        input.push((
            Event::Touch(touch::Event::FingerLifted {
                id,
                position: start,
            }),
            mouse::Cursor::Available(start),
        ));
        assert!(run(&input).is_empty());
    }

    #[test]
    fn dragging_down_at_the_top_stays_at_the_top() {
        let mut input = drag(at(100.0, 25.0), at(100.0, 175.0), 5);
        input.extend(tap(at(100.0, 25.0)));
        assert_eq!(run(&input), vec![0]);
    }

    #[test]
    fn the_list_stops_at_its_end() {
        // Far more than the list's length: the last row ends at the bottom.
        let mut input = Vec::new();
        for _ in 0..10 {
            input.extend(drag(at(100.0, 190.0), at(100.0, 10.0), 4));
        }
        input.extend(tap(at(100.0, 175.0)));
        assert_eq!(run(&input), vec![19]);
    }

    #[test]
    fn a_mouse_click_still_activates_an_item() {
        let cursor = mouse::Cursor::Available(at(100.0, 75.0));
        let input = [
            (
                Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)),
                cursor,
            ),
            (
                Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)),
                cursor,
            ),
        ];
        assert_eq!(run(&input), vec![1]);
    }
}
