# cosmic-text 0.15.0, with one fix

This is cosmic-text 0.15.0 as published on crates.io, by the cosmic-text
authors (MIT OR Apache-2.0, see `LICENSE-MIT` and `LICENSE-APACHE`). The
workspace uses it in place of the published crate through `[patch.crates-io]`
in the top `Cargo.toml`, because iced 0.14 needs cosmic-text 0.15.

Only `Cargo.toml` (tests, benchmarks, dev-dependencies and the test profile
removed, since their files are not copied) and `src/shape.rs` differ.

## The fix in `src/shape.rs`

Issue #13. Text is split into spans of one direction. When wrapping, a span's
first word that did not fit was added to the line anyway if the line was
filled by an earlier span, so the line overflowed. In Hebrew this happens at
every number or English word: a Hebrew line with a phone number in it ran
past its container. Both places that commit a line now also commit it when
an earlier span left words on it. Each is marked with a `BazeletOS:` comment.

cosmic-text 0.18.0 rewrote this code and no longer has the defect: with the
test strings in `crates/ui/src/wrapping_tests.rs`, it breaks the lines where
this patched copy does.

## Removing this copy

When iced moves to cosmic-text 0.18 or later, delete this directory and the
`[patch.crates-io]` entry, and check that the wrapping tests in `crates/ui`
still pass.
