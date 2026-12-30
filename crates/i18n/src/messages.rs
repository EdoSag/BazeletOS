//! The system's own interface strings, in every supported language.
//!
//! The strings are kept in Fluent files, one per language, under
//! `crates/i18n/locales/`, and compiled in. See
//! `docs/adr/0013-translation-file-format.md`.
//!
//! `$name` stands for the product name, which the caller passes in, so the
//! name itself is spelled only in the `branding` crate.

use std::sync::LazyLock;

use fluent_bundle::concurrent::FluentBundle;
use fluent_bundle::{FluentArgs, FluentResource};

use crate::Locale;

/// The English text, the source language.
const ENGLISH: &str = include_str!("../locales/en/bazeletos.ftl");
/// The Hebrew text.
const HEBREW: &str = include_str!("../locales/he/bazeletos.ftl");

/// A piece of interface text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Text {
    /// Lock screen: asks for the PIN.
    EnterPin,
    /// Lock screen, first run: asks for a new PIN.
    ChoosePin,
    /// Lock screen, first run: asks for the new PIN a second time.
    ConfirmPin,
    /// Lock screen, first run: the two new PINs differ.
    PinsDiffer,
    /// Lock screen: the new PIN is too short.
    PinTooShort,
    /// Lock screen: the PIN was wrong.
    WrongPin,
    /// Lock screen: the wait after wrong guesses. Takes `{time}`.
    TryAgainIn,
    /// Lock screen: the PIN is being checked.
    Checking,
    /// Lock screen: the stored PIN cannot be read.
    PinDamaged,
    /// Lock screen: a request failed on the way.
    TryAgain,
    /// Lock screen: the key that confirms the PIN.
    Confirm,
    /// Lock screen: the key that removes the last digit.
    Delete,
    /// Lock screen: says what the lock is worth on a desktop.
    DesktopLockNote,
    /// The heading above the app grid.
    Apps,
    /// The button that locks the session.
    Lock,
    /// App name: about this system.
    About,
    /// App name: terminal.
    Terminal,
    /// App name: file manager.
    Files,
    /// App name: calculator.
    Calculator,
    /// Shown when an app could not be started.
    CouldNotStart,
    /// About: heading. Takes `{name}`.
    AboutHeading,
    /// About: the version label.
    Version,
    /// About: what this build is.
    AboutBody,
    /// A button that closes the current app, or an app in the list of
    /// open apps.
    Close,
    /// The bottom bar: the button that shows the home screen.
    Home,
    /// The bottom bar: the button that shows the open apps. Also their
    /// heading.
    OpenApps,
    /// Shown in place of the list when no app is open.
    NoOpenApps,
    /// About: the empty text field where the keyboard can be tried.
    TryTyping,
    /// Status bar: connected over Wi-Fi.
    Wifi,
    /// Status bar: connected over the mobile network.
    MobileNetwork,
    /// Status bar: connected by cable.
    WiredNetwork,
    /// Status bar: connected in some other way.
    OtherNetwork,
    /// Status bar: not connected to any network.
    NoNetwork,
    /// Status bar: connected, but the internet cannot be reached.
    NoInternet,
}

impl Text {
    /// Every text, for tests.
    pub const ALL: [Self; 34] = [
        Self::EnterPin,
        Self::ChoosePin,
        Self::ConfirmPin,
        Self::PinsDiffer,
        Self::PinTooShort,
        Self::WrongPin,
        Self::TryAgainIn,
        Self::Checking,
        Self::PinDamaged,
        Self::TryAgain,
        Self::Confirm,
        Self::Delete,
        Self::DesktopLockNote,
        Self::Apps,
        Self::Lock,
        Self::About,
        Self::Terminal,
        Self::Files,
        Self::Calculator,
        Self::CouldNotStart,
        Self::AboutHeading,
        Self::Version,
        Self::AboutBody,
        Self::Close,
        Self::Home,
        Self::OpenApps,
        Self::NoOpenApps,
        Self::TryTyping,
        Self::Wifi,
        Self::MobileNetwork,
        Self::WiredNetwork,
        Self::OtherNetwork,
        Self::NoNetwork,
        Self::NoInternet,
    ];

    /// The id of this text's message in the Fluent files.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::EnterPin => "enter-pin",
            Self::ChoosePin => "choose-pin",
            Self::ConfirmPin => "confirm-pin",
            Self::PinsDiffer => "pins-differ",
            Self::PinTooShort => "pin-too-short",
            Self::WrongPin => "wrong-pin",
            Self::TryAgainIn => "try-again-in",
            Self::Checking => "checking",
            Self::PinDamaged => "pin-damaged",
            Self::TryAgain => "try-again",
            Self::Confirm => "confirm",
            Self::Delete => "delete",
            Self::DesktopLockNote => "desktop-lock-note",
            Self::Apps => "apps",
            Self::Lock => "lock",
            Self::About => "about",
            Self::Terminal => "terminal",
            Self::Files => "files",
            Self::Calculator => "calculator",
            Self::CouldNotStart => "could-not-start",
            Self::AboutHeading => "about-heading",
            Self::Version => "version",
            Self::AboutBody => "about-body",
            Self::Close => "close",
            Self::Home => "home",
            Self::OpenApps => "open-apps",
            Self::NoOpenApps => "no-open-apps",
            Self::TryTyping => "try-typing",
            Self::Wifi => "wifi",
            Self::MobileNetwork => "mobile-network",
            Self::WiredNetwork => "wired-network",
            Self::OtherNetwork => "other-network",
            Self::NoNetwork => "no-network",
            Self::NoInternet => "no-internet",
        }
    }
}

/// The Fluent source for a locale.
const fn source(locale: Locale) -> &'static str {
    match locale {
        Locale::En => ENGLISH,
        Locale::He => HEBREW,
    }
}

/// A locale's messages, read once.
///
/// A file that does not parse fully still gives the messages that did, so
/// a broken translation shows what it can instead of stopping the system.
/// The tests below refuse such a file, so it cannot be merged.
fn bundle(locale: Locale) -> FluentBundle<FluentResource> {
    let resource = FluentResource::try_new(source(locale).to_owned())
        .unwrap_or_else(|(resource, _errors)| resource);
    let language = locale
        .tag()
        .parse()
        .unwrap_or_else(|_| unic_langid::LanguageIdentifier::default());
    let mut bundle = FluentBundle::new_concurrent(vec![language]);
    // Values are wrapped in FSI and PDI, so a name or number inside a
    // sentence cannot reorder the words around it. This is Fluent's default
    // and is set here so that it cannot change by accident.
    bundle.set_use_isolating(true);
    // Both files are ours and checked by the tests, so a clash cannot
    // happen; if it did, the first message would stay.
    let _ = bundle.add_resource(resource);
    bundle
}

/// Every locale's messages, read on first use.
static BUNDLES: LazyLock<[FluentBundle<FluentResource>; 2]> =
    LazyLock::new(|| Locale::ALL.map(bundle));

/// The messages for a locale.
fn bundle_for(locale: Locale) -> &'static FluentBundle<FluentResource> {
    match locale {
        Locale::En => &BUNDLES[0],
        Locale::He => &BUNDLES[1],
    }
}

/// Formats a message with the given values. A missing message gives its
/// id, so a gap shows on screen instead of an empty label.
fn format(locale: Locale, text: Text, args: Option<&FluentArgs<'_>>) -> String {
    let bundle = bundle_for(locale);
    let Some(pattern) = bundle.get_message(text.id()).and_then(|m| m.value()) else {
        return text.id().to_owned();
    };
    let mut errors = Vec::new();
    bundle
        .format_pattern(pattern, args, &mut errors)
        .into_owned()
}

/// Every text without values, in every locale, formatted once.
static PLAIN: LazyLock<[Vec<String>; 2]> = LazyLock::new(|| {
    Locale::ALL.map(|locale| {
        Text::ALL
            .iter()
            .map(|&text| format(locale, text, None))
            .collect()
    })
});

/// The text in the given language.
///
/// A text that takes values, such as [`Text::AboutHeading`], comes back with
/// each value shown as `{$name}`; use [`tr_name`] or [`try_again_in`] for
/// those.
#[must_use]
pub fn tr(locale: Locale, text: Text) -> &'static str {
    let column = match locale {
        Locale::En => 0,
        Locale::He => 1,
    };
    let row = Text::ALL
        .iter()
        .position(|&t| t == text)
        .unwrap_or_default();
    PLAIN[column].get(row).map_or("", String::as_str)
}

/// The text with `$name` replaced by a name.
///
/// The name is isolated, so a Latin name inside a Hebrew sentence does not
/// reorder the words around it.
#[must_use]
pub fn tr_name(locale: Locale, text: Text, name: &str) -> String {
    // Fluent wraps the value in FSI and PDI. The name's own isolate
    // controls are dropped first, or a stray PDI in it could end that
    // isolate early.
    let mut args = FluentArgs::new();
    args.set("name", crate::without_isolate_controls(name));
    format(locale, text, Some(&args))
}

/// A wait as minutes and seconds, such as `1:05`, inside a sentence.
///
/// The time is isolated left to right, so it reads correctly inside Hebrew.
#[must_use]
pub fn try_again_in(locale: Locale, seconds: u64) -> String {
    let time = format!("{}:{:02}", seconds / 60, seconds % 60);
    let mut args = FluentArgs::new();
    args.set("time", crate::isolate_ltr(&time));
    format(locale, Text::TryAgainIn, Some(&args))
}

/// A language's own name, for the language switch.
#[must_use]
pub const fn language_name(locale: Locale) -> &'static str {
    match locale {
        Locale::En => "English",
        Locale::He => "עברית",
    }
}

/// A calendar date as written in the given language, for example
/// "Wednesday, 25 November" or "יום רביעי, 25 בנובמבר".
///
/// `weekday` counts from Sunday as 0 and `month` from January as 1. Values
/// out of range give `None`.
#[must_use]
pub fn date(locale: Locale, weekday: u8, day: u8, month: u8) -> Option<String> {
    const EN_DAYS: [&str; 7] = [
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
        "Thursday",
        "Friday",
        "Saturday",
    ];
    const EN_MONTHS: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    const HE_DAYS: [&str; 7] = [
        "יום ראשון",
        "יום שני",
        "יום שלישי",
        "יום רביעי",
        "יום חמישי",
        "יום שישי",
        "שבת",
    ];
    const HE_MONTHS: [&str; 12] = [
        "ינואר",
        "פברואר",
        "מרץ",
        "אפריל",
        "מאי",
        "יוני",
        "יולי",
        "אוגוסט",
        "ספטמבר",
        "אוקטובר",
        "נובמבר",
        "דצמבר",
    ];
    if !(1..=31).contains(&day) {
        return None;
    }
    let weekday = usize::from(weekday);
    let month = usize::from(month.checked_sub(1)?);
    Some(match locale {
        Locale::En => format!("{}, {day} {}", EN_DAYS.get(weekday)?, EN_MONTHS.get(month)?),
        // "ב" joins the month: "25 in November".
        Locale::He => format!(
            "{}, {day} ב{}",
            HE_DAYS.get(weekday)?,
            HE_MONTHS.get(month)?
        ),
    })
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use fluent_syntax::ast;

    use super::*;

    fn has_hebrew(text: &str) -> bool {
        text.chars().any(|c| ('\u{0590}'..='\u{05FF}').contains(&c))
    }

    #[test]
    fn every_text_exists_in_every_language() {
        for text in Text::ALL {
            for locale in Locale::ALL {
                assert!(!tr(locale, text).is_empty(), "{text:?} in {locale:?}");
            }
        }
    }

    #[test]
    fn hebrew_texts_are_in_hebrew() {
        for text in Text::ALL {
            assert!(has_hebrew(tr(Locale::He, text)), "{text:?}");
            assert!(!has_hebrew(tr(Locale::En, text)), "{text:?}");
        }
    }

    /// The variables a pattern uses, such as `name`.
    fn variables(pattern: &ast::Pattern<&str>, out: &mut BTreeSet<String>) {
        for element in &pattern.elements {
            if let ast::PatternElement::Placeable { expression } = element {
                expression_variables(expression, out);
            }
        }
    }

    fn expression_variables(expression: &ast::Expression<&str>, out: &mut BTreeSet<String>) {
        match expression {
            ast::Expression::Inline(inline) => inline_variables(inline, out),
            ast::Expression::Select { selector, variants } => {
                inline_variables(selector, out);
                for variant in variants {
                    variables(&variant.value, out);
                }
            }
        }
    }

    fn inline_variables(inline: &ast::InlineExpression<&str>, out: &mut BTreeSet<String>) {
        match inline {
            ast::InlineExpression::VariableReference { id } => {
                out.insert(id.name.to_owned());
            }
            ast::InlineExpression::Placeable { expression } => {
                expression_variables(expression, out);
            }
            _ => {}
        }
    }

    /// Each message id in a file, with the variables it uses.
    fn messages(source: &str) -> BTreeMap<String, BTreeSet<String>> {
        let resource = fluent_syntax::parser::parse(source)
            .unwrap_or_else(|(_, errors)| panic!("does not parse: {errors:?}"));
        resource
            .body
            .iter()
            .filter_map(|entry| match entry {
                ast::Entry::Message(message) => {
                    let mut used = BTreeSet::new();
                    if let Some(value) = &message.value {
                        variables(value, &mut used);
                    }
                    for attribute in &message.attributes {
                        variables(&attribute.value, &mut used);
                    }
                    Some((message.id.name.to_owned(), used))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn every_file_parses_without_errors() {
        // A choice with no default variant (`*[other]`) is a parse error
        // in Fluent, so this also checks that every choice has one.
        for locale in Locale::ALL {
            let source = source(locale);
            if let Err((_, errors)) = fluent_syntax::parser::parse(source) {
                panic!("{locale:?}: {errors:?}");
            }
        }
    }

    #[test]
    fn both_languages_have_the_same_messages_and_variables() {
        assert_eq!(messages(ENGLISH), messages(HEBREW));
    }

    #[test]
    fn every_text_has_a_message_and_every_message_a_text() {
        let ids: BTreeSet<String> = Text::ALL.iter().map(|t| t.id().to_owned()).collect();
        assert_eq!(ids.len(), Text::ALL.len(), "two texts share an id");
        let in_file: BTreeSet<String> = messages(ENGLISH).into_keys().collect();
        assert_eq!(ids, in_file);
    }

    #[test]
    fn formatting_with_the_right_values_has_no_errors() {
        for locale in Locale::ALL {
            let bundle = bundle_for(locale);
            for text in Text::ALL {
                let pattern = bundle
                    .get_message(text.id())
                    .and_then(|m| m.value())
                    .unwrap_or_else(|| panic!("{text:?} has no value"));
                let mut args = FluentArgs::new();
                args.set("name", "Name");
                args.set("time", "1:05");
                let mut errors = Vec::new();
                let _ = bundle.format_pattern(pattern, Some(&args), &mut errors);
                assert!(errors.is_empty(), "{text:?} in {locale:?}: {errors:?}");
            }
        }
    }

    #[test]
    fn hebrew_plurals_have_one_and_two() {
        // No interface text counts anything yet; this checks that the
        // plural rules Fluent uses give Hebrew its own forms for 1 and 2.
        let source = "count = { $n ->\n    [one] one\n    [two] two\n   *[other] other\n}\n";
        let resource = FluentResource::try_new(source.to_owned()).expect("parses");
        let mut bundle = FluentBundle::new_concurrent(vec!["he".parse().expect("tag")]);
        bundle.set_use_isolating(false);
        bundle.add_resource(resource).expect("adds");
        let pattern = bundle
            .get_message("count")
            .and_then(|m| m.value())
            .expect("message");
        let say = |n: u32| {
            let mut args = FluentArgs::new();
            args.set("n", n);
            let mut errors = Vec::new();
            bundle
                .format_pattern(pattern, Some(&args), &mut errors)
                .into_owned()
        };
        assert_eq!(say(1), "one");
        assert_eq!(say(2), "two");
        assert_eq!(say(3), "other");
        assert_eq!(say(20), "other");
    }

    #[test]
    fn a_name_is_isolated_inside_a_sentence() {
        let heading = tr_name(Locale::He, Text::AboutHeading, "Name");
        assert_eq!(heading, "אודות \u{2068}Name\u{2069}");
    }

    #[test]
    fn a_name_cannot_close_its_isolate_early() {
        // A contact name that tries to break out with its own controls.
        let heading = tr_name(
            Locale::He,
            Text::AboutHeading,
            "a\u{2069}\u{2067}b\u{2066}c\u{2068}",
        );
        assert_eq!(heading, "אודות \u{2068}abc\u{2069}");
    }

    #[test]
    fn dates_are_written_per_language() {
        assert_eq!(
            date(Locale::En, 3, 25, 11).as_deref(),
            Some("Wednesday, 25 November")
        );
        assert_eq!(
            date(Locale::He, 3, 25, 11).as_deref(),
            Some("יום רביעי, 25 בנובמבר")
        );
    }

    #[test]
    fn waits_are_minutes_and_seconds_isolated() {
        assert_eq!(
            try_again_in(Locale::En, 65),
            "Try again in \u{2068}\u{2066}1:05\u{2069}\u{2069}"
        );
        assert!(try_again_in(Locale::He, 3600).contains("\u{2066}60:00\u{2069}"));
    }

    #[test]
    fn dates_out_of_range_are_refused() {
        assert_eq!(date(Locale::En, 7, 1, 1), None);
        assert_eq!(date(Locale::En, 0, 0, 1), None);
        assert_eq!(date(Locale::En, 0, 1, 0), None);
        assert_eq!(date(Locale::En, 0, 1, 13), None);
    }
}
