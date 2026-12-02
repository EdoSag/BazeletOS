//! What the keyboard shows and what a key press does, without any drawing
//! or Wayland, so it can be tested.

use control::EditKey;
use i18n::Locale;
use ui::runtime::{Field, FieldKind};

use crate::layout::{self, Rows};

/// A language the keyboard types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    /// QWERTY.
    English,
    /// SI 1452.
    Hebrew,
}

impl Language {
    /// What the space bar says.
    pub fn name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::Hebrew => "עברית",
        }
    }

    /// The short name on the key that switches to this language.
    pub fn short_name(self) -> &'static str {
        match self {
            Self::English => "EN",
            Self::Hebrew => "עב",
        }
    }

    /// What the key back to the letters says.
    pub fn letters_label(self) -> &'static str {
        match self {
            Self::English => "ABC",
            Self::Hebrew => "אבג",
        }
    }

    /// Whether letters have capitals, so the keyboard has a shift key.
    pub fn has_capitals(self) -> bool {
        self == Self::English
    }

    fn currency(self) -> &'static str {
        match self {
            Self::English => "$",
            Self::Hebrew => "₪",
        }
    }
}

/// One language's pages of keys.
#[derive(Debug, Clone)]
struct Layout {
    language: Language,
    letters: Rows,
    symbols: Rows,
}

/// Which page of keys is showing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    /// The language's letters.
    Letters,
    /// Digits along the top, then symbols.
    Symbols,
    /// A large digits pad, for number fields.
    Digits,
}

/// Whether the next letter is a capital.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shift {
    /// Small letters.
    Off,
    /// The next letter only is a capital.
    Once,
    /// Capitals until shift is pressed again.
    Locked,
}

/// A key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    /// Type this text.
    Text(String),
    /// A key with no text, which the compositor presses for us.
    Edit(EditKey),
    /// Change between small letters and capitals.
    Shift,
    /// Show another page.
    Page(Page),
    /// Switch to the next language.
    NextLanguage,
    /// Take the keyboard off the screen.
    Hide,
}

/// What the program must do after a key press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Nothing outside the keyboard.
    None,
    /// Type text into the field.
    Type(String),
    /// Ask the compositor to press a key.
    Press(EditKey),
    /// Go off the screen.
    Hide,
}

/// The keyboard's state.
#[derive(Debug, Clone)]
pub struct Model {
    layouts: Vec<Layout>,
    /// Index into `layouts`.
    language: usize,
    pub page: Page,
    pub shift: Shift,
    /// The field being typed into.
    pub field: Option<Field>,
}

/// Why the keyboard could not start.
pub type Error = layout::BadLayout;

impl Model {
    /// Loads both layouts. The system language comes first.
    pub fn new(locale: Locale) -> Result<Self, Error> {
        let numbers = layout::parse_text(include_str!("../layouts/number_row_basic.txt"), "");
        let symbols = |language: Language| {
            let mut rows = numbers.clone();
            rows.extend(layout::parse_text(
                include_str!("../layouts/symbols.txt"),
                language.currency(),
            ));
            rows
        };
        let english = Layout {
            language: Language::English,
            letters: layout::parse_text(include_str!("../layouts/qwerty.txt"), ""),
            symbols: symbols(Language::English),
        };
        let hebrew = Layout {
            language: Language::Hebrew,
            letters: layout::parse_json(include_str!("../layouts/hebrew.json"))?,
            symbols: symbols(Language::Hebrew),
        };
        let layouts = match locale {
            Locale::He => vec![hebrew, english],
            Locale::En => vec![english, hebrew],
        };
        Ok(Self {
            layouts,
            language: 0,
            page: Page::Letters,
            shift: Shift::Off,
            field: None,
        })
    }

    /// The language typed now.
    pub fn language(&self) -> Language {
        self.layouts[self.language].language
    }

    /// The language the language key switches to.
    pub fn next_language(&self) -> Language {
        self.layouts[(self.language + 1) % self.layouts.len()].language
    }

    /// The rows of character keys on the page showing, as they are typed:
    /// capitals while shift is on.
    pub fn rows(&self) -> Rows {
        let layout = &self.layouts[self.language];
        match self.page {
            Page::Letters if self.shift != Shift::Off => layout
                .letters
                .iter()
                .map(|row| row.iter().map(|key| key.to_uppercase()).collect())
                .collect(),
            Page::Letters => layout.letters.clone(),
            Page::Symbols => layout.symbols.clone(),
            Page::Digits => {
                let digit_rows = ["123", "456", "789"];
                digit_rows
                    .iter()
                    .map(|row| row.chars().map(String::from).collect())
                    .collect()
            }
        }
    }

    /// The key beside 0 on the digits page, if the field takes one.
    pub fn digits_extra(&self) -> Option<&'static str> {
        match self.field.map(|field| field.kind) {
            Some(FieldKind::Number) => Some("."),
            Some(FieldKind::Phone) => Some("+"),
            _ => None,
        }
    }

    /// A field now wants text, or none does. A number field starts on the
    /// digits page, any other on the letters. The same field asking again
    /// keeps the page it was on.
    pub fn set_field(&mut self, field: Option<Field>) {
        if let Some(new) = field
            && field != self.field
        {
            self.page = match new.kind {
                FieldKind::Digits | FieldKind::Number | FieldKind::Phone => Page::Digits,
                _ => Page::Letters,
            };
            self.shift = Shift::Off;
        }
        self.field = field;
    }

    /// Reacts to a key press.
    pub fn update(&mut self, message: Message) -> Effect {
        match message {
            Message::Text(text) => {
                if self.page == Page::Letters && self.shift == Shift::Once {
                    self.shift = Shift::Off;
                }
                Effect::Type(text)
            }
            Message::Edit(key) => Effect::Press(key),
            Message::Shift => {
                self.shift = match self.shift {
                    Shift::Off => Shift::Once,
                    Shift::Once => Shift::Locked,
                    Shift::Locked => Shift::Off,
                };
                Effect::None
            }
            Message::Page(page) => {
                self.page = page;
                self.shift = Shift::Off;
                Effect::None
            }
            Message::NextLanguage => {
                self.language = (self.language + 1) % self.layouts.len();
                self.page = Page::Letters;
                self.shift = Shift::Off;
                Effect::None
            }
            Message::Hide => Effect::Hide,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Model {
        Model::new(Locale::En).expect("the layouts load")
    }

    fn field(kind: FieldKind) -> Option<Field> {
        Some(Field {
            kind,
            secret: false,
        })
    }

    #[test]
    fn the_system_language_comes_first() {
        assert_eq!(model().language(), Language::English);
        let hebrew = Model::new(Locale::He).expect("the layouts load");
        assert_eq!(hebrew.language(), Language::Hebrew);
        assert_eq!(hebrew.next_language(), Language::English);
        assert_eq!(hebrew.rows()[0][2], "ק");
    }

    #[test]
    fn shift_once_capitalises_one_letter() {
        let mut model = model();
        model.update(Message::Shift);
        assert_eq!(model.rows()[0][0], "Q");
        assert_eq!(
            model.update(Message::Text("Q".into())),
            Effect::Type("Q".into())
        );
        assert_eq!(model.shift, Shift::Off);
        assert_eq!(model.rows()[0][0], "q");
    }

    #[test]
    fn shift_twice_locks_capitals_and_a_third_time_unlocks() {
        let mut model = model();
        model.update(Message::Shift);
        model.update(Message::Shift);
        model.update(Message::Text("A".into()));
        assert_eq!(model.shift, Shift::Locked);
        model.update(Message::Shift);
        assert_eq!(model.shift, Shift::Off);
    }

    #[test]
    fn the_language_key_switches_and_wraps() {
        let mut model = model();
        model.update(Message::Page(Page::Symbols));
        model.update(Message::NextLanguage);
        assert_eq!(model.language(), Language::Hebrew);
        assert_eq!(model.page, Page::Letters, "a new language shows letters");
        model.update(Message::NextLanguage);
        assert_eq!(model.language(), Language::English);
    }

    #[test]
    fn the_symbols_page_has_digits_on_top_and_the_local_currency() {
        let mut model = model();
        model.update(Message::Page(Page::Symbols));
        let rows = model.rows();
        assert_eq!(rows[0].concat(), "1234567890");
        assert_eq!(rows[2][2], "$");
        model.update(Message::NextLanguage);
        model.update(Message::Page(Page::Symbols));
        assert_eq!(model.rows()[2][2], "₪");
    }

    #[test]
    fn number_fields_start_on_digits_laid_out_one_two_three() {
        let mut model = model();
        model.set_field(field(FieldKind::Digits));
        assert_eq!(model.page, Page::Digits);
        assert_eq!(model.rows()[0].concat(), "123");
        assert_eq!(model.digits_extra(), None);
        model.set_field(field(FieldKind::Phone));
        assert_eq!(model.digits_extra(), Some("+"));
        model.set_field(field(FieldKind::Text));
        assert_eq!(model.page, Page::Letters);
    }

    #[test]
    fn the_digits_do_not_change_order_in_hebrew() {
        let mut model = Model::new(Locale::He).expect("the layouts load");
        model.set_field(field(FieldKind::Number));
        assert_eq!(model.rows()[0].concat(), "123");
    }

    #[test]
    fn edit_keys_and_hide_reach_the_program() {
        let mut model = model();
        assert_eq!(
            model.update(Message::Edit(EditKey::Backspace)),
            Effect::Press(EditKey::Backspace)
        );
        assert_eq!(model.update(Message::Hide), Effect::Hide);
    }

    #[test]
    fn the_same_field_asking_again_keeps_the_page() {
        let mut model = model();
        model.set_field(field(FieldKind::Text));
        model.update(Message::Page(Page::Symbols));
        model.set_field(field(FieldKind::Text));
        assert_eq!(model.page, Page::Symbols);
    }

    #[test]
    fn a_field_going_away_keeps_the_page() {
        let mut model = model();
        model.update(Message::Page(Page::Symbols));
        model.set_field(None);
        assert_eq!(model.page, Page::Symbols);
        assert_eq!(model.field, None);
    }
}
