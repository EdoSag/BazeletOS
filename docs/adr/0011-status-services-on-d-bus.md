# 0011. Power and network status as our first D-Bus services

- Status: Proposed
- Date: 2026-12-02

## Context

The plan gives the system its own services over D-Bus (telephony, network,
audio, power), each under its own user, and says our code talks to the base
system only through standard interfaces. Until now nothing of ours was on
D-Bus: the compositor talks to the programs it starts over private sockets.

The first thing a phone screen needs from those services is small: the
battery level and whether there is a network, on a status bar. That makes
it a good first service to settle how our services are named, where they
live, and how a program follows one.

The base system already knows both answers. UPower tells the battery's
state and NetworkManager the network's, both on the system bus, and Nura
ships both for its phone interfaces. (That Nura's images for our future
target phone include them is assumed from how Phosh works, not checked on
an image.)

Two things in the security model bear on this. A Wi-Fi network's name
tells where the phone is, and Wi-Fi scans are listed among the things we
protect. And the message bus policy must list exactly who may call whom.

Checked on 2026-12-02: zbus 6.6.0 (MIT) is current, its API is async, and
a program with no async runtime drives it with `zbus::block_on`.

## Decision

The power and network services are two small programs, `powerd` and
`netd`, each owning one bus name and serving one object with one
read-only interface. They read UPower and NetworkManager and pass on only
what the status bar needs.

| | Power | Network |
| --- | --- | --- |
| Bus name | `dev.sagron.bazeletos.Power` | `dev.sagron.bazeletos.Network` |
| Object | `/dev/sagron/bazeletos/Power` | `/dev/sagron/bazeletos/Network` |
| Interface | `dev.sagron.bazeletos.Power1` | `dev.sagron.bazeletos.Network1` |

`Power1` properties:

- `BatteryPresent` (`b`): whether there is a battery.
- `BatteryPercent` (`y`): 0 to 100.
- `BatteryState` (`s`): `charging`, `discharging`, `full` or `unknown`.

`Network1` properties:

- `Kind` (`s`): `none`, `wifi`, `mobile`, `wired` or `other`.
- `Connectivity` (`s`): `unknown`, `none`, `limited` or `full`.
- `SignalKnown` (`b`) and `SignalPercent` (`y`): strength, 0 to 100.

The rules behind this:

- **Names** follow the application ID: the bus name is the ID, the object
  path is the ID with slashes, and the interface is the ID with a version
  number. A change old callers cannot read gets a new number.
- **Two services, not one "status" service.** The plan gives power and
  network their own users and rights. Suspending and connecting to
  networks will join these two programs later; a combined service would be
  split and renamed then.
- **Our own interface, not UPower's and NetworkManager's directly.** The
  shell depends only on our names, so the base system can change its
  daemons, and the shell needs no right to talk to NetworkManager, which
  can do far more than tell the state.
- **Least information.** `Network1` never carries a network's name, an
  address or an operator. A test fails if a property is added without
  thought. Words on the bus are from fixed lists made here; nothing read
  from UPower or NetworkManager is passed on as text, and numbers are cut
  to their range.
- **Words, not numbers, for states.** A caller that meets a word it does
  not know treats it as unknown, so a newer service does not break an
  older shell.
- **Properties only.** A caller reads all properties, listens for
  `PropertiesChanged` and for the name's owner changing, and reads again.
  A service that is not running reads as "nothing to show", and is picked
  up when it starts. The same small helper (`services::watch`) is how the
  services follow UPower and NetworkManager.
- **Which bus.** On a phone the services are on the system bus, started by
  the init system. Running in a window on a desktop, `cargo xtask run`
  starts them on the session bus instead, because owning a name on the
  system bus needs a policy file installed as root. One environment
  variable, `BAZELETOS_SERVICE_BUS=session`, tells the services and the
  shell.
- **The status bar** is a third surface of the shell, along the top edge
  above apps: the clock at the start, the network and the battery at the
  end, mirrored in Hebrew. A thread in the shell follows the two services
  and wakes the screen.

## Consequences

- The shell shows real battery and network state on a desktop today, with
  no test phone. On a desktop computer with no battery, the status bar
  shows no battery.
- The contract lives in one crate, `services`, which holds both the object
  a service serves and the reading of it by a caller, and tests them
  against each other. The interface names are written out there because
  the macro needs them written out; tests keep them equal to the names
  built from `branding`.
- Tests run each service against a stand-in UPower or NetworkManager on a
  private bus, so CI needs the `dbus-daemon` program.
- New dependency: zbus, with its own small runtime. No Tokio.
- Not done, and needed before a phone:
  - The system bus policy files that let `powerd` and `netd` own their
    names and let only the shell call them, and the users they run as.
    Until those exist the services cannot take their names on a system
    bus at all, so nothing is exposed by accident.
  - On the desktop's session bus any program of the same user can read
    both services. That is the same as every other desktop limit so far:
    the desktop run protects nothing.
  - `Connectivity` repeats NetworkManager's own check, which asks a server
    whether the internet is reachable. The plan says such checks go only
    to servers we run or the user chooses, so the phone image must point
    NetworkManager's check at ours or switch it off. Switched off, the
    service falls back to NetworkManager's coarser state.
  - Mobile signal strength comes from the modem, with the telephony
    service. Until then a mobile connection shows no bars.
  - The lock screen does not show the status yet.
  - Sandboxed apps must not reach these services directly: a battery level
    is a known fingerprinting signal. They will ask the permission broker.
- Never run against a real UPower or NetworkManager by us: the cloud
  machine has neither. The mapping from their numbers follows their
  published documentation from memory and the stand-ins in the tests; Edo's
  desktop is the first real run.
- The Hebrew words on the status bar were written by Claude and need
  Edo's eye.
