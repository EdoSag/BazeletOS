# 0012. Run on a real screen, packaged as a layer on Nura

- Status: Proposed
- Date: 2026-12-02

## Context

Until now the compositor could only run as a window on a desktop. Phase 2
of the roadmap needs it to be the session of an operating system: first in
a virtual machine, then on a phone. ADR 0002 says the base is Nura
(formerly postmarketOS), used as a layer and never forked.

## Decision

**The compositor has a second backend, for a real screen.** Started with
no desktop running (`WAYLAND_DISPLAY` and `DISPLAY` unset), it drives the
screen through the kernel (DRM/KMS), reads input with libinput, and gets
the right to open those devices from the seat service (seatd or logind)
through libseat. It therefore runs as the ordinary user, not as root.
Started on a desktop it opens a window as before. Both backends share all
the rest of the compositor.

The first version is small on purpose: one graphics card, the first
connected screen in its preferred mode, everything drawn into one picture
(no overlay or cursor planes), a frame every 16 ms while idle. It draws a
small square as the mouse cursor, because no desktop under it does.

**The system reaches Nura as two packages**, kept in `packaging/nura/`:

- `bazeletos`: our programs, built from this repository.
- `postmarketos-ui-bazeletos`: the "user interface" choice that Nura's
  tool `pmbootstrap` offers. It depends on `bazeletos`, and starts the seat
  service and the session at boot.

`cargo xtask vm` copies the two package folders into the local Nura
package tree, builds them from the checkout, builds an image for the QEMU
device and boots it. Nothing in Nura's tree is changed; our files sit next
to it. When the packages work, the better home for them is a package
repository of our own that a stock Nura image adds, so that no copy step
is needed. That needs a signing key, which is a decision for Edo.

## What was tested, and what was not

- Tested: the screen backend in QEMU, on an Ubuntu 24.04 guest with seatd
  and a virtio screen, keyboard and tablet. Lock screen, choosing a PIN,
  unlocking, the home screen in English and Hebrew, starting an app and
  the on-screen keyboard all work by touch.
- Not tested: anything on Nura. The session that wrote this could not
  reach the Nura and Alpine servers. The package files and the `vm`
  command are written from the documentation; names of dependencies, the
  way the session is started (`tinydm`) and the Rust version on Alpine
  are the likely places for a first build to fail.
- Not tested: a real graphics card, a real touch screen, the musl C
  library that Alpine uses.

This record stays "Proposed" until an image has booted on Nura.

## Consequences

- Building the compositor now needs the development files of libudev,
  libinput, libseat, libgbm and libdrm, on the desktop too.
- Two `unsafe` blocks were added, both to start OpenGL on the screen
  (creating the EGL display and the renderer). Each is explained where it
  is.
- Not done yet, each to become an issue: screens plugged in while
  running, rotation and scaling, switching virtual terminals, buffers
  shared with apps without a copy (linux-dmabuf, which GPU-drawn apps such
  as Flutter need), drawing only when something changed, and turning the
  screen off.
- The security model's image controls (verified read-only system, A/B
  updates) are not addressed by a package layer. That tension is recorded
  in ADR 0002 and is unchanged.
