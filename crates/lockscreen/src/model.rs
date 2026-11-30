//! What the lock screen knows and how it reacts, apart from drawing.
//!
//! The lock screen never decides anything about the PIN. It collects
//! digits, sends them to `authd` through the compositor, and shows what
//! comes back. Only a grant from `authd` lets it ask for an unlock, and the
//! compositor checks that grant itself.

use std::time::{Duration, Instant};

use control::{MIN_NEW_PIN, Pin, Reply, Request};
use i18n::Locale;
use ui::runtime::Key;

/// The wall-clock time shown above the keypad.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Clock {
    /// Hour, 0 to 23.
    pub hour: u8,
    /// Minute, 0 to 59.
    pub minute: u8,
    /// Day of the week, Sunday is 0.
    pub weekday: u8,
    /// Day of the month, from 1.
    pub day: u8,
    /// Month, January is 1.
    pub month: u8,
}

impl Clock {
    /// The time as `14:05`.
    pub fn time(self) -> String {
        format!("{}:{:02}", self.hour, self.minute)
    }
}

/// Where the lock screen is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Phase {
    /// Waiting for `authd` to say what to ask for.
    Starting,
    /// Asking for the PIN.
    Enter,
    /// First run: asking for a new PIN.
    Choose,
    /// First run: asking for the new PIN again. Holds the first one.
    Confirm(Pin),
    /// A request is on its way.
    Checking,
    /// Too many wrong guesses: no input until then.
    Wait {
        /// When the keypad comes back.
        until: Instant,
    },
    /// The saved PIN cannot be read. The session stays locked.
    Damaged,
}

/// A message under the prompt about what just happened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    /// The PIN was wrong.
    Wrong,
    /// The two new PINs were different.
    PinsDiffer,
    /// The new PIN is too short.
    TooShort,
    /// A request failed on the way.
    Failed,
}

/// Something the user did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Message {
    /// Pressed a digit, 0 to 9.
    Digit(u8),
    /// Pressed Delete.
    Delete,
    /// Pressed OK.
    Confirm,
    /// Pressed the language switch.
    SwitchLanguage,
}

/// What must happen after a message or a reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    /// Nothing outside the model.
    None,
    /// Send this to `authd`.
    Send(Request),
    /// `authd` granted an unlock: give up the lock.
    Unlock,
}

/// The lock screen's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// The interface language.
    pub locale: Locale,
    /// The current time.
    pub clock: Clock,
    /// Where the lock screen is.
    pub phase: Phase,
    /// The digits typed so far. Never shown, only counted.
    pub entry: Pin,
    /// What happened last, if worth saying.
    pub notice: Option<Notice>,
    /// The time the model last saw, for the countdown.
    pub now: Instant,
}

impl Model {
    /// A lock screen that has not heard from `authd` yet.
    pub fn new(locale: Locale, clock: Clock, now: Instant) -> Self {
        Self {
            locale,
            clock,
            phase: Phase::Starting,
            entry: Pin::new(),
            notice: None,
            now,
        }
    }

    /// The first request: what to show.
    pub const fn start() -> Request {
        Request::Status
    }

    /// Whether the keypad takes input now.
    pub const fn accepts_input(&self) -> bool {
        matches!(self.phase, Phase::Enter | Phase::Choose | Phase::Confirm(_))
    }

    /// Seconds left in a wait, rounded up.
    pub fn seconds_left(&self) -> Option<u64> {
        match self.phase {
            Phase::Wait { until } => {
                let left = until.saturating_duration_since(self.now);
                Some(left.as_secs() + u64::from(left.subsec_nanos() > 0))
            }
            _ => None,
        }
    }

    /// A key from a hardware keyboard.
    pub fn key(&mut self, key: Key) -> Effect {
        self.update(match key {
            Key::Digit(digit) => Message::Digit(digit),
            Key::Backspace => Message::Delete,
            Key::Enter => Message::Confirm,
        })
    }

    /// Applies a message and says what to do next.
    pub fn update(&mut self, message: Message) -> Effect {
        if message == Message::SwitchLanguage {
            self.locale = self.locale.next();
            return Effect::None;
        }
        if !self.accepts_input() {
            return Effect::None;
        }
        match message {
            Message::Digit(digit) => {
                if self.entry.push(digit) {
                    self.notice = None;
                }
                Effect::None
            }
            Message::Delete => {
                self.entry.pop();
                Effect::None
            }
            Message::Confirm => self.confirm(),
            Message::SwitchLanguage => Effect::None,
        }
    }

    fn confirm(&mut self) -> Effect {
        if self.entry.is_empty() {
            return Effect::None;
        }
        let entry = std::mem::take(&mut self.entry);
        match std::mem::replace(&mut self.phase, Phase::Checking) {
            Phase::Enter => Effect::Send(Request::Attempt(entry)),
            Phase::Choose if entry.len() < MIN_NEW_PIN => {
                self.phase = Phase::Choose;
                self.notice = Some(Notice::TooShort);
                Effect::None
            }
            Phase::Choose => {
                self.phase = Phase::Confirm(entry);
                self.notice = None;
                Effect::None
            }
            Phase::Confirm(first) if first == entry => Effect::Send(Request::Setup(first)),
            Phase::Confirm(_) => {
                self.phase = Phase::Choose;
                self.notice = Some(Notice::PinsDiffer);
                Effect::None
            }
            other => {
                self.phase = other;
                Effect::None
            }
        }
    }

    /// Applies `authd`'s answer.
    pub fn reply(&mut self, reply: Reply, now: Instant) -> Effect {
        self.now = now;
        self.entry.clear();
        let wait = |seconds| Phase::Wait {
            until: now + Duration::from_secs(seconds),
        };
        match reply {
            Reply::NeedsSetup => {
                if !matches!(self.phase, Phase::Choose | Phase::Confirm(_)) {
                    self.phase = Phase::Choose;
                }
            }
            Reply::Ready => self.phase = Phase::Enter,
            Reply::Wait(seconds) => self.phase = wait(seconds),
            Reply::Wrong(seconds) => {
                self.notice = Some(Notice::Wrong);
                self.phase = if seconds > 0 {
                    wait(seconds)
                } else {
                    Phase::Enter
                };
            }
            Reply::Granted => return Effect::Unlock,
            Reply::TooShort => {
                self.notice = Some(Notice::TooShort);
                self.phase = Phase::Choose;
            }
            Reply::Damaged => {
                self.notice = None;
                self.phase = Phase::Damaged;
            }
            Reply::Failed => {
                // Asked again on the next tick, not at once: if authd is
                // being restarted, an immediate retry would fail again.
                self.notice = Some(Notice::Failed);
                self.phase = Phase::Starting;
            }
        }
        Effect::None
    }

    /// Called every second. Ends a wait that is over.
    pub fn tick(&mut self, clock: Clock, now: Instant) -> Effect {
        self.clock = clock;
        self.now = now;
        match self.phase {
            Phase::Wait { until } if now >= until => {
                self.phase = Phase::Starting;
                Effect::Send(Request::Status)
            }
            Phase::Starting if self.notice == Some(Notice::Failed) => Effect::Send(Request::Status),
            _ => Effect::None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Model {
        Model::new(Locale::En, Clock::default(), Instant::now())
    }

    fn type_digits(model: &mut Model, digits: &str) {
        for digit in digits.bytes() {
            model.update(Message::Digit(digit - b'0'));
        }
    }

    fn pin(text: &str) -> Pin {
        Pin::parse(text).unwrap()
    }

    #[test]
    fn nothing_is_typed_before_authd_answers() {
        let mut model = model();
        type_digits(&mut model, "123");
        assert!(model.entry.is_empty());
        assert_eq!(model.update(Message::Confirm), Effect::None);
    }

    #[test]
    fn entering_the_pin() {
        let mut model = model();
        let now = model.now;
        model.reply(Reply::Ready, now);
        type_digits(&mut model, "1234567");
        model.update(Message::Delete);
        assert_eq!(
            model.update(Message::Confirm),
            Effect::Send(Request::Attempt(pin("123456")))
        );
        assert_eq!(model.phase, Phase::Checking);
        assert!(model.entry.is_empty(), "the digits leave the model");
        // Typing while the guess is checked does nothing.
        type_digits(&mut model, "9");
        assert!(model.entry.is_empty());
        assert_eq!(model.reply(Reply::Granted, now), Effect::Unlock);
    }

    #[test]
    fn an_empty_entry_is_not_sent() {
        let mut model = model();
        let now = model.now;
        model.reply(Reply::Ready, now);
        assert_eq!(model.update(Message::Confirm), Effect::None);
        assert_eq!(model.phase, Phase::Enter);
    }

    #[test]
    fn wrong_then_wait_then_back() {
        let mut model = model();
        let now = model.now;
        model.reply(Reply::Ready, now);
        type_digits(&mut model, "000000");
        model.update(Message::Confirm);
        model.reply(Reply::Wrong(0), now);
        assert_eq!(model.phase, Phase::Enter);
        assert_eq!(model.notice, Some(Notice::Wrong));

        type_digits(&mut model, "000000");
        model.update(Message::Confirm);
        model.reply(Reply::Wrong(30), now);
        assert!(!model.accepts_input());
        assert_eq!(model.seconds_left(), Some(30));
        type_digits(&mut model, "1");
        assert!(model.entry.is_empty());

        let later = now + Duration::from_secs(29);
        assert_eq!(model.tick(Clock::default(), later), Effect::None);
        assert_eq!(model.seconds_left(), Some(1));
        let over = now + Duration::from_secs(30);
        assert_eq!(
            model.tick(Clock::default(), over),
            Effect::Send(Request::Status)
        );
        model.reply(Reply::Ready, over);
        assert!(model.accepts_input());
    }

    #[test]
    fn choosing_the_first_pin() {
        let mut model = model();
        let now = model.now;
        model.reply(Reply::NeedsSetup, now);
        assert_eq!(model.phase, Phase::Choose);

        type_digits(&mut model, "12345");
        assert_eq!(model.update(Message::Confirm), Effect::None);
        assert_eq!(model.notice, Some(Notice::TooShort));
        assert_eq!(model.phase, Phase::Choose);

        type_digits(&mut model, "135790");
        model.update(Message::Confirm);
        assert!(matches!(model.phase, Phase::Confirm(_)));
        type_digits(&mut model, "135791");
        model.update(Message::Confirm);
        assert_eq!(model.notice, Some(Notice::PinsDiffer));
        assert_eq!(model.phase, Phase::Choose);

        type_digits(&mut model, "135790");
        model.update(Message::Confirm);
        type_digits(&mut model, "135790");
        assert_eq!(
            model.update(Message::Confirm),
            Effect::Send(Request::Setup(pin("135790")))
        );
        assert_eq!(model.reply(Reply::Granted, now), Effect::Unlock);
    }

    #[test]
    fn a_damaged_pin_locks_the_keypad() {
        let mut model = model();
        let now = model.now;
        model.reply(Reply::Damaged, now);
        assert!(!model.accepts_input());
        type_digits(&mut model, "1");
        assert_eq!(model.update(Message::Confirm), Effect::None);
    }

    #[test]
    fn a_failure_asks_again_every_tick_until_answered() {
        let mut model = model();
        let now = model.now;
        model.reply(Reply::Ready, now);
        type_digits(&mut model, "123456");
        model.update(Message::Confirm);
        assert_eq!(model.phase, Phase::Checking);
        // authd went away before answering.
        assert_eq!(model.reply(Reply::Failed, now), Effect::None);
        assert_eq!(model.notice, Some(Notice::Failed));
        assert!(!model.accepts_input());
        let later = now + Duration::from_secs(1);
        let status = Effect::Send(Request::Status);
        assert_eq!(model.tick(Clock::default(), later), status);
        assert_eq!(model.tick(Clock::default(), later), status);
        model.reply(Reply::Ready, later);
        assert!(model.accepts_input());
        assert_eq!(model.tick(Clock::default(), later), Effect::None);
    }

    #[test]
    fn hardware_keys() {
        let mut model = model();
        let now = model.now;
        model.reply(Reply::Ready, now);
        for key in [Key::Digit(4), Key::Digit(2), Key::Digit(7), Key::Backspace] {
            model.key(key);
        }
        assert_eq!(
            model.key(Key::Enter),
            Effect::Send(Request::Attempt(pin("42")))
        );
    }

    #[test]
    fn the_language_switch_works_while_waiting() {
        let mut model = model();
        let now = model.now;
        model.reply(Reply::Wait(60), now);
        model.update(Message::SwitchLanguage);
        assert_eq!(model.locale, Locale::He);
    }
}
