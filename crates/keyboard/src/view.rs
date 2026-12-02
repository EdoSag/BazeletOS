//! Draws the keyboard.
//!
//! Keys stay where they are in both languages: a keyboard is a physical
//! thing, so its rows are not mirrored for Hebrew, and the digits pad reads
//! 1 2 3 from left to right (ADR 0009). Keys whose symbol the bundled font
//! lacks, such as Backspace, are drawn as small icons.

use control::EditKey;
use iced_core::{Color, Length, Point, Rectangle, Theme, mouse};
use iced_widget::{
    Space, button,
    canvas::{self, Canvas, Frame, Geometry, Path, Stroke},
    column, container, row, text,
};
use ui::{Element, Renderer};

use crate::model::{Message, Model, Page, Shift};

/// Width units of a key that types one character.
const KEY: u16 = 2;
/// Width units of a whole row: ten character keys.
const ROW: u16 = 10 * KEY;
const GAP: f32 = 4.0;
const TEXT: f32 = 22.0;
const SMALL_TEXT: f32 = 16.0;

/// A key's look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    /// A key that types.
    Character,
    /// A key that does something else.
    Function,
    /// The key that confirms.
    Action,
}

/// What is drawn on a key.
enum Face {
    Label(String, f32),
    Icon(Icon),
}

/// Icons drawn on keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Icon {
    Backspace,
    Enter,
    Hide,
    Shift(Shift),
}

fn key<'a>(face: Face, units: u16, look: Look, message: Message) -> Element<'a, Message> {
    let content: Element<'a, Message> = match face {
        Face::Label(label, size) => text(label).size(size).into(),
        Face::Icon(icon) => Canvas::new(icon)
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
    };
    let style = match look {
        Look::Character => button::secondary,
        Look::Function => button::text,
        Look::Action => button::primary,
    };
    button(container(content).center(Length::Fill))
        .width(Length::FillPortion(units))
        .height(Length::Fill)
        .padding(0)
        .style(style)
        .on_press(message)
        .into()
}

fn character<'a>(label: &str, units: u16) -> Element<'a, Message> {
    key(
        Face::Label(label.to_owned(), TEXT),
        units,
        Look::Character,
        Message::Text(label.to_owned()),
    )
}

fn icon<'a>(icon: Icon, units: u16, look: Look, message: Message) -> Element<'a, Message> {
    key(Face::Icon(icon), units, look, message)
}

fn label<'a>(label: &str, units: u16, message: Message) -> Element<'a, Message> {
    key(
        Face::Label(label.to_owned(), SMALL_TEXT),
        units,
        Look::Function,
        message,
    )
}

fn gap<'a>(units: u16) -> Element<'a, Message> {
    Space::new()
        .width(Length::FillPortion(units))
        .height(Length::Fill)
        .into()
}

/// A row of character keys, centred, with `start` and `end` keys taking
/// the room the characters leave.
fn character_row<'a>(
    labels: &[String],
    start: Option<(Icon, Message)>,
    end: Option<(Icon, Message)>,
) -> Element<'a, Message> {
    let used = KEY * labels.len() as u16;
    let room = ROW.saturating_sub(used);
    let sides = u16::from(start.is_some()) + u16::from(end.is_some());
    let mut keys = Vec::new();
    match room.checked_div(sides) {
        // Centre a short row with the room split between its two ends.
        None => {
            let half = room / 2;
            if half > 0 {
                keys.push(gap(half));
            }
            keys.extend(labels.iter().map(|label| character(label, KEY)));
            if half > 0 {
                keys.push(gap(half));
            }
        }
        Some(side) => {
            let side = side.max(KEY);
            if let Some((which, message)) = start {
                keys.push(icon(which, side, Look::Function, message));
            }
            keys.extend(labels.iter().map(|label| character(label, KEY)));
            if let Some((which, message)) = end {
                keys.push(icon(which, side, Look::Function, message));
            }
        }
    }
    row(keys).spacing(GAP).height(Length::Fill).into()
}

fn backspace() -> (Icon, Message) {
    (Icon::Backspace, Message::Edit(EditKey::Backspace))
}

fn bottom_row<'a>(
    model: &Model,
    page_key: (&str, Page),
    punctuation: &str,
) -> Element<'a, Message> {
    row![
        icon(Icon::Hide, KEY, Look::Function, Message::Hide),
        label(page_key.0, 3, Message::Page(page_key.1)),
        label(
            model.next_language().short_name(),
            KEY,
            Message::NextLanguage
        ),
        key(
            Face::Label(model.language().name().to_owned(), SMALL_TEXT),
            8,
            Look::Character,
            Message::Text(" ".to_owned()),
        ),
        character(punctuation, KEY),
        icon(Icon::Enter, 3, Look::Action, Message::Edit(EditKey::Enter)),
    ]
    .spacing(GAP)
    .height(Length::Fill)
    .into()
}

fn letters(model: &Model) -> Vec<Element<'_, Message>> {
    let rows = model.rows();
    let last = rows.len().saturating_sub(1);
    let mut lines: Vec<Element<'_, Message>> = rows
        .iter()
        .enumerate()
        .map(|(index, labels)| {
            if index < last {
                character_row(labels, None, None)
            } else {
                let shift = model
                    .language()
                    .has_capitals()
                    .then_some((Icon::Shift(model.shift), Message::Shift));
                character_row(labels, shift, Some(backspace()))
            }
        })
        .collect();
    lines.push(bottom_row(model, ("?123", Page::Symbols), "."));
    lines
}

fn symbols(model: &Model) -> Vec<Element<'_, Message>> {
    let rows = model.rows();
    let last = rows.len().saturating_sub(1);
    let mut lines: Vec<Element<'_, Message>> = rows
        .iter()
        .enumerate()
        .map(|(index, labels)| {
            let end = (index == last).then(backspace);
            character_row(labels, None, end)
        })
        .collect();
    let letters = model.language().letters_label();
    lines.push(bottom_row(model, (letters, Page::Letters), ","));
    lines
}

fn digits(model: &Model) -> Vec<Element<'_, Message>> {
    const WIDE: u16 = 3;
    let rows = model.rows();
    let side = [
        icon(
            Icon::Backspace,
            WIDE,
            Look::Function,
            Message::Edit(EditKey::Backspace),
        ),
        icon(
            Icon::Enter,
            WIDE,
            Look::Action,
            Message::Edit(EditKey::Enter),
        ),
        icon(Icon::Hide, WIDE, Look::Function, Message::Hide),
    ];
    let mut lines: Vec<Element<'_, Message>> = rows
        .iter()
        .zip(side)
        .map(|(labels, side)| {
            let mut keys: Vec<Element<'_, Message>> =
                labels.iter().map(|label| character(label, WIDE)).collect();
            keys.push(side);
            row(keys).spacing(GAP).height(Length::Fill).into()
        })
        .collect();
    let extra = match model.digits_extra() {
        Some(extra) => character(extra, WIDE),
        None => gap(WIDE),
    };
    lines.push(
        row![
            label(
                model.language().letters_label(),
                WIDE,
                Message::Page(Page::Letters)
            ),
            character("0", WIDE),
            extra,
            gap(WIDE),
        ]
        .spacing(GAP)
        .height(Length::Fill)
        .into(),
    );
    lines
}

/// The whole keyboard.
pub fn keyboard(model: &Model) -> Element<'_, Message> {
    let lines = match model.page {
        Page::Letters => letters(model),
        Page::Symbols => symbols(model),
        Page::Digits => digits(model),
    };
    container(column(lines).spacing(GAP + 2.0))
        .padding(GAP)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(|theme: &Theme| {
            let background = theme.extended_palette().background.weakest.color;
            container::Style::default().background(background)
        })
        .into()
}

impl canvas::Program<Message, Theme, Renderer> for Icon {
    type State = ();

    fn draw(
        &self,
        _state: &(),
        renderer: &Renderer,
        theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry<Renderer>> {
        let mut frame = Frame::new(renderer, bounds.size());
        let color = match self {
            Self::Enter => theme.extended_palette().primary.base.text,
            _ => theme.palette().text,
        };
        let centre = frame.center();
        draw_icon(&mut frame, *self, centre, color);
        vec![frame.into_geometry()]
    }
}

fn polyline(points: &[(f32, f32)], centre: Point, closed: bool) -> Path {
    Path::new(|path| {
        let at = |(x, y): (f32, f32)| Point::new(centre.x + x, centre.y + y);
        if let Some((first, rest)) = points.split_first() {
            path.move_to(at(*first));
            for point in rest {
                path.line_to(at(*point));
            }
            if closed {
                path.close();
            }
        }
    })
}

fn draw_icon(frame: &mut Frame<Renderer>, icon: Icon, centre: Point, color: Color) {
    let stroke = Stroke::default().with_width(2.0).with_color(color);
    match icon {
        Icon::Backspace => {
            let outline = [
                (-11.0, 0.0),
                (-5.0, -8.0),
                (11.0, -8.0),
                (11.0, 8.0),
                (-5.0, 8.0),
            ];
            frame.stroke(&polyline(&outline, centre, true), stroke);
            frame.stroke(
                &polyline(&[(-1.0, -4.0), (7.0, 4.0)], centre, false),
                stroke,
            );
            frame.stroke(
                &polyline(&[(7.0, -4.0), (-1.0, 4.0)], centre, false),
                stroke,
            );
        }
        Icon::Enter => {
            let bend = [(9.0, -8.0), (9.0, 2.0), (-8.0, 2.0)];
            frame.stroke(&polyline(&bend, centre, false), stroke);
            let head = [(-4.0, -2.0), (-8.0, 2.0), (-4.0, 6.0)];
            frame.stroke(&polyline(&head, centre, false), stroke);
        }
        Icon::Hide => {
            let chevron = [(-8.0, -3.0), (0.0, 5.0), (8.0, -3.0)];
            frame.stroke(&polyline(&chevron, centre, false), stroke);
        }
        Icon::Shift(shift) => {
            let arrow = [
                (0.0, -10.0),
                (9.0, 0.0),
                (4.0, 0.0),
                (4.0, 7.0),
                (-4.0, 7.0),
                (-4.0, 0.0),
                (-9.0, 0.0),
            ];
            let path = polyline(&arrow, centre, true);
            if shift == Shift::Off {
                frame.stroke(&path, stroke);
            } else {
                frame.fill(&path, color);
            }
            if shift == Shift::Locked {
                frame.stroke(
                    &polyline(&[(-5.0, 11.0), (5.0, 11.0)], centre, false),
                    stroke,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use i18n::Locale;
    use iced_core::Point;
    use ui::runtime::{Field, FieldKind, KEYBOARD_HEIGHT, feed, render, renderer, tap, theme};

    use super::*;

    const WIDTH: f32 = 400.0;
    const HEIGHT: f32 = KEYBOARD_HEIGHT as f32;

    fn press(model: &Model, x: f32, y: f32) -> Vec<Message> {
        feed(
            &mut renderer(),
            keyboard(model),
            (WIDTH as u32, KEYBOARD_HEIGHT),
            &tap(Point::new(x, y)),
        )
    }

    /// The middle of row `row` of `rows`, `fraction` of the way across.
    fn at(rows: f32, row: f32, fraction: f32) -> (f32, f32) {
        let height = (HEIGHT - 2.0 * GAP) / rows;
        (WIDTH * fraction, GAP + height * (row + 0.5))
    }

    fn model(locale: Locale) -> Model {
        Model::new(locale).expect("the layouts load")
    }

    #[test]
    fn the_first_key_types_q_in_english_and_a_quote_in_hebrew() {
        let (x, y) = at(4.0, 0.0, 0.04);
        assert_eq!(press(&model(Locale::En), x, y), [Message::Text("q".into())]);
        assert_eq!(press(&model(Locale::He), x, y), [Message::Text("'".into())]);
        let (x, y) = at(4.0, 0.0, 0.25);
        assert_eq!(press(&model(Locale::He), x, y), [Message::Text("ק".into())]);
    }

    #[test]
    fn backspace_is_at_the_right_end_in_both_languages() {
        for locale in Locale::ALL {
            let (x, y) = at(4.0, 2.0, 0.96);
            assert_eq!(
                press(&model(locale), x, y),
                [Message::Edit(EditKey::Backspace)],
                "{locale:?}"
            );
        }
    }

    #[test]
    fn english_has_shift_and_hebrew_does_not() {
        let (x, y) = at(4.0, 2.0, 0.04);
        assert_eq!(press(&model(Locale::En), x, y), [Message::Shift]);
        assert_eq!(press(&model(Locale::He), x, y), [Message::Text("ז".into())]);
    }

    #[test]
    fn the_bottom_row_hides_switches_spaces_and_enters() {
        let model = model(Locale::En);
        let bottom = |fraction| {
            let (x, y) = at(4.0, 3.0, fraction);
            press(&model, x, y)
        };
        assert_eq!(bottom(0.04), [Message::Hide]);
        assert_eq!(bottom(0.18), [Message::Page(Page::Symbols)]);
        assert_eq!(bottom(0.3), [Message::NextLanguage]);
        assert_eq!(bottom(0.55), [Message::Text(" ".into())]);
        assert_eq!(bottom(0.95), [Message::Edit(EditKey::Enter)]);
    }

    #[test]
    fn the_digits_pad_reads_one_two_three_from_the_left_in_hebrew() {
        let mut model = model(Locale::He);
        model.set_field(Some(Field {
            kind: FieldKind::Digits,
            secret: true,
        }));
        let (x, y) = at(4.0, 0.0, 0.1);
        assert_eq!(press(&model, x, y), [Message::Text("1".into())]);
        let (x, y) = at(4.0, 0.0, 0.6);
        assert_eq!(press(&model, x, y), [Message::Text("3".into())]);
        let (x, y) = at(4.0, 3.0, 0.4);
        assert_eq!(press(&model, x, y), [Message::Text("0".into())]);
    }

    #[test]
    fn every_page_draws_in_both_languages() {
        for locale in Locale::ALL {
            for page in [Page::Letters, Page::Symbols, Page::Digits] {
                let mut model = model(locale);
                model.update(Message::Page(page));
                model.update(Message::Shift);
                let pixels = render(
                    &mut renderer(),
                    &theme(),
                    keyboard(&model),
                    (400, KEYBOARD_HEIGHT),
                    1,
                );
                assert_eq!(pixels.len(), 400 * KEYBOARD_HEIGHT as usize * 4);
            }
        }
    }
}
