//! Starting the system programs and keeping them running.
//!
//! The compositor starts four programs itself (ADRs 0005, 0006 and 0009):
//!
//! - `authd`, which checks the lock screen PIN;
//! - the lock screen, while the session is locked;
//! - the shell, which draws the home screen;
//! - the on-screen keyboard.
//!
//! Each gets one end of a control socket as its standard input. The others
//! also get an already connected Wayland socket, and only those connections
//! may use the session lock, layer shell or input method protocols, each
//! only the ones it needs. Apps connect to the public socket and get none.

use std::{
    ffi::OsString,
    io,
    os::{
        fd::{AsRawFd, OwnedFd},
        unix::net::UnixStream,
    },
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Arc,
};

use control::Lines;
use rustix::io::{FdFlags, fcntl_getfd, fcntl_setfd};
use smithay::reexports::{
    calloop::{Interest, LoopHandle, Mode, PostAction, generic::Generic},
    wayland_server::DisplayHandle,
};

use crate::{
    Loop,
    state::{ClientRole, ClientState},
};

/// Which system program a child is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Checks the PIN. No Wayland connection.
    Auth,
    /// Holds the session lock and shows the keypad.
    LockScreen,
    /// Draws the home screen.
    Shell,
    /// The on-screen keyboard.
    Keyboard,
}

impl Role {
    fn name(self) -> &'static str {
        match self {
            Self::Auth => "authd",
            Self::LockScreen => "the lock screen",
            Self::Shell => "the shell",
            Self::Keyboard => "the keyboard",
        }
    }

    /// The Wayland rights this program's connection gets, if it has one.
    fn client_role(self) -> Option<ClientRole> {
        match self {
            Self::Auth => None,
            Self::LockScreen => Some(ClientRole::LockScreen),
            Self::Shell => Some(ClientRole::Shell),
            Self::Keyboard => Some(ClientRole::Keyboard),
        }
    }
}

/// One system program, running or not.
pub struct Supervised {
    role: Role,
    program: PathBuf,
    child: Option<Child>,
    /// The compositor's end of the control socket.
    control: Option<UnixStream>,
    /// Counts starts, so lines from an earlier run are told apart.
    generation: u64,
}

impl Supervised {
    /// Remembers which program to run. Nothing is started yet.
    pub fn new(role: Role, program: PathBuf) -> Self {
        Self {
            role,
            program,
            child: None,
            control: None,
            generation: 0,
        }
    }

    /// Whether the program is running.
    pub fn is_running(&mut self) -> bool {
        let Some(child) = &mut self.child else {
            return false;
        };
        match child.try_wait() {
            Ok(None) => true,
            Ok(Some(status)) => {
                tracing::info!(%status, "{} stopped", self.role.name());
                self.forget();
                false
            }
            Err(error) => {
                tracing::warn!(%error, "could not check on {}", self.role.name());
                false
            }
        }
    }

    /// The current run, if the program is running.
    pub fn generation(&self) -> Option<u64> {
        self.child.is_some().then_some(self.generation)
    }

    /// Whether `generation` is the current run.
    pub fn is_current(&self, generation: u64) -> bool {
        self.child.is_some() && generation == self.generation
    }

    fn forget(&mut self) {
        self.child = None;
        self.control = None;
    }

    /// Forgets a run that has ended. Returns whether there was one.
    fn reap_ended(&mut self) -> bool {
        self.child.is_some() && !self.is_running()
    }

    /// Starts the program if it is not running.
    ///
    /// Returns whether an earlier run had ended on its own and is now
    /// replaced. Whatever that run was doing is lost, and its socket may
    /// not have been noticed closing yet: once the generation moves on,
    /// that notice is ignored, so the caller has to handle the loss here.
    pub fn ensure_running(
        &mut self,
        display: &mut DisplayHandle,
        socket_name: &OsString,
        handle: &LoopHandle<'static, Loop>,
    ) -> bool {
        let ended = self.reap_ended();
        if self.child.is_some() {
            return false;
        }
        self.generation += 1;
        match self.spawn(display, socket_name, handle) {
            Ok(()) => tracing::info!("started {}", self.role.name()),
            Err(error) => {
                tracing::error!(%error, program = %self.program.display(), "could not start {}", self.role.name());
                self.forget();
            }
        }
        ended
    }

    /// Sends one line. A program that does not take it is stopped, and is
    /// started again on the next check.
    pub fn send(&mut self, line: &str) -> bool {
        let Some(control) = &self.control else {
            return false;
        };
        if let Err(error) = control::send(control, line) {
            tracing::warn!(%error, "{} did not take a message; stopping it", self.role.name());
            self.stop();
            return false;
        }
        true
    }

    /// Stops the program.
    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        self.control = None;
    }

    fn spawn(
        &mut self,
        display: &mut DisplayHandle,
        socket_name: &OsString,
        handle: &LoopHandle<'static, Loop>,
    ) -> io::Result<()> {
        let (ours, theirs) = UnixStream::pair()?;
        ours.set_nonblocking(true)?;

        let mut command = Command::new(&self.program);
        command.stdin(Stdio::from(OwnedFd::from(theirs)));

        // The Wayland connection, for programs that draw.
        let mut wayland = None;
        if let Some(client_role) = self.role.client_role() {
            let (ours, theirs) = UnixStream::pair()?;
            let theirs = OwnedFd::from(theirs);
            // The child must inherit this socket under its own number, so
            // close-on-exec is switched off for the moment of the spawn. The
            // compositor is single threaded, so no other child can be
            // started in between.
            let flags = fcntl_getfd(&theirs)?;
            fcntl_setfd(&theirs, flags.difference(FdFlags::CLOEXEC))?;
            command
                .env("WAYLAND_SOCKET", theirs.as_raw_fd().to_string())
                // Apps the shell launches connect here, without its rights.
                .env("WAYLAND_DISPLAY", socket_name);
            wayland = Some((ours, theirs, client_role));
        } else {
            command
                .env_remove("WAYLAND_DISPLAY")
                .env_remove("WAYLAND_SOCKET");
        }

        let child = command.spawn();
        // Our copy of the child's Wayland end is closed here either way.
        let wayland = wayland.map(|(ours, _theirs, role)| (ours, role));
        let child = child?;

        if let Some((ours, role)) = wayland {
            display
                .insert_client(
                    ours,
                    Arc::new(ClientState {
                        role,
                        ..ClientState::default()
                    }),
                )
                .map_err(io::Error::other)?;
        }

        let reader = ours.try_clone()?;
        let role = self.role;
        let generation = self.generation;
        let mut lines = Lines::new();
        handle
            .insert_source(
                Generic::new(reader, Interest::READ, Mode::Level),
                move |_, stream, data| {
                    let open = match lines.read_from(stream) {
                        Ok(open) => open,
                        Err(error) => {
                            tracing::warn!(%error, "reading from {}", role.name());
                            false
                        }
                    };
                    loop {
                        match lines.next_line() {
                            Ok(Some(line)) => data.on_control_line(role, generation, &line),
                            Ok(None) => break,
                            Err(_) => {
                                tracing::warn!("{} sent a bad line; stopping it", role.name());
                                data.stop_child(role, generation);
                                return Ok(PostAction::Remove);
                            }
                        }
                    }
                    if open {
                        Ok(PostAction::Continue)
                    } else {
                        data.on_child_closed(role, generation);
                        Ok(PostAction::Remove)
                    }
                },
            )
            .map_err(|error| io::Error::other(error.to_string()))?;

        self.child = Some(child);
        self.control = Some(ours);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supervising(command: &str, args: &[&str]) -> Supervised {
        let mut supervised = Supervised::new(Role::Auth, PathBuf::from(command));
        let child = Command::new(command)
            .args(args)
            .spawn()
            .expect("the test program starts");
        supervised.child = Some(child);
        supervised.generation = 1;
        supervised
    }

    #[test]
    fn a_run_that_ended_on_its_own_is_reported_once() {
        let mut supervised = supervising("true", &[]);
        let _ = supervised.child.as_mut().map(Child::wait);
        assert!(supervised.reap_ended());
        assert!(!supervised.is_current(1));
        assert!(!supervised.reap_ended());
    }

    #[test]
    fn a_running_program_is_not_reported() {
        let mut supervised = supervising("sleep", &["30"]);
        assert!(!supervised.reap_ended());
        assert!(supervised.is_current(1));
        supervised.stop();
    }

    #[test]
    fn a_program_the_compositor_stopped_is_not_reported() {
        let mut supervised = supervising("sleep", &["30"]);
        supervised.stop();
        assert!(!supervised.reap_ended());
    }
}
