//! What `authd` answers to each request.
//!
//! Time is passed in as the time since boot, so tests can move it.

use std::time::Duration;

use argon2::Params;
use control::{MIN_NEW_PIN, Pin, Reply, Request};

use crate::{
    credential::{Credential, Damaged, Kind},
    store::Store,
    throttle::wait_after,
};

/// The checker and its memory of wrong guesses.
pub struct Auth {
    store: Store,
    params: Params,
    /// Wrong guesses in a row, as last saved.
    failures: u32,
    /// No guess is checked before this time since boot.
    wait_until: Duration,
}

/// Whole seconds from `now` to `until`, rounded up.
fn seconds_left(now: Duration, until: Duration) -> u64 {
    let left = until.saturating_sub(now);
    left.as_secs() + u64::from(left.subsec_nanos() > 0)
}

impl Auth {
    /// Starts with the saved count of wrong guesses.
    ///
    /// If that count calls for a wait, the whole wait starts now: restarting
    /// never shortens it.
    pub fn new(store: Store, params: Params, now: Duration) -> Self {
        let failures = store.load_failures();
        Self {
            store,
            params,
            failures,
            wait_until: now + wait_after(failures),
        }
    }

    /// Wrong guesses in a row.
    pub const fn failures(&self) -> u32 {
        self.failures
    }

    /// Answers one request.
    pub fn handle(&mut self, request: &Request, now: Duration) -> Reply {
        let credential = match self.store.load_credential() {
            Err(Damaged) => return Reply::Damaged,
            Ok(credential) => credential,
        };
        match (request, credential) {
            (Request::Setup(pin), None) => self.setup(pin),
            (Request::Status | Request::Attempt(_), None) => Reply::NeedsSetup,
            (Request::Attempt(pin), Some(credential)) => self.attempt(&credential, pin, now),
            // A PIN exists, so setup is refused; say what to do instead.
            (Request::Status | Request::Setup(_), Some(_)) => {
                self.waiting(now).unwrap_or(Reply::Ready)
            }
        }
    }

    fn waiting(&self, now: Duration) -> Option<Reply> {
        (now < self.wait_until).then(|| Reply::Wait(seconds_left(now, self.wait_until)))
    }

    fn setup(&mut self, pin: &Pin) -> Reply {
        if pin.len() < MIN_NEW_PIN {
            return Reply::TooShort;
        }
        let Ok(credential) = Credential::create(Kind::Pin, pin.as_bytes(), &self.params) else {
            return Reply::Failed;
        };
        if self.store.save_credential(&credential).is_err() {
            return Reply::Failed;
        }
        self.failures = 0;
        let _ = self.store.save_failures(0);
        Reply::Granted
    }

    fn attempt(&mut self, credential: &Credential, pin: &Pin, now: Duration) -> Reply {
        if let Some(wait) = self.waiting(now) {
            return wait;
        }
        if credential.kind() != Kind::Pin {
            // The lock screen only has a keypad so far.
            return Reply::Damaged;
        }
        // Count the guess before checking it, so cutting the power during
        // the check cannot make it free.
        let counted = self.failures.saturating_add(1);
        if self.store.save_failures(counted).is_err() {
            return Reply::Failed;
        }
        self.failures = counted;

        if credential.verify(pin.as_bytes()) {
            self.failures = 0;
            let _ = self.store.save_failures(0);
            if !credential.uses(&self.params)
                && let Ok(upgraded) = Credential::create(Kind::Pin, pin.as_bytes(), &self.params)
            {
                let _ = self.store.save_credential(&upgraded);
            }
            Reply::Granted
        } else {
            let wait = wait_after(self.failures);
            self.wait_until = now + wait;
            Reply::Wrong(seconds_left(now, self.wait_until))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{credential::test_params, store::tests::TempDir, throttle::FREE_TRIES};

    fn pin(text: &str) -> Request {
        Request::Attempt(Pin::parse(text).unwrap())
    }

    fn setup(text: &str) -> Request {
        Request::Setup(Pin::parse(text).unwrap())
    }

    const T0: Duration = Duration::from_secs(1000);

    fn ready(temp: &TempDir) -> Auth {
        let mut auth = Auth::new(temp.store(), test_params(), T0);
        assert_eq!(auth.handle(&setup("246810"), T0), Reply::Granted);
        auth
    }

    #[test]
    fn first_run_asks_for_a_pin() {
        let temp = TempDir::new();
        let mut auth = Auth::new(temp.store(), test_params(), T0);
        assert_eq!(auth.handle(&Request::Status, T0), Reply::NeedsSetup);
        assert_eq!(auth.handle(&pin("123456"), T0), Reply::NeedsSetup);
        assert_eq!(auth.handle(&setup("12345"), T0), Reply::TooShort);
        assert_eq!(auth.handle(&setup("123456"), T0), Reply::Granted);
        assert_eq!(auth.handle(&Request::Status, T0), Reply::Ready);
    }

    #[test]
    fn setup_cannot_replace_a_pin() {
        let temp = TempDir::new();
        let mut auth = ready(&temp);
        assert_eq!(auth.handle(&setup("111111"), T0), Reply::Ready);
        assert_eq!(auth.handle(&pin("111111"), T0), Reply::Wrong(0));
        assert_eq!(auth.handle(&pin("246810"), T0), Reply::Granted);
    }

    #[test]
    fn five_free_tries_then_growing_waits() {
        let temp = TempDir::new();
        let mut auth = ready(&temp);
        let mut now = T0;
        for _ in 0..FREE_TRIES {
            assert_eq!(auth.handle(&pin("000000"), now), Reply::Wrong(0));
        }
        assert_eq!(auth.handle(&pin("000000"), now), Reply::Wrong(30));
        // During the wait nothing is checked, not even the right PIN.
        now += Duration::from_secs(29);
        assert_eq!(auth.handle(&pin("246810"), now), Reply::Wait(1));
        assert_eq!(auth.handle(&Request::Status, now), Reply::Wait(1));
        assert_eq!(auth.failures(), 6);
        now += Duration::from_secs(1);
        assert_eq!(auth.handle(&pin("000000"), now), Reply::Wrong(60));
        now += Duration::from_secs(60);
        assert_eq!(auth.handle(&pin("246810"), now), Reply::Granted);
        assert_eq!(auth.failures(), 0);
        assert_eq!(auth.handle(&pin("000000"), now), Reply::Wrong(0));
    }

    #[test]
    fn a_restart_keeps_the_count_and_restarts_the_wait() {
        let temp = TempDir::new();
        let mut auth = ready(&temp);
        for _ in 0..=FREE_TRIES {
            auth.handle(&pin("000000"), T0);
        }
        drop(auth);
        // The boot clock may have moved on; the full wait starts again.
        let later = T0 + Duration::from_secs(10_000);
        let mut auth = Auth::new(temp.store(), test_params(), later);
        assert_eq!(auth.failures(), FREE_TRIES + 1);
        assert_eq!(auth.handle(&Request::Status, later), Reply::Wait(30));
    }

    #[test]
    fn a_guess_that_cannot_be_counted_is_not_checked() {
        let temp = TempDir::new();
        let mut auth = ready(&temp);
        // Make the throttle file impossible to replace.
        let throttle = temp.store().dir().join("throttle");
        std::fs::remove_file(&throttle).unwrap();
        std::fs::create_dir(&throttle).unwrap();
        assert_eq!(auth.handle(&pin("246810"), T0), Reply::Failed);
        assert_eq!(auth.failures(), 0);
    }

    #[test]
    fn a_damaged_credential_fails_closed() {
        let temp = TempDir::new();
        let mut auth = ready(&temp);
        std::fs::write(temp.store().dir().join("credential"), "garbage\n").unwrap();
        assert_eq!(auth.handle(&pin("246810"), T0), Reply::Damaged);
        assert_eq!(auth.handle(&setup("135790"), T0), Reply::Damaged);
        assert_eq!(auth.handle(&Request::Status, T0), Reply::Damaged);
    }

    #[test]
    fn old_settings_are_upgraded_after_a_correct_pin() {
        let temp = TempDir::new();
        let store = temp.store();
        let old = Params::new(16, 1, 1, None).unwrap();
        let credential = Credential::create(Kind::Pin, b"246810", &old).unwrap();
        store.save_credential(&credential).unwrap();

        let mut auth = Auth::new(store.clone(), test_params(), T0);
        assert_eq!(auth.handle(&pin("246810"), T0), Reply::Granted);
        let upgraded = store.load_credential().unwrap().unwrap();
        assert!(upgraded.uses(&test_params()));
        assert!(upgraded.verify(b"246810"));
    }

    #[test]
    fn seconds_round_up() {
        let s = Duration::from_secs;
        assert_eq!(seconds_left(s(10), s(40)), 30);
        assert_eq!(seconds_left(s(10) + Duration::from_millis(1), s(40)), 30);
        assert_eq!(seconds_left(s(50), s(40)), 0);
    }
}
