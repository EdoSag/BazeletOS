//! Turns `wl_keyboard` keys into the toolkit's keyboard events.
//!
//! The compositor sends a key's Linux input code, and the keyboard layout
//! (via xkbcommon) turns it into a keysym and the text it types. The
//! toolkit wants three things from that: the logical key (what the layout
//! says it is, such as "a", "ש" or Enter), the physical key (where it sits
//! on the keyboard, so Ctrl+C works on a Hebrew layout too) and the text.
//! Kept apart from the Wayland code so it can be tested.

use iced_core::keyboard::{
    self, Location, Modifiers,
    key::{Code, Key, Named, NativeCode, Physical},
};
use smithay_client_toolkit::seat::keyboard::Keysym;

/// One key going down, held, or coming up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Press {
    Down,
    Repeat,
    Up,
}

/// The toolkit event for a key.
///
/// `utf8` is the text the layout says the key types, with modifiers.
pub(crate) fn key_event(
    press: Press,
    raw_code: u32,
    keysym: Keysym,
    utf8: Option<&str>,
    modifiers: Modifiers,
) -> keyboard::Event {
    let modified_key = logical_key(keysym);
    let key = unmodified(&modified_key);
    let physical_key = physical_key(raw_code);
    let location = location(raw_code);
    // Control characters (Enter types "\r", Backspace "\x08", Ctrl+A
    // "\x01") are not text: the named key says what to do.
    let text = utf8
        .filter(|text| !text.is_empty() && !text.chars().any(char::is_control))
        .map(Into::into);
    match press {
        Press::Down | Press::Repeat => keyboard::Event::KeyPressed {
            key,
            modified_key,
            physical_key,
            location,
            modifiers,
            text,
            repeat: press == Press::Repeat,
        },
        Press::Up => keyboard::Event::KeyReleased {
            key,
            modified_key,
            physical_key,
            location,
            modifiers,
        },
    }
}

/// The toolkit's modifiers from the keyboard's.
pub(crate) fn modifiers(ctrl: bool, alt: bool, shift: bool, logo: bool) -> Modifiers {
    let mut modifiers = Modifiers::empty();
    modifiers.set(Modifiers::CTRL, ctrl);
    modifiers.set(Modifiers::ALT, alt);
    modifiers.set(Modifiers::SHIFT, shift);
    modifiers.set(Modifiers::LOGO, logo);
    modifiers
}

/// The key as if Shift and Caps Lock were not held, which is what the
/// toolkit matches shortcuts against: Ctrl+A must select all with Caps Lock
/// on. The layout only tells us the shifted symbol, so letters are lowered;
/// shifted punctuation such as `!` stays as it is.
fn unmodified(key: &Key) -> Key {
    match key {
        Key::Character(c) => Key::Character(c.to_lowercase().into()),
        other => other.clone(),
    }
}

/// What the layout says the key is.
fn logical_key(keysym: Keysym) -> Key {
    if let Some(named) = named(keysym) {
        return Key::Named(named);
    }
    match keysym.key_char() {
        Some(c) if !c.is_control() => Key::Character(c.to_string().into()),
        _ => Key::Unidentified,
    }
}

fn named(keysym: Keysym) -> Option<Named> {
    Some(match keysym {
        Keysym::Return | Keysym::KP_Enter => Named::Enter,
        Keysym::BackSpace => Named::Backspace,
        Keysym::Delete | Keysym::KP_Delete => Named::Delete,
        Keysym::Tab | Keysym::ISO_Left_Tab | Keysym::KP_Tab => Named::Tab,
        Keysym::Escape => Named::Escape,
        Keysym::space | Keysym::KP_Space => Named::Space,
        Keysym::Left | Keysym::KP_Left => Named::ArrowLeft,
        Keysym::Right | Keysym::KP_Right => Named::ArrowRight,
        Keysym::Up | Keysym::KP_Up => Named::ArrowUp,
        Keysym::Down | Keysym::KP_Down => Named::ArrowDown,
        Keysym::Home | Keysym::KP_Home => Named::Home,
        Keysym::End | Keysym::KP_End => Named::End,
        Keysym::Prior | Keysym::KP_Prior => Named::PageUp,
        Keysym::Next | Keysym::KP_Next => Named::PageDown,
        Keysym::Insert | Keysym::KP_Insert => Named::Insert,
        Keysym::Shift_L | Keysym::Shift_R => Named::Shift,
        Keysym::Control_L | Keysym::Control_R => Named::Control,
        Keysym::Alt_L | Keysym::Alt_R => Named::Alt,
        Keysym::ISO_Level3_Shift => Named::AltGraph,
        Keysym::Super_L | Keysym::Super_R => Named::Super,
        Keysym::Caps_Lock => Named::CapsLock,
        _ => return None,
    })
}

/// Where the key is on the keyboard, from its Linux input code
/// (`linux/input-event-codes.h`). Letters and digits matter most: the
/// toolkit uses them for shortcuts when the layout is not Latin.
fn physical_key(raw_code: u32) -> Physical {
    const ROW_Q: [Code; 10] = [
        Code::KeyQ,
        Code::KeyW,
        Code::KeyE,
        Code::KeyR,
        Code::KeyT,
        Code::KeyY,
        Code::KeyU,
        Code::KeyI,
        Code::KeyO,
        Code::KeyP,
    ];
    const ROW_A: [Code; 9] = [
        Code::KeyA,
        Code::KeyS,
        Code::KeyD,
        Code::KeyF,
        Code::KeyG,
        Code::KeyH,
        Code::KeyJ,
        Code::KeyK,
        Code::KeyL,
    ];
    const ROW_Z: [Code; 7] = [
        Code::KeyZ,
        Code::KeyX,
        Code::KeyC,
        Code::KeyV,
        Code::KeyB,
        Code::KeyN,
        Code::KeyM,
    ];
    const DIGITS: [Code; 10] = [
        Code::Digit1,
        Code::Digit2,
        Code::Digit3,
        Code::Digit4,
        Code::Digit5,
        Code::Digit6,
        Code::Digit7,
        Code::Digit8,
        Code::Digit9,
        Code::Digit0,
    ];
    let index = |start: u32| (raw_code - start) as usize;
    let code = match raw_code {
        1 => Code::Escape,
        2..=11 => DIGITS[index(2)],
        12 => Code::Minus,
        13 => Code::Equal,
        14 => Code::Backspace,
        15 => Code::Tab,
        16..=25 => ROW_Q[index(16)],
        26 => Code::BracketLeft,
        27 => Code::BracketRight,
        28 => Code::Enter,
        29 => Code::ControlLeft,
        30..=38 => ROW_A[index(30)],
        39 => Code::Semicolon,
        40 => Code::Quote,
        41 => Code::Backquote,
        42 => Code::ShiftLeft,
        43 => Code::Backslash,
        44..=50 => ROW_Z[index(44)],
        51 => Code::Comma,
        52 => Code::Period,
        53 => Code::Slash,
        54 => Code::ShiftRight,
        56 => Code::AltLeft,
        57 => Code::Space,
        58 => Code::CapsLock,
        96 => Code::NumpadEnter,
        97 => Code::ControlRight,
        100 => Code::AltRight,
        102 => Code::Home,
        103 => Code::ArrowUp,
        104 => Code::PageUp,
        105 => Code::ArrowLeft,
        106 => Code::ArrowRight,
        107 => Code::End,
        108 => Code::ArrowDown,
        109 => Code::PageDown,
        110 => Code::Insert,
        111 => Code::Delete,
        125 => Code::SuperLeft,
        126 => Code::SuperRight,
        // xkbcommon numbers keys 8 higher than Linux does.
        _ => return Physical::Unidentified(NativeCode::Xkb(raw_code + 8)),
    };
    Physical::Code(code)
}

fn location(raw_code: u32) -> Location {
    match raw_code {
        29 | 42 | 56 | 125 => Location::Left,
        54 | 97 | 100 | 126 => Location::Right,
        // The number pad: 7 8 9 - 4 5 6 + 1 2 3 0 . and its Enter and /.
        71..=83 | 96 | 98 | 55 => Location::Numpad,
        _ => Location::Standard,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_A: u32 = 30;
    const KEY_C: u32 = 46;
    const KEY_ENTER: u32 = 28;
    const KEY_BACKSPACE: u32 = 14;
    const KEY_LEFT: u32 = 105;

    fn pressed(event: &keyboard::Event) -> (&Key, Physical, Option<&str>, bool) {
        let keyboard::Event::KeyPressed {
            key,
            physical_key,
            text,
            repeat,
            ..
        } = event
        else {
            panic!("not a press: {event:?}");
        };
        (key, *physical_key, text.as_deref(), *repeat)
    }

    #[test]
    fn a_letter_types_itself() {
        let event = key_event(Press::Down, KEY_A, Keysym::a, Some("a"), Modifiers::empty());
        let (key, physical, text, repeat) = pressed(&event);
        assert_eq!(key, &Key::Character("a".into()));
        assert_eq!(physical, Physical::Code(Code::KeyA));
        assert_eq!(text, Some("a"));
        assert!(!repeat);
    }

    #[test]
    fn a_hebrew_letter_types_itself_and_keeps_its_place() {
        // On the Israeli layout the key with Latin C types bet.
        let event = key_event(
            Press::Down,
            KEY_C,
            Keysym::hebrew_bet,
            Some("ב"),
            Modifiers::empty(),
        );
        let (key, physical, text, _) = pressed(&event);
        assert_eq!(key, &Key::Character("ב".into()));
        assert_eq!(text, Some("ב"));
        // So Ctrl+C still copies.
        assert_eq!(key.to_latin(physical), Some('c'));
    }

    #[test]
    fn enter_and_backspace_are_named_and_type_nothing() {
        let enter = key_event(
            Press::Down,
            KEY_ENTER,
            Keysym::Return,
            Some("\r"),
            Modifiers::empty(),
        );
        assert_eq!(pressed(&enter).0, &Key::Named(Named::Enter));
        assert_eq!(pressed(&enter).2, None);
        let backspace = key_event(
            Press::Down,
            KEY_BACKSPACE,
            Keysym::BackSpace,
            Some("\u{8}"),
            Modifiers::empty(),
        );
        assert_eq!(pressed(&backspace).0, &Key::Named(Named::Backspace));
        assert_eq!(pressed(&backspace).2, None);
    }

    #[test]
    fn ctrl_with_a_letter_types_nothing() {
        let ctrl = modifiers(true, false, false, false);
        let event = key_event(Press::Down, KEY_A, Keysym::a, Some("\u{1}"), ctrl);
        let (key, _, text, _) = pressed(&event);
        assert_eq!(key, &Key::Character("a".into()));
        assert_eq!(text, None);
    }

    #[test]
    fn caps_lock_does_not_change_the_shortcut_key() {
        let caps = Modifiers::empty();
        let event = key_event(Press::Down, KEY_A, Keysym::A, Some("A"), caps);
        let keyboard::Event::KeyPressed {
            key,
            modified_key,
            text,
            ..
        } = event
        else {
            panic!("not a press");
        };
        assert_eq!(key, Key::Character("a".into()));
        assert_eq!(modified_key, Key::Character("A".into()));
        assert_eq!(text.as_deref(), Some("A"));
    }

    #[test]
    fn arrows_are_named() {
        let event = key_event(
            Press::Down,
            KEY_LEFT,
            Keysym::Left,
            None,
            Modifiers::empty(),
        );
        assert_eq!(pressed(&event).0, &Key::Named(Named::ArrowLeft));
        assert_eq!(pressed(&event).1, Physical::Code(Code::ArrowLeft));
    }

    #[test]
    fn a_held_key_repeats_and_a_lifted_key_is_released() {
        let held = key_event(
            Press::Repeat,
            KEY_A,
            Keysym::a,
            Some("a"),
            Modifiers::empty(),
        );
        assert!(pressed(&held).3);
        let lifted = key_event(Press::Up, KEY_A, Keysym::a, None, Modifiers::empty());
        assert!(matches!(lifted, keyboard::Event::KeyReleased { .. }));
    }

    #[test]
    fn unknown_keys_keep_their_code() {
        let event = key_event(Press::Down, 240, Keysym::NoSymbol, None, Modifiers::empty());
        let (key, physical, text, _) = pressed(&event);
        assert_eq!(key, &Key::Unidentified);
        assert_eq!(physical, Physical::Unidentified(NativeCode::Xkb(248)));
        assert_eq!(text, None);
    }

    #[test]
    fn every_letter_and_digit_has_its_place() {
        let mut seen = std::collections::HashSet::new();
        for raw in (2..=11).chain(16..=25).chain(30..=38).chain(44..=50) {
            let Physical::Code(code) = physical_key(raw) else {
                panic!("{raw} has no code");
            };
            assert!(seen.insert(code), "{raw} repeats {code:?}");
        }
        assert_eq!(seen.len(), 36);
    }
}
