//! Where the credential and the count of wrong guesses are kept.
//!
//! One folder, readable only by its owner. Every write goes to a temporary
//! file that is synced and then renamed over the old one, so a power cut
//! leaves either the old file or the new one, never half of each.

use std::{
    fs::{self, DirBuilder, File, OpenOptions},
    io::{self, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

use crate::credential::{Credential, Damaged};

const CREDENTIAL: &str = "credential";
const THROTTLE: &str = "throttle";

/// The default folder: `$XDG_STATE_HOME/<system>/auth`, or
/// `~/.local/state/<system>/auth`. `None` if neither variable is set.
pub fn default_dir(get: impl Fn(&str) -> Option<String>) -> Option<PathBuf> {
    let state = get("XDG_STATE_HOME")
        .filter(|path| Path::new(path).is_absolute())
        .map(PathBuf::from)
        .or_else(|| get("HOME").map(|home| Path::new(&home).join(".local/state")))?;
    Some(state.join(branding::SYSTEM_ID).join("auth"))
}

/// The folder that holds the files.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

fn throttle_header() -> String {
    format!("{}-throttle 1", branding::SYSTEM_ID)
}

impl Store {
    /// Uses this folder. Nothing is created until the first write.
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// The folder.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Reads the credential. `Ok(None)` if none was ever saved; `Err` if the
    /// file exists but cannot be read or is not in the format.
    pub fn load_credential(&self) -> Result<Option<Credential>, Damaged> {
        match fs::read_to_string(self.dir.join(CREDENTIAL)) {
            Ok(text) => Credential::parse(&text).map(Some),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err(Damaged),
        }
    }

    /// Saves the credential, replacing any old one.
    pub fn save_credential(&self, credential: &Credential) -> io::Result<()> {
        self.write(CREDENTIAL, &credential.format())
    }

    /// Reads the number of wrong guesses in a row.
    ///
    /// A missing file means none. A file that cannot be read counts as all
    /// the free tries used, so the next wrong guess starts the waits.
    pub fn load_failures(&self) -> u32 {
        let text = match fs::read_to_string(self.dir.join(THROTTLE)) {
            Ok(text) => text,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return 0,
            Err(_) => return crate::throttle::FREE_TRIES,
        };
        let parsed = text
            .strip_prefix(&throttle_header())
            .and_then(|rest| rest.strip_prefix("\nfailures="))
            .and_then(|rest| rest.strip_suffix('\n'))
            .and_then(|number| number.parse().ok());
        parsed.unwrap_or(crate::throttle::FREE_TRIES)
    }

    /// Saves the number of wrong guesses in a row, and waits until it is on
    /// disk.
    pub fn save_failures(&self, failures: u32) -> io::Result<()> {
        self.write(
            THROTTLE,
            &format!("{}\nfailures={failures}\n", throttle_header()),
        )
    }

    /// Creates the folder, owner only.
    fn ensure_dir(&self) -> io::Result<()> {
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.dir)?;
        // An existing folder may have looser permissions.
        fs::set_permissions(&self.dir, fs::Permissions::from_mode(0o700))
    }

    fn write(&self, name: &str, contents: &str) -> io::Result<()> {
        self.ensure_dir()?;
        let temporary = self.dir.join(format!(".{name}.new"));
        let mut file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&temporary)?;
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, self.dir.join(name))?;
        // The rename itself is on disk only once the folder is synced.
        File::open(&self.dir)?.sync_all()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::*;
    use crate::credential::{Kind, test_params};

    /// A fresh folder under the system's temporary folder. Removed on drop.
    pub(crate) struct TempDir(pub PathBuf);

    impl TempDir {
        pub(crate) fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let path = std::env::temp_dir().join(format!(
                "authd-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = fs::remove_dir_all(&path);
            Self(path)
        }

        pub(crate) fn store(&self) -> Store {
            Store::new(self.0.join("auth"))
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_default_folder() {
        let env = |vars: &'static [(&'static str, &'static str)]| {
            move |name: &str| {
                vars.iter()
                    .find(|(key, _)| *key == name)
                    .map(|(_, value)| (*value).to_owned())
            }
        };
        let id = branding::SYSTEM_ID;
        assert_eq!(
            default_dir(env(&[("XDG_STATE_HOME", "/s"), ("HOME", "/h")])),
            Some(PathBuf::from(format!("/s/{id}/auth")))
        );
        assert_eq!(
            default_dir(env(&[("XDG_STATE_HOME", "relative"), ("HOME", "/h")])),
            Some(PathBuf::from(format!("/h/.local/state/{id}/auth")))
        );
        assert_eq!(default_dir(env(&[])), None);
    }

    #[test]
    fn nothing_saved_yet() {
        let temp = TempDir::new();
        let store = temp.store();
        assert_eq!(store.load_credential(), Ok(None));
        assert_eq!(store.load_failures(), 0);
    }

    #[test]
    fn a_credential_is_saved_owner_only() {
        let temp = TempDir::new();
        let store = temp.store();
        let credential = Credential::create(Kind::Pin, b"123456", &test_params()).unwrap();
        store.save_credential(&credential).unwrap();
        assert_eq!(store.load_credential(), Ok(Some(credential)));

        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(store.dir()), 0o700);
        assert_eq!(mode(&store.dir().join(CREDENTIAL)), 0o600);
        // No temporary file is left behind.
        let names: Vec<_> = fs::read_dir(store.dir())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, [CREDENTIAL]);
    }

    #[test]
    fn a_damaged_credential_is_reported() {
        let temp = TempDir::new();
        let store = temp.store();
        store.ensure_dir().unwrap();
        fs::write(store.dir().join(CREDENTIAL), "garbage\n").unwrap();
        assert_eq!(store.load_credential(), Err(Damaged));
    }

    #[test]
    fn failures_round_trip_and_damage_is_not_a_reset() {
        let temp = TempDir::new();
        let store = temp.store();
        store.save_failures(7).unwrap();
        assert_eq!(store.load_failures(), 7);
        fs::write(store.dir().join(THROTTLE), "failures=0\n").unwrap();
        assert_eq!(store.load_failures(), crate::throttle::FREE_TRIES);
    }
}
