//! Developer commands, run as `cargo xtask <command>`.
//!
//! Keeping these in Rust means one tool chain on every platform and no
//! shell scripts to maintain.

use std::env;
use std::path::PathBuf;
use std::process::{Child, Command, ExitCode};

mod vm;

const USAGE: &str = "\
Usage: cargo xtask <command>

Commands:
  run        Start the session in a window: lock screen, then home screen
             --touch: the mouse acts as a finger, to try touch on a desktop
  vm         Build a Nura image with this checkout and boot it in QEMU.
             Needs pmbootstrap, set up once with `pmbootstrap init`.
             Arguments after `--` go to `pmbootstrap qemu`
  check      Run the checks CI runs: fmt, clippy and tests
  reset-pin  Forget the lock screen PIN, so the next run asks for a new one
  help       Show this message
";

/// A command the user asked for.
#[derive(Debug, PartialEq, Eq)]
enum Task {
    /// Start the session. `touch`: the mouse acts as a finger.
    Run {
        touch: bool,
    },
    /// Build an image and boot it. `qemu`: more arguments for QEMU.
    Vm {
        qemu: Vec<String>,
    },
    Check,
    ResetPin,
    Help,
}

/// Reads the task from the arguments after the program name.
fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Task, String> {
    let mut args = args.into_iter();
    let mut task = match args.next().as_deref() {
        Some("run") => Task::Run { touch: false },
        Some("vm") => Task::Vm { qemu: Vec::new() },
        Some("check") => Task::Check,
        Some("reset-pin") => Task::ResetPin,
        None | Some("help" | "--help" | "-h") => Task::Help,
        Some(other) => return Err(format!("unknown command `{other}`")),
    };
    while let Some(extra) = args.next() {
        match (&mut task, extra.as_str()) {
            (Task::Vm { qemu }, "--") => {
                qemu.extend(args);
                break;
            }
            (Task::Run { touch }, "--touch") if !*touch => *touch = true,
            _ => return Err(format!("unexpected argument `{extra}`")),
        }
    }
    Ok(task)
}

/// Runs `cargo` with `args` and reports whether it succeeded.
fn cargo(args: &[&str]) -> bool {
    cargo_with(args, &[])
}

/// Runs `cargo` with `args` and extra environment variables, and reports
/// whether it succeeded.
fn cargo_with(args: &[&str], variables: &[(String, String)]) -> bool {
    let cargo = env::var("CARGO").unwrap_or_else(|_| "cargo".to_owned());
    println!("$ cargo {}", args.join(" "));
    let mut command = Command::new(cargo);
    command.args(args).envs(variables.iter().cloned());
    match command.status() {
        Ok(status) => status.success(),
        Err(error) => {
            eprintln!("could not start cargo: {error}");
            false
        }
    }
}

/// Where cargo puts the programs it builds for development.
fn build_dir() -> PathBuf {
    env::var_os("CARGO_TARGET_DIR")
        .map_or_else(
            || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target"),
            PathBuf::from,
        )
        .join("debug")
}

/// The system services, running for as long as this value lives.
///
/// On a phone the init system starts them and they answer on the system
/// bus. On a desktop nothing may be installed there, so they are started
/// here and answer on the session bus.
struct Services(Vec<Child>);

impl Services {
    fn start() -> Self {
        let children = ["powerd", "netd"]
            .into_iter()
            .filter_map(|name| {
                Command::new(build_dir().join(name))
                    .env(branding::service_bus_variable(), "session")
                    .spawn()
                    .inspect_err(|error| eprintln!("could not start {name}: {error}"))
                    .ok()
            })
            .collect();
        Self(children)
    }
}

impl Drop for Services {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn run(touch: bool) -> bool {
    // The compositor starts authd, the lock screen, the shell and the
    // keyboard, and the shell starts apps, from the directory the compositor itself is in. So
    // all of them are built first.
    cargo(&[
        "build",
        "--package",
        "powerd",
        "--package",
        "netd",
        "--package",
        "compositor",
        "--package",
        "authd",
        "--package",
        "lockscreen",
        "--package",
        "shell",
        "--package",
        "keyboard",
        "--package",
        "about",
    ]) && {
        // Without them, or without a session bus, the status bar shows the
        // clock alone.
        let _services = Services::start();
        let mut args = vec!["run", "--quiet", "--package", "compositor"];
        if touch {
            args.extend(["--", "--touch"]);
        }
        cargo_with(
            &args,
            &[(branding::service_bus_variable(), "session".to_owned())],
        )
    }
}

fn reset_pin() -> bool {
    // The same folder authd uses. Only for desktop development.
    let Some(dir) = authd::store::default_dir(|key| env::var(key).ok()) else {
        eprintln!("set HOME or XDG_STATE_HOME");
        return false;
    };
    match std::fs::remove_dir_all(&dir) {
        Ok(()) => {
            println!(
                "Removed {}. The next run asks for a new PIN.",
                dir.display()
            );
            true
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            println!("No PIN was set ({} does not exist).", dir.display());
            true
        }
        Err(error) => {
            eprintln!("could not remove {}: {error}", dir.display());
            false
        }
    }
}

fn check() -> bool {
    cargo(&["fmt", "--all", "--check"])
        && cargo(&[
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ])
        && cargo(&["test", "--workspace", "--locked"])
}

fn main() -> ExitCode {
    let ok = match parse(env::args().skip(1)) {
        Ok(Task::Run { touch }) => run(touch),
        Ok(Task::Vm { qemu }) => vm::run(&qemu),
        Ok(Task::Check) => check(),
        Ok(Task::ResetPin) => reset_pin(),
        Ok(Task::Help) => {
            print!("{USAGE}");
            true
        }
        Err(message) => {
            eprintln!("error: {message}\n\n{USAGE}");
            false
        }
    };
    if ok {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn known_commands_parse() {
        assert_eq!(parse(args(&["run"])), Ok(Task::Run { touch: false }));
        assert_eq!(
            parse(args(&["run", "--touch"])),
            Ok(Task::Run { touch: true })
        );
        assert_eq!(parse(args(&["check"])), Ok(Task::Check));
        assert_eq!(parse(args(&["vm"])), Ok(Task::Vm { qemu: vec![] }));
        assert_eq!(
            parse(args(&["vm", "--", "--no-kvm", "-m", "2048"])),
            Ok(Task::Vm {
                qemu: args(&["--no-kvm", "-m", "2048"])
            })
        );
        assert_eq!(parse(args(&["reset-pin"])), Ok(Task::ResetPin));
    }

    #[test]
    fn no_command_shows_help() {
        assert_eq!(parse(args(&[])), Ok(Task::Help));
        assert_eq!(parse(args(&["--help"])), Ok(Task::Help));
    }

    #[test]
    fn unknown_commands_are_errors() {
        assert!(parse(args(&["flash"])).is_err());
        assert!(parse(args(&["run", "extra"])).is_err());
        assert!(parse(args(&["run", "--touch", "--touch"])).is_err());
        assert!(parse(args(&["check", "--touch"])).is_err());
        assert!(parse(args(&["vm", "--no-kvm"])).is_err());
        assert!(parse(args(&["run", "--", "x"])).is_err());
    }
}
