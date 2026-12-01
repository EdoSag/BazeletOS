//! The Wayland compositor.
//!
//! For now it runs nested, as a window on a desktop. It starts locked,
//! starts `authd`, the lock screen and the shell, and shows only the lock
//! screen until `authd` grants an unlock.

mod backend;
mod children;
mod handlers;
mod input;
mod session;
mod state;

use std::{
    ffi::OsString,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use control::{Reply, Request, ShellRequest};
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
}

/// How often the compositor checks that its programs are still running.
const CHILD_CHECK: Duration = Duration::from_secs(1);

impl Loop {
    /// Starts whatever should be running and is not: `authd` and the shell
    /// always, the lock screen while the session is locked.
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
    }

    fn child(&mut self, role: Role) -> &mut Supervised {
        match role {
            Role::Auth => &mut self.auth,
            Role::LockScreen => &mut self.lock_screen,
            Role::Shell => &mut self.shell,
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
                None => tracing::warn!("the shell sent something that is not a request"),
            },
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn,compositor=info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let shell_program = shell_program()?;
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
            data.display
                .dispatch_clients(&mut data.state)
                .map(|_| PostAction::Continue)
        },
    )?;

    let mut state = State::new(display.handle(), event_loop.get_signal(), socket_name);
    backend::init(&handle, &mut state)?;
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
    };
    event_loop.run(None, &mut data, |data| {
        let _ = data.display.flush_clients();
    })?;

    data.shell.stop();
    data.lock_screen.stop();
    data.auth.stop();
    Ok(())
}

/// Reads the arguments after the program name: nothing, or `--shell <path>`
/// to run a different shell program.
fn parse_args<I: IntoIterator<Item = OsString>>(args: I) -> Result<Option<PathBuf>, String> {
    let mut args = args.into_iter();
    let shell = match args.next() {
        None => return Ok(None),
        Some(flag) if flag == "--shell" => args.next().ok_or("--shell needs a path")?,
        Some(other) => return Err(format!("unknown argument: {}", other.display())),
    };
    match args.next() {
        Some(extra) => Err(format!("unexpected argument: {}", extra.display())),
        None => Ok(Some(shell.into())),
    }
}

/// Finds the shell program: the one named on the command line, or the
/// `shell` binary next to this one.
fn shell_program() -> Result<PathBuf, Box<dyn std::error::Error>> {
    if let Some(path) = parse_args(std::env::args_os().skip(1))? {
        return Ok(path);
    }
    Ok(std::env::current_exe()?.with_file_name(Path::new("shell")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn no_arguments_means_the_default_shell() {
        assert_eq!(parse_args(args(&[])), Ok(None));
    }

    #[test]
    fn a_shell_can_be_named() {
        assert_eq!(
            parse_args(args(&["--shell", "/opt/shell"])),
            Ok(Some(PathBuf::from("/opt/shell")))
        );
    }

    #[test]
    fn bad_arguments_are_errors() {
        assert!(parse_args(args(&["--shell"])).is_err());
        assert!(parse_args(args(&["--other"])).is_err());
        assert!(parse_args(args(&["--shell", "a", "b"])).is_err());
    }
}
