# The system's own interface text in English, the source language.
#
# Each message id is a stable name, not the English text, so fixing the
# English does not break a translation. Values such as `{ $name }` are
# isolated from the sentence around them, so translators never type
# direction marks. See docs/adr/0013-translation-file-format.md.

# Lock screen: asks for the PIN.
enter-pin = Enter your PIN

# Lock screen, first run: asks for a new PIN.
choose-pin = Choose a PIN of at least 6 digits

# Lock screen, first run: asks for the new PIN a second time.
confirm-pin = Enter the new PIN again

# Lock screen, first run: the two new PINs differ.
pins-differ = The two PINs were different. Start again.

# Lock screen: the new PIN is too short.
pin-too-short = A PIN needs at least 6 digits

# Lock screen: the PIN was wrong.
wrong-pin = Wrong PIN

# Lock screen: the wait after wrong guesses. Takes `$time`.
try-again-in = Try again in { $time }

# Lock screen: the PIN is being checked.
checking = Checking…

# Lock screen: the stored PIN cannot be read.
pin-damaged = The saved PIN cannot be read. The device stays locked.

# Lock screen: a request failed on the way.
try-again = Something went wrong. Try again.

# Lock screen: the key that confirms the PIN.
confirm = OK

# Lock screen: the key that removes the last digit.
delete = Delete

# Lock screen: says what the lock is worth on a desktop.
desktop-lock-note = Development build. On a desktop this lock only demonstrates.

# The heading above the app grid.
apps = Apps

# The button that locks the session.
lock = Lock

# App name: about this system.
about = About

# App name: terminal.
terminal = Terminal

# App name: file manager.
files = Files

# App name: calculator.
calculator = Calculator

# Shown when an app could not be started.
could-not-start = The app could not be started.

# About: heading. Takes `$name`.
about-heading = About { $name }

# About: the version label.
version = Version

# About: what this build is.
about-body = An early development build. It runs in a window on a desktop and is not ready for a phone.

# A button that closes the current app, or an app in the list of open apps.
close = Close

# The bottom bar: the button that shows the home screen.
home = Home

# The bottom bar: the button that shows the open apps. Also their heading.
open-apps = Open apps

# Shown in place of the list when no app is open.
no-open-apps = No apps are open

# About: the empty text field where the keyboard can be tried.
try-typing = Try typing here

# Status bar: connected over Wi-Fi.
wifi = Wi-Fi

# Status bar: connected over the mobile network.
mobile-network = Mobile

# Status bar: connected by cable.
wired-network = Wired

# Status bar: connected in some other way.
other-network = Connected

# Status bar: not connected to any network.
no-network = No network

# Status bar: connected, but the internet cannot be reached.
no-internet = No internet
