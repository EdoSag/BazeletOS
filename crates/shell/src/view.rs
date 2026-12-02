//! The home screen, the list of open apps, and the bar along the bottom.
//!
//! Everything here is written in reading order and placed through
//! `ui::widget`, so the same code gives the English and the Hebrew layout.

use control::AppEntry;
use i18n::{Text, isolate_unknown, messages, tr};
use iced_core::{Alignment, Background, Border, Color, Length, Padding, Theme};
use iced_widget::{Column, Space, button, column, container};
use ui::{
    Edge, Element, Insets,
    runtime::FONT_BOLD,
    widget::{align, label, padding, row, scroll_list, small_button},
};

use crate::model::{Message, Model, Screen};

/// Apps per row of the grid.
const COLUMNS: usize = 4;
/// Space around a screen's content.
const MARGIN: f32 = 20.0;
/// Colours for app tiles, used in turn.
const TILE_COLORS: [u32; 6] = [0x3b82f6, 0x22c55e, 0xf59e0b, 0xef4444, 0x8b5cf6, 0x06b6d4];

fn rgb(value: u32) -> Color {
    Color::from_rgb8((value >> 16) as u8, (value >> 8) as u8, value as u8)
}

fn muted(theme: &Theme) -> Color {
    theme.extended_palette().background.strong.color
}

/// A small button for the top bar, still large enough to touch.
fn bar_button<'a>(text: &'a str, message: Message) -> Element<'a, Message> {
    small_button(text, 14.0, message)
        .style(button::secondary)
        .into()
}

/// The button that switches to the other language, named in that language.
fn language_button<'a>(model: &Model) -> Element<'a, Message> {
    bar_button(
        messages::language_name(model.locale.next()),
        Message::SwitchLanguage,
    )
}

/// One app in the grid: a coloured tile with the name's first letter, and
/// the name below it.
fn tile<'a>(model: &Model, index: usize) -> Element<'a, Message> {
    let Some(app) = model.apps.get(index) else {
        // An empty cell keeps the columns of a short last row in place.
        return Space::new().width(Length::FillPortion(1)).into();
    };
    let name = tr(model.locale, app.name);
    let initial: String = name.chars().take(1).collect();
    let color = rgb(TILE_COLORS[index % TILE_COLORS.len()]);

    let icon = container(label(initial).size(28).font(FONT_BOLD).color(Color::WHITE))
        .center(60)
        .style(move |_: &Theme| container::Style {
            background: Some(Background::Color(color)),
            border: Border {
                radius: 16.0.into(),
                ..Border::default()
            },
            ..container::Style::default()
        });

    button(
        column![icon, label(name).size(13)]
            .spacing(6)
            .align_x(Alignment::Center)
            .width(Length::Fill),
    )
    .width(Length::FillPortion(1))
    .padding(4)
    .style(button::text)
    .on_press(Message::Launch(index))
    .into()
}

/// One open app in the list: its title, which switches to it, and a Close
/// button at the end of the line.
fn open_app<'a>(model: &Model, entry: &AppEntry) -> Element<'a, Message> {
    let direction = model.locale.direction();
    // Apps choose their own titles: isolated, a title cannot reorder the
    // interface text around it.
    let title = isolate_unknown(&entry.title);
    let switch = button(
        container(align(direction, Edge::Start, label(title).size(16))).center_y(Length::Fill),
    )
    .width(Length::Fill)
    .height(ui::MIN_TOUCH_TARGET + 8.0)
    .padding([0, 12])
    .style(button::secondary)
    .on_press(Message::Switch(entry.id));
    row(
        direction,
        vec![
            switch.into(),
            Space::new().width(8).into(),
            small_button(
                tr(model.locale, Text::Close),
                14.0,
                Message::CloseApp(entry.id),
            )
            .style(button::text)
            .into(),
        ],
    )
    .into()
}

/// The open apps, most recently used first, or a note that there are none.
fn open_apps(model: &Model) -> Element<'_, Message> {
    let direction = model.locale.direction();
    let heading = align(
        direction,
        Edge::Start,
        label(tr(model.locale, Text::OpenApps))
            .size(18)
            .font(FONT_BOLD),
    );
    let body: Element<'_, Message> = if model.open.is_empty() {
        align(
            direction,
            Edge::Start,
            label(tr(model.locale, Text::NoOpenApps)).size(15),
        )
        .into()
    } else {
        let list = Column::with_children(model.open.iter().map(|entry| open_app(model, entry)))
            .spacing(10);
        scroll_list(list)
    };
    column![heading, Space::new().height(14), body].into()
}

/// The bar along the bottom edge: Home, and the list of open apps. It sits
/// above apps, so these always work while the session is unlocked.
pub fn bar(model: &Model) -> Element<'_, Message> {
    let direction = model.locale.direction();
    let item = |text: Text, message: Message| -> Element<'_, Message> {
        button(container(label(tr(model.locale, text)).size(15)).center(Length::Fill))
            .width(Length::FillPortion(1))
            .height(Length::Fill)
            .style(button::text)
            .on_press(message)
            .into()
    };
    container(row(
        direction,
        vec![
            item(Text::Home, Message::Home),
            item(Text::OpenApps, Message::OpenApps),
        ],
    ))
    .width(Length::Fill)
    .height(Length::Fill)
    .style(|theme: &Theme| container::Style {
        background: Some(Background::Color(
            theme.extended_palette().background.weak.color,
        )),
        ..container::Style::default()
    })
    .into()
}

/// The home screen: a bar with the lock and language buttons, and the apps
/// or the list of open apps.
pub fn home(model: &Model) -> Element<'_, Message> {
    let direction = model.locale.direction();

    let bar = row(
        direction,
        vec![
            label(tr(model.locale, Text::Apps))
                .size(22)
                .font(FONT_BOLD)
                .into(),
            Space::new().width(Length::Fill).into(),
            language_button(model),
            Space::new().width(8).into(),
            bar_button(tr(model.locale, Text::Lock), Message::Lock),
        ],
    );

    let mut grid = Column::new().spacing(18);
    for first in (0..model.apps.len()).step_by(COLUMNS) {
        let cells = (first..first + COLUMNS)
            .map(|index| tile(model, index))
            .collect();
        grid = grid.push(row(direction, cells).align_y(Alignment::Start));
    }

    let main: Element<'_, Message> = match model.screen {
        Screen::Grid => grid.into(),
        Screen::OpenApps => open_apps(model),
    };
    let mut content = column![bar, Space::new().height(28), main];
    if model.launch_failed {
        content = content.push(Space::new().height(20)).push(
            container(align(
                direction,
                Edge::Start,
                label(tr(model.locale, Text::CouldNotStart)).size(14),
            ))
            .padding(padding(direction, Insets::all(12.0)))
            .style(|theme: &Theme| container::Style {
                background: Some(Background::Color(muted(theme))),
                border: Border {
                    radius: 12.0.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            }),
        );
    }
    // The bar covers the bottom of the screen, so the content stops above
    // it: the last row of a long list can still be scrolled into view.
    content
        .padding(Padding {
            bottom: MARGIN + ui::runtime::BAR_HEIGHT as f32,
            ..Padding::new(MARGIN)
        })
        .into()
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use i18n::Locale;

    use iced_core::mouse;

    use super::*;
    use crate::apps::App;
    use crate::model::Screen;

    const SIZE: (u32, u32) = (400, 800);

    fn model(locale: Locale) -> Model {
        let app = |name| App {
            name,
            program: PathBuf::from("/bin/true"),
        };
        Model::new(locale, vec![app(Text::About), app(Text::Terminal)])
    }

    fn render(element: Element<'_, Message>) -> Vec<u8> {
        let mut renderer = ui::runtime::renderer();
        ui::runtime::render(&mut renderer, &ui::runtime::theme(), element, SIZE, 1)
    }

    /// The average x position of the pixels with exactly this colour.
    fn mean_x(pixels: &[u8], color: u32) -> f32 {
        let wanted = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
        let xs: Vec<u32> = pixels
            .chunks_exact(4)
            .enumerate()
            .filter(|(_, pixel)| pixel[..3] == wanted)
            .map(|(index, _)| index as u32 % SIZE.0)
            .collect();
        assert!(!xs.is_empty(), "colour {color:06x} is not on the screen");
        xs.iter().sum::<u32>() as f32 / xs.len() as f32
    }

    #[test]
    fn the_app_grid_mirrors_in_hebrew() {
        let middle = SIZE.0 as f32 / 2.0;
        let first = TILE_COLORS[0];
        let second = TILE_COLORS[1];

        let english = render(home(&model(Locale::En)));
        assert!(mean_x(&english, first) < mean_x(&english, second));
        assert!(mean_x(&english, first) < middle);

        let hebrew = render(home(&model(Locale::He)));
        assert!(mean_x(&hebrew, first) > mean_x(&hebrew, second));
        assert!(mean_x(&hebrew, first) > middle);

        // The first tile sits as far from its edge in both directions.
        let from_left = mean_x(&english, first);
        let from_right = SIZE.0 as f32 - mean_x(&hebrew, first);
        assert!(
            (from_left - from_right).abs() < 2.0,
            "{from_left} vs {from_right}"
        );
    }

    /// The messages from one tap at (x, y), counting x from the start
    /// edge: the left in English, the right in Hebrew.
    fn tap(locale: Locale, from_start: f32, y: f32) -> Vec<Message> {
        let x = match locale.direction() {
            i18n::Direction::Ltr => from_start,
            i18n::Direction::Rtl => SIZE.0 as f32 - from_start,
        };
        let model = model(locale);
        let mut renderer = ui::runtime::renderer();
        ui::runtime::feed(
            &mut renderer,
            home(&model),
            SIZE,
            &ui::runtime::tap(iced_core::Point::new(x, y)),
        )
    }

    #[test]
    fn lock_is_large_enough_to_touch() {
        // Lock is the last thing on the top bar, MARGIN from the end edge.
        // Taps just inside a 44 pixel square from that corner all hit it.
        let end = SIZE.0 as f32 - MARGIN;
        let near = 1.0;
        let far = ui::MIN_TOUCH_TARGET - 1.0;
        for locale in Locale::ALL {
            for (inward, down) in [(near, near), (far, near), (near, far), (far, far)] {
                assert_eq!(
                    tap(locale, end - inward, MARGIN + down),
                    vec![Message::Lock],
                    "{locale:?}"
                );
            }
        }
    }

    #[test]
    fn a_tap_on_an_app_launches_it_in_both_languages() {
        // The first tile is in the first quarter of the grid from the start
        // edge, below the bar.
        let column = (SIZE.0 as f32 - 2.0 * MARGIN) / COLUMNS as f32;
        let icon_y = MARGIN + ui::MIN_TOUCH_TARGET + 28.0 + 30.0;
        for locale in Locale::ALL {
            assert_eq!(
                tap(locale, MARGIN + column / 2.0, icon_y),
                vec![Message::Launch(0)],
                "{locale:?}"
            );
            assert_eq!(
                tap(locale, MARGIN + column * 1.5, icon_y),
                vec![Message::Launch(1)],
                "{locale:?}"
            );
            assert!(tap(locale, MARGIN + column * 2.5, icon_y).is_empty());
        }
    }

    fn tap_on(element: Element<'_, Message>, size: (u32, u32), x: f32, y: f32) -> Vec<Message> {
        let mut renderer = ui::runtime::renderer();
        ui::runtime::feed(
            &mut renderer,
            element,
            size,
            &ui::runtime::tap(iced_core::Point::new(x, y)),
        )
    }

    /// x counted from the start edge: the left in English, the right in
    /// Hebrew.
    fn from_start(locale: Locale, x: f32) -> f32 {
        match locale.direction() {
            i18n::Direction::Ltr => x,
            i18n::Direction::Rtl => SIZE.0 as f32 - x,
        }
    }

    fn with_open_apps(locale: Locale) -> Model {
        let mut model = model(locale);
        model.screen = Screen::OpenApps;
        model.set_open(vec![
            AppEntry {
                id: 5,
                shown: false,
                title: "Terminal".to_owned(),
            },
            AppEntry {
                id: 2,
                shown: false,
                title: "About".to_owned(),
            },
        ]);
        model
    }

    #[test]
    fn the_bar_puts_home_at_the_start_in_both_languages() {
        let bar_size = (SIZE.0, ui::runtime::BAR_HEIGHT);
        let middle = ui::runtime::BAR_HEIGHT as f32 / 2.0;
        for locale in Locale::ALL {
            let model = model(locale);
            let quarter = SIZE.0 as f32 / 4.0;
            assert_eq!(
                tap_on(bar(&model), bar_size, from_start(locale, quarter), middle),
                vec![Message::Home],
                "{locale:?}"
            );
            assert_eq!(
                tap_on(
                    bar(&model),
                    bar_size,
                    from_start(locale, 3.0 * quarter),
                    middle
                ),
                vec![Message::OpenApps],
                "{locale:?}"
            );
        }
    }

    #[test]
    fn the_open_apps_switch_and_close_by_touch_in_both_languages() {
        // The list starts below the top bar and the heading; the first row
        // is about 52 pixels tall.
        let first_row = MARGIN + ui::MIN_TOUCH_TARGET + 28.0 + 27.0 + 14.0 + 26.0;
        let second_row = first_row + 52.0 + 10.0;
        for locale in Locale::ALL {
            let model = with_open_apps(locale);
            let title_x = from_start(locale, MARGIN + 40.0);
            let close_x = from_start(locale, SIZE.0 as f32 - MARGIN - 20.0);
            assert_eq!(
                tap_on(home(&model), SIZE, title_x, first_row),
                vec![Message::Switch(5)],
                "{locale:?}"
            );
            assert_eq!(
                tap_on(home(&model), SIZE, title_x, second_row),
                vec![Message::Switch(2)],
                "{locale:?}"
            );
            assert_eq!(
                tap_on(home(&model), SIZE, close_x, first_row),
                vec![Message::CloseApp(5)],
                "{locale:?}"
            );
        }
    }

    #[test]
    fn the_last_open_app_can_be_reached_above_the_bar() {
        // Enough apps to need scrolling. Scroll the list as far down as it
        // goes, then tap just above the bar: that must be the last app.
        let mut model = model(Locale::En);
        model.screen = Screen::OpenApps;
        model.set_open(
            (1..=20)
                .map(|id| AppEntry {
                    id,
                    shown: false,
                    title: format!("App {id}"),
                })
                .collect(),
        );
        let x = MARGIN + 40.0;
        let over_list = mouse::Cursor::Available(iced_core::Point::new(x, 400.0));
        let scroll = (
            iced_core::Event::Mouse(mouse::Event::WheelScrolled {
                delta: mouse::ScrollDelta::Pixels { x: 0.0, y: -5000.0 },
            }),
            over_list,
        );
        let above_bar = SIZE.1 as f32 - ui::runtime::BAR_HEIGHT as f32 - MARGIN - 20.0;
        let mut input = vec![scroll];
        input.extend(ui::runtime::tap(iced_core::Point::new(x, above_bar)));
        let mut renderer = ui::runtime::renderer();
        let messages = ui::runtime::feed(&mut renderer, home(&model), SIZE, &input);
        assert_eq!(messages.last(), Some(&Message::Switch(20)), "{messages:?}");
    }

    /// Twenty open apps, "App 1" at the top: more than fit on the screen.
    fn with_many_open_apps(locale: Locale) -> Model {
        let mut model = model(locale);
        model.screen = Screen::OpenApps;
        model.set_open(
            (1..=20)
                .map(|id| AppEntry {
                    id,
                    shown: false,
                    title: format!("App {id}"),
                })
                .collect(),
        );
        model
    }

    #[test]
    fn dragging_on_the_open_apps_scrolls_them_in_both_languages() {
        // Same rows as in the switch and close test: each row and the
        // space after it are 62 pixels.
        let first_row = MARGIN + ui::MIN_TOUCH_TARGET + 28.0 + 27.0 + 14.0 + 26.0;
        let row = 52.0 + 10.0;
        for locale in Locale::ALL {
            let model = with_many_open_apps(locale);
            // Start on an app's title, which is a button, and on its
            // Close button: both must scroll the list, and neither fires.
            for start in [MARGIN + 40.0, SIZE.0 as f32 - MARGIN - 20.0] {
                let x = from_start(locale, start);
                let from = iced_core::Point::new(x, first_row + 3.0 * row);
                let to = iced_core::Point::new(x, first_row + row);
                let mut input = ui::runtime::drag(from, to, 6);
                input.extend(ui::runtime::tap(iced_core::Point::new(
                    from_start(locale, MARGIN + 40.0),
                    first_row,
                )));
                let mut renderer = ui::runtime::renderer();
                let messages = ui::runtime::feed(&mut renderer, home(&model), SIZE, &input);
                assert_eq!(
                    messages,
                    vec![Message::Switch(3)],
                    "{locale:?} from {start}"
                );
            }
        }
    }

    #[test]
    fn a_tap_on_a_long_open_apps_list_still_switches() {
        let first_row = MARGIN + ui::MIN_TOUCH_TARGET + 28.0 + 27.0 + 14.0 + 26.0;
        for locale in Locale::ALL {
            let model = with_many_open_apps(locale);
            let point = iced_core::Point::new(from_start(locale, MARGIN + 40.0), first_row);
            let mut renderer = ui::runtime::renderer();
            let messages =
                ui::runtime::feed(&mut renderer, home(&model), SIZE, &ui::runtime::tap(point));
            assert_eq!(messages, vec![Message::Switch(1)], "{locale:?}");
        }
    }

    #[test]
    fn every_screen_draws_in_both_languages() {
        for locale in Locale::ALL {
            let mut empty = model(locale);
            empty.screen = Screen::OpenApps;
            for model in [with_open_apps(locale), empty] {
                let pixels = render(home(&model));
                let background = &pixels[..4];
                assert!(pixels.chunks_exact(4).any(|pixel| pixel != background));
            }
            let mut renderer = ui::runtime::renderer();
            let pixels = ui::runtime::render(
                &mut renderer,
                &ui::runtime::theme(),
                bar(&model(locale)),
                (SIZE.0, ui::runtime::BAR_HEIGHT),
                1,
            );
            assert_eq!(
                pixels.len(),
                (SIZE.0 * ui::runtime::BAR_HEIGHT * 4) as usize
            );
        }
    }

    #[test]
    fn the_home_screen_draws_in_both_languages() {
        for locale in Locale::ALL {
            let pixels = render(home(&model(locale)));
            assert_eq!(pixels.len(), (SIZE.0 * SIZE.1 * 4) as usize);
            let background = &pixels[..4];
            assert!(pixels.chunks_exact(4).any(|pixel| pixel != background));
        }
    }
}
