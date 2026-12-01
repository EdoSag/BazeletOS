//! The lock screen: the time, a prompt, and a keypad.
//!
//! The screen around the keypad mirrors in Hebrew. The digit grid and the
//! dots that count typed digits do not, because digits run left to right in
//! Hebrew too (ADR 0006). Only the bottom row's Delete and OK keys swap
//! sides.

use i18n::{Direction, Text, messages, tr};
use iced_core::{Alignment, Background, Border, Color, Length, Theme};
use iced_widget::{Row, Space, button, column, container, text};
use ui::{
    Edge, Element,
    runtime::FONT_BOLD,
    widget::{align, centered, label, small_button},
};

use crate::model::{Message, Model, Notice, Phase};

/// Space around the screen's content.
const MARGIN: f32 = 20.0;
/// Height of a keypad key.
const KEY_HEIGHT: f32 = 60.0;
/// Space between keys.
const KEY_GAP: f32 = 12.0;

/// The digit rows, top to bottom, left to right in every language.
pub const DIGIT_ROWS: [[u8; 3]; 3] = [[1, 2, 3], [4, 5, 6], [7, 8, 9]];

/// A key in the bottom row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BottomKey {
    /// Removes the last digit.
    Delete,
    /// The digit 0.
    Zero,
    /// Sends the PIN.
    Confirm,
}

/// The bottom row from left to right: Delete at the start of the line and
/// OK at its end, so they swap sides in Hebrew. 0 stays in the middle.
pub fn bottom_row(direction: Direction) -> [BottomKey; 3] {
    match direction {
        Direction::Ltr => [BottomKey::Delete, BottomKey::Zero, BottomKey::Confirm],
        Direction::Rtl => [BottomKey::Confirm, BottomKey::Zero, BottomKey::Delete],
    }
}

fn quiet(theme: &Theme) -> Color {
    theme
        .extended_palette()
        .background
        .weak
        .text
        .scale_alpha(0.7)
}

/// The language switch, named in the other language.
fn language_button<'a>(model: &Model) -> Element<'a, Message> {
    small_button(
        messages::language_name(model.locale.next()),
        14.0,
        Message::SwitchLanguage,
    )
    .style(button::secondary)
    .into()
}

/// One key. Without input allowed it is drawn but does nothing.
fn key<'a>(
    model: &Model,
    content: Element<'a, Message>,
    message: Message,
    style: fn(&Theme, button::Status) -> button::Style,
) -> Element<'a, Message> {
    button(container(content).center(Length::Fill))
        .width(Length::FillPortion(1))
        .height(KEY_HEIGHT)
        .style(style)
        .on_press_maybe(model.accepts_input().then_some(message))
        .into()
}

fn digit_key<'a>(model: &Model, digit: u8) -> Element<'a, Message> {
    key(
        model,
        text(digit.to_string()).size(26).into(),
        Message::Digit(digit),
        button::secondary,
    )
}

fn bottom_key<'a>(model: &Model, which: BottomKey) -> Element<'a, Message> {
    match which {
        BottomKey::Delete => key(
            model,
            label(tr(model.locale, Text::Delete)).size(16).into(),
            Message::Delete,
            button::text,
        ),
        BottomKey::Zero => digit_key(model, 0),
        BottomKey::Confirm => key(
            model,
            label(tr(model.locale, Text::Confirm))
                .size(18)
                .font(FONT_BOLD)
                .into(),
            Message::Confirm,
            button::primary,
        ),
    }
}

/// The keypad. Rows are built left to right on purpose: see the module
/// comment.
fn keypad<'a>(model: &Model) -> Element<'a, Message> {
    let mut rows = column![].spacing(KEY_GAP);
    for digits in DIGIT_ROWS {
        let keys = digits.iter().map(|&digit| digit_key(model, digit));
        rows = rows.push(Row::with_children(keys).spacing(KEY_GAP));
    }
    let bottom = bottom_row(model.locale.direction()).map(|which| bottom_key(model, which));
    rows.push(Row::with_children(bottom).spacing(KEY_GAP))
        .into()
}

/// One dot per typed digit, left to right. The digits themselves are never
/// drawn.
fn dots<'a>(count: usize) -> Element<'a, Message> {
    let dot = || {
        container(Space::new())
            .width(14)
            .height(14)
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(theme.palette().text)),
                border: Border {
                    radius: 7.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            })
            .into()
    };
    let row = Row::with_children((0..count).map(|_| dot()))
        .spacing(12)
        .height(14)
        .align_y(Alignment::Center);
    centered(row).into()
}

fn prompt(model: &Model) -> String {
    let locale = model.locale;
    match &model.phase {
        Phase::Starting | Phase::Checking => tr(locale, Text::Checking).to_owned(),
        Phase::Enter => tr(locale, Text::EnterPin).to_owned(),
        Phase::Choose => tr(locale, Text::ChoosePin).to_owned(),
        Phase::Confirm(_) => tr(locale, Text::ConfirmPin).to_owned(),
        Phase::Wait { .. } => {
            messages::try_again_in(locale, model.seconds_left().unwrap_or_default())
        }
        Phase::Damaged => tr(locale, Text::PinDamaged).to_owned(),
    }
}

fn notice(model: &Model) -> Option<&'static str> {
    let text = match model.notice? {
        Notice::Wrong => Text::WrongPin,
        Notice::PinsDiffer => Text::PinsDiffer,
        Notice::TooShort => Text::PinTooShort,
        Notice::Failed => Text::TryAgain,
    };
    Some(tr(model.locale, text))
}

/// The whole lock screen.
pub fn lock(model: &Model) -> Element<'_, Message> {
    let direction = model.locale.direction();
    let clock = model.clock;
    let date =
        messages::date(model.locale, clock.weekday, clock.day, clock.month).unwrap_or_default();

    let notice_line: Element<'_, Message> = match notice(model) {
        Some(words) => {
            centered(
                label(words)
                    .size(15)
                    .style(|theme: &Theme| iced_widget::text::Style {
                        color: Some(theme.palette().danger),
                    }),
            )
            .into()
        }
        None => Space::new().height(20).into(),
    };

    column![
        align(direction, Edge::End, language_button(model)),
        Space::new().height(24),
        centered(label(clock.time()).size(64).font(FONT_BOLD)),
        centered(label(date).size(16)),
        Space::new().height(Length::Fill),
        centered(label(prompt(model)).size(18)),
        Space::new().height(8),
        notice_line,
        Space::new().height(12),
        dots(model.entry.len()),
        Space::new().height(20),
        keypad(model),
        Space::new().height(16),
        centered(
            label(tr(model.locale, Text::DesktopLockNote))
                .size(12)
                .style(|theme: &Theme| iced_widget::text::Style {
                    color: Some(quiet(theme)),
                })
        ),
    ]
    .padding(MARGIN)
    .into()
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use control::{Pin, Reply};
    use i18n::Locale;

    use super::*;
    use crate::model::Clock;

    const SIZE: (u32, u32) = (400, 800);

    fn model(locale: Locale) -> Model {
        let mut model = Model::new(
            locale,
            Clock {
                hour: 9,
                minute: 41,
                weekday: 1,
                day: 30,
                month: 11,
            },
            Instant::now(),
        );
        let now = model.now;
        model.reply(Reply::Ready, now);
        model.entry = Pin::parse("123").unwrap();
        model
    }

    fn render(model: &Model) -> Vec<u8> {
        let mut renderer = ui::runtime::renderer();
        ui::runtime::render(&mut renderer, &ui::runtime::theme(), lock(model), SIZE, 1)
    }

    /// The pixels of the OK key, found by the theme's primary colour, as
    /// (x, y) pairs.
    fn ok_key_pixels(pixels: &[u8]) -> Vec<(u32, u32)> {
        let primary = ui::runtime::theme().palette().primary;
        let wanted = [
            (primary.r * 255.0).round() as u8,
            (primary.g * 255.0).round() as u8,
            (primary.b * 255.0).round() as u8,
        ];
        pixels
            .chunks_exact(4)
            .enumerate()
            .filter(|(_, pixel)| pixel[..3] == wanted)
            .map(|(index, _)| (index as u32 % SIZE.0, index as u32 / SIZE.0))
            .collect()
    }

    /// The messages from one tap at (x, y).
    fn tap(model: &Model, x: f32, y: f32) -> Vec<Message> {
        let mut renderer = ui::runtime::renderer();
        ui::runtime::feed(
            &mut renderer,
            lock(model),
            SIZE,
            &ui::runtime::tap(iced_core::Point::new(x, y)),
        )
    }

    #[test]
    fn the_keypad_works_by_touch_with_digits_in_place_in_both_languages() {
        for locale in Locale::ALL {
            let model = model(locale);
            let ok = ok_key_pixels(&render(&model));
            let (top, bottom) = (
                ok.iter().map(|p| p.1).min().unwrap() as f32,
                ok.iter().map(|p| p.1).max().unwrap() as f32,
            );
            assert!(bottom - top + 1.0 >= ui::MIN_TOUCH_TARGET);
            let ok_x = ok.iter().map(|p| p.0).sum::<u32>() as f32 / ok.len() as f32;
            let ok_y = (top + bottom) / 2.0;
            assert_eq!(tap(&model, ok_x, ok_y), vec![Message::Confirm]);

            // Keys are a third of the width between the margins, and the
            // digit rows are above the bottom row, one key and gap apart.
            let column = (SIZE.0 as f32 - 2.0 * MARGIN + KEY_GAP) / 3.0;
            let x = |index: f32| MARGIN + column * index + (column - KEY_GAP) / 2.0;
            let row_y = |rows_up: f32| ok_y - rows_up * (KEY_HEIGHT + KEY_GAP);
            assert_eq!(tap(&model, x(0.0), row_y(3.0)), vec![Message::Digit(1)]);
            assert_eq!(tap(&model, x(2.0), row_y(3.0)), vec![Message::Digit(3)]);
            assert_eq!(tap(&model, x(1.0), row_y(1.0)), vec![Message::Digit(8)]);
            assert_eq!(tap(&model, x(1.0), row_y(0.0)), vec![Message::Digit(0)]);
        }
    }

    #[test]
    fn the_language_switch_is_large_enough_to_touch() {
        // It sits at the end of the top line, MARGIN from the edges. Taps
        // just inside a 44 pixel square from that corner must all hit it.
        let near = MARGIN + 1.0;
        let far = MARGIN + ui::MIN_TOUCH_TARGET - 1.0;
        for locale in Locale::ALL {
            let model = model(locale);
            for (inward, y) in [(near, near), (far, near), (near, far), (far, far)] {
                let x = match locale.direction() {
                    Direction::Ltr => SIZE.0 as f32 - inward,
                    Direction::Rtl => inward,
                };
                assert_eq!(
                    tap(&model, x, y),
                    vec![Message::SwitchLanguage],
                    "{locale:?} at ({x}, {y})"
                );
            }
        }
    }

    /// The average x of the pixels in the OK key's colour, the theme's
    /// primary colour.
    fn ok_key_x(pixels: &[u8]) -> f32 {
        let primary = ui::runtime::theme().palette().primary;
        let wanted = [
            (primary.r * 255.0).round() as u8,
            (primary.g * 255.0).round() as u8,
            (primary.b * 255.0).round() as u8,
        ];
        let xs: Vec<u32> = pixels
            .chunks_exact(4)
            .enumerate()
            .filter(|(_, pixel)| pixel[..3] == wanted)
            .map(|(index, _)| index as u32 % SIZE.0)
            .collect();
        assert!(xs.len() > 100, "the OK key is on the screen");
        xs.iter().sum::<u32>() as f32 / xs.len() as f32
    }

    #[test]
    fn the_digit_grid_does_not_mirror() {
        // The grid is the same constant in both directions; only the
        // bottom row depends on the direction.
        assert_eq!(DIGIT_ROWS[0], [1, 2, 3]);
        assert_eq!(bottom_row(Direction::Ltr)[1], BottomKey::Zero);
        assert_eq!(bottom_row(Direction::Rtl)[1], BottomKey::Zero);
    }

    #[test]
    fn delete_and_ok_swap_sides_in_hebrew() {
        assert_eq!(bottom_row(Direction::Ltr)[0], BottomKey::Delete);
        assert_eq!(bottom_row(Direction::Rtl)[0], BottomKey::Confirm);

        let middle = SIZE.0 as f32 / 2.0;
        assert!(ok_key_x(&render(&model(Locale::En))) > middle);
        assert!(ok_key_x(&render(&model(Locale::He))) < middle);
    }

    #[test]
    fn every_phase_draws_in_both_languages() {
        for locale in Locale::ALL {
            let mut model = model(locale);
            let now = model.now;
            for reply in [
                Reply::NeedsSetup,
                Reply::Wrong(0),
                Reply::Wait(95),
                Reply::Damaged,
            ] {
                model.reply(reply, now);
                let pixels = render(&model);
                assert_eq!(pixels.len(), (SIZE.0 * SIZE.1 * 4) as usize);
                let background = &pixels[..4];
                assert!(pixels.chunks_exact(4).any(|pixel| pixel != background));
            }
        }
    }
}
