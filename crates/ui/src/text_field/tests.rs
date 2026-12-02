//! The text field driven the way the runtime drives it, with the real
//! font: taps, keys, and where the cursor is said to be.

use iced_core::{
    Event, Length, Point, Rectangle, Size,
    input_method::InputMethod,
    keyboard::{Modifiers, key::Named},
    mouse,
};
use iced_runtime::{UserInterface, user_interface::Cache};
use smithay_client_toolkit::seat::keyboard::Keysym;

use crate::{
    Direction,
    keys::{self, Press},
    runtime::{self, Element, Input, feed, renderer, tap},
    widget::text_field,
};

const SIZE: (u32, u32) = (200, 40);
/// The space the field leaves around its text.
const PADDING: f32 = 5.0;

fn field(direction: Direction, value: &str) -> Element<'_, String> {
    text_field(direction, "", value)
        .on_input(|typed| typed)
        .width(Length::Fill)
        .into()
}

fn key(event: iced_core::keyboard::Event) -> Input {
    (Event::Keyboard(event), mouse::Cursor::Unavailable)
}

fn letter(letter: &str) -> Input {
    // The key itself does not matter to a field, only its text.
    key(keys::key_event(
        Press::Down,
        30,
        Keysym::a,
        Some(letter),
        Modifiers::empty(),
    ))
}

fn arrow(arrow: Named, modifiers: Modifiers) -> Vec<Input> {
    let (code, keysym) = match arrow {
        Named::ArrowLeft => (105, Keysym::Left),
        _ => (106, Keysym::Right),
    };
    vec![
        key(iced_core::keyboard::Event::ModifiersChanged(modifiers)),
        key(keys::key_event(Press::Down, code, keysym, None, modifiers)),
        key(iced_core::keyboard::Event::ModifiersChanged(
            Modifiers::empty(),
        )),
    ]
}

/// What the field holds after `input`, starting from `value`.
fn after(direction: Direction, value: &str, input: &[Input]) -> String {
    feed(&mut renderer(), field(direction, value), SIZE, input)
        .pop()
        .expect("the field changed")
}

/// Taps the middle of an empty field and types `letters`.
fn typing(letters: &[&str]) -> Vec<Input> {
    let mut input = tap(Point::new(100.0, 20.0));
    input.extend(letters.iter().map(|text| letter(text)));
    input
}

/// Where the field says its cursor is after `input`.
fn cursor_after(direction: Direction, value: &str, input: &[Input]) -> Rectangle {
    let mut renderer = renderer();
    let mut interface = UserInterface::build(
        field(direction, value),
        Size::new(SIZE.0 as f32, SIZE.1 as f32),
        Cache::default(),
        &mut renderer,
    );
    let mut messages = Vec::new();
    runtime::apply(
        &mut interface,
        &mut renderer,
        &mut runtime::Clipboard::default(),
        input,
        &mut messages,
    );
    let request = runtime::draw(
        &mut interface,
        &mut renderer,
        &runtime::theme(),
        mouse::Cursor::Unavailable,
    );
    match request {
        InputMethod::Enabled { cursor, .. } => cursor,
        InputMethod::Disabled => panic!("the field has focus"),
    }
}

#[test]
fn the_left_arrow_goes_back_in_english() {
    let mut input = typing(&["a", "b"]);
    input.extend(arrow(Named::ArrowLeft, Modifiers::empty()));
    input.push(letter("c"));
    assert_eq!(after(Direction::Ltr, "", &input), "acb");
}

#[test]
fn the_right_arrow_goes_back_in_hebrew() {
    // Hebrew is read from the right, so the letter before the cursor is
    // on its right.
    let mut input = typing(&["א", "ב"]);
    input.extend(arrow(Named::ArrowRight, Modifiers::empty()));
    input.push(letter("ג"));
    assert_eq!(after(Direction::Rtl, "", &input), "אגב");
}

#[test]
fn the_left_arrow_at_the_end_of_hebrew_stays_at_the_end() {
    let mut input = typing(&["א", "ב"]);
    input.extend(arrow(Named::ArrowLeft, Modifiers::empty()));
    input.push(letter("ג"));
    assert_eq!(after(Direction::Rtl, "", &input), "אבג");
}

#[test]
fn hebrew_typed_in_an_english_screen_still_follows_the_arrows() {
    // The direction comes from the text, not from the screen's language.
    let mut input = typing(&["א", "ב"]);
    input.extend(arrow(Named::ArrowRight, Modifiers::empty()));
    input.push(letter("ג"));
    assert_eq!(after(Direction::Ltr, "", &input), "אגב");
}

#[test]
fn shift_and_the_right_arrow_select_the_last_hebrew_letter() {
    let mut input = typing(&["א", "ב"]);
    input.extend(arrow(Named::ArrowRight, Modifiers::SHIFT));
    // Typing replaces what is selected.
    input.push(letter("ג"));
    assert_eq!(after(Direction::Rtl, "", &input), "אג");
}

#[test]
fn a_tap_left_of_hebrew_puts_the_cursor_at_its_end() {
    let mut input = tap(Point::new(8.0, 20.0));
    input.push(letter("ד"));
    assert_eq!(after(Direction::Rtl, "אבג", &input), "אבגד");
    // The same when the text sits at the left of an English screen.
    let mut input = tap(Point::new(150.0, 20.0));
    input.push(letter("ד"));
    assert_eq!(after(Direction::Ltr, "אבג", &input), "דאבג");
}

#[test]
fn a_tap_at_the_right_of_hebrew_puts_the_cursor_at_its_start() {
    let mut input = tap(Point::new(194.0, 20.0));
    input.push(letter("ד"));
    assert_eq!(after(Direction::Rtl, "אבג", &input), "דאבג");
}

#[test]
fn a_tap_between_hebrew_letters_puts_the_cursor_there() {
    // The text is at the right of the field. Measured from that edge, the
    // first letter ends about 12 pixels in.
    let right = SIZE.0 as f32 - PADDING;
    let mut input = tap(Point::new(right - 12.0, 20.0));
    input.push(letter("ד"));
    assert_eq!(after(Direction::Rtl, "אבג", &input), "אדבג");
}

#[test]
fn an_empty_hebrew_field_has_its_cursor_at_the_right() {
    let cursor = cursor_after(Direction::Rtl, "", &tap(Point::new(100.0, 20.0)));
    assert_eq!(cursor.x, SIZE.0 as f32 - PADDING);
    let cursor = cursor_after(Direction::Ltr, "", &tap(Point::new(100.0, 20.0)));
    assert_eq!(cursor.x, PADDING);
}

#[test]
fn the_cursor_moves_left_as_hebrew_is_typed() {
    let right = SIZE.0 as f32 - PADDING;
    let one = cursor_after(Direction::Rtl, "", &typing(&["א"])).x;
    let two = cursor_after(Direction::Rtl, "", &typing(&["א", "ב"])).x;
    assert!(one < right, "after one letter the cursor left the edge");
    assert!(two < one, "each letter moves it further left");
}

#[test]
fn the_cursor_is_at_the_left_end_of_typed_hebrew_in_an_english_screen() {
    // The text starts at the left edge and the cursor, at its end, is on
    // its left: it does not move while Hebrew is typed.
    let one = cursor_after(Direction::Ltr, "", &typing(&["א"])).x;
    let two = cursor_after(Direction::Ltr, "", &typing(&["א", "ב"])).x;
    assert_eq!(one, PADDING);
    assert_eq!(two, PADDING);
}

#[test]
fn english_typed_after_hebrew_keeps_the_cursor_beside_it() {
    let hebrew = cursor_after(Direction::Rtl, "", &typing(&["א", "ב", " "])).x;
    let mixed = cursor_after(Direction::Rtl, "", &typing(&["א", "ב", " ", "a", "b"])).x;
    // The English word grows to the left of the space and the cursor
    // stays at its right, where the Hebrew ended.
    assert!((mixed - hebrew).abs() < 1.0, "{mixed} is not {hebrew}");
}

#[test]
fn a_long_hebrew_line_keeps_its_cursor_inside_the_field() {
    let letters = ["ש"; 60];
    let cursor = cursor_after(Direction::Rtl, "", &typing(&letters)).x;
    assert!(
        (PADDING..SIZE.0 as f32 - PADDING).contains(&cursor),
        "cursor at {cursor}"
    );
}

#[test]
fn a_tap_lands_on_a_long_line_as_it_is_shown_before_it_takes_focus() {
    // A Hebrew line much longer than the field, with its cursor left at
    // the end. Out of focus the field shows the start of the line, at the
    // right, so a tap at the right edge is a tap on the start.
    let value = "ש".repeat(60);
    let mut input = tap(Point::new(100.0, 15.0));
    input.push(key(keys::key_event(
        Press::Down,
        107,
        Keysym::End,
        None,
        Modifiers::empty(),
    )));
    // A tap under the field takes focus away.
    input.extend(tap(Point::new(20.0, 38.0)));
    input.extend(tap(Point::new(194.0, 15.0)));
    input.push(letter("ד"));
    assert_eq!(after(Direction::Rtl, &value, &input), format!("ד{value}"));
}
