# 0010. A text field of our own, for right-to-left text

- Status: Accepted
- Date: 2026-12-02

## Context

Hebrew is required from the first screen (ADR 0004). The toolkit's text
field (`text_input`, iced_widget 0.14.2) shapes and draws Hebrew
correctly, but finds its cursor by counting letters from the left of the
line. In Hebrew that puts the cursor on the wrong side of the text, and
in mixed Hebrew and English it lands in the wrong place piece by piece.
The selection, the scrolling of a line too long for the field, a press
beside the text and the arrow keys make the same assumption.

None of this can be changed from outside the widget: the cursor is
private to it, and it is drawn in the same pass as the text.

## Decision

The `ui` crate has its own text field, `ui::text_field`, used through
`ui::widget::text_field`. It is the toolkit's widget, copied (MIT, the
licence is kept beside it) with the parts that assumed left-to-right text
replaced. Screens never use the toolkit's `text_input`.

- The place of the cursor, the selection, scrolling and presses are
  worked out from the shaped line (`caret.rs`): every piece of it knows
  which bytes it draws, where it is and which way it reads. This part has
  no fonts in it and is tested with made-up lines.
- The cursor stays beside the letter before it, the one just typed. Where
  the direction changes, this keeps the cursor next to what was typed
  last.
- The arrow keys follow the direction of the whole line: in a Hebrew line
  the left arrow goes on through the text and the right arrow goes back.
  Inside an English word in a Hebrew line the cursor therefore moves
  against the arrow. Qt and Windows do the same. Moving by what is seen
  in every case needs the cursor to remember which side of a direction
  change it is on, and is left for later.
- A line takes the direction of its first letter that has one, whatever
  the language of the screen. Only the edge the text starts from follows
  the screen.

## Consequences

- About 1,800 lines of the toolkit now live in our tree and must be
  compared with the original when the toolkit is updated. The theme types
  are still the toolkit's, so fields look as before.
- Icons inside a field were dropped; nothing used them.
- Not done: moving by what is seen inside mixed text (above), and drawing
  text the keyboard is still composing, which no screen needs until the
  keyboard predicts words.
- If the toolkit fixes its own field, this one can go: only
  `ui::widget::text_field` would change.
