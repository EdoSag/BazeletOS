# 0009. An on-screen keyboard of our own, the only input method

- Status: Accepted
- Date: 2026-12-01

## Context

A phone has no hardware keyboard, so every text field needs an on-screen
keyboard (issue #7). A keyboard sees everything typed: messages, searches,
and passwords. On Wayland, a keyboard program is an input method: it uses
`input-method-v2`, and apps with text fields use `text-input-v3`. The
compositor carries everything between the two.

The Zero-Trust Keyboard already does what we want on Android, offline and
without an account. But even its offline edition is an Android keyboard
service (about 430 Kotlin and Java files), and nothing on Linux can run
one. Checked in its repository on 2026-12-01: its layout files are plain
text and JSON, and its prediction engine is C++, so both can be reused.

Smithay 0.7 implements both protocols and lets the compositor choose which
clients see `input-method-v2`. It does not let the compositor withhold the
text around the cursor from the input method, or refuse the input
method's grab of the hardware keyboard: both are granted without asking.

The design was written up and approved by Edo on 2026-12-01
([design document](https://claude.ai/artifact/BRyb9c4BcqEpa8pKjHPTCv)).

## Decision

We build a small on-screen keyboard of our own now, as a system program
started by the compositor, and it is the only program allowed to be an
input method. It reads the Zero-Trust Keyboard's layout files, so it
matches that keyboard key for key, and grows towards it: prediction from
its C++ engine comes later.

- Every app may use `text-input-v3`; only the keyboard sees
  `input-method-v2`, and it may also use layer shell to draw along the
  bottom edge.
- While the session is locked, no text field reaches the keyboard and the
  keyboard can type into nothing. The lock screen keeps its own keypad; a
  passphrase lock, if one comes, gets its keyboard inside the lock screen.
- Password fields always use the system keyboard, even once other
  keyboards can be installed.
- The keyboard stores nothing and sends nothing: no prediction, no
  learning, no settings in the first version. On the phone it runs with no
  network and no writable files.
- The keyboard never reads the text around the cursor in password, PIN or
  sensitive fields, and never grabs the hardware keyboard. Until the
  compositor can enforce this (see Consequences), it holds because the only
  keyboard is ours and tests check it.
- Layouts: English (QWERTY) and Hebrew (SI 1452, as in the Zero-Trust
  Keyboard's `hebrew.json`), numbers and symbols, and a digits page laid
  out 1 2 3 left to right in both languages.

## Consequences

- The first step (compositor) offers the two protocols with that filter and
  keeps text input off the lock screen. Then the toolkit speaks
  `text-input-v3`, then the keyboard program arrives, then apps make room
  for it.
- Before any keyboard we did not write may run, the compositor must enforce
  the two rules Smithay grants without asking: a hook proposed to Smithay,
  or our own handling of the two protocols.
- Input method popups (such as a row of suggested words in a window of its
  own) are not shown yet; the keyboard draws everything on its layer.
- Never tried on a phone. Keys on a 400 px wide screen are 40 px wide,
  under our 44 px touch target; their touch area runs into the gaps, which
  must be checked on real hardware.
