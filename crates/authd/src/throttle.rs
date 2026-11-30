//! How long to wait after wrong guesses.

use std::time::Duration;

/// Wrong guesses in a row that cost nothing.
pub const FREE_TRIES: u32 = 5;

/// The first wait, after the first wrong guess past the free ones.
const FIRST_WAIT: Duration = Duration::from_secs(30);

/// The longest wait.
const MAX_WAIT: Duration = Duration::from_secs(60 * 60);

/// The wait after this many wrong guesses in a row: none for the first
/// five, then 30 seconds, doubling each time, up to an hour.
pub fn wait_after(failures: u32) -> Duration {
    let Some(extra) = failures.checked_sub(FREE_TRIES + 1) else {
        return Duration::ZERO;
    };
    // 30 s × 2^7 is already past the cap, so larger shifts are not needed.
    let factor = 1u32 << extra.min(7);
    FIRST_WAIT.saturating_mul(factor).min(MAX_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_schedule() {
        let secs = |n| wait_after(n).as_secs();
        assert_eq!((0..=5).map(secs).collect::<Vec<_>>(), [0; 6]);
        assert_eq!(secs(6), 30);
        assert_eq!(secs(7), 60);
        assert_eq!(secs(8), 120);
        assert_eq!(secs(12), 1920);
        assert_eq!(secs(13), 3600);
        assert_eq!(secs(u32::MAX), 3600);
    }
}
