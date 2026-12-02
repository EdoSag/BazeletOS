//! The system's own interface strings, in every supported language.
//!
//! The strings are compiled in for now. A translation file format is an
//! on-disk format and will be chosen in an ADR before translators need it.
//!
//! `{name}` stands for the product name, which the caller passes in, so the
//! name itself is spelled only in the `branding` crate.

use crate::Locale;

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
}

/// The text in the given language.
#[must_use]
pub const fn tr(locale: Locale, text: Text) -> &'static str {
    match locale {
        Locale::En => match text {
            Text::EnterPin => "Enter your PIN",
            Text::ChoosePin => "Choose a PIN of at least 6 digits",
            Text::ConfirmPin => "Enter the new PIN again",
            Text::PinsDiffer => "The two PINs were different. Start again.",
            Text::PinTooShort => "A PIN needs at least 6 digits",
            Text::WrongPin => "Wrong PIN",
            Text::TryAgainIn => "Try again in {time}",
            Text::Checking => "Checking…",
            Text::PinDamaged => "The saved PIN cannot be read. The device stays locked.",
            Text::TryAgain => "Something went wrong. Try again.",
            Text::Confirm => "OK",
            Text::Delete => "Delete",
            Text::DesktopLockNote => "Development build. On a desktop this lock only demonstrates.",
            Text::Apps => "Apps",
            Text::Lock => "Lock",
            Text::About => "About",
            Text::Terminal => "Terminal",
            Text::Files => "Files",
            Text::Calculator => "Calculator",
            Text::CouldNotStart => "The app could not be started.",
            Text::AboutHeading => "About {name}",
            Text::Version => "Version",
            Text::AboutBody => {
                "An early development build. It runs in a window on a desktop and is not ready for a phone."
            }
            Text::Close => "Close",
            Text::Home => "Home",
            Text::OpenApps => "Open apps",
            Text::NoOpenApps => "No apps are open",
            Text::TryTyping => "Try typing here",
            Text::Wifi => "Wi-Fi",
            Text::MobileNetwork => "Mobile",
            Text::WiredNetwork => "Wired",
            Text::OtherNetwork => "Connected",
            Text::NoNetwork => "No network",
            Text::NoInternet => "No internet",
        },
        Locale::He => match text {
            Text::EnterPin => "יש להזין את הקוד",
            Text::ChoosePin => "יש לבחור קוד בן 6 ספרות לפחות",
            Text::ConfirmPin => "יש להזין שוב את הקוד החדש",
            Text::PinsDiffer => "שני הקודים היו שונים. יש להתחיל מחדש.",
            Text::PinTooShort => "קוד צריך לכלול 6 ספרות לפחות",
            Text::WrongPin => "קוד שגוי",
            Text::TryAgainIn => "אפשר לנסות שוב בעוד {time}",
            Text::Checking => "בבדיקה…",
            Text::PinDamaged => "לא ניתן לקרוא את הקוד השמור. המכשיר נשאר נעול.",
            Text::TryAgain => "משהו השתבש. יש לנסות שוב.",
            Text::Confirm => "אישור",
            Text::Delete => "מחיקה",
            Text::DesktopLockNote => "גרסת פיתוח. במחשב שולחני הנעילה היא להדגמה בלבד.",
            Text::Apps => "יישומים",
            Text::Lock => "נעילה",
            Text::About => "אודות",
            Text::Terminal => "מסוף",
            Text::Files => "קבצים",
            Text::Calculator => "מחשבון",
            Text::CouldNotStart => "לא ניתן היה להפעיל את היישום.",
            Text::AboutHeading => "אודות {name}",
            Text::Version => "גרסה",
            Text::AboutBody => {
                "גרסת פיתוח מוקדמת. היא פועלת בחלון על מחשב שולחני ואינה מוכנה לטלפון."
            }
            Text::Close => "סגירה",
            Text::Home => "בית",
            Text::OpenApps => "יישומים פתוחים",
            Text::NoOpenApps => "אין יישומים פתוחים",
            Text::TryTyping => "אפשר לנסות להקליד כאן",
            Text::Wifi => "רשת Wi-Fi",
            Text::MobileNetwork => "סלולרי",
            Text::WiredNetwork => "קווי",
            Text::OtherNetwork => "מחובר",
            Text::NoNetwork => "אין רשת",
            Text::NoInternet => "אין אינטרנט",
        },
    }
}

/// The text with `{name}` replaced by a name.
///
/// The name is isolated, so a Latin name inside a Hebrew sentence does not
/// reorder the words around it.
#[must_use]
pub fn tr_name(locale: Locale, text: Text, name: &str) -> String {
    tr(locale, text).replace("{name}", &crate::isolate_unknown(name))
}

/// A wait as minutes and seconds, such as `1:05`, inside a sentence.
///
/// The time is isolated left to right, so it reads correctly inside Hebrew.
#[must_use]
pub fn try_again_in(locale: Locale, seconds: u64) -> String {
    let time = format!("{}:{:02}", seconds / 60, seconds % 60);
    tr(locale, Text::TryAgainIn).replace("{time}", &crate::isolate_ltr(&time))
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

    #[test]
    fn placeholders_match_between_languages() {
        for text in Text::ALL {
            let en = tr(Locale::En, text).contains("{name}");
            let he = tr(Locale::He, text).contains("{name}");
            assert_eq!(en, he, "{text:?}");
        }
    }

    #[test]
    fn a_name_is_isolated_inside_a_sentence() {
        let heading = tr_name(Locale::He, Text::AboutHeading, "Name");
        assert_eq!(heading, "אודות \u{2068}Name\u{2069}");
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
            "Try again in \u{2066}1:05\u{2069}"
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
