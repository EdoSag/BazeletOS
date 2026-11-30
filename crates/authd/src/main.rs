//! `authd`: checks the lock screen PIN.
//!
//! The compositor starts it with a socket as standard input and passes it
//! the lock screen's requests, one line each. It answers each in turn. It
//! never logs a PIN. See `docs/adr/0006-lock-screen-passcode.md`.

use std::{
    ffi::OsString,
    io::{self, Read},
    path::PathBuf,
    process::ExitCode,
    time::Duration,
};

use authd::{auth::Auth, credential::default_params, store};
use control::{Lines, Request};
use rustix::time::{ClockId, clock_gettime};
use zeroize::Zeroizing;

/// Time since boot, counting time spent suspended, so that neither setting
/// the clock nor suspending shortens a wait.
fn boot_time() -> Duration {
    let now = clock_gettime(ClockId::Boottime);
    Duration::new(
        now.tv_sec.try_into().unwrap_or_default(),
        now.tv_nsec.try_into().unwrap_or_default(),
    )
}

/// Reads the arguments after the program name: nothing, or
/// `--state-dir <path>`.
fn parse_args<I: IntoIterator<Item = OsString>>(args: I) -> Result<Option<PathBuf>, String> {
    let mut args = args.into_iter();
    let dir = match args.next() {
        None => return Ok(None),
        Some(flag) if flag == "--state-dir" => args.next().ok_or("--state-dir needs a path")?,
        Some(other) => return Err(format!("unknown argument: {}", other.display())),
    };
    match args.next() {
        Some(extra) => Err(format!("unexpected argument: {}", extra.display())),
        None => Ok(Some(dir.into())),
    }
}

fn main() -> ExitCode {
    let name = branding::Component::Auth.app_id();
    let dir = match parse_args(std::env::args_os().skip(1)) {
        Ok(Some(dir)) => dir,
        Ok(None) => match store::default_dir(|key| std::env::var(key).ok()) {
            Some(dir) => dir,
            None => {
                eprintln!("{name}: set HOME or XDG_STATE_HOME, or pass --state-dir");
                return ExitCode::FAILURE;
            }
        },
        Err(message) => {
            eprintln!("{name}: {message}");
            return ExitCode::FAILURE;
        }
    };
    let Some(mut socket) = control::from_stdin() else {
        eprintln!("{name}: standard input must be the compositor's control socket");
        return ExitCode::FAILURE;
    };
    if let Err(error) = socket.set_nonblocking(false) {
        eprintln!("{name}: {error}");
        return ExitCode::FAILURE;
    }

    let mut auth = Auth::new(store::Store::new(dir), default_params(), boot_time());
    match serve(&mut socket, &mut auth) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{name}: {error}");
            ExitCode::FAILURE
        }
    }
}

/// Answers requests until the compositor closes the socket.
fn serve(socket: &mut std::os::unix::net::UnixStream, auth: &mut Auth) -> io::Result<()> {
    let mut lines = Lines::new();
    let mut chunk = Zeroizing::new([0u8; control::MAX_LINE]);
    loop {
        let read = socket.read(&mut chunk[..])?;
        if read == 0 {
            return Ok(());
        }
        lines.push(&chunk[..read]);
        while let Some(line) = lines
            .next_line()
            .map_err(|_| io::Error::other("the compositor sent a bad line"))?
        {
            // Anything that is not a request is ignored, not answered, so
            // replies stay in step with the requests they answer.
            let Some(request) = Request::decode(&line) else {
                eprintln!("ignored a line that is not a request");
                continue;
            };
            let reply = auth.handle(&request, boot_time());
            control::send(socket, &reply.encode())?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn arguments() {
        assert_eq!(parse_args(args(&[])), Ok(None));
        assert_eq!(
            parse_args(args(&["--state-dir", "/tmp/x"])),
            Ok(Some(PathBuf::from("/tmp/x")))
        );
        assert!(parse_args(args(&["--state-dir"])).is_err());
        assert!(parse_args(args(&["--other"])).is_err());
    }

    #[test]
    fn the_boot_clock_runs() {
        assert!(boot_time() > Duration::ZERO);
    }
}
