//! Reads the Zero-Trust Keyboard's layout files (see `layouts/README.md`).
//!
//! Two formats are used. The plain text one has one key per line, its
//! label first and its long-press keys after it, and a blank line between
//! rows. The JSON one is a list of rows, each a list of keys. Only each
//! key's main label is read for now.

use serde_json::Value;

/// Rows of key labels, top row first, each row from left to right.
pub type Rows = Vec<Vec<String>>;

/// Stands for the local currency in the plain text format.
const CURRENCY: &str = "$$$";

/// Reads the plain text format. `currency` replaces `$$$`.
pub fn parse_text(source: &str, currency: &str) -> Rows {
    let mut rows: Rows = Vec::new();
    let mut row = Vec::new();
    for line in source.lines() {
        match line.split_whitespace().next() {
            Some(label) if label == CURRENCY => row.push(currency.to_owned()),
            Some(label) => row.push(label.to_owned()),
            None if !row.is_empty() => rows.push(std::mem::take(&mut row)),
            None => {}
        }
    }
    if !row.is_empty() {
        rows.push(row);
    }
    rows
}

/// Why a JSON layout could not be read.
#[derive(Debug)]
pub struct BadLayout(String);

impl std::fmt::Display for BadLayout {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadLayout {}

/// Reads the JSON format. A key that varies by field uses its default
/// label; a key with no label is left out.
pub fn parse_json(source: &str) -> Result<Rows, BadLayout> {
    let value: Value = serde_json::from_str(source).map_err(|e| BadLayout(e.to_string()))?;
    let rows = value
        .as_array()
        .ok_or_else(|| BadLayout("a layout is a list of rows".into()))?;
    rows.iter()
        .map(|row| {
            let keys = row
                .as_array()
                .ok_or_else(|| BadLayout("a row is a list of keys".into()))?;
            Ok(keys.iter().filter_map(label).collect())
        })
        .collect()
}

fn label(key: &Value) -> Option<String> {
    let key = match key.get("$").and_then(Value::as_str) {
        Some("variation_selector") => key.get("default")?,
        Some(_) => return None,
        None => key,
    };
    key.get("label")?.as_str().map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lengths(rows: &Rows) -> Vec<usize> {
        rows.iter().map(Vec::len).collect()
    }

    #[test]
    fn english_is_qwerty() {
        let rows = parse_text(include_str!("../layouts/qwerty.txt"), "$");
        assert_eq!(lengths(&rows), [10, 9, 7]);
        assert_eq!(rows[0].concat(), "qwertyuiop");
        assert_eq!(rows[2].concat(), "zxcvbnm");
    }

    #[test]
    fn hebrew_is_si_1452() {
        let rows = parse_json(include_str!("../layouts/hebrew.json")).expect("the layout reads");
        assert_eq!(lengths(&rows), [10, 10, 9]);
        assert_eq!(rows[0].concat(), "'-קראטוןםפ");
        assert_eq!(rows[1].concat(), "שדגכעיחלךף");
        assert_eq!(rows[2].concat(), "זסבהנמצתץ");
    }

    #[test]
    fn symbols_take_the_local_currency() {
        let rows = parse_text(include_str!("../layouts/symbols.txt"), "₪");
        assert_eq!(lengths(&rows), [10, 10, 7]);
        assert_eq!(rows[1][2], "₪");
        assert_eq!(rows[1].concat(), "@#₪_&-+()/");
    }

    #[test]
    fn the_number_row_is_one_to_zero() {
        let rows = parse_text(include_str!("../layouts/number_row_basic.txt"), "$");
        assert_eq!(
            rows,
            vec!["1234567890".chars().map(String::from).collect::<Vec<_>>()]
        );
    }

    #[test]
    fn long_press_keys_and_extra_blank_lines_are_skipped() {
        assert_eq!(
            parse_text("\n\na 1 2\nb\n\n\nc ç\n", "$"),
            vec![vec!["a".to_owned(), "b".to_owned()], vec!["c".to_owned()]]
        );
    }

    #[test]
    fn broken_json_is_an_error() {
        assert!(parse_json("{").is_err());
        assert!(parse_json("{}").is_err());
        assert!(parse_json("[{}]").is_err());
        assert_eq!(
            parse_json(r#"[[{"label":"x"},{"type":"placeholder"}]]"#).unwrap(),
            vec![vec!["x".to_owned()]]
        );
    }
}
