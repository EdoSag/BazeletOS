//! The lock state of the session, kept apart from Wayland so it can be tested.
//!
//! Rules, from the security model in `docs/PLAN.md` and ADRs 0005 and 0006:
//!
//! - The session starts locked. Nothing but the lock screen is drawn or
//!   receives input until an unlock is accepted.
//! - An unlock is accepted only from the lock screen that holds the lock,
//!   and only while a grant from `authd` is held. A grant is used up by the
//!   unlock and expires after [`GRANT_LIFETIME`].
//! - If the lock screen goes away while the session is locked, the session
//!   stays locked. A crashed lock screen must never reveal the session.

use std::time::{Duration, Instant};

/// How long a grant from `authd` waits for the lock screen to unlock.
pub const GRANT_LIFETIME: Duration = Duration::from_secs(5);

/// Whether the session is locked, and who holds the lock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lock {
    /// Locked. `held` says whether a lock screen client currently holds the
    /// lock. Without one the screen stays blank.
    Locked {
        /// A lock screen client holds the lock.
        held: bool,
    },
    /// Unlocked. Apps and the home screen are visible.
    Unlocked,
}

/// The lock state and any pending grant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Session {
    lock: Lock,
    /// A correct PIN was entered; an unlock is accepted until this time.
    grant_until: Option<Instant>,
}

impl Session {
    /// The state at start-up: locked, with no lock screen yet.
    pub const fn new() -> Self {
        Self {
            lock: Lock::Locked { held: false },
            grant_until: None,
        }
    }

    /// The lock state.
    #[cfg(test)]
    pub const fn lock(self) -> Lock {
        self.lock
    }

    /// Whether the session is locked.
    pub const fn is_locked(self) -> bool {
        matches!(self.lock, Lock::Locked { .. })
    }

    /// A lock screen client asked to take the lock.
    ///
    /// Returns `true` if the request is granted. A second lock screen cannot
    /// take a lock that another one already holds.
    pub fn request_lock(&mut self) -> bool {
        match self.lock {
            Lock::Locked { held: true } => false,
            Lock::Locked { held: false } | Lock::Unlocked => {
                self.lock = Lock::Locked { held: true };
                self.grant_until = None;
                true
            }
        }
    }

    /// The compositor locks the session itself, before any lock screen runs.
    /// Everything is hidden at once.
    pub fn lock_now(&mut self) {
        if self.lock == Lock::Unlocked {
            self.lock = Lock::Locked { held: false };
            self.grant_until = None;
        }
    }

    /// `authd` reported a correct PIN.
    pub fn grant(&mut self, now: Instant) {
        if self.is_locked() {
            self.grant_until = Some(now + GRANT_LIFETIME);
        }
    }

    /// The client that holds the lock asked to unlock.
    ///
    /// Returns `true` if the session is now unlocked. Without a live grant
    /// the request is refused and the lock screen loses the lock; the
    /// session stays locked until a new lock screen takes it.
    pub fn unlock(&mut self, now: Instant) -> bool {
        let granted = self.grant_until.take().is_some_and(|until| now < until);
        match self.lock {
            Lock::Locked { held: true } if granted => {
                self.lock = Lock::Unlocked;
                true
            }
            Lock::Locked { held: true } => {
                self.lock = Lock::Locked { held: false };
                false
            }
            Lock::Locked { held: false } => false,
            Lock::Unlocked => true,
        }
    }

    /// The client that held the lock went away without unlocking.
    pub fn holder_gone(&mut self) {
        if self.is_locked() {
            self.lock = Lock::Locked { held: false };
        }
    }
}

impl Default for Session {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> Instant {
        Instant::now()
    }

    #[test]
    fn starts_locked() {
        assert!(Session::new().is_locked());
    }

    #[test]
    fn lock_grant_then_unlock() {
        let now = t0();
        let mut session = Session::new();
        assert!(session.request_lock());
        session.grant(now);
        assert!(session.unlock(now));
        assert_eq!(session.lock(), Lock::Unlocked);
    }

    #[test]
    fn unlock_without_a_grant_is_refused_and_drops_the_holder() {
        let now = t0();
        let mut session = Session::new();
        assert!(session.request_lock());
        assert!(!session.unlock(now));
        assert_eq!(session.lock(), Lock::Locked { held: false });
        // A new lock screen can take over.
        assert!(session.request_lock());
    }

    #[test]
    fn a_grant_expires() {
        let now = t0();
        let mut session = Session::new();
        assert!(session.request_lock());
        session.grant(now);
        assert!(!session.unlock(now + GRANT_LIFETIME));
        assert!(session.is_locked());
    }

    #[test]
    fn a_grant_is_used_once() {
        let now = t0();
        let mut session = Session::new();
        assert!(session.request_lock());
        session.grant(now);
        assert!(session.unlock(now));
        session.lock_now();
        assert!(session.request_lock());
        assert!(!session.unlock(now), "the old grant was used up");
    }

    #[test]
    fn locking_again_drops_a_grant() {
        let now = t0();
        let mut session = Session::new();
        assert!(session.request_lock());
        session.grant(now);
        session.holder_gone();
        // The grant would still be live, but a new lock clears it.
        assert!(session.request_lock());
        assert!(!session.unlock(now));
    }

    #[test]
    fn a_grant_while_unlocked_is_ignored() {
        let now = t0();
        let mut session = Session {
            lock: Lock::Unlocked,
            grant_until: None,
        };
        session.grant(now);
        session.lock_now();
        assert!(session.request_lock());
        assert!(!session.unlock(now));
    }

    #[test]
    fn unlock_without_a_holder_is_ignored() {
        let now = t0();
        let mut session = Session::new();
        session.grant(now);
        assert!(!session.unlock(now));
        assert!(session.is_locked());
    }

    #[test]
    fn a_second_lock_screen_is_refused() {
        let mut session = Session::new();
        assert!(session.request_lock());
        assert!(!session.request_lock());
    }

    #[test]
    fn a_crashed_lock_screen_leaves_the_session_locked() {
        let mut session = Session::new();
        assert!(session.request_lock());
        session.holder_gone();
        assert_eq!(session.lock(), Lock::Locked { held: false });
    }

    #[test]
    fn the_compositor_can_lock_at_once() {
        let mut session = Session {
            lock: Lock::Unlocked,
            grant_until: None,
        };
        session.lock_now();
        assert_eq!(session.lock(), Lock::Locked { held: false });
        assert!(session.request_lock());
    }
}
