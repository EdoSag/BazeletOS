//! The stored credential: what kind of secret it is, and its verifier.
//!
//! The file is a few lines of text:
//!
//! ```text
//! bazeletos-credential 1
//! kind=pin
//! verifier=$argon2id$v=19$m=65536,t=3,p=1$<salt>$<hash>
//! ```
//!
//! The PIN itself is never stored. Anything that does not match this format
//! exactly is [`Damaged`], and a damaged credential keeps the session locked.

use argon2::{Argon2, Params, PasswordHash, PasswordHasher, PasswordVerifier};

/// The version of the file format this code writes and reads.
const FORMAT_VERSION: u32 = 1;

/// The Argon2id settings new verifiers use: 64 MiB, 3 passes, 1 lane. This
/// is the second setting RFC 9106 recommends; the first needs 2 GiB.
pub fn default_params() -> Params {
    Params::new(64 * 1024, 3, 1, None).expect("the recommended settings are valid")
}

/// What kind of secret unlocks the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Digits only, typed on a keypad.
    Pin,
    /// Any text. Reserved until the toolkit takes text input.
    Passphrase,
}

impl Kind {
    const fn name(self) -> &'static str {
        match self {
            Self::Pin => "pin",
            Self::Passphrase => "passphrase",
        }
    }
}

/// The credential file is not in the expected format.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Damaged;

/// A stored credential.
#[derive(Clone, PartialEq, Eq)]
pub struct Credential {
    kind: Kind,
    /// An Argon2id hash in the PHC string format.
    verifier: String,
}

impl std::fmt::Debug for Credential {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The verifier is not secret, but it is what an attacker would brute
        // force, so it stays out of logs.
        f.debug_struct("Credential")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

fn header() -> String {
    format!("{}-credential {FORMAT_VERSION}", branding::SYSTEM_ID)
}

impl Credential {
    /// Hashes a new secret with a fresh random salt.
    pub fn create(
        kind: Kind,
        secret: &[u8],
        params: &Params,
    ) -> Result<Self, argon2::password_hash::Error> {
        let hash = Argon2::from(params).hash_password(secret)?;
        Ok(Self {
            kind,
            verifier: hash.to_string(),
        })
    }

    /// The kind of secret.
    pub const fn kind(&self) -> Kind {
        self.kind
    }

    /// Whether `secret` is the stored secret. Takes as long as one hash.
    pub fn verify(&self, secret: &[u8]) -> bool {
        Argon2::default()
            .verify_password(secret, self.verifier.as_str())
            .is_ok()
    }

    /// Whether the verifier was made with these settings. If not, it should
    /// be made again after the next correct secret.
    pub fn uses(&self, params: &Params) -> bool {
        let Ok(hash) = PasswordHash::new(&self.verifier) else {
            return false;
        };
        Params::try_from(&hash).is_ok_and(|stored| {
            stored.m_cost() == params.m_cost()
                && stored.t_cost() == params.t_cost()
                && stored.p_cost() == params.p_cost()
        })
    }

    /// The file contents.
    pub fn format(&self) -> String {
        format!(
            "{}\nkind={}\nverifier={}\n",
            header(),
            self.kind.name(),
            self.verifier
        )
    }

    /// Reads the file contents.
    pub fn parse(text: &str) -> Result<Self, Damaged> {
        let text = text.strip_suffix('\n').ok_or(Damaged)?;
        let mut lines = text.split('\n');
        if lines.next() != Some(header().as_str()) {
            return Err(Damaged);
        }
        let kind = match lines.next() {
            Some("kind=pin") => Kind::Pin,
            Some("kind=passphrase") => Kind::Passphrase,
            _ => return Err(Damaged),
        };
        let verifier = lines
            .next()
            .and_then(|line| line.strip_prefix("verifier="))
            .ok_or(Damaged)?;
        if lines.next().is_some() {
            return Err(Damaged);
        }
        let hash = PasswordHash::new(verifier).map_err(|_| Damaged)?;
        let complete = hash.algorithm.as_str() == argon2::ARGON2ID_IDENT.as_str()
            && hash.salt.is_some()
            && hash.hash.is_some()
            && Params::try_from(&hash).is_ok();
        if !complete {
            return Err(Damaged);
        }
        Ok(Self {
            kind,
            verifier: verifier.to_owned(),
        })
    }
}

#[cfg(test)]
pub(crate) fn test_params() -> Params {
    // The smallest valid settings, so tests run fast.
    Params::new(8, 1, 1, None).expect("valid")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_verifies_and_others_do_not() {
        let credential = Credential::create(Kind::Pin, b"123456", &test_params()).unwrap();
        assert!(credential.verify(b"123456"));
        assert!(!credential.verify(b"123457"));
        assert!(!credential.verify(b""));
    }

    #[test]
    fn the_same_secret_gets_a_different_salt() {
        let a = Credential::create(Kind::Pin, b"123456", &test_params()).unwrap();
        let b = Credential::create(Kind::Pin, b"123456", &test_params()).unwrap();
        assert_ne!(a.verifier, b.verifier);
    }

    #[test]
    fn the_file_round_trips() {
        let credential = Credential::create(Kind::Pin, b"123456", &test_params()).unwrap();
        let text = credential.format();
        assert!(text.starts_with(&format!("{}-credential 1\nkind=pin\n", branding::SYSTEM_ID)));
        assert!(!text.contains("123456"));
        let read = Credential::parse(&text).unwrap();
        assert_eq!(read, credential);
        assert!(read.verify(b"123456"));
    }

    #[test]
    fn new_verifiers_use_the_recommended_settings() {
        let params = default_params();
        assert_eq!(
            (params.m_cost(), params.t_cost(), params.p_cost()),
            (65536, 3, 1)
        );
    }

    #[test]
    fn old_settings_are_noticed() {
        let credential = Credential::create(Kind::Pin, b"123456", &test_params()).unwrap();
        assert!(credential.uses(&test_params()));
        assert!(!credential.uses(&Params::new(16, 1, 1, None).unwrap()));
    }

    #[test]
    fn anything_else_is_damaged() {
        let good = Credential::create(Kind::Pin, b"123456", &test_params())
            .unwrap()
            .format();
        let verifier_line = good.lines().nth(2).unwrap().to_owned();
        let cases = [
            String::new(),
            good.trim_end().to_owned(),
            good.replace("credential 1", "credential 2"),
            good.replace("kind=pin", "kind=face"),
            good.replace("argon2id", "argon2i"),
            good.replace(&verifier_line, "verifier="),
            good.replace(&verifier_line, "verifier=$argon2id$v=19$m=8,t=1,p=1"),
            format!("{good}extra=1\n"),
            good.replace('\n', "\r\n"),
        ];
        for case in cases {
            assert_eq!(Credential::parse(&case), Err(Damaged), "{case:?}");
        }
    }

    #[test]
    fn debug_hides_the_verifier() {
        let credential = Credential::create(Kind::Pin, b"123456", &test_params()).unwrap();
        assert!(!format!("{credential:?}").contains("argon2id"));
    }
}
