//! Asks the compositor for the on-screen keyboard when a text field wants
//! text, and turns what the keyboard types into the toolkit's events.
//!
//! The toolkit says, each time a screen is drawn, whether a text field has
//! focus, where its cursor is and whether it holds a secret. This keeps the
//! compositor told through `text-input-v3`, sending only what changed, and
//! collects the text the keyboard sends until the compositor says a batch
//! is complete. Kept apart from the Wayland code so it can be tested.

use iced_core::{
    Rectangle,
    input_method::{self, InputMethod, Purpose},
};

/// What the compositor should know about the text field with focus.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Wanted {
    pub purpose: Purpose,
    /// Where the cursor is, in surface coordinates, so the keyboard does
    /// not cover it.
    pub cursor: (i32, i32, i32, i32),
}

impl Wanted {
    /// What a screen's input method request asks of the compositor.
    pub(crate) fn from_request(request: &InputMethod) -> Option<Self> {
        match request {
            InputMethod::Disabled => None,
            InputMethod::Enabled {
                cursor, purpose, ..
            } => Some(Self {
                purpose: *purpose,
                cursor: whole(*cursor),
            }),
        }
    }
}

fn whole(rectangle: Rectangle) -> (i32, i32, i32, i32) {
    (
        rectangle.x.round() as i32,
        rectangle.y.round() as i32,
        rectangle.width.round().max(1.0) as i32,
        rectangle.height.round().max(1.0) as i32,
    )
}

/// One request to send, in order, followed by a commit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Request {
    Enable,
    Disable,
    /// The field's purpose. Secret fields are marked both as passwords and
    /// as sensitive, so the keyboard neither shows nor learns them.
    ContentType(Purpose),
    CursorRectangle(i32, i32, i32, i32),
}

/// The text input state the compositor was last told, and the keyboard's
/// text waiting for the end of its batch.
#[derive(Debug, Default)]
pub(crate) struct TextInput {
    /// What the compositor was last told; `None` while disabled.
    sent: Option<Wanted>,
    preedit: Option<(String, Option<std::ops::Range<usize>>)>,
    commit: Option<String>,
}

impl TextInput {
    /// The requests that bring the compositor from what it was last told to
    /// `wanted`. Empty when nothing changed. A commit follows them.
    pub(crate) fn update(&mut self, wanted: Option<Wanted>) -> Vec<Request> {
        if wanted == self.sent {
            return Vec::new();
        }
        let requests = match (&self.sent, &wanted) {
            (_, None) => vec![Request::Disable],
            // A field of another kind is another field. The protocol lets
            // a compositor ignore a new content type without a new enable,
            // and a password field must never keep the hints of the field
            // before it, so the field is enabled again.
            (None, Some(new)) => enable(new),
            (Some(old), Some(new)) if old.purpose != new.purpose => enable(new),
            (Some(old), Some(new)) => {
                if old.cursor != new.cursor {
                    vec![cursor(new)]
                } else {
                    Vec::new()
                }
            }
        };
        self.sent = wanted;
        requests
    }

    /// The surface lost the keyboard: the compositor forgets the field, so
    /// the next field must be enabled again.
    pub(crate) fn left(&mut self) {
        self.sent = None;
        self.preedit = None;
        self.commit = None;
    }

    /// The next update enables text input again even if nothing changed,
    /// so a hidden keyboard comes back.
    pub(crate) fn ask_again(&mut self) {
        self.sent = None;
    }

    /// The keyboard is composing text that is not typed yet.
    pub(crate) fn preedit(&mut self, text: Option<String>, begin: i32, end: i32) {
        let cursor = (begin >= 0 && end >= begin).then_some(begin as usize..end as usize);
        self.preedit = Some((text.unwrap_or_default(), cursor));
    }

    /// The keyboard typed text.
    pub(crate) fn commit(&mut self, text: Option<String>) {
        self.commit = Some(text.unwrap_or_default());
    }

    /// The compositor finished a batch: the toolkit events for it, in the
    /// order the protocol gives (the composing text is replaced by what was
    /// typed, then new composing text is shown).
    pub(crate) fn done(&mut self) -> Vec<input_method::Event> {
        let mut events = Vec::new();
        let preedit = self.preedit.take();
        if let Some(text) = self.commit.take().filter(|text| !text.is_empty()) {
            events.push(input_method::Event::Preedit(String::new(), None));
            events.push(input_method::Event::Commit(text));
        }
        if let Some((text, cursor)) = preedit {
            events.push(input_method::Event::Preedit(text, cursor));
        }
        events
    }
}

fn enable(wanted: &Wanted) -> Vec<Request> {
    vec![
        Request::Enable,
        Request::ContentType(wanted.purpose),
        cursor(wanted),
    ]
}

fn cursor(wanted: &Wanted) -> Request {
    let (x, y, width, height) = wanted.cursor;
    Request::CursorRectangle(x, y, width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn field(purpose: Purpose, x: f32) -> Option<Wanted> {
        Wanted::from_request(&InputMethod::Enabled {
            cursor: Rectangle::new(
                iced_core::Point::new(x, 10.0),
                iced_core::Size::new(1.0, 20.0),
            ),
            purpose,
            preedit: None,
        })
    }

    #[test]
    fn focusing_a_field_enables_text_input_once() {
        let mut text_input = TextInput::default();
        assert_eq!(
            text_input.update(field(Purpose::Normal, 5.0)),
            vec![
                Request::Enable,
                Request::ContentType(Purpose::Normal),
                Request::CursorRectangle(5, 10, 1, 20)
            ]
        );
        assert!(text_input.update(field(Purpose::Normal, 5.0)).is_empty());
    }

    #[test]
    fn a_moving_cursor_sends_only_the_cursor() {
        let mut text_input = TextInput::default();
        text_input.update(field(Purpose::Normal, 5.0));
        assert_eq!(
            text_input.update(field(Purpose::Normal, 12.0)),
            vec![Request::CursorRectangle(12, 10, 1, 20)]
        );
    }

    #[test]
    fn moving_to_a_password_field_enables_it_afresh() {
        let mut text_input = TextInput::default();
        text_input.update(field(Purpose::Normal, 5.0));
        assert_eq!(
            text_input.update(field(Purpose::Secure, 5.0)),
            vec![
                Request::Enable,
                Request::ContentType(Purpose::Secure),
                Request::CursorRectangle(5, 10, 1, 20)
            ]
        );
    }

    #[test]
    fn losing_focus_disables_and_the_next_field_enables_again() {
        let mut text_input = TextInput::default();
        text_input.update(field(Purpose::Normal, 5.0));
        assert_eq!(text_input.update(None), vec![Request::Disable]);
        assert!(text_input.update(None).is_empty());
        text_input.update(field(Purpose::Normal, 5.0));
        text_input.left();
        assert_eq!(
            text_input.update(field(Purpose::Normal, 5.0)).first(),
            Some(&Request::Enable)
        );
    }

    #[test]
    fn asking_again_enables_the_same_field_again() {
        let mut text_input = TextInput::default();
        text_input.update(field(Purpose::Normal, 5.0));
        text_input.ask_again();
        assert_eq!(
            text_input.update(field(Purpose::Normal, 5.0)).first(),
            Some(&Request::Enable)
        );
    }

    #[test]
    fn typed_text_arrives_when_the_batch_is_done() {
        let mut text_input = TextInput::default();
        text_input.commit(Some("שלום".into()));
        text_input.preedit(Some("a".into()), 1, 1);
        assert_eq!(
            text_input.done(),
            vec![
                input_method::Event::Preedit(String::new(), None),
                input_method::Event::Commit("שלום".into()),
                input_method::Event::Preedit("a".into(), Some(1..1)),
            ]
        );
        assert!(text_input.done().is_empty(), "a batch is used once");
    }

    #[test]
    fn a_hidden_preedit_cursor_is_none() {
        let mut text_input = TextInput::default();
        text_input.preedit(Some("x".into()), -1, -1);
        assert_eq!(
            text_input.done(),
            vec![input_method::Event::Preedit("x".into(), None)]
        );
    }
}
