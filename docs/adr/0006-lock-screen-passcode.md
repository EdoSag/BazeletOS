# 0006. A PIN on the lock screen, checked by a separate auth service

- Status: Accepted
- Date: 2026-11-30

## Context

ADR 0005 left the lock screen with a plain Unlock button and said that
passcodes, key handling and what unlocking releases need their own
decision. The security model in `docs/PLAN.md` asks for a passphrase or
PIN, a key derived with Argon2id, and a lock that holds against someone
holding the phone. Edo approved the design on 2026-11-30.

In the standard `ext-session-lock-v1` protocol the lock screen client
checks the password itself and then asks the compositor to unlock
(`unlock_and_destroy`). Trusting that request would make every bug in the
lock screen an unlock bug.

## Decision

The lock screen asks for a numeric PIN of at least 6 digits. A separate
program, `authd`, checks it. The compositor unlocks only when `authd` has
just said the PIN was right.

**Processes.** The compositor starts three programs and hands each a
pre-connected control socket, so authority comes from which socket a
program holds, as in ADR 0005:

- `authd` keeps the credential and the count of wrong guesses.
- `lockscreen` takes the session lock, shows the keypad and sends the
  digits it collects to the compositor. It exits after an unlock. It is the
  only client that can see the session lock protocol.
- `shell` is now only the home screen. Its Lock button asks the compositor
  to lock. It is the only client that can see layer shell.

The compositor relays PIN attempts from the lock screen to `authd` and
`authd`'s answers back. It never stores or logs the digits.

**Unlocking.** When `authd` reports a correct PIN, the compositor holds a
one-shot grant for 5 seconds. An `unlock_and_destroy` request is honoured
only while a grant is held, and uses it up. Without a grant the request is
refused and logged, the session stays locked with a blank screen, and the
lock screen is started again.

**Locking.** The compositor locks at start and when the shell asks. It
hides everything at once and starts the lock screen, so no frame of an app
is shown while the lock screen starts.

**Storage.** `authd` keeps one folder, mode 0700, with files mode 0600:
`$XDG_STATE_HOME/bazeletos/auth/` on a desktop (the name comes from the
`branding` crate). On a phone it moves to `/var/lib/bazeletos/auth/`, owned
by a dedicated `authd` user.

The `credential` file is a small text format:

```
bazeletos-credential 1
kind=pin
verifier=$argon2id$v=19$m=65536,t=3,p=1$<salt>$<hash>
```

- The first line names the format and version. An unknown version, an
  unknown line or a bad verifier means "damaged", and damaged fails closed:
  the session stays locked.
- `kind` is `pin` now; `passphrase` is reserved for when our toolkit has
  text input (#7). The PIN length is not stored.
- `verifier` is a standard PHC string. The PIN itself is never stored.
- Writes go to a temporary file, are synced, then renamed into place.

The `throttle` file holds the number of wrong guesses in a row, in the same
style (`bazeletos-throttle 1`, then `failures=N`). It is kept apart so a
wrong guess never rewrites the credential.

**Hashing.** Argon2id with 64 MiB of memory, 3 passes and 1 lane, the
second of the two settings RFC 9106 recommends. The settings live in the
verifier, so they can be raised later; a correct PIN checked against older
settings is hashed again with the current ones. Crate: RustCrypto `argon2`
0.6. Digits are held in `zeroize` buffers and cleared after use.

**Wrong guesses.** Five free tries, then a wait of 30 seconds, doubling with
each further wrong guess up to one hour. The count is written and synced
before a guess is checked, so cutting power during a check still counts it.
A correct PIN resets it. Waits run on the boot clock (`CLOCK_BOOTTIME`), so
changing the time does not shorten them; after a restart of `authd` the
current wait starts again in full. During a wait `authd` answers without
hashing. Nothing is wiped.

**First PIN.** With no credential file, the lock screen asks for a new PIN
twice and `authd` saves it. A missing file means "never set up"; a damaged
one fails closed. `cargo xtask reset-pin` deletes the folder on a desktop.

**Keypad and Hebrew.** The screen around the keypad mirrors. The digit grid
and the dots that count typed digits do not: digits run left to right in
Hebrew too (confirmed by Edo, 2026-11-30). The lock screen also takes the
number keys, Backspace and Enter from a hardware keyboard.

## Consequences

- On a desktop this demonstrates the design but does not protect anything:
  `authd`, the compositor and every other program run as the same user, who
  can read or delete the credential. Separation comes with the phone's own
  `authd` user and access control profile.
- The plan requires a longer passphrase on phones without a secure element.
  The phone gate (#10) must not ship PIN-only on such a phone. Passphrase
  input waits for keyboard support (#7).
- Unlocking does not release any key yet. Binding the lock screen secret to
  per-user storage keys is a later decision with the storage work.
- A 6-digit PIN copied off the device with its verifier can be found in a
  few hours (about 35 core-hours at these settings, measured on a desktop
  core). Only disk encryption protects a powered-off phone.
- The lock screen sees the digits it sends. On a phone, trust in it rests
  on verified boot checking the binary (#4).
- Memory holding the PIN is not locked, because `mlock` needs `unsafe`.
- The sockets are plain Unix socket pairs because the nested desktop session
  has no system bus of ours. On a phone `authd` becomes a D-Bus service with
  a bus policy; the messages stay the same.
- Unverified: hashing time on a phone. On the cloud test machine one check
  took 126 ms; a phone core will be several times slower.
