//! Checks the lock screen PIN and counts wrong guesses.
//!
//! The pieces are kept apart from the program around them so they can be
//! tested without sockets: [`credential`] is the stored verifier and its
//! file format, [`store`] reads and writes the files, [`throttle`] is the
//! schedule of waits, and [`auth`] ties them together. See
//! `docs/adr/0006-lock-screen-passcode.md`.

pub mod auth;
pub mod credential;
pub mod store;
pub mod throttle;
