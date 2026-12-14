# cosmic-text 0.15.0, with one fix

This is cosmic-text 0.15.0 as published on crates.io, by the cosmic-text
authors (MIT OR Apache-2.0, see `LICENSE-MIT` and `LICENSE-APACHE`). The
workspace uses it in place of the published crate through `[patch.crates-io]`
in the top `Cargo.toml`, because iced 0.14 needs cosmic-text 0.15.

Only `Cargo.toml` differs: tests, benchmarks, dev-dependencies and the test
profile are removed, since their files are not copied.
