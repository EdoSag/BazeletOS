//! Rendering tests for text that wraps: Hebrew with numbers and English in
//! it, English with Hebrew in it, and words too long for a line.
//!
//! Each test string is drawn in a column of several widths, and every
//! pixel of its text must land inside the column. Issue #13: a Hebrew line
//! with a phone number in it ran past its column, because cosmic-text added
//! the first word of each run of the other direction to a full line. The
//! fix is in `vendor/cosmic-text`.

use i18n::{Direction, isolate, isolate_ltr};
use iced_core::Length;
use iced_widget::{Space, container, row};

use crate::{
    runtime::{Element, render, renderer, theme},
    widget::label,
};

const SIZE: (u32, u32) = (400, 400);
const TEXT_SIZE: f32 = 20.0;
/// The column starts here, so text that spills to either side is seen.
const LEFT: u32 = 60;
/// Column widths: a narrow phone, a phone, and wider.
const WIDTHS: [u32; 4] = [120, 160, 200, 280];

/// Hebrew with numbers inside: a phone number, a date, an amount and a
/// percentage.
const NUMBERS_IN_HEBREW: [&str; 4] = [
    "לפרטים נוספים התקשרו אלינו למספר 03-1234567 בכל שעות היום",
    "הפגישה נקבעה ליום 14.12.2026 בשעה 18:30 במשרד",
    "החשבון החודשי הוא 1,250 ש״ח ויש לשלם עד סוף החודש",
    "הסוללה טעונה ב-80% ותספיק לעוד כמה שעות",
];

/// Text in both directions.
const MIXED_DIRECTION: [&str; 3] = [
    "אפשר להתקין את Firefox ואת Thunderbird מחנות האפליקציות",
    "בקרו באתר example.com/help לעזרה נוספת בכל עת",
    "Open the app called מחשבון from the home screen to add numbers",
];

/// A single word much longer than any column, so it has to break inside.
const LONG_WORDS: [&str; 3] = [
    "אבגדהוזחטיכלמנסעפצקרשתאבגדהוזחטיכלמנסעפצקרשת",
    "Donaudampfschiffahrtsgesellschaftskapitänsmütze",
    "https://example.com/a/very/long/address/that/has/no/spaces/in/it",
];

/// The height of one line of text, with room for accents and descenders.
const ONE_LINE: u32 = 30;

fn screen(text: &str, width: u32) -> Element<'_, ()> {
    row![
        Space::new().width(LEFT as f32),
        container(label(text).size(TEXT_SIZE)).width(Length::Fixed(width as f32)),
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// Where the text was drawn: its leftmost and rightmost columns and its
/// top and bottom rows, or `None` if nothing was drawn.
fn ink(pixels: &[u8]) -> Option<(u32, u32, u32, u32)> {
    let background = &pixels[..4];
    let mut found: Option<(u32, u32, u32, u32)> = None;
    for y in 0..SIZE.1 {
        for x in 0..SIZE.0 {
            let i = ((y * SIZE.0 + x) * 4) as usize;
            if &pixels[i..i + 4] != background {
                let (left, right, top, bottom) = found.unwrap_or((x, x, y, y));
                found = Some((left.min(x), right.max(x), top.min(y), bottom.max(y)));
            }
        }
    }
    found
}

/// Draws `text` in each column width and checks that it stays inside.
/// Returns the height of the text at each width.
fn assert_stays_inside(text: &str) -> Vec<u32> {
    let mut renderer = renderer();
    WIDTHS
        .iter()
        .map(|&width| {
            let pixels = render(&mut renderer, &theme(), screen(text, width), SIZE, 1);
            let Some((left, right, top, bottom)) = ink(&pixels) else {
                panic!("nothing was drawn for {text:?} at width {width}");
            };
            assert!(
                left >= LEFT && right < LEFT + width,
                "{text:?} at width {width} was drawn from x={left} to x={right}, \
                 outside the column from x={LEFT} to x={}",
                LEFT + width - 1,
            );
            bottom - top + 1
        })
        .collect()
}

#[test]
fn numbers_inside_hebrew_wrap_inside_the_column() {
    for text in NUMBERS_IN_HEBREW {
        assert_stays_inside(text);
    }
}

#[test]
fn an_isolated_phone_number_wraps_inside_the_column() {
    // How screens put numbers in Hebrew text: isolated, so the digits and
    // the dash keep their order. This is the case from the first rendering
    // test (ADR 0004).
    let sentence = format!(
        "לפרטים נוספים התקשרו אלינו למספר {} בכל שעות היום",
        isolate_ltr("03-1234567")
    );
    assert_stays_inside(&sentence);
    assert_stays_inside(&isolate(Direction::Rtl, &sentence));
}

#[test]
fn mixed_direction_text_wraps_inside_the_column() {
    for text in MIXED_DIRECTION {
        assert_stays_inside(text);
    }
    assert_stays_inside(&format!(
        "אפשר להתקין את {} מחנות האפליקציות",
        isolate_ltr("Firefox")
    ));
}

#[test]
fn a_long_word_breaks_inside_the_column() {
    for text in LONG_WORDS {
        for (height, width) in assert_stays_inside(text).into_iter().zip(WIDTHS) {
            assert!(
                height > ONE_LINE,
                "{text:?} at width {width} is {height} pixels tall: it did not break"
            );
        }
    }
}

#[test]
fn a_line_that_fits_does_not_wrap() {
    for text in ["שלום", "Hello", "שלום 123", "Hello שלום"] {
        for height in assert_stays_inside(text) {
            assert!(height <= ONE_LINE, "{text:?} wrapped: {height} pixels tall");
        }
    }
}
