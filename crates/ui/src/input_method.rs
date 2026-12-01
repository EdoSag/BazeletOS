//! The on-screen keyboard's side of the input method protocol: which text
//! field, if any, the keyboard is typing into.
//!
//! The compositor tells the keyboard about the field in batches: a field
//! became active or stopped being active, what kind of text it takes, then
//! `done`. Only after `done` does any of it count, and the keyboard must
//! quote how many batches it has seen when it types, so the compositor can
//! drop text meant for a field that has since changed. Kept apart from the
//! Wayland code so it can be tested.

use wayland_protocols::wp::text_input::zv3::client::zwp_text_input_v3::{
    ContentHint, ContentPurpose,
};

/// What kind of text a field takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldKind {
    /// Words.
    Text,
    /// Digits only, such as a PIN or a one-time code.
    Digits,
    /// A number, which may have a sign or a decimal point.
    Number,
    /// A phone number.
    Phone,
    /// An email address.
    Email,
    /// A web address.
    Url,
}

/// The text field the keyboard types into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// What kind of text it takes.
    pub kind: FieldKind,
    /// A password, PIN or other secret: the keyboard must not show, keep or
    /// learn what is typed.
    pub secret: bool,
}

impl Field {
    const PLAIN: Self = Self {
        kind: FieldKind::Text,
        secret: false,
    };

    fn from_content_type(hint: ContentHint, purpose: ContentPurpose) -> Self {
        let kind = match purpose {
            ContentPurpose::Digits | ContentPurpose::Pin => FieldKind::Digits,
            ContentPurpose::Number => FieldKind::Number,
            ContentPurpose::Phone => FieldKind::Phone,
            ContentPurpose::Email => FieldKind::Email,
            ContentPurpose::Url => FieldKind::Url,
            _ => FieldKind::Text,
        };
        let secret = matches!(purpose, ContentPurpose::Password | ContentPurpose::Pin)
            || hint.intersects(ContentHint::HiddenText | ContentHint::SensitiveData);
        Self { kind, secret }
    }
}

/// The batch being received, and the field as of the last `done`.
#[derive(Debug, Default)]
pub(crate) struct InputMethodState {
    /// `Some(true)` after `activate`, `Some(false)` after `deactivate`.
    pending_active: Option<bool>,
    pending_field: Option<Field>,
    field: Option<Field>,
    /// How many batches were done. Typed text quotes it.
    serial: u32,
}

impl InputMethodState {
    /// A field got the keyboard. Its kind starts plain until told otherwise.
    pub(crate) fn activate(&mut self) {
        self.pending_active = Some(true);
        self.pending_field = Some(Field::PLAIN);
    }

    /// No field has the keyboard any more.
    pub(crate) fn deactivate(&mut self) {
        self.pending_active = Some(false);
        self.pending_field = None;
    }

    /// What kind of text the field takes.
    pub(crate) fn content_type(&mut self, hint: ContentHint, purpose: ContentPurpose) {
        self.pending_field = Some(Field::from_content_type(hint, purpose));
    }

    /// The batch is complete. Returns the field the keyboard now types
    /// into, if that changed or the field was activated again (the user
    /// asked for the keyboard): `Some(None)` means it should go away.
    pub(crate) fn done(&mut self) -> Option<Option<Field>> {
        self.serial = self.serial.wrapping_add(1);
        let activated = self.pending_active == Some(true);
        let field = match self.pending_active.take() {
            Some(false) => None,
            Some(true) => self.pending_field.take(),
            None if self.field.is_some() => self.pending_field.take().or(self.field),
            None => None,
        };
        self.pending_field = None;
        (activated || field != self.field).then(|| {
            self.field = field;
            field
        })
    }

    /// The field, if one is active.
    pub(crate) fn field(&self) -> Option<Field> {
        self.field
    }

    /// The number of batches done, to quote when typing.
    pub(crate) fn serial(&self) -> u32 {
        self.serial
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_counts_before_done() {
        let mut state = InputMethodState::default();
        state.activate();
        assert_eq!(state.field(), None);
        assert_eq!(state.done(), Some(Some(Field::PLAIN)));
        assert_eq!(state.field(), Some(Field::PLAIN));
        assert_eq!(state.serial(), 1);
    }

    #[test]
    fn a_password_field_is_secret() {
        let mut state = InputMethodState::default();
        state.activate();
        state.content_type(
            ContentHint::HiddenText | ContentHint::SensitiveData,
            ContentPurpose::Password,
        );
        assert_eq!(
            state.done(),
            Some(Some(Field {
                kind: FieldKind::Text,
                secret: true
            }))
        );
    }

    #[test]
    fn a_pin_field_is_digits_and_secret() {
        let mut state = InputMethodState::default();
        state.activate();
        state.content_type(ContentHint::empty(), ContentPurpose::Pin);
        assert_eq!(
            state.done(),
            Some(Some(Field {
                kind: FieldKind::Digits,
                secret: true
            }))
        );
    }

    #[test]
    fn a_changed_kind_is_reported_and_an_unchanged_batch_is_not() {
        let mut state = InputMethodState::default();
        state.activate();
        state.done();
        assert_eq!(state.done(), None, "nothing changed");
        state.content_type(ContentHint::empty(), ContentPurpose::Email);
        assert_eq!(
            state.done(),
            Some(Some(Field {
                kind: FieldKind::Email,
                secret: false
            }))
        );
        assert_eq!(state.serial(), 3, "every batch counts");
    }

    #[test]
    fn activating_the_same_field_again_is_reported() {
        let mut state = InputMethodState::default();
        state.activate();
        state.done();
        state.activate();
        assert_eq!(state.done(), Some(Some(Field::PLAIN)));
    }

    #[test]
    fn deactivating_takes_the_field_away() {
        let mut state = InputMethodState::default();
        state.activate();
        state.done();
        state.deactivate();
        assert_eq!(state.done(), Some(None));
        assert_eq!(state.field(), None);
    }

    #[test]
    fn a_content_type_without_an_active_field_is_ignored() {
        let mut state = InputMethodState::default();
        state.content_type(ContentHint::empty(), ContentPurpose::Email);
        assert_eq!(state.done(), None);
        assert_eq!(state.field(), None);
    }

    #[test]
    fn a_new_field_starts_plain() {
        let mut state = InputMethodState::default();
        state.activate();
        state.content_type(ContentHint::empty(), ContentPurpose::Password);
        state.done();
        state.deactivate();
        state.activate();
        assert_eq!(state.done(), Some(Some(Field::PLAIN)));
    }
}
