//! The Wayland compositor.
//!
//! It runs as a window when started on a desktop (`WAYLAND_DISPLAY` or
//! `DISPLAY` is set), and takes the real screen otherwise. It starts locked,
//! starts `authd`, the lock screen, the shell and the on-screen keyboard,
//! and shows only the lock screen until `authd` grants an unlock.
//!
//! Arguments: `--shell <path>` runs a different shell program, and
//! `--touch` makes the mouse act as a finger on a touch screen.

mod apps;
mod backend;
mod children;
mod handlers;
mod input;
mod screen;
mod session;
mod state;
mod touch;

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use control::{AppEntry, KeyboardRequest, Reply, Request, ShellNotice, ShellRequest};
use smithay::{
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, Mode, PostAction,
            generic::Generic,
            timer::{TimeoutAction, Timer},
        },
        wayland_server::Display,
    },
    wayland::socket::ListeningSocketSource,
};

use crate::{
    children::{Role, Supervised},
    state::State,
};

/// What the event loop hands to every callback.
pub struct Loop {
    state: State,
    display: Display<State>,
    handle: LoopHandle<'static, Loop>,
    auth: Supervised,
    lock_screen: Supervised,
    shell: Supervised,
    keyboard: Supervised,
    /// The app list last sent to the shell, and to which run of it.
    apps_sent: Option<(u64, Vec<AppEntry>)>,
}

/// How often the compositor checks that its programs are still running.
const CHILD_CHECK: Duration = Duration::from_secs(1);

impl Loop {
    /// Starts whatever should be running and is not: `authd`, the shell and
    /// the keyboard always, the lock screen while the session is locked.
    fn ensure_children(&mut self) {
        let display = &mut self.state.display_handle;
        let socket = &self.state.socket_name;
        if self.auth.ensure_running(display, socket, &self.handle) {
            // authd died and its closed socket may not have been noticed
            // yet. Tell the lock screen now, or a request it is waiting on
            // would never be answered.
            tracing::warn!("authd stopped and was started again");
            self.lock_screen.send(&Reply::Failed.encode());
        }
        if self.state.session.is_locked() {
            self.lock_screen
                .ensure_running(display, socket, &self.handle);
        }
        self.shell.ensure_running(display, socket, &self.handle);
        self.keyboard.ensure_running(display, socket, &self.handle);
    }

    /// Tells the shell about the open apps if they changed since it was
    /// last told, or if it is a new run of the shell.
    fn send_app_list(&mut self) {
        let Some(generation) = self.shell.generation() else {
            return;
        };
        let entries = self.state.app_entries();
        if self
            .apps_sent
            .as_ref()
            .is_some_and(|(sent_to, sent)| *sent_to == generation && *sent == entries)
        {
            return;
        }
        let mut message: String = entries
            .iter()
            .map(|entry| ShellNotice::App(entry.clone()).encode())
            .collect();
        message.push_str(&ShellNotice::End.encode());
        if self.shell.send(&message) {
            self.apps_sent = Some((generation, entries));
        }
    }

    fn child(&mut self, role: Role) -> &mut Supervised {
        match role {
            Role::Auth => &mut self.auth,
            Role::LockScreen => &mut self.lock_screen,
            Role::Shell => &mut self.shell,
            Role::Keyboard => &mut self.keyboard,
        }
    }

    /// Stops a program that broke the rules, if it is still that run.
    fn stop_child(&mut self, role: Role, generation: u64) {
        let child = self.child(role);
        if child.is_current(generation) {
            child.stop();
        }
    }

    /// A program closed its control socket, usually because it exited.
    ///
    /// If `authd` went away, any request it had not answered is lost, so
    /// the lock screen is told the request failed. It asks again once a new
    /// `authd` runs.
    fn on_child_closed(&mut self, role: Role, generation: u64) {
        if role == Role::Auth && self.auth.is_current(generation) {
            tracing::warn!("authd closed its socket");
            self.auth.stop();
            self.lock_screen.send(&Reply::Failed.encode());
        }
    }

    /// One line from a program's control socket.
    ///
    /// The lock screen's requests go to `authd`, and `authd`'s replies go
    /// back to the lock screen. A grant is noted on the way. The digits are
    /// never logged.
    fn on_control_line(&mut self, role: Role, generation: u64, line: &str) {
        if !self.child(role).is_current(generation) {
            return;
        }
        // The shell's requests show, hide or close apps, and lock.
        self.state.queue_redraw();
        match role {
            Role::LockScreen => {
                let Some(request) = Request::decode(line) else {
                    tracing::warn!("the lock screen sent something that is not a request");
                    return;
                };
                if !self.auth.send(&request.encode()) {
                    self.lock_screen.send(&Reply::Failed.encode());
                }
            }
            Role::Auth => {
                let Some(reply) = Reply::decode(line) else {
                    tracing::warn!("authd sent something that is not a reply");
                    return;
                };
                if reply == Reply::Granted {
                    self.state.session.grant(Instant::now());
                }
                self.lock_screen.send(&reply.encode());
            }
            Role::Shell => match ShellRequest::decode(line) {
                Some(ShellRequest::Lock) => {
                    self.state.lock_now();
                    self.ensure_children();
                }
                // The state refuses these while the session is locked.
                Some(ShellRequest::Home) => self.state.go_home(),
                Some(ShellRequest::Show(id)) => self.state.show_app(id),
                Some(ShellRequest::Close(id)) => self.state.close_app(id),
                None => tracing::warn!("the shell sent something that is not a request"),
            },
            // The state refuses this while the session is locked.
            Role::Keyboard => match KeyboardRequest::decode(line) {
                Some(KeyboardRequest::Press(key)) => {
                    self.state.press_for_keyboard(key);
                }
                None => tracing::warn!("the keyboard sent something that is not a request"),
            },
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,compositor=info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let options = parse_args(std::env::args_os().skip(1))?;
    let shell_program = match options.shell {
        Some(path) => path,
        None => std::env::current_exe()?.with_file_name(Path::new("shell")),
    };
    let beside_us = |name: &str| -> std::io::Result<PathBuf> {
        Ok(std::env::current_exe()?.with_file_name(name))
    };

    let mut event_loop: EventLoop<'static, Loop> = EventLoop::try_new()?;
    let handle = event_loop.handle();
    let mut display: Display<State> = Display::new()?;

    // The public socket. Apps connect here and get no special rights.
    let socket = ListeningSocketSource::new_auto()?;
    let socket_name = socket.socket_name().to_os_string();
    handle.insert_source(socket, |stream, _, data| {
        data.state.insert_app_client(stream)
    })?;

    // Wake up when a client sent something.
    let poll_fd = display.backend().poll_fd().try_clone_to_owned()?;
    handle.insert_source(
        Generic::new(poll_fd, Interest::READ, Mode::Level),
        |_, _, data| {
            // Everything on screen comes from clients, so whatever they
            // sent may change it: a new frame, a window that opens or
            // closes, a client that went away.
            data.state.queue_redraw();
            data.display
                .dispatch_clients(&mut data.state)
                .map(|_| PostAction::Continue)
        },
    )?;

    let mut state = State::new(
        display.handle(),
        event_loop.get_signal(),
        socket_name,
        options.touch,
    );
    if options.touch {
        tracing::info!("the mouse acts as a finger: hold the left button to touch");
    }
    if on_a_desktop(|name| std::env::var_os(name)) {
        backend::init(&handle, &mut state)?;
    } else {
        screen::init(&handle, &mut state)?;
    }
    tracing::info!(socket = ?state.socket_name, "{} is running", branding::PRODUCT_NAME);

    handle.insert_source(Timer::immediate(), |_, _, data| {
        data.ensure_children();
        TimeoutAction::ToDuration(CHILD_CHECK)
    })?;

    let mut data = Loop {
        state,
        display,
        handle: handle.clone(),
        auth: Supervised::new(Role::Auth, beside_us("authd")?),
        lock_screen: Supervised::new(Role::LockScreen, beside_us("lockscreen")?),
        shell: Supervised::new(Role::Shell, shell_program),
        keyboard: Supervised::new(Role::Keyboard, beside_us("keyboard")?),
        apps_sent: None,
    };
    event_loop.run(None, &mut data, |data| {
        data.send_app_list();
        let _ = data.display.flush_clients();
    })?;

    data.keyboard.stop();
    data.shell.stop();
    data.lock_screen.stop();
    data.auth.stop();
    Ok(())
}

/// Whether a desktop is running that the compositor can open a window on.
/// An empty variable counts as not set.
fn on_a_desktop(var: impl Fn(&str) -> Option<OsString>) -> bool {
    ["WAYLAND_DISPLAY", "DISPLAY"]
        .into_iter()
        .any(|name| var(name).is_some_and(|value| !value.is_empty()))
}

/// What the command line asked for.
#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    /// A different shell program to run.
    shell: Option<PathBuf>,
    /// The mouse acts as a finger, and clients get no pointer.
    touch: bool,
}

/// Reads the arguments after the program name: `--shell <path>` and
/// `--touch`, in any order, each at most once.
fn parse_args<I: IntoIterator<Item = OsString>>(args: I) -> Result<Options, String> {
    let mut options = Options::default();
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        if arg == "--shell" && options.shell.is_none() {
            options.shell = Some(args.next().ok_or("--shell needs a path")?.into());
        } else if arg == "--touch" && !options.touch {
            options.touch = true;
        } else {
            return Err(format!("unexpected argument: {}", arg.display()));
        }
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn a_desktop_is_found_by_its_display_variables() {
        let with = |set: &'static [(&'static str, &'static str)]| {
            on_a_desktop(move |name| {
                set.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| OsString::from(value))
            })
        };
        assert!(with(&[("WAYLAND_DISPLAY", "wayland-0")]));
        assert!(with(&[("DISPLAY", ":0")]));
        assert!(!with(&[]));
        assert!(!with(&[("DISPLAY", ""), ("HOME", "/home/user")]));
    }

    #[test]
    fn no_arguments_means_the_defaults() {
        assert_eq!(parse_args(args(&[])), Ok(Options::default()));
    }

    #[test]
    fn a_shell_can_be_named() {
        assert_eq!(
            parse_args(args(&["--shell", "/opt/shell"])),
            Ok(Options {
                shell: Some(PathBuf::from("/opt/shell")),
                touch: false,
            })
        );
    }

    #[test]
    fn touch_can_be_asked_for_in_any_order() {
        let both = Options {
            shell: Some(PathBuf::from("/opt/shell")),
            touch: true,
        };
        assert_eq!(
            parse_args(args(&["--touch", "--shell", "/opt/shell"])),
            Ok(both)
        );
        assert_eq!(
            parse_args(args(&["--shell", "/opt/shell", "--touch"])),
            Ok(Options {
                shell: Some(PathBuf::from("/opt/shell")),
                touch: true,
            })
        );
    }

    #[test]
    fn bad_arguments_are_errors() {
        assert!(parse_args(args(&["--shell"])).is_err());
        assert!(parse_args(args(&["--other"])).is_err());
        assert!(parse_args(args(&["--shell", "a", "b"])).is_err());
        assert!(parse_args(args(&["--touch", "--touch"])).is_err());
        assert!(parse_args(args(&["--shell", "a", "--shell", "b"])).is_err());
    }
}
