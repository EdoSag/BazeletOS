# 0008. Default apps work without a Zero-Trust account

- Status: Accepted
- Date: 2026-12-01

## Context

The plan uses the Zero-Trust suite as the core apps. On 2026-12-01 every
app in the suite was built for Linux desktop with Flutter 3.47.9 and
launched once under X11. All 23 apps compile, and 20 reach their first
screen. None uses Firebase, FCM or Google Play services in its Dart code.

17 of them open on a sign-in screen for a Zero-Trust account before
anything else. The account lives on a hosted Supabase project, and its
address is built into each app from a `.env` file. Only Doctor, Clock,
Camera, Gallery and the Keyboard companion app work without one.

A phone's built-in notes, calendar and contacts that will not open until
the user creates an account with an outside service go against the plan's
goals: the phone must be usable on its own, offline, from first boot.

## Decision

Every Zero-Trust app that ships as a BazeletOS default app works fully
without an account. Signing in is optional and only adds end-to-end
encrypted sync and sharing. Edo chose this on 2026-12-01 over keeping the
account required.

- The no-account mode belongs in Zero-Trust-Core, so every app gets it
  the same way, and on Android as well as on BazeletOS.
- Data kept only on the phone is still encrypted at rest. Where the key
  comes from without an account password depends on the keystore
  question in `docs/PLAN.md` and is not decided here.

## Consequences

- Zero-Trust-Core needs a local-only path through its account service and
  vault lock, and each app's start-up has to stop assuming a signed-in
  user. This is work in the Zero-Trust repositories, not in this one.
- Moving local data into an account when the user signs in later has to
  be designed, including what happens if that account already has data.
- How a local-only vault is unlocked and where its key is kept are still
  open. That is a key-handling choice, so it needs Edo's approval.
- Untested: nothing beyond each app's first screen was run on Linux, and
  nothing ran inside our compositor yet.
