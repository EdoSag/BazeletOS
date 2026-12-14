//! The lock screen.
//!
//! The compositor starts this program while the session is locked. It takes
//! the session lock at once, asks `authd` (through the compositor, over its
//! standard input) what to show, and collects the PIN on a keypad. When
//! `authd` grants an unlock it gives up the lock and exits. See
//! `docs/adr/0006-lock-screen-passcode.md`.

mod model;
mod view;

use std::{
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::ExitCode,
    time::{Duration, Instant},
};

use control::{Lines, Reply};
use i18n::Locale;
use ui::runtime::{Action, Config, Element, Key, Kind, Program, Role, Tick};

use crate::model::{Clock, Effect, Message, Model};

/// The current local time.
fn now() -> Clock {
    let now = jiff::ZonedDateTime::now();
    Clock {
        hour: now.hour().unsigned_abs(),
        minute: now.minute().unsigned_abs(),
        weekday: now.weekday().to_sunday_zero_offset().unsigned_abs(),
        day: now.day().unsigned_abs(),
        month: now.month().unsigned_abs(),
    }
}

struct LockScreen {
    model: Model,
    control: UnixStream,
    lines: Lines,
}

impl LockScreen {
    fn apply(&mut self, effect: Effect) -> Vec<Action> {
        match effect {
            Effect::None => Vec::new(),
            Effect::Send(request) => {
                if control::send(&self.control, &request.encode()).is_err() {
                    // Without the compositor nothing can be checked.
                    return vec![Action::Exit];
                }
                Vec::new()
            }
            Effect::Unlock => vec![Action::Unlock, Action::Exit],
        }
    }
}

impl Program for LockScreen {
    type Message = Message;

    fn view(&self, _role: Role) -> Element<'_, Message> {
        view::lock(&self.model)
    }

    fn update(&mut self, message: Message) -> Vec<Action> {
        let effect = self.model.update(message);
        self.apply(effect)
    }

    fn key(&mut self, key: Key) -> Vec<Action> {
        let effect = self.model.key(key);
        self.apply(effect)
    }

    fn tick(&mut self) {
        let effect = self.model.tick(now(), Instant::now());
        // A tick only ever asks for the status again.
        let _ = self.apply(effect);
    }

    fn readable(&mut self) -> Vec<Action> {
        let open = self.lines.read_from(&self.control).unwrap_or(false);
        let mut actions = Vec::new();
        loop {
            match self.lines.next_line() {
                Ok(Some(line)) => match Reply::decode(&line) {
                    Some(reply) => {
                        let effect = self.model.reply(reply, Instant::now());
                        actions.extend(self.apply(effect));
                    }
                    None => eprintln!("ignored a line that is not a reply"),
                },
                Ok(None) => break,
                Err(_) => return vec![Action::Exit],
            }
        }
        if !open {
            // The compositor went away. The session stays locked.
            actions.push(Action::Exit);
        }
        actions
    }
}

fn main() -> ExitCode {
    let name = branding::Component::LockScreen.app_id();
    let Some(control) = control::from_stdin() else {
        eprintln!("{name}: standard input must be the compositor's control socket");
        return ExitCode::FAILURE;
    };
    let watch = control
        .set_nonblocking(true)
        .and_then(|()| control.try_clone())
        .map(OwnedFd::from);
    let watch = match watch {
        Ok(watch) => watch,
        Err(error) => {
            eprintln!("{name}: {error}");
            return ExitCode::FAILURE;
        }
    };

    let locale = Locale::from_env(|key| std::env::var(key).ok());
    let mut lock_screen = LockScreen {
        model: Model::new(locale, now(), Instant::now()),
        control,
        lines: Lines::new(),
    };
    if !lock_screen.apply(Effect::Send(Model::start())).is_empty() {
        eprintln!("{name}: could not reach the compositor");
        return ExitCode::FAILURE;
    }

    let config = Config {
        kind: Kind::Lock,
        app_id: name.clone(),
        title: branding::PRODUCT_NAME.to_owned(),
        tick: Some(Tick::Every(Duration::from_secs(1))),
        watch: Some(watch),
        wake: None,
    };
    match ui::runtime::run(lock_screen, config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{name}: {error}");
            ExitCode::FAILURE
        }
    }
}
