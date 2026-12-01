//! The system shell: the home screen.
//!
//! The compositor starts this program, gives it the only connection that may
//! use layer shell, and a control socket as its standard input. The Lock
//! button asks the compositor, over that socket, to lock the session. The
//! lock screen is a separate program (ADR 0006).

mod apps;
mod model;
mod view;

use std::{
    os::unix::net::UnixStream,
    path::Path,
    process::{Child, ExitCode},
    time::Duration,
};

use control::ShellRequest;
use i18n::Locale;
use ui::runtime::{Action, Config, Element, Kind, Program, Role};

use crate::model::{Effect, Message, Model};

struct Shell {
    model: Model,
    /// Apps started from here that have not exited yet.
    children: Vec<Child>,
    /// The socket to the compositor.
    control: Option<UnixStream>,
}

impl Program for Shell {
    type Message = Message;

    fn view(&self, _role: Role) -> Element<'_, Message> {
        view::home(&self.model)
    }

    fn update(&mut self, message: Message) -> Vec<Action> {
        match self.model.update(message) {
            Effect::None => {}
            Effect::Lock => {
                let sent = self.control.as_ref().is_some_and(|control| {
                    control::send(control, &ShellRequest::Lock.encode()).is_ok()
                });
                if !sent {
                    eprintln!("could not ask the compositor to lock");
                }
            }
            Effect::Launch(app) => match apps::launch(&app, self.model.locale) {
                Ok(child) => {
                    self.children.push(child);
                    self.model.launch_failed = false;
                }
                Err(error) => {
                    eprintln!("could not start {}: {error}", app.program.display());
                    self.model.launch_failed = true;
                }
            },
        }
        Vec::new()
    }

    fn tick(&mut self) {
        // Collect apps that exited, so they do not linger as zombies.
        self.children
            .retain_mut(|child| matches!(child.try_wait(), Ok(None)));
    }
}

fn main() -> ExitCode {
    let locale = Locale::from_env(|name| std::env::var(name).ok());
    let own_directory = std::env::current_exe()
        .ok()
        .and_then(|path| path.parent().map(Path::to_path_buf))
        .unwrap_or_default();
    let path = std::env::var_os("PATH").unwrap_or_default();
    let apps = apps::discover(&own_directory, &path, |candidate| candidate.is_file());

    let shell = Shell {
        model: Model::new(locale, apps),
        children: Vec::new(),
        control: control::from_stdin(),
    };
    let config = Config {
        kind: Kind::Home,
        app_id: branding::Component::Shell.app_id(),
        title: branding::PRODUCT_NAME.to_owned(),
        tick: Some(Duration::from_secs(1)),
        watch: None,
    };
    match ui::runtime::run(shell, config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}: {error}", branding::Component::Shell.app_id());
            ExitCode::FAILURE
        }
    }
}
