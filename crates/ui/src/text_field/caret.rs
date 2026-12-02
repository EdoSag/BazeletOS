//! Where the cursor and the selection are drawn in a line of text that may
//! mix right-to-left and left-to-right writing.
//!
//! The text is stored in the order it is read (logical order) and drawn in
//! the order it appears (visual order). In Hebrew the two run in opposite
//! directions, and in mixed text they differ piece by piece, so a position
//! in the text cannot be turned into a place on screen by counting letters
//! from the left. This works from the shaped line instead: every piece
//! knows which bytes of the text it draws, where it is and which way it
//! reads.
//!
//! Kept apart from the widget and free of fonts so the rules can be tested
//! with made-up lines.

use unicode_segmentation::UnicodeSegmentation;

/// One drawn piece of the line: a letter, or several letters the font
/// joined into one shape.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Piece {
    /// The first byte of the text this piece draws.
    pub start: usize,
    /// One past the last byte of the text this piece draws.
    pub end: usize,
    /// The left edge.
    pub x: f32,
    /// The width.
    pub width: f32,
    /// Whether the piece reads right to left.
    pub rtl: bool,
}

impl Piece {
    /// Where the edge at byte `index` is, given how far into the piece's
    /// letters that is (0 = before the first, 1 = after the last).
    fn edge(&self, text: &str, index: usize) -> f32 {
        let part = self.part(text, index);
        if self.rtl {
            self.x + self.width * (1.0 - part)
        } else {
            self.x + self.width * part
        }
    }

    /// How much of the piece lies before byte `index`, from 0 to 1. A
    /// piece of several letters is split evenly between them.
    fn part(&self, text: &str, index: usize) -> f32 {
        if index <= self.start {
            return 0.0;
        }
        if index >= self.end {
            return 1.0;
        }
        let Some(letters) = text.get(self.start..self.end) else {
            return 0.0;
        };
        let all = letters.graphemes(true).count().max(1);
        let before = letters
            .grapheme_indices(true)
            .take_while(|(at, _)| self.start + at < index)
            .count();
        before as f32 / all as f32
    }
}

/// A shaped line of text.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Line {
    /// The pieces, in any order.
    pub pieces: Vec<Piece>,
    /// Whether the line as a whole reads right to left. A line takes the
    /// direction of its first letter that has one.
    pub rtl: bool,
    /// The width of the whole line.
    pub width: f32,
}

impl Line {
    /// Reads the first line of a shaped paragraph.
    pub(crate) fn of(buffer: &iced_graphics::text::cosmic_text::Buffer) -> Self {
        let Some(run) = buffer.layout_runs().next() else {
            return Self::default();
        };
        let mut pieces: Vec<Piece> = Vec::new();
        for glyph in run.glyphs {
            // A letter with marks on it (Hebrew vowel points) is several
            // glyphs drawing the same bytes: they count as one piece. They
            // come one after the other, so only the last piece is looked
            // at, which keeps a long line quick to read.
            if let Some(piece) = pieces
                .last_mut()
                .filter(|piece| piece.start == glyph.start && piece.end == glyph.end)
            {
                let right = (piece.x + piece.width).max(glyph.x + glyph.w);
                piece.x = piece.x.min(glyph.x);
                piece.width = right - piece.x;
            } else {
                pieces.push(Piece {
                    start: glyph.start,
                    end: glyph.end,
                    x: glyph.x,
                    width: glyph.w,
                    rtl: glyph.level.is_rtl(),
                });
            }
        }
        Self {
            pieces,
            rtl: run.rtl,
            width: run.line_w,
        }
    }

    /// Where the cursor is drawn when it stands before byte `index` of
    /// `text`.
    ///
    /// The cursor stays beside the letter before it, the one just typed,
    /// on that letter's far side: its right in English, its left in
    /// Hebrew. Where the direction changes, the letters before and after
    /// the cursor are not next to each other on screen, and this is the
    /// choice that keeps the cursor beside what was typed last.
    pub(crate) fn caret(&self, text: &str, index: usize) -> f32 {
        let before = self
            .pieces
            .iter()
            .find(|piece| piece.start < index && index <= piece.end);
        let after = || {
            self.pieces
                .iter()
                .find(|piece| piece.start <= index && index < piece.end)
        };
        match before.or_else(after) {
            Some(piece) => piece.edge(text, index),
            // No letter there: the line is empty.
            None if self.rtl => self.width,
            None => 0.0,
        }
    }

    /// The byte of `text` the cursor goes before when the line is pressed
    /// at `x`: the nearest place a cursor can stand. A press beside the
    /// line counts as a press on its nearest end.
    pub(crate) fn index_at(&self, text: &str, x: f32) -> usize {
        let x = x.clamp(0.0, self.width.max(0.0));
        let Some(piece) = self
            .pieces
            .iter()
            .filter(|piece| piece.x <= x)
            .max_by(|a, b| a.x.total_cmp(&b.x))
            .or_else(|| self.pieces.iter().min_by(|a, b| a.x.total_cmp(&b.x)))
        else {
            return 0;
        };
        let Some(letters) = text.get(piece.start..piece.end) else {
            return piece.start;
        };
        // The places between the piece's letters, counted from its left.
        let all = letters.graphemes(true).count().max(1);
        let part = if piece.width > 0.0 {
            ((x - piece.x) / piece.width).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let from_left = (part * all as f32).round() as usize;
        let from_start = if piece.rtl {
            all - from_left.min(all)
        } else {
            from_left.min(all)
        };
        letters
            .grapheme_indices(true)
            .map(|(at, _)| piece.start + at)
            .chain([piece.end])
            .nth(from_start)
            .unwrap_or(piece.end)
    }

    /// The stretches of the line covered by the bytes `from..to` of
    /// `text`, as left edge and width, from left to right. Selected text
    /// that changes direction is more than one stretch on screen.
    pub(crate) fn selection(&self, text: &str, from: usize, to: usize) -> Vec<(f32, f32)> {
        let mut spans: Vec<(f32, f32)> = self
            .pieces
            .iter()
            .filter(|piece| piece.start < to && from < piece.end)
            .map(|piece| {
                let a = piece.edge(text, from.max(piece.start));
                let b = piece.edge(text, to.min(piece.end));
                (a.min(b), a.max(b))
            })
            .filter(|(left, right)| right > left)
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));

        let mut joined: Vec<(f32, f32)> = Vec::new();
        for (left, right) in spans {
            match joined.last_mut() {
                // Pieces that touch are one stretch.
                Some(last) if left <= last.1 + 0.5 => last.1 = last.1.max(right),
                _ => joined.push((left, right)),
            }
        }
        joined
            .into_iter()
            .map(|(left, right)| (left, right - left))
            .collect()
    }

    /// How far the line is moved to the left so the cursor at `caret` is
    /// inside a field `view` wide. Zero when the line fits.
    ///
    /// A line that does not fit shows where reading starts: its left end
    /// in English, its right end in Hebrew. It moves only as far as the
    /// cursor needs.
    pub(crate) fn scroll(&self, caret: f32, view: f32) -> f32 {
        let most = (self.width - view).max(0.0);
        if self.rtl {
            (caret - SCROLL_MARGIN).clamp(0.0, most)
        } else {
            (caret + SCROLL_MARGIN - view).clamp(0.0, most)
        }
    }
}

/// Room kept between the cursor and the edge of the field while scrolling.
const SCROLL_MARGIN: f32 = 5.0;

/// A key that moves the cursor sideways.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arrow {
    /// The left arrow key.
    Left,
    /// The right arrow key.
    Right,
}

/// A step through the text in reading order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    /// Towards the start of the text.
    Back,
    /// Towards the end of the text.
    Forward,
}

impl Arrow {
    /// Which way through the text this arrow goes in a line that reads
    /// right to left (`rtl`) or left to right.
    ///
    /// The left arrow goes on through a Hebrew line and back through an
    /// English one, so the cursor moves the way the arrow points. The
    /// whole line follows one rule: inside English words in a Hebrew line
    /// the cursor moves against the arrow, as it does in Qt and Windows.
    pub(crate) fn step(self, rtl: bool) -> Step {
        match (self, rtl) {
            (Self::Left, false) | (Self::Right, true) => Step::Back,
            (Self::Left, true) | (Self::Right, false) => Step::Forward,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A line of letters 10 wide, given left to right as they appear on
    /// screen: each is its byte range and whether it reads right to left.
    fn line(rtl: bool, pieces: &[(usize, usize, bool)]) -> Line {
        Line {
            pieces: pieces
                .iter()
                .enumerate()
                .map(|(place, &(start, end, rtl))| Piece {
                    start,
                    end,
                    x: place as f32 * 10.0,
                    width: 10.0,
                    rtl,
                })
                .collect(),
            rtl,
            width: pieces.len() as f32 * 10.0,
        }
    }

    /// "abc", as it appears: a b c.
    fn english() -> (Line, &'static str) {
        (
            line(false, &[(0, 1, false), (1, 2, false), (2, 3, false)]),
            "abc",
        )
    }

    /// "אבג" (two bytes a letter), as it appears: ג ב א.
    fn hebrew() -> (Line, &'static str) {
        (
            line(true, &[(4, 6, true), (2, 4, true), (0, 2, true)]),
            "אבג",
        )
    }

    /// "אב ab" in a Hebrew line, as it appears: a b space ב א.
    fn hebrew_then_english() -> (Line, &'static str) {
        (
            line(
                true,
                &[
                    (5, 6, false),
                    (6, 7, false),
                    (4, 5, true),
                    (2, 4, true),
                    (0, 2, true),
                ],
            ),
            "אב ab",
        )
    }

    #[test]
    fn the_cursor_in_english_counts_from_the_left() {
        let (line, text) = english();
        let places: Vec<f32> = (0..=3).map(|index| line.caret(text, index)).collect();
        assert_eq!(places, vec![0.0, 10.0, 20.0, 30.0]);
    }

    #[test]
    fn the_cursor_in_hebrew_counts_from_the_right() {
        let (line, text) = hebrew();
        let places: Vec<f32> = [0, 2, 4, 6]
            .iter()
            .map(|&index| line.caret(text, index))
            .collect();
        assert_eq!(places, vec![30.0, 20.0, 10.0, 0.0]);
    }

    #[test]
    fn the_cursor_stays_beside_english_typed_in_a_hebrew_line() {
        let (line, text) = hebrew_then_english();
        // After the space the cursor is at the space's left.
        assert_eq!(line.caret(text, 5), 20.0);
        // English letters push out to the left and the cursor follows
        // their right side, so at the end of the text it is back in the
        // middle of the line, not at its left end.
        assert_eq!(line.caret(text, 6), 10.0);
        assert_eq!(line.caret(text, 7), 20.0);
    }

    #[test]
    fn an_empty_line_has_its_cursor_at_its_start() {
        assert_eq!(Line::default().caret("", 0), 0.0);
        assert_eq!(Line::default().index_at("", 40.0), 0);
    }

    #[test]
    fn a_press_on_english_finds_the_nearest_gap() {
        let (line, text) = english();
        assert_eq!(line.index_at(text, 2.0), 0);
        assert_eq!(line.index_at(text, 8.0), 1);
        assert_eq!(line.index_at(text, 14.0), 1);
        assert_eq!(line.index_at(text, 29.0), 3);
    }

    #[test]
    fn a_press_on_hebrew_counts_from_the_right() {
        let (line, text) = hebrew();
        // The right end is the start of the text.
        assert_eq!(line.index_at(text, 29.0), 0);
        assert_eq!(line.index_at(text, 22.0), 2);
        assert_eq!(line.index_at(text, 14.0), 4);
        assert_eq!(line.index_at(text, 1.0), 6);
    }

    #[test]
    fn a_press_beside_the_line_goes_to_its_nearest_end() {
        let (line, text) = hebrew();
        assert_eq!(line.index_at(text, -50.0), 6, "left of Hebrew is its end");
        assert_eq!(
            line.index_at(text, 500.0),
            0,
            "right of Hebrew is its start"
        );
        let (line, text) = english();
        assert_eq!(line.index_at(text, -50.0), 0);
        assert_eq!(line.index_at(text, 500.0), 3);
    }

    #[test]
    fn a_press_on_english_inside_hebrew_lands_where_it_was_pressed() {
        let (line, text) = hebrew_then_english();
        // As it appears: a b space ב א. Between "a" and "b":
        assert_eq!(line.index_at(text, 11.0), 6);
        // On the left half of "a", the cursor goes before "a".
        assert_eq!(line.index_at(text, 1.0), 5);
        // On the right half of ב, the cursor goes before ב.
        assert_eq!(line.index_at(text, 38.0), 2);
    }

    #[test]
    fn a_press_never_lands_inside_a_letter_with_vowel_points() {
        // Shin with two points on it: three characters, one letter.
        let text = "שָׁ";
        let line = line(true, &[(0, text.len(), true)]);
        assert_eq!(line.index_at(text, 9.0), 0);
        assert_eq!(line.index_at(text, 1.0), text.len());
        assert_eq!(line.index_at(text, 4.0), text.len());
    }

    #[test]
    fn a_shape_of_two_letters_is_split_between_them() {
        // "fi" drawn as one shape 10 wide.
        let joined = line(false, &[(0, 2, false)]);
        assert_eq!(joined.caret("fi", 1), 5.0);
        // The same for a shape that reads right to left: "לא".
        let joined = line(true, &[(0, 4, true)]);
        assert_eq!(joined.caret("לא", 2), 5.0);
        assert_eq!(joined.caret("לא", 0), 10.0);
        assert_eq!(joined.caret("לא", 4), 0.0);
    }

    #[test]
    fn a_selection_in_one_direction_is_one_stretch() {
        let (line, text) = hebrew();
        // The first two letters are the two on the right.
        assert_eq!(line.selection(text, 0, 4), vec![(10.0, 20.0)]);
        let (line, text) = english();
        assert_eq!(line.selection(text, 1, 3), vec![(10.0, 20.0)]);
        assert!(line.selection(text, 2, 2).is_empty());
    }

    #[test]
    fn a_selection_across_directions_is_two_stretches() {
        let (line, text) = hebrew_then_english();
        // From the second Hebrew letter to after "a": ב and the space on
        // the right, "a" at the far left, with "b" between them left out.
        assert_eq!(line.selection(text, 2, 6), vec![(0.0, 10.0), (20.0, 20.0)]);
    }

    #[test]
    fn a_line_that_fits_is_not_moved() {
        let (line, text) = hebrew();
        assert_eq!(line.scroll(line.caret(text, 6), 100.0), 0.0);
        let (line, text) = english();
        assert_eq!(line.scroll(line.caret(text, 3), 100.0), 0.0);
    }

    #[test]
    fn a_long_english_line_follows_the_cursor_to_the_right() {
        let (line, _) = english();
        // 30 wide in a field of 20.
        assert_eq!(line.scroll(0.0, 20.0), 0.0);
        assert_eq!(line.scroll(30.0, 20.0), 10.0);
    }

    #[test]
    fn a_long_hebrew_line_starts_at_its_right_end() {
        let (line, _) = hebrew();
        // 30 wide in a field of 20: the start of the text, at the right,
        // is in view, and the line moves when the cursor goes left.
        assert_eq!(line.scroll(30.0, 20.0), 10.0);
        assert_eq!(line.scroll(12.0, 20.0), 7.0);
        assert_eq!(line.scroll(0.0, 20.0), 0.0);
    }

    #[test]
    fn arrows_follow_the_direction_of_the_line() {
        assert_eq!(Arrow::Left.step(false), Step::Back);
        assert_eq!(Arrow::Right.step(false), Step::Forward);
        assert_eq!(Arrow::Left.step(true), Step::Forward);
        assert_eq!(Arrow::Right.step(true), Step::Back);
    }
}
