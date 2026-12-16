# Architecture decision records

Each file here records one decision: the context, what was decided, and
what follows from it. Records are numbered and never rewritten. To change a
decision, add a new record that supersedes the old one and update
`docs/PLAN.md`.

Copy [`template.md`](template.md) to start a new record.

| No. | Decision | Status |
| --- | --- | --- |
| [0001](0001-record-decisions.md) | Record architecture decisions | Accepted |
| [0002](0002-base-as-a-layer.md) | Build on Nura as a layer, never a fork | Accepted |
| [0003](0003-name-and-licences.md) | Working name, application ID and licences | Accepted |
| [0004](0004-ui-toolkit-and-font.md) | UI toolkit and bundled font | Accepted |
| [0005](0005-shell-and-session-lock.md) | The shell is a client, and the session starts locked | Accepted |
| [0006](0006-lock-screen-passcode.md) | A PIN on the lock screen, checked by a separate auth service | Accepted |
| [0007](0007-home-and-open-apps.md) | Going home and switching apps: a bottom bar and a list of open apps | Accepted |
| [0008](0008-default-apps-without-an-account.md) | Default apps work without a Zero-Trust account | Accepted |
| [0009](0009-on-screen-keyboard.md) | An on-screen keyboard of our own, the only input method | Accepted |
| [0010](0010-own-text-field.md) | A text field of our own, for right-to-left text | Accepted |
| [0011](0011-status-services-on-d-bus.md) | Power and network status as our first D-Bus services | Accepted |
| [0012](0012-real-screen-and-nura-packages.md) | Run on a real screen, packaged as a layer on Nura | Proposed |
| [0013](0013-translation-file-format.md) | Translation files in Fluent | Proposed |
