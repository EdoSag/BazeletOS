//! End-to-end test of the session (#12).
//!
//! Starts the real compositor, with the real `authd`, lock screen, shell and
//! keyboard, as a window on an X server, and drives it from outside the way
//! a person would: clicks and key presses through XTEST, and pictures of the
//! window to see what is on screen. Test apps are ordinary Wayland clients
//! on the public socket, so they see the session the way any app does.
//!
//! Every case must pass. A case is never skipped to get a green run.
//!
//! Run it with `cargo xtask e2e`, which builds everything and starts a
//! virtual X server if none is running. Arguments, for running it by hand:
//! `--pictures <dir>` saves a picture of the window after every case and
//! when a case fails.

mod app;
mod x11;

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, ExitCode, Stdio},
    time::{Duration, Instant},
};

use app::{App, Seen, is_app_colour};
use x11::{Desktop, Picture, keysym};

/// The PIN the test chooses on the first run and then unlocks with.
const PIN: &str = "135790";

/// Globals that only the session's own programs may see.
const PRIVILEGED_GLOBALS: [&str; 3] = [
    "ext_session_lock_manager_v1",
    "zwlr_layer_shell_v1",
    "zwp_input_method_manager_v2",
];

/// One case: it fails with the reason.
type Case = fn(&mut Session) -> Result<(), String>;

/// How long a "this never happens" check watches before it believes it.
const WATCH: Duration = Duration::from_millis(1500);

fn main() -> ExitCode {
    let pictures = match parse_args(std::env::args_os().skip(1)) {
        Ok(pictures) => pictures,
        Err(error) => {
            eprintln!("e2e: {error}");
            return ExitCode::from(2);
        }
    };
    let mut session = match Session::start(pictures) {
        Ok(session) => session,
        Err(error) => {
            eprintln!("e2e: could not start the session: {error}");
            return ExitCode::FAILURE;
        }
    };
    let cases: &[(&str, Case)] = &[
        ("the session starts locked", starts_locked),
        (
            "an app is not shown or focused while locked",
            app_hidden_while_locked,
        ),
        (
            "an app cannot see the privileged globals",
            app_cannot_see_privileged_globals,
        ),
        (
            "the lock screen mirrors in Hebrew",
            lock_screen_mirrors_in_hebrew,
        ),
        (
            "killing the lock screen leaves the session locked",
            lock_screen_killed_while_locked,
        ),
        (
            "killing the shell while locked leaves it locked",
            shell_killed_while_locked,
        ),
        (
            "choosing a PIN unlocks and shows the app",
            choose_pin_and_unlock,
        ),
        ("the unlocked app gets keys", unlocked_app_gets_keys),
        ("Ctrl+Alt+Backspace closes the app", shortcut_closes_app),
        (
            "a new app opens on top with the keyboard",
            launch_after_unlock,
        ),
    ];
    let mut failed = None;
    for (number, (name, case)) in cases.iter().enumerate() {
        let result = case(&mut session);
        session.save_picture(&format!(
            "{:02}-{}",
            number + 1,
            if result.is_ok() { "ok" } else { "failed" }
        ));
        match result {
            Ok(()) => println!("ok {} - {name}", number + 1),
            Err(reason) => {
                println!("not ok {} - {name}: {reason}", number + 1);
                failed = Some(number);
                break;
            }
        }
    }
    match failed {
        None => {
            println!("all {} cases passed", cases.len());
            ExitCode::SUCCESS
        }
        Some(number) => {
            // Later cases build on earlier ones, so they are not run, and
            // say so. None is ever skipped on a green run.
            for (later, (name, _)) in cases.iter().enumerate().skip(number + 1) {
                println!("not run {} - {name}", later + 1);
            }
            session.print_log();
            ExitCode::FAILURE
        }
    }
}

/// Reads `--pictures <dir>`, the only argument.
fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Option<PathBuf>, String> {
    let mut args = args.into_iter();
    let mut pictures = None;
    while let Some(arg) = args.next() {
        if arg == "--pictures" && pictures.is_none() {
            pictures = Some(PathBuf::from(
                args.next().ok_or("--pictures needs a folder")?,
            ));
        } else {
            return Err(format!("unexpected argument: {}", arg.display()));
        }
    }
    Ok(pictures)
}

/// The compositor under test, its window, and the test apps.
struct Session {
    compositor: Child,
    /// A fresh folder for HOME and XDG_RUNTIME_DIR, removed at the end.
    root: PathBuf,
    socket: PathBuf,
    log: PathBuf,
    desktop: Desktop,
    pictures: Option<PathBuf>,
    apps: Vec<App>,
    /// The process ids of the lock screen and shell seen last.
    lock_screen_pid: Option<u32>,
}

impl Session {
    /// Starts the compositor with an empty home, so it starts as on a new
    /// phone, and waits for its window and its public socket.
    fn start(pictures: Option<PathBuf>) -> Result<Self, String> {
        let compositor_program = std::env::current_exe()
            .map_err(|e| e.to_string())?
            .with_file_name("compositor");
        if !compositor_program.exists() {
            return Err(format!(
                "{} is missing; run `cargo xtask e2e`, which builds it",
                compositor_program.display()
            ));
        }
        let display =
            std::env::var_os("DISPLAY").ok_or("DISPLAY is not set; run `cargo xtask e2e`")?;
        if let Some(pictures) = &pictures {
            fs::create_dir_all(pictures).map_err(|e| e.to_string())?;
        }

        let root = std::env::temp_dir().join(format!("e2e-{}", std::process::id()));
        let home = root.join("home");
        let runtime = root.join("runtime");
        fs::create_dir_all(&home).map_err(|e| e.to_string())?;
        fs::create_dir_all(&runtime).map_err(|e| e.to_string())?;
        set_private(&runtime)?;
        let log = root.join("compositor.log");
        let log_file = fs::File::create(&log).map_err(|e| e.to_string())?;

        // Nothing from the environment that runs the test leaks in, apart
        // from where to find programs and the X server.
        let compositor = Command::new(&compositor_program)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("DISPLAY", display)
            .env("HOME", &home)
            .env("XDG_RUNTIME_DIR", &runtime)
            .env("LANG", "en_US.UTF-8")
            .env("RUST_LOG", "warn,compositor=info")
            .stdin(Stdio::null())
            .stdout(log_file.try_clone().map_err(|e| e.to_string())?)
            .stderr(log_file)
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", compositor_program.display()))?;

        let mut session = Self {
            compositor,
            root,
            socket: PathBuf::new(),
            log,
            desktop: Desktop::connect()?,
            pictures,
            apps: Vec::new(),
            lock_screen_pid: None,
        };
        session.socket = wait_for(
            "the compositor's public socket",
            Duration::from_secs(20),
            || find_socket(&runtime),
        )?;
        let desktop = &mut session.desktop;
        wait_for("the compositor's window", Duration::from_secs(20), || {
            desktop.find_window().ok().filter(|found| *found)
        })?;
        Ok(session)
    }

    fn picture(&self) -> Result<Picture, String> {
        self.desktop.picture()
    }

    /// Saves a picture of the window, when asked to with `--pictures`.
    fn save_picture(&self, name: &str) {
        let (Some(folder), Ok(picture)) = (&self.pictures, self.picture()) else {
            return;
        };
        let _ = fs::write(folder.join(format!("{name}.ppm")), picture.to_ppm());
    }

    /// Prints what the compositor and its programs logged.
    fn print_log(&self) {
        if let Ok(log) = fs::read_to_string(&self.log) {
            println!("--- compositor log ---\n{log}--- end of log ---");
        }
    }

    /// Opens a test app and waits until the compositor has configured it.
    fn open_app(&mut self, title: &str) -> Result<usize, String> {
        let app = App::open(&self.socket, title)?;
        wait_for("the app to be configured", Duration::from_secs(10), || {
            let seen = app.seen();
            if let Some(error) = &seen.error {
                return Some(Err(error.clone()));
            }
            seen.configured.then_some(Ok(()))
        })??;
        self.apps.push(app);
        Ok(self.apps.len() - 1)
    }

    fn seen(&self, app: usize) -> Seen {
        self.apps[app].seen()
    }

    /// The processes the compositor started, by name.
    fn child_pid(&self, name: &str) -> Option<u32> {
        children_of(self.compositor.id())
            .into_iter()
            .find(|(_, command)| command == name)
            .map(|(pid, _)| pid)
    }

    /// Kills one of the compositor's programs as a crash would.
    fn kill_child(&self, name: &str) -> Result<u32, String> {
        let pid = self
            .child_pid(name)
            .ok_or_else(|| format!("{name} is not running"))?;
        kill(pid)?;
        Ok(pid)
    }

    /// Checks that the compositor itself is still running.
    fn compositor_alive(&mut self) -> Result<(), String> {
        match self.compositor.try_wait() {
            Ok(None) => Ok(()),
            Ok(Some(status)) => Err(format!("the compositor exited: {status}")),
            Err(error) => Err(error.to_string()),
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // Apps first, so none waits on a compositor that is gone.
        self.apps.clear();
        for (pid, _) in children_of(self.compositor.id()) {
            let _ = kill(pid);
        }
        let _ = self.compositor.kill();
        let _ = self.compositor.wait();
        let _ = fs::remove_dir_all(&self.root);
    }
}

// The cases, in order. Each starts where the one before it left off.

/// The lock screen is on screen: its blue OK button is drawn.
fn starts_locked(session: &mut Session) -> Result<(), String> {
    wait_for("the lock screen", Duration::from_secs(20), || {
        let picture = session.picture().ok()?;
        (count(&picture, is_primary) > 500).then_some(())
    })?;
    session.lock_screen_pid = session.child_pid("lockscreen");
    if session.lock_screen_pid.is_none() {
        return Err("the lock screen is shown but no lockscreen process runs".to_owned());
    }
    // Give the lock screen a moment to learn from authd that no PIN is set.
    std::thread::sleep(Duration::from_millis(500));
    Ok(())
}

/// An app that opens while locked is never drawn, never asked to draw,
/// and gets neither the keyboard nor the pointer, even when the person
/// clicks and types.
fn app_hidden_while_locked(session: &mut Session) -> Result<(), String> {
    let app = session.open_app("hidden while locked")?;
    let picture = session.picture()?;
    session
        .desktop
        .click(picture.width / 2, picture.height / 3)?;
    // A letter: the lock screen ignores it, so it does not touch the PIN.
    session.desktop.type_text("x")?;
    stays_true("the app stays hidden", WATCH, || {
        let seen = session.seen(app);
        let picture = session.picture()?;
        let shown = count(&picture, is_app_colour);
        if shown > 0 {
            return Err(format!("{shown} pixels of the app are on screen"));
        }
        hidden(&seen)
    })
}

/// The app is told about the usual globals but not the session's own.
fn app_cannot_see_privileged_globals(session: &mut Session) -> Result<(), String> {
    let globals = session.seen(0).globals;
    if !globals.iter().any(|g| g == "xdg_wm_base") {
        return Err(format!("the app did not see xdg_wm_base, only {globals:?}"));
    }
    match PRIVILEGED_GLOBALS
        .iter()
        .find(|name| globals.iter().any(|g| g == *name))
    {
        Some(name) => Err(format!("the app can see {name}")),
        None => Ok(()),
    }
}

/// The language switch turns the lock screen to Hebrew, which puts OK and
/// the switch itself on the left, and turns it back.
fn lock_screen_mirrors_in_hebrew(session: &mut Session) -> Result<(), String> {
    let picture = session.picture()?;
    let half = picture.width as f64 / 2.0;
    let ok = centroid(&picture, 0..picture.height, is_primary).ok_or("no OK button")?;
    let switch = language_switch(&picture).ok_or("no language switch")?;
    if ok.0 < half || switch.0 < half {
        return Err(format!(
            "in English, OK ({:.0}) and the language switch ({:.0}) should be on the right",
            ok.0, switch.0
        ));
    }
    session.desktop.click(switch.0 as u32, switch.1 as u32)?;
    let hebrew = wait_for("the lock screen in Hebrew", Duration::from_secs(5), || {
        let picture = session.picture().ok()?;
        let ok = centroid(&picture, 0..picture.height, is_primary)?;
        let switch = language_switch(&picture)?;
        (ok.0 < half && switch.0 < half).then_some(switch)
    })?;
    session.desktop.click(hebrew.0 as u32, hebrew.1 as u32)?;
    wait_for(
        "the lock screen back in English",
        Duration::from_secs(5),
        || {
            let picture = session.picture().ok()?;
            let ok = centroid(&picture, 0..picture.height, is_primary)?;
            (ok.0 > half).then_some(())
        },
    )
}

/// A lock screen that crashes does not unlock anything: apps stay hidden,
/// and the compositor starts a new lock screen.
fn lock_screen_killed_while_locked(session: &mut Session) -> Result<(), String> {
    let old = session.kill_child("lockscreen")?;
    stays_true("the app stays hidden", WATCH, || {
        let picture = session.picture()?;
        if count(&picture, is_app_colour) > 0 {
            return Err("the app is on screen".to_owned());
        }
        hidden(&session.seen(0))
    })?;
    wait_for("a new lock screen", Duration::from_secs(10), || {
        let pid = session.child_pid("lockscreen").filter(|pid| *pid != old)?;
        let picture = session.picture().ok()?;
        (count(&picture, is_primary) > 500).then_some(pid)
    })
    .map(|pid| session.lock_screen_pid = Some(pid))?;
    session.compositor_alive()?;
    // Let the new lock screen hear from authd before it is typed into.
    std::thread::sleep(Duration::from_millis(500));
    Ok(())
}

/// A shell that crashes while locked changes nothing, and is started again.
fn shell_killed_while_locked(session: &mut Session) -> Result<(), String> {
    let old = session.kill_child("shell")?;
    stays_true("the session stays locked", WATCH, || {
        let picture = session.picture()?;
        if count(&picture, is_app_colour) > 0 {
            return Err("the app is on screen".to_owned());
        }
        if count(&picture, is_primary) < 500 {
            return Err("the lock screen went away".to_owned());
        }
        hidden(&session.seen(0))
    })?;
    wait_for("a new shell", Duration::from_secs(10), || {
        session.child_pid("shell").filter(|pid| *pid != old)
    })?;
    session.compositor_alive()
}

/// On a new phone the lock screen asks for a PIN twice. Once it is set the
/// session unlocks, the lock screen exits, and the app that opened while
/// locked is shown and gets the keyboard and frames.
fn choose_pin_and_unlock(session: &mut Session) -> Result<(), String> {
    session.desktop.type_text(PIN)?;
    session.desktop.chord(&[keysym::RETURN])?;
    std::thread::sleep(Duration::from_millis(500));
    session.desktop.type_text(PIN)?;
    session.desktop.chord(&[keysym::RETURN])?;
    // Setting the PIN takes one Argon2 hash.
    wait_for(
        "the app to be shown after unlocking",
        Duration::from_secs(30),
        || {
            let picture = session.picture().ok()?;
            let seen = session.seen(0);
            (count(&picture, is_app_colour) > 1000 && seen.has_keyboard && seen.frames > 0)
                .then_some(())
        },
    )?;
    wait_for("the lock screen to exit", Duration::from_secs(10), || {
        session.child_pid("lockscreen").is_none().then_some(())
    })
}

/// Keys now reach the app.
fn unlocked_app_gets_keys(session: &mut Session) -> Result<(), String> {
    session.desktop.type_text("a")?;
    wait_for("the app to get the key", Duration::from_secs(5), || {
        session
            .seen(0)
            .keys
            .contains(&keysym::ascii(b'a'))
            .then_some(())
    })
}

/// The compositor's shortcut asks the app on top to close, and once it has,
/// it is no longer on screen.
fn shortcut_closes_app(session: &mut Session) -> Result<(), String> {
    session
        .desktop
        .chord(&[keysym::CONTROL, keysym::ALT, keysym::BACKSPACE])?;
    wait_for(
        "the app to be asked to close",
        Duration::from_secs(5),
        || session.seen(0).close_requested.then_some(()),
    )?;
    session.apps.remove(0).close();
    wait_for(
        "the app to leave the screen",
        Duration::from_secs(5),
        || {
            let picture = session.picture().ok()?;
            (count(&picture, is_app_colour) == 0).then_some(())
        },
    )
}

/// A new app is shown at once, with the keyboard, and can be closed again.
fn launch_after_unlock(session: &mut Session) -> Result<(), String> {
    let app = session.open_app("opened after unlocking")?;
    wait_for("the new app to be shown", Duration::from_secs(10), || {
        let picture = session.picture().ok()?;
        let seen = session.seen(app);
        (count(&picture, is_app_colour) > 1000 && seen.has_keyboard && seen.frames > 0)
            .then_some(())
    })?;
    session
        .desktop
        .chord(&[keysym::CONTROL, keysym::ALT, keysym::BACKSPACE])?;
    wait_for(
        "the new app to be asked to close",
        Duration::from_secs(5),
        || session.seen(app).close_requested.then_some(()),
    )?;
    session.compositor_alive()
}

// Helpers.

/// An app that is hidden has been told nothing that lets it draw or read
/// input.
fn hidden(seen: &Seen) -> Result<(), String> {
    if let Some(error) = &seen.error {
        return Err(format!("the app failed: {error}"));
    }
    if seen.frames > 0 {
        return Err(format!("the app was asked to draw {} frames", seen.frames));
    }
    if seen.ever_had_keyboard {
        return Err("the app got the keyboard".to_owned());
    }
    if seen.pointer_entered {
        return Err("the pointer entered the app".to_owned());
    }
    if !seen.keys.is_empty() {
        return Err(format!("the app got keys {:x?}", seen.keys));
    }
    Ok(())
}

/// The theme's primary colour: the lock screen's OK button.
fn is_primary(pixel: [u8; 3]) -> bool {
    let [r, g, b] = pixel;
    r.abs_diff(0x4f) < 12 && g.abs_diff(0x9c) < 12 && b.abs_diff(0xf9) < 12
}

/// Anything but the theme's background colour.
fn is_drawn(pixel: [u8; 3]) -> bool {
    let [r, g, b] = pixel;
    r.abs_diff(0x10) > 24 || g.abs_diff(0x13) > 24 || b.abs_diff(0x18) > 24
}

fn count(picture: &Picture, matches: impl Fn([u8; 3]) -> bool) -> usize {
    picture
        .all()
        .filter(|(_, _, pixel)| matches(*pixel))
        .count()
}

/// The middle of the pixels that match, within some rows.
fn centroid(
    picture: &Picture,
    rows: std::ops::Range<u32>,
    matches: impl Fn([u8; 3]) -> bool,
) -> Option<(f64, f64)> {
    let (mut n, mut x, mut y) = (0.0, 0.0, 0.0);
    for (px, py, pixel) in picture.region(0..picture.width, rows) {
        if matches(pixel) {
            n += 1.0;
            x += f64::from(px);
            y += f64::from(py);
        }
    }
    (n > 50.0).then(|| (x / n, y / n))
}

/// The language switch: the only thing drawn in the band at the top of the
/// lock screen.
fn language_switch(picture: &Picture) -> Option<(f64, f64)> {
    centroid(picture, 8..picture.height / 10, is_drawn)
}

/// Polls until `check` gives a value, or fails after `timeout`.
fn wait_for<T>(
    what: &str,
    timeout: Duration,
    mut check: impl FnMut() -> Option<T>,
) -> Result<T, String> {
    let start = Instant::now();
    loop {
        if let Some(value) = check() {
            return Ok(value);
        }
        if start.elapsed() > timeout {
            return Err(format!("timed out after {timeout:?} waiting for {what}"));
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Checks `check` again and again for `duration`; the first failure ends it.
fn stays_true(
    what: &str,
    duration: Duration,
    mut check: impl FnMut() -> Result<(), String>,
) -> Result<(), String> {
    let start = Instant::now();
    while start.elapsed() < duration {
        check().map_err(|reason| format!("{what}: {reason}"))?;
        std::thread::sleep(Duration::from_millis(100));
    }
    check().map_err(|reason| format!("{what}: {reason}"))
}

/// The compositor's public socket, once it is there.
fn find_socket(runtime: &Path) -> Option<PathBuf> {
    fs::read_dir(runtime).ok()?.flatten().find_map(|entry| {
        let name = entry.file_name();
        let name = name.to_str()?;
        (name.starts_with("wayland-") && !name.ends_with(".lock")).then(|| entry.path())
    })
}

/// XDG_RUNTIME_DIR must be readable by its owner only.
fn set_private(folder: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(folder, fs::Permissions::from_mode(0o700)).map_err(|e| e.to_string())
}

/// The running children of a process: their ids and command names.
fn children_of(parent: u32) -> Vec<(u32, String)> {
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| {
            let pid: u32 = entry.file_name().to_str()?.parse().ok()?;
            let stat = fs::read_to_string(entry.path().join("stat")).ok()?;
            // "pid (command) state ppid ...". The command may hold spaces
            // or brackets, so it ends at the last ")".
            let open = stat.find('(')?;
            let close = stat.rfind(')')?;
            let command = stat.get(open + 1..close)?.to_owned();
            let mut rest = stat.get(close + 1..)?.split_whitespace();
            // A process that has exited but not been waited for yet
            // ("Z") is not running.
            let running = rest.next()? != "Z";
            let ppid: u32 = rest.next()?.parse().ok()?;
            (ppid == parent && running).then_some((pid, command))
        })
        .collect()
}

/// Kills a process at once, as a crash would end it.
fn kill(pid: u32) -> Result<(), String> {
    let pid = i32::try_from(pid)
        .ok()
        .and_then(rustix::process::Pid::from_raw)
        .ok_or("not a process id")?;
    rustix::process::kill_process(pid, rustix::process::Signal::KILL).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments() {
        assert_eq!(parse_args(Vec::<OsString>::new()), Ok(None));
        assert_eq!(
            parse_args(["--pictures".into(), "out".into()]),
            Ok(Some(PathBuf::from("out")))
        );
        assert!(parse_args(["--pictures".into()]).is_err());
        assert!(parse_args(["--other".into()]).is_err());
    }

    #[test]
    fn colours() {
        assert!(is_primary([0x4f, 0x9c, 0xf9]));
        assert!(!is_primary([0x10, 0x13, 0x18]));
        assert!(!is_drawn([0x10, 0x13, 0x18]));
        assert!(is_drawn([0xf2, 0xf4, 0xf7]));
        assert!(is_app_colour(app::COLOUR));
        assert!(!is_app_colour([0x4f, 0x9c, 0xf9]));
    }
}
