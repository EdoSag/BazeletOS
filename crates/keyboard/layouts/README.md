# Keyboard layouts

These files are copied unchanged from the Zero-Trust Keyboard
(<https://github.com/EdoSag/Zero-Trust-Keyboard>, commit `b3e26d1`,
2026-11-30), folder `android/app/src/main/assets/layouts`, so that this
keyboard matches it key for key (ADR 0009). Its `layouts.md` describes the
formats.

| File | From |
| --- | --- |
| `qwerty.txt` | `main/qwerty.txt` |
| `hebrew.json` | `main/hebrew.json` (SI 1452) |
| `symbols.txt` | `symbols/symbols.txt` |
| `number_row_basic.txt` | `number_row/number_row_basic.txt` |

The Zero-Trust Keyboard builds on HeliBoard, which is licensed under the
GNU General Public License v3.0; its own changes are under the GNU Affero
General Public License v3.0, by the same copyright holder as this project.
Copy them again from there when they change there, rather than editing
them here.

For now the keyboard reads only each key's main label: long-press popups,
`email` and `uri` variations and the functional key layouts are not used
yet.
