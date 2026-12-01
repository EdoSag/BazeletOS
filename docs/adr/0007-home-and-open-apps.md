# 0007. Going home and switching apps

- Status: Accepted
- Date: 2026-12-01

## Context

Before this, the only way back to the home screen was to close the app in
front. A phone needs a way home that keeps the app running, and a way to
see the open apps, switch to one, and close one (issue #6). It must mirror
in Hebrew and must not work while the session is locked.

The compositor owns which window is on screen and gets every input event.
The shell draws the home screen. Something has to tell one about the other.

## Decision

A bar along the bottom edge with two buttons, Home and Open apps, now; a
swipe gesture is added later on top of the same messages. Edo chose this
on 2026-12-01 over a gesture only or buttons only.

- **One app on screen at a time.** The compositor keeps every open app in
  a list, most recently used first, and puts at most one of them in the
  frame. The others keep running but get no frames and no input. A new
  app is shown at once. Closing the shown app goes home, never to another
  app the user did not ask for.
- **The bar is part of the shell.** It is a second layer surface on the
  top layer, anchored to the bottom edge, 56 logical pixels tall, with an
  exclusive zone so apps are sized to leave it room. Like every layer
  surface, it is not drawn and gets no input while the session is locked.
- **Open apps is a screen of the home screen.** Pressing it sends the app
  in front away (it keeps running) and shows the list. Picking an app shows
  it, and Close asks that app to close.
- **Shell and compositor talk over the shell's existing control socket**
  (ADR 0006), not a new Wayland protocol. The shell may send `home`,
  `show <id>`, `close <id>` and `lock`. The compositor sends the whole list
  of open apps, as `app <id> <shown> <title>` lines and then `end`,
  whenever it changes. IDs are numbers the compositor hands out and never
  reuses. Lines stay within the 64-byte limit.
- **The compositor refuses `home`, `show` and `close` while locked**, even
  though the shell gets no input then.
- **Titles are untrusted.** Apps choose their own window titles. The
  compositor replaces control characters, drops bidi embedding, override
  and isolate characters, and cuts the title to fit a line. The shell shows
  it isolated, so it cannot reorder the text around it.

## Consequences

- Only the shell can switch or close apps: apps never hold the control
  socket. An app could still give itself a misleading title in the list.
- Apps that are out of sight get no frame callbacks, so they stop drawing
  until shown again. Whether apps also need to be told they are hidden
  (to pause work) is open.
- The bar costs 56 pixels of every app's height. A gesture-only model
  would win that back; the messages above would not change.
- No previews of the open apps, only titles. Previews need the compositor
  to capture app surfaces and are left for later.
- Tested headlessly with the mouse acting as a finger, never on a phone.
