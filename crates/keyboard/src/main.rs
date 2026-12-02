//! The on-screen keyboard.
//!
//! The compositor starts this program and gives it the only connection that
//! may be an input method (ADR 0009). It shows itself along the bottom edge
//! while a text field wants text, and types into that field. Keys that are
//! not text, such as Backspace and Enter, go to the compositor over the
//! control socket on standard input, and the compositor presses them in the
//! app, never while the session is locked.
//!
//! It keeps nothing and sends nothing anywhere else: no prediction, no
//! learning and no settings yet.

mod layout;
mod model;
mod view;

use std::{os::unix::net::UnixStream, process::ExitCode};

use control::KeyboardRequest;
use i18n::Locale;
use ui::runtime::{Action, Config, Element, Field, Kind, Program, Role};

use crate::model::{Effect, Message, Model};

struct Keyboard {
    model: Model,
    /// The socket to the compositor.
    control: Option<UnixStream>,
}

impl Program for Keyboard {
    type Message = Message;

    fn view(&self, _role: Role) -> Element<'_, Message> {
        view::keyboard(&self.model)
    }

    fn update(&mut self, message: Message) -> Vec<Action> {
        match self.model.update(message) {
            Effect::None => Vec::new(),
            Effect::Type(text) => vec![Action::Type(text)],
            Effect::Hide => vec![Action::HideKeyboard],
            Effect::Press(key) => {
                let request = KeyboardRequest::Press(key);
                let sent = self
                    .control
                    .as_ref()
                    .is_some_and(|control| control::send(control, &request.encode()).is_ok());
                if !sent {
                    eprintln!("could not ask the compositor to press {key:?}");
                }
                Vec::new()
            }
        }
    }

    fn text_field(&mut self, field: Option<Field>) {
        self.model.set_field(field);
    }
}

fn main() -> ExitCode {
    let id = branding::Component::Keyboard.app_id();
    let locale = Locale::from_env(|name| std::env::var(name).ok());
    let model = match Model::new(locale) {
        Ok(model) => model,
        Err(error) => {
            eprintln!("{id}: a layout is broken: {error}");
            return ExitCode::FAILURE;
        }
    };
    // Without a control socket (run by hand) the keyboard still types text,
    // but Backspace, Enter and the arrows do nothing.
    let control = control::from_stdin();
    if let Some(control) = &control
        && let Err(error) = control.set_nonblocking(true)
    {
        eprintln!("{id}: cannot use the control socket: {error}");
    }
    let config = Config {
        kind: Kind::Keyboard,
        app_id: id.clone(),
        title: id.clone(),
        tick: None,
        watch: None,
        wake: None,
    };
    match ui::runtime::run(Keyboard { model, control }, config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{id}: {error}");
            ExitCode::FAILURE
        }
    }
}
