# BazeletOS

A phone operating system that is independent of Android: a Linux base
([Nura](https://nura.eco), formerly postmarketOS) with our own userspace
written in Rust.

**Status: pre-alpha.** Nothing here runs on a phone yet. What exists is a
compositor that runs in a window on a Linux desktop and shows a lock
screen with a PIN, a home screen and an app launcher, in English and
Hebrew. On a desktop the PIN only demonstrates the design: everything runs
as your own user, so it protects nothing there.

"BazeletOS" is a working name. It lives in one place,
[`crates/branding`](crates/branding), so it stays easy to change.

## What is in this repository

| Path | What it is |
| --- | --- |
| `crates/branding` | The product name and application IDs. Nothing else hard-codes them. |
| `crates/compositor` | The Wayland compositor, built on Smithay. Runs in a window for now. |
| `crates/shell` | The home screen, the status bar and the bar with Home and Open apps. |
| `crates/lockscreen` | The lock screen: a keypad for the PIN. |
| `crates/keyboard` | The on-screen keyboard: English and Hebrew, with the Zero-Trust Keyboard's layouts. |
| `crates/authd` | Checks the PIN (Argon2id) and counts wrong guesses. |
| `crates/powerd` | The power service: tells the battery's state over D-Bus, read from UPower. |
| `crates/netd` | The network service: tells the network's state over D-Bus, read from NetworkManager. |
| `crates/services` | The D-Bus contract between the system services and the programs that ask them. |
| `crates/control` | The messages between the compositor and the programs it starts. |
| `crates/about` | A small About app, the first app built on the system toolkit. |
| `crates/ui` | The toolkit layer: direction-aware layout, so every screen mirrors for right-to-left languages, and the code that shows screens on Wayland surfaces. |
| `crates/i18n` | Locales, interface strings and helpers for mixed Hebrew and English text. |
| `assets` | The bundled font. |
| `packaging/nura` | The two packages that put the system on Nura. |
| `xtask` | Developer commands, run as `cargo xtask <command>`. |
| `docs/PLAN.md` | The project plan: goals, security model, roadmap. |
| `docs/adr` | Architecture decision records: what was decided, and why. |

The other system services, the permission broker and the store get their
own crates when their milestone starts.

## Building and running

You need Linux with a graphical session (Wayland or X11), a C compiler and
linker, and the development files for libxkbcommon, libudev, libinput,
libseat, libgbm and libdrm. `rust-toolchain.toml`
pins the Rust version and `rustup` installs it for you.

```sh
# Arch, EndeavourOS
sudo pacman -S --needed base-devel libxkbcommon wayland mesa libinput seatd libdrm

# Debian, Ubuntu, Pop!_OS
sudo apt install build-essential libxkbcommon-dev libwayland-dev libegl1 \
  libudev-dev libinput-dev libseat-dev libgbm-dev libdrm-dev
```

Then:

```sh
cargo xtask run        # start the session in a window
cargo xtask run --touch  # the same, with the mouse acting as a finger
cargo xtask check      # fmt, clippy and tests, the same checks CI runs
cargo xtask e2e        # the end-to-end session test, on a virtual screen
cargo xtask reset-pin  # forget the PIN, so the next run asks for a new one
```

`cargo xtask run` opens a phone-sized window with the lock screen. The
first time, it asks you to choose a PIN of at least 6 digits and type it
twice; after that it asks for the PIN. Click the keys or type the digits,
then **OK** or Enter. After five wrong PINs in a row you wait 30 seconds,
then longer with each further wrong one. The PIN is kept, as a hash, in
`~/.local/state/bazeletos/auth/`. How it works is in
[ADR 0006](docs/adr/0006-lock-screen-passcode.md).

On the home screen, press an app to start it. The button in the corner
switches between English and Hebrew, separately on the lock screen and the
home screen. **Lock** returns to the lock screen. The bar at the bottom has
**Home**, which goes back to the home screen and keeps the app running, and
**Open apps**, which lists the running apps to switch to or close.
Ctrl+Alt+Backspace closes the app in front. Closing the window ends the session.

The status bar along the top shows the clock, the network and the battery.
The last two come from the power and network services, which
`cargo xtask run` starts on your session bus; they read UPower and
NetworkManager, so a computer with no battery shows none, and without a
session bus the status bar shows the clock alone. How they work is in
[ADR 0011](docs/adr/0011-status-services-on-d-bus.md). The tests also need
the `dbus-daemon` program, which a desktop already has.

`cargo xtask e2e` starts the whole session on its own virtual X server
(Xvfb) and drives it like a person: it checks that the session starts
locked, that an app stays hidden and gets no input while locked, that apps
cannot see the lock and home screen protocols, that the lock screen mirrors
in Hebrew, that a crashed lock screen or shell leaves the session locked,
and that unlocking, typing and closing an app work. It needs `xvfb` and,
on Debian and Ubuntu, `libxkbcommon-x11-0`. CI runs it on every pull
request. Pictures of each step are saved in `target/e2e`.

With `--touch`, apps see a touch screen and no mouse: hold the left button
to put a finger down, move to drag, release to lift it. Use it to check that
a screen works by touch alone. A real touch screen on the desktop works in
either mode.

The home screen lists the About app and, if they are installed, a terminal
(for example `foot`), a file manager and a calculator.

## Run it as an operating system

Started with no desktop running, the compositor takes the real screen
instead of opening a window. `cargo xtask vm` uses that to boot BazeletOS
on Nura (formerly postmarketOS) in a virtual machine:

```sh
# Once: install Nura's image tool and set it up. Choose the edge channel;
# the device and user interface you pick do not matter, the command
# below sets them.
sudo pacman -S pmbootstrap qemu-desktop   # or: sudo apt install pmbootstrap qemu-system-x86
pmbootstrap init

# Every time: build our packages and an image, and boot it.
cargo xtask vm
cargo xtask vm -- --no-kvm    # arguments after -- go to `pmbootstrap qemu`
```

**This command has not been run on Nura yet.** It and the packages in
[`packaging/nura`](packaging/nura/README.md) were written from the Nura
documentation, without access to its servers, so expect the first run to
need fixes. What has been tested is the compositor on a real (virtual)
screen: in QEMU on an Ubuntu guest, the lock screen, the home screen in
both languages, apps and the on-screen keyboard work by touch. Details are
in [ADR 0012](docs/adr/0012-real-screen-and-nura-packages.md).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). Every commit needs a
`Signed-off-by` line (the Developer Certificate of Origin). Security issues
go through [SECURITY.md](SECURITY.md), not public issues.

## Licences

- Code in this repository: [GPL-3.0-or-later](LICENSE).
- Libraries that apps link against, once they exist:
  [MPL-2.0](LICENSES/MPL-2.0.txt). None exist yet.
- Documentation: [CC BY-SA 4.0](LICENSES/CC-BY-SA-4.0.txt).
- The bundled Heebo font: [SIL Open Font License 1.1](LICENSES/OFL-1.1.txt).
  See [`assets`](assets/README.md).

The reasons are recorded in
[ADR 0003](docs/adr/0003-name-and-licences.md).
