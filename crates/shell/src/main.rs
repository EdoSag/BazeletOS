//! The system shell: the home screen, the status bar along the top edge and
//! the bar along the bottom edge.
//!
//! The compositor starts this program, gives it the only connection that may
//! use layer shell, and a control socket as its standard input. Over that
//! socket the shell asks the compositor to lock the session, go home, or
//! show or close an app, and hears which apps are open (ADR 0007). The lock
//! screen is a separate program (ADR 0006).
//!
//! The battery and the network on the status bar come from the power and
//! network services over D-Bus (ADR 0011). A thread follows them and wakes
//! the screen when they say something new.

mod apps;
mod model;
mod view;

use std::{
    io::{Read, Write},
    os::{fd::OwnedFd, unix::net::UnixStream},
    path::Path,
    process::{Child, ExitCode},
    sync::mpsc::{Receiver, channel},
    time::Duration,
};

use control::{AppEntry, Lines, ShellNotice};
use i18n::Locale;
use services::{Bus, client::Status};
use ui::runtime::{Action, Config, Element, Kind, Program, Role};

use crate::model::{Clock, Effect, Message, Model};

/// The current local time.
fn now() -> Clock {
    let now = jiff::ZonedDateTime::now();
    Clock {
        hour: now.hour().unsigned_abs(),
        minute: now.minute().unsigned_abs(),
    }
}

/// What the thread that follows the services hands to the screen.
struct StatusFeed {
    /// Readings, oldest first.
    readings: Receiver<Status>,
    /// Has a byte to read for each reading.
    wake: UnixStream,
}

impl StatusFeed {
    /// Starts following the services. Returns the feed and the file the
    /// runtime watches for it. Without the services the status bar shows
    /// the clock alone.
    fn start() -> Option<(Self, OwnedFd)> {
        let (ours, theirs) = UnixStream::pair().ok()?;
        ours.set_nonblocking(true).ok()?;
        let watch = OwnedFd::from(ours.try_clone().ok()?);
        let (sender, readings) = channel();
        let bus = Bus::from_env(|name| std::env::var(name).ok());
        let mut theirs = theirs;
        services::client::spawn(bus, move |status| {
            // If the screen is gone there is nobody to tell.
            let _ = sender.send(status);
            let _ = theirs.write_all(&[0]);
        })
        .inspect_err(|error| eprintln!("cannot follow the system services: {error}"))
        .ok()?;
        Some((
            Self {
                readings,
                wake: ours,
            },
            watch,
        ))
    }

    /// The newest reading since the last call, if there was one.
    fn latest(&mut self) -> Option<Status> {
        let mut spent = [0; 64];
        while matches!(self.wake.read(&mut spent), Ok(count) if count > 0) {}
        self.readings.try_iter().last()
    }
}

struct Shell {
    model: Model,
    /// Apps started from here that have not exited yet.
    children: Vec<Child>,
    /// The socket to the compositor.
    control: Option<UnixStream>,
    /// What has arrived on the socket and not been read as lines yet.
    lines: Lines,
    /// Open apps heard about so far, until the end of the list arrives.
    incoming: Vec<AppEntry>,
    /// What the power and network services say, if they can be followed.
    status: Option<StatusFeed>,
}

impl Program for Shell {
    type Message = Message;

    fn view(&self, role: Role) -> Element<'_, Message> {
        match role {
            Role::Bar => view::bar(&self.model),
            Role::Status => view::status(&self.model),
            _ => view::home(&self.model),
        }
    }

    fn update(&mut self, message: Message) -> Vec<Action> {
        match self.model.update(message) {
            Effect::None => {}
            Effect::Ask(request) => {
                let sent = self
                    .control
                    .as_ref()
                    .is_some_and(|control| control::send(control, &request.encode()).is_ok());
                if !sent {
                    eprintln!("could not ask the compositor: {request:?}");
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

    fn readable(&mut self) -> Vec<Action> {
        let Some(control) = &self.control else {
            return Vec::new();
        };
        let open = self.lines.read_from(control).unwrap_or(false);
        loop {
            match self.lines.next_line() {
                Ok(Some(line)) => match ShellNotice::decode(&line) {
                    Some(ShellNotice::App(entry)) => self.incoming.push(entry),
                    Some(ShellNotice::End) => {
                        self.model.set_open(std::mem::take(&mut self.incoming));
                    }
                    None => eprintln!("ignored a line that is not a notice"),
                },
                Ok(None) => break,
                Err(_) => return vec![Action::Exit],
            }
        }
        if open {
            Vec::new()
        } else {
            // The compositor went away; it starts a new shell if it is
            // still running.
            vec![Action::Exit]
        }
    }

    fn woken(&mut self) -> Vec<Action> {
        if let Some(status) = self.status.as_mut().and_then(StatusFeed::latest) {
            self.model.status = status;
        }
        Vec::new()
    }

    fn tick(&mut self) {
        self.model.clock = now();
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

    let control = control::from_stdin();
    // Without a control socket (run by hand) the shell still shows the home
    // screen, but cannot lock or switch apps.
    let watch = control.as_ref().and_then(|control| {
        control
            .set_nonblocking(true)
            .and_then(|()| control.try_clone())
            .map(OwnedFd::from)
            .inspect_err(|error| eprintln!("cannot watch the control socket: {error}"))
            .ok()
    });
    let (status, wake) = StatusFeed::start().unzip();
    let mut model = Model::new(locale, apps);
    model.clock = now();
    let shell = Shell {
        model,
        children: Vec::new(),
        control,
        lines: Lines::new(),
        incoming: Vec::new(),
        status,
    };
    let config = Config {
        kind: Kind::Home,
        app_id: branding::Component::Shell.app_id(),
        title: branding::PRODUCT_NAME.to_owned(),
        tick: Some(Duration::from_secs(1)),
        watch,
        wake,
    };
    match ui::runtime::run(shell, config) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}: {error}", branding::Component::Shell.app_id());
            ExitCode::FAILURE
        }
    }
}
