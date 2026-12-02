//! Messages between the compositor and the system programs it starts.
//!
//! The compositor starts `authd`, the lock screen and the shell, and gives
//! each one end of a Unix socket pair as its standard input. Which socket a
//! program holds is what it may do: apps never get one. See
//! `docs/adr/0006-lock-screen-passcode.md`.
//!
//! Messages are short lines of ASCII text. The lock screen sends a
//! [`Request`], the compositor passes it to `authd`, and `authd`'s [`Reply`]
//! comes back the same way. The shell can only send [`ShellRequest`]s, and
//! the compositor tells it about open apps with [`ShellNotice`]s. The
//! on-screen keyboard can only send [`KeyboardRequest`]s.

use std::{
    io::{self, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
};

use zeroize::{Zeroize, Zeroizing};

/// The longest line any side accepts, newline included. Longer input is a
/// broken or hostile peer, and the connection is dropped.
pub const MAX_LINE: usize = 64;

/// The fewest digits a new PIN may have.
pub const MIN_NEW_PIN: usize = 6;

/// The most digits a PIN may have.
pub const MAX_PIN: usize = 16;

/// A PIN: only the digits 0 to 9, at most [`MAX_PIN`] of them.
///
/// The digits are wiped from memory when the value is dropped. `Debug`
/// never prints them.
#[derive(Clone, PartialEq, Eq, Default)]
pub struct Pin(Zeroizing<String>);

impl Pin {
    /// An empty PIN, for typing into.
    #[must_use]
    pub fn new() -> Self {
        Self(Zeroizing::new(String::with_capacity(MAX_PIN)))
    }

    /// Reads a PIN. `None` if it is empty, too long, or not all digits.
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let valid =
            !text.is_empty() && text.len() <= MAX_PIN && text.bytes().all(|b| b.is_ascii_digit());
        valid.then(|| {
            let mut pin = Self::new();
            pin.0.push_str(text);
            pin
        })
    }

    /// Adds a digit at the end. Returns `false`, and changes nothing, if the
    /// PIN is full or `digit` is not 0 to 9.
    pub fn push(&mut self, digit: u8) -> bool {
        if digit > 9 || self.0.len() >= MAX_PIN {
            return false;
        }
        self.0.push(char::from(b'0' + digit));
        true
    }

    /// Removes the last digit.
    pub fn pop(&mut self) {
        // A digit is one byte, so this never splits a character.
        self.0.pop();
    }

    /// Removes every digit.
    pub fn clear(&mut self) {
        self.0.zeroize();
    }

    /// How many digits there are.
    #[must_use]
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Whether there are no digits.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The digits as bytes, for hashing.
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        self.0.as_bytes()
    }

    fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Debug for Pin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Pin({} digits)", self.len())
    }
}

/// What the lock screen asks `authd`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    /// What should the lock screen show?
    Status,
    /// Is this the PIN?
    Attempt(Pin),
    /// Set the first PIN. Refused once a PIN exists.
    Setup(Pin),
}

impl Request {
    /// The request as one line, newline included.
    #[must_use]
    pub fn encode(&self) -> Zeroizing<String> {
        let mut line = Zeroizing::new(String::with_capacity(MAX_LINE));
        match self {
            Self::Status => line.push_str("status"),
            Self::Attempt(pin) => {
                line.push_str("attempt ");
                line.push_str(pin.as_str());
            }
            Self::Setup(pin) => {
                line.push_str("setup ");
                line.push_str(pin.as_str());
            }
        }
        line.push('\n');
        line
    }

    /// Reads a line without its newline. `None` if it is not a request.
    #[must_use]
    pub fn decode(line: &str) -> Option<Self> {
        match line.split_once(' ') {
            None if line == "status" => Some(Self::Status),
            Some(("attempt", pin)) => Pin::parse(pin).map(Self::Attempt),
            Some(("setup", pin)) => Pin::parse(pin).map(Self::Setup),
            _ => None,
        }
    }
}

/// What `authd` answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    /// No PIN has been set: ask for a new one.
    NeedsSetup,
    /// Ask for the PIN.
    Ready,
    /// Too many wrong guesses: try again after this many seconds.
    Wait(u64),
    /// Wrong PIN. If the number is not zero, wait that many seconds.
    Wrong(u64),
    /// The PIN was right (or the first PIN was saved). The compositor will
    /// accept one unlock.
    Granted,
    /// The new PIN has fewer than [`MIN_NEW_PIN`] digits.
    TooShort,
    /// The stored credential cannot be read. The session stays locked.
    Damaged,
    /// Something failed on the way, such as saving a file. Nothing was
    /// checked; try again.
    Failed,
}

impl Reply {
    /// The reply as one line, newline included.
    #[must_use]
    pub fn encode(self) -> String {
        let mut line = match self {
            Self::NeedsSetup => "needs-setup".to_owned(),
            Self::Ready => "ready".to_owned(),
            Self::Wait(seconds) => format!("wait {seconds}"),
            Self::Wrong(seconds) => format!("wrong {seconds}"),
            Self::Granted => "granted".to_owned(),
            Self::TooShort => "too-short".to_owned(),
            Self::Damaged => "damaged".to_owned(),
            Self::Failed => "failed".to_owned(),
        };
        line.push('\n');
        line
    }

    /// Reads a line without its newline. `None` if it is not a reply.
    #[must_use]
    pub fn decode(line: &str) -> Option<Self> {
        let seconds = |text: &str| text.parse::<u64>().ok();
        match line.split_once(' ') {
            Some(("wait", n)) => seconds(n).map(Self::Wait),
            Some(("wrong", n)) => seconds(n).map(Self::Wrong),
            Some(_) => None,
            None => match line {
                "needs-setup" => Some(Self::NeedsSetup),
                "ready" => Some(Self::Ready),
                "granted" => Some(Self::Granted),
                "too-short" => Some(Self::TooShort),
                "damaged" => Some(Self::Damaged),
                "failed" => Some(Self::Failed),
                _ => None,
            },
        }
    }
}

/// Identifies an open app window. The compositor hands these out; they are
/// not reused while the compositor runs.
pub type AppId = u32;

/// What the shell may ask the compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellRequest {
    /// Lock the session.
    Lock,
    /// Show the home screen. Open apps keep running behind it.
    Home,
    /// Bring this app to the front.
    Show(AppId),
    /// Ask this app to close.
    Close(AppId),
}

impl ShellRequest {
    /// The request as one line, newline included.
    #[must_use]
    pub fn encode(self) -> String {
        match self {
            Self::Lock => "lock\n".to_owned(),
            Self::Home => "home\n".to_owned(),
            Self::Show(id) => format!("show {id}\n"),
            Self::Close(id) => format!("close {id}\n"),
        }
    }

    /// Reads a line without its newline. `None` if it is not a request.
    #[must_use]
    pub fn decode(line: &str) -> Option<Self> {
        let id = strict_number::<AppId>;
        match line.split_once(' ') {
            None => match line {
                "lock" => Some(Self::Lock),
                "home" => Some(Self::Home),
                _ => None,
            },
            Some(("show", n)) => id(n).map(Self::Show),
            Some(("close", n)) => id(n).map(Self::Close),
            Some(_) => None,
        }
    }
}

/// A key the on-screen keyboard cannot type as text: the compositor
/// presses it on the app's behalf, never while the session is locked
/// (ADR 0009).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditKey {
    /// Delete the character before the cursor.
    Backspace,
    /// Confirm, or start a new line.
    Enter,
    /// Move the cursor one character left.
    Left,
    /// Move the cursor one character right.
    Right,
    /// Move the cursor one line up.
    Up,
    /// Move the cursor one line down.
    Down,
}

impl EditKey {
    const NAMES: [(Self, &'static str); 6] = [
        (Self::Backspace, "backspace"),
        (Self::Enter, "enter"),
        (Self::Left, "left"),
        (Self::Right, "right"),
        (Self::Up, "up"),
        (Self::Down, "down"),
    ];

    fn name(self) -> &'static str {
        Self::NAMES
            .iter()
            .find(|(key, _)| *key == self)
            .map_or("", |(_, name)| name)
    }

    /// The key's Linux input event code, the same on every keyboard layout.
    #[must_use]
    pub const fn evdev_code(self) -> u32 {
        // Values from linux/input-event-codes.h.
        match self {
            Self::Backspace => 14,
            Self::Enter => 28,
            Self::Up => 103,
            Self::Left => 105,
            Self::Right => 106,
            Self::Down => 108,
        }
    }
}

/// What the on-screen keyboard may ask the compositor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyboardRequest {
    /// Press and release this key in the app that has the keyboard.
    Press(EditKey),
}

impl KeyboardRequest {
    /// The request as one line, newline included.
    #[must_use]
    pub fn encode(self) -> String {
        match self {
            Self::Press(key) => format!("press {}\n", key.name()),
        }
    }

    /// Reads a line without its newline. `None` if it is not a request.
    #[must_use]
    pub fn decode(line: &str) -> Option<Self> {
        let name = line.strip_prefix("press ")?;
        EditKey::NAMES
            .iter()
            .find(|(_, known)| *known == name)
            .map(|(key, _)| Self::Press(*key))
    }
}

/// Reads a number written the one way `encode` writes it: digits only, no
/// sign, no leading zero.
fn strict_number<T: std::str::FromStr>(text: &str) -> Option<T> {
    let plain = !text.is_empty()
        && text.bytes().all(|b| b.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    plain.then(|| text.parse().ok()).flatten()
}

/// One open app, as the compositor tells the shell about it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppEntry {
    /// Which app.
    pub id: AppId,
    /// Whether it is the one on screen.
    pub shown: bool,
    /// Its window title, made safe to show: no control characters, and
    /// short enough to fit on one line of this protocol.
    pub title: String,
}

/// What the compositor tells the shell.
///
/// The list of open apps is sent whole whenever it changes: one
/// [`ShellNotice::App`] per app, most recently used first, then
/// [`ShellNotice::End`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellNotice {
    /// One open app.
    App(AppEntry),
    /// The end of the list.
    End,
}

impl ShellNotice {
    /// The notice as one line, newline included, never longer than
    /// [`MAX_LINE`]. A title that does not fit is cut at a character
    /// boundary.
    #[must_use]
    pub fn encode(&self) -> String {
        match self {
            Self::End => "end\n".to_owned(),
            Self::App(entry) => {
                let mut line = format!("app {} {} ", entry.id, u8::from(entry.shown));
                let room = MAX_LINE - 1 - line.len();
                line.push_str(&safe_title(&entry.title, room));
                line.push('\n');
                line
            }
        }
    }

    /// Reads a line without its newline. `None` if it is not a notice.
    #[must_use]
    pub fn decode(line: &str) -> Option<Self> {
        if line == "end" {
            return Some(Self::End);
        }
        let rest = line.strip_prefix("app ")?;
        let (id, rest) = rest.split_once(' ')?;
        let (shown, title) = rest.split_once(' ')?;
        let shown = match shown {
            "0" => false,
            "1" => true,
            _ => return None,
        };
        Some(Self::App(AppEntry {
            id: strict_number(id)?,
            shown,
            title: safe_title(title, MAX_LINE),
        }))
    }
}

/// A window title made safe to send and show: control characters such as
/// newlines and tabs become spaces, the bidi embedding, override and
/// isolate characters are dropped, and the text is cut to at most
/// `max_bytes` at a character boundary. Without those bidi characters a
/// title cannot break out of the isolation the shell wraps it in, nor
/// reorder the text around it.
#[must_use]
pub fn safe_title(title: &str, max_bytes: usize) -> String {
    let mut safe = String::with_capacity(max_bytes.min(title.len()));
    for c in title.chars() {
        let bidi_control = matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if bidi_control {
            continue;
        }
        let c = if c.is_control() { ' ' } else { c };
        if safe.len() + c.len_utf8() > max_bytes {
            break;
        }
        safe.push(c);
    }
    safe
}

/// The peer sent a line longer than [`MAX_LINE`] or not valid UTF-8.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadLine;

/// Collects bytes from a socket and splits them into lines.
///
/// The buffer is wiped when it is dropped and after each line, since lines
/// may hold a PIN.
#[derive(Default)]
pub struct Lines {
    buffer: Zeroizing<Vec<u8>>,
}

impl Lines {
    /// An empty buffer.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds bytes that were read.
    pub fn push(&mut self, bytes: &[u8]) {
        self.buffer.extend_from_slice(bytes);
    }

    /// Takes the next whole line, without its newline.
    ///
    /// `Ok(None)` means no whole line yet. `Err` means the peer broke the
    /// rules and should be cut off.
    pub fn next_line(&mut self) -> Result<Option<Zeroizing<String>>, BadLine> {
        let Some(end) = self.buffer.iter().position(|&b| b == b'\n') else {
            return if self.buffer.len() >= MAX_LINE {
                Err(BadLine)
            } else {
                Ok(None)
            };
        };
        if end >= MAX_LINE {
            return Err(BadLine);
        }
        let line = std::str::from_utf8(&self.buffer[..end])
            .map(|text| Zeroizing::new(text.to_owned()))
            .map_err(|_| BadLine);
        let rest = self.buffer[end + 1..].to_vec();
        self.buffer.zeroize();
        self.buffer.extend_from_slice(&rest);
        line.map(Some)
    }

    /// Reads what is available from a non-blocking socket.
    ///
    /// Returns `Ok(false)` when the peer closed the connection.
    pub fn read_from(&mut self, mut stream: &UnixStream) -> io::Result<bool> {
        let mut chunk = Zeroizing::new([0u8; MAX_LINE]);
        loop {
            match stream.read(&mut chunk[..]) {
                Ok(0) => return Ok(false),
                Ok(n) => self.push(&chunk[..n]),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(true),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }
}

/// Writes one whole line.
///
/// Lines are short, far below a socket's buffer, so a non-blocking socket
/// takes them in one go unless the peer has stopped reading.
pub fn send(mut stream: &UnixStream, line: &str) -> io::Result<()> {
    stream.write_all(line.as_bytes())
}

/// This program's control socket: its standard input, as the compositor set
/// it up. `None` if standard input is not a socket.
#[must_use]
pub fn from_stdin() -> Option<UnixStream> {
    let fd = io::stdin().as_fd().try_clone_to_owned().ok()?;
    let stream = UnixStream::from(fd);
    // A socket has a peer; a terminal or a file does not.
    stream.peer_addr().ok()?;
    Some(stream)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_hold_only_digits() {
        assert!(Pin::parse("123456").is_some());
        assert!(Pin::parse("").is_none());
        assert!(Pin::parse("12a4").is_none());
        assert!(Pin::parse("１２３").is_none(), "full-width digits");
        assert!(Pin::parse(&"1".repeat(MAX_PIN)).is_some());
        assert!(Pin::parse(&"1".repeat(MAX_PIN + 1)).is_none());
    }

    #[test]
    fn typing_a_pin() {
        let mut pin = Pin::new();
        assert!(pin.push(4));
        assert!(pin.push(2));
        assert!(!pin.push(10));
        assert_eq!(pin.as_bytes(), b"42");
        pin.pop();
        assert_eq!(pin.as_bytes(), b"4");
        pin.clear();
        assert!(pin.is_empty());
        for _ in 0..MAX_PIN {
            assert!(pin.push(1));
        }
        assert!(!pin.push(1));
    }

    #[test]
    fn debug_never_shows_the_digits() {
        let pin = Pin::parse("987654").expect("valid");
        assert_eq!(format!("{pin:?}"), "Pin(6 digits)");
        let request = Request::Attempt(pin);
        assert!(!format!("{request:?}").contains("987654"));
    }

    #[test]
    fn requests_round_trip() {
        let pin = Pin::parse("0123456789").expect("valid");
        for request in [
            Request::Status,
            Request::Attempt(pin.clone()),
            Request::Setup(pin),
        ] {
            let line = request.encode();
            let line = line.strip_suffix('\n').expect("ends in a newline");
            assert!(line.len() < MAX_LINE);
            assert_eq!(Request::decode(line), Some(request));
        }
    }

    #[test]
    fn bad_requests_are_refused() {
        for line in [
            "",
            "status ",
            "attempt",
            "attempt ",
            "attempt 12 34",
            "setup x",
            "lock",
            "granted",
        ] {
            assert_eq!(Request::decode(line), None, "{line:?}");
        }
    }

    #[test]
    fn replies_round_trip() {
        for reply in [
            Reply::NeedsSetup,
            Reply::Ready,
            Reply::Wait(30),
            Reply::Wrong(0),
            Reply::Wrong(3600),
            Reply::Granted,
            Reply::TooShort,
            Reply::Damaged,
            Reply::Failed,
        ] {
            let line = reply.encode();
            assert_eq!(Reply::decode(line.trim_end()), Some(reply));
        }
        assert_eq!(Reply::decode("wait -1"), None);
        assert_eq!(Reply::decode("granted now"), None);
    }

    #[test]
    fn shell_requests_round_trip() {
        for request in [
            ShellRequest::Lock,
            ShellRequest::Home,
            ShellRequest::Show(0),
            ShellRequest::Show(42),
            ShellRequest::Close(u32::MAX),
        ] {
            let line = request.encode();
            assert!(line.len() <= MAX_LINE);
            assert_eq!(ShellRequest::decode(line.trim_end()), Some(request));
        }
    }

    #[test]
    fn the_shell_cannot_unlock_or_send_odd_numbers() {
        for bad in [
            "show", "show ", "show -1", "show +1", "show 01", "show 1 2", "show x",
        ] {
            assert_eq!(ShellRequest::decode(bad), None, "{bad:?}");
        }
        assert_eq!(ShellRequest::decode("show 4294967296"), None, "too large");
        assert_eq!(ShellRequest::decode("unlock"), None);
        assert_eq!(ShellRequest::decode("granted"), None);
    }

    #[test]
    fn app_notices_round_trip() {
        let entry = AppEntry {
            id: 7,
            shown: true,
            title: "About BazeletOS".to_owned(),
        };
        let line = ShellNotice::App(entry.clone()).encode();
        assert_eq!(line, "app 7 1 About BazeletOS\n");
        assert_eq!(
            ShellNotice::decode(line.trim_end()),
            Some(ShellNotice::App(entry))
        );
        assert_eq!(ShellNotice::decode("end"), Some(ShellNotice::End));
        assert_eq!(ShellNotice::decode("app 7 2 x"), None);
        assert_eq!(ShellNotice::decode("app 07 1 x"), None);
        assert_eq!(ShellNotice::decode("app 7 1"), None);
    }

    #[test]
    fn long_and_hostile_titles_are_made_safe() {
        let entry = AppEntry {
            id: u32::MAX,
            shown: false,
            title: format!("evil\nlock\r\t{}", "א".repeat(100)),
        };
        let line = ShellNotice::App(entry).encode();
        assert!(line.len() <= MAX_LINE, "{} bytes", line.len());
        assert_eq!(line.matches('\n').count(), 1, "only the final newline");
        let Some(ShellNotice::App(decoded)) = ShellNotice::decode(line.trim_end()) else {
            panic!("the line decodes");
        };
        assert!(decoded.title.starts_with("evil lock  א"));
        assert!(decoded.title.chars().all(|c| !c.is_control()));
        let mut lines = Lines::new();
        lines.push(line.as_bytes());
        assert!(lines.next_line().is_ok(), "fits the line limit");
    }

    #[test]
    fn titles_are_cut_at_character_boundaries() {
        assert_eq!(safe_title("אבג", 5), "אב");
        assert_eq!(safe_title("abc", 3), "abc");
        assert_eq!(safe_title("abc", 0), "");
    }

    #[test]
    fn titles_cannot_carry_bidi_overrides_or_isolates() {
        let title = "a\u{202e}b\u{2069}c\u{2066}d\u{200f}e";
        assert_eq!(safe_title(title, 64), "abcd\u{200f}e", "marks are kept");
    }

    #[test]
    fn lines_are_split_and_limited() {
        let mut lines = Lines::new();
        lines.push(b"status\natt");
        assert_eq!(
            lines.next_line().unwrap().as_deref().map(String::as_str),
            Some("status")
        );
        assert_eq!(lines.next_line(), Ok(None));
        lines.push(b"empt 12\n");
        assert_eq!(
            lines.next_line().unwrap().as_deref().map(String::as_str),
            Some("attempt 12")
        );

        let mut long = Lines::new();
        long.push(&[b'1'; MAX_LINE]);
        assert_eq!(long.next_line(), Err(BadLine));

        let mut binary = Lines::new();
        binary.push(&[0xff, b'\n']);
        assert_eq!(binary.next_line(), Err(BadLine));
    }

    #[test]
    fn lines_travel_over_a_socket() {
        let (a, b) = UnixStream::pair().expect("socket pair");
        b.set_nonblocking(true).expect("non-blocking");
        send(&a, &Request::Status.encode()).expect("send");
        let mut lines = Lines::new();
        assert!(lines.read_from(&b).expect("read"));
        assert_eq!(
            lines.next_line().unwrap().as_deref().map(String::as_str),
            Some("status")
        );
        drop(a);
        assert!(!lines.read_from(&b).expect("read after close"));
    }

    #[test]
    fn keyboard_requests_round_trip_and_nothing_else_is_one() {
        for (key, _) in EditKey::NAMES {
            let request = KeyboardRequest::Press(key);
            let line = request.encode();
            assert!(line.len() <= MAX_LINE);
            assert_eq!(
                KeyboardRequest::decode(line.trim_end_matches('\n')),
                Some(request)
            );
        }
        for bad in [
            "press",
            "press ",
            "press a",
            "press Enter",
            "lock",
            "press enter x",
        ] {
            assert_eq!(KeyboardRequest::decode(bad), None, "{bad:?}");
        }
    }
}
