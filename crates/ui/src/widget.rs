//! Widgets that follow the reading direction.
//!
//! Screens are written once, in logical order (start to end), and these
//! helpers place things on the correct physical side. Use them instead of
//! the toolkit's own left and right.
//!
//! Text alignment is done by placing a text that is only as wide as its
//! content inside a container. The toolkit's own text alignment clips or
//! hides right-to-left text, as found in the first rendering test.

use iced_core::{Alignment, Length, Padding, alignment::Horizontal, widget::text::Wrapping};
use iced_widget::{
    Button, Container, Row, Space, Text, button, column, container,
    scrollable::{self, Scrollbar},
    text,
};

pub use crate::drag_scroll::TOUCH_SLOP;
use crate::{
    Direction, Edge, Insets, MIN_TOUCH_TARGET, Side,
    drag_scroll::{DragScroll, SCROLLBAR_WIDTH},
    row_order,
    runtime::Element,
    text_field::TextInput,
};

/// A row whose children are given in reading order.
pub fn row<'a, M: 'a>(
    direction: Direction,
    children: Vec<Element<'a, M>>,
) -> Row<'a, M, crate::Theme, crate::Renderer> {
    Row::with_children(row_order(direction, children)).align_y(Alignment::Center)
}

/// Padding given as start and end instead of left and right.
pub fn padding(direction: Direction, insets: Insets) -> Padding {
    let physical = insets.resolve(direction);
    Padding {
        top: physical.top,
        right: physical.right,
        bottom: physical.bottom,
        left: physical.left,
    }
}

/// The toolkit's horizontal alignment for a logical edge.
pub fn horizontal(direction: Direction, edge: Edge) -> Horizontal {
    match edge.side(direction) {
        Side::Left => Horizontal::Left,
        Side::Right => Horizontal::Right,
    }
}

/// A piece of text that wraps, even inside a long word.
pub fn label<'a>(content: impl text::IntoFragment<'a>) -> Text<'a, crate::Theme, crate::Renderer> {
    text(content).wrapping(Wrapping::WordOrGlyph)
}

/// A one-line field to type in. What is typed starts at the start edge:
/// the left in English, the right in Hebrew. Use this, not the toolkit's
/// `text_input`, whose cursor is in the wrong place in Hebrew.
pub fn text_field<'a, M: Clone + 'a>(
    direction: Direction,
    hint: &str,
    value: &str,
) -> TextInput<'a, M, crate::Theme, crate::Renderer> {
    TextInput::new(hint, value).align_x(horizontal(direction, Edge::Start))
}

/// Fills the width and puts the content at the start or the end.
pub fn align<'a, M: 'a>(
    direction: Direction,
    edge: Edge,
    content: impl Into<Element<'a, M>>,
) -> Container<'a, M, crate::Theme, crate::Renderer> {
    container(content)
        .width(Length::Fill)
        .align_x(horizontal(direction, edge))
}

/// Fills the width and centres the content.
pub fn centered<'a, M: 'a>(
    content: impl Into<Element<'a, M>>,
) -> Container<'a, M, crate::Theme, crate::Renderer> {
    container(content).center_x(Length::Fill)
}

/// Space on each side of a small button's text.
const SMALL_BUTTON_PADDING: f32 = 14.0;

/// A button with a short text, such as Lock or a language name. However
/// short the text, the button is at least [`MIN_TOUCH_TARGET`] tall and
/// wide, so a finger can hit it.
pub fn small_button<'a, M: Clone + 'a>(
    content: impl text::IntoFragment<'a>,
    size: f32,
    message: M,
) -> Button<'a, M, crate::Theme, crate::Renderer> {
    // The empty space keeps the button wide enough when the text is short.
    let min_width = Space::new().width(MIN_TOUCH_TARGET - 2.0 * SMALL_BUTTON_PADDING);
    let content = column![label(content).size(size), min_width].align_x(Alignment::Center);
    button(container(content).center_y(Length::Fill))
        .height(MIN_TOUCH_TARGET)
        .padding([0.0, SMALL_BUTTON_PADDING])
        .on_press(message)
}

/// A list that scrolls up and down and fills the height it is given. A
/// finger scrolls it by dragging anywhere, on its items too, while a tap
/// on an item still activates it. Use this for any list that can grow
/// longer than the screen.
pub fn scroll_list<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> Element<'a, M> {
    let list = iced_widget::scrollable(content)
        .direction(scrollable::Direction::Vertical(
            Scrollbar::new()
                .width(SCROLLBAR_WIDTH)
                .scroller_width(SCROLLBAR_WIDTH),
        ))
        .height(Length::Fill);
    DragScroll::new(list).into()
}
