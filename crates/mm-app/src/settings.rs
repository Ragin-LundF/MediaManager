//! Settings in the database and API keys in a file of their own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::{fs, io};

use keyring::v1::Entry;
use mm_domain::metadata::Provider;
use mm_domain::profile::MediaServer;
use mm_domain::settings::Settings;
use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;

use crate::{App, Error, Reply};

/// The login at Trakt, apart from the app key.
pub(crate) const TRAKT_TOKENS: &str = "trakt-login";

/// What the user enters to be let in somewhere.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Secret {
    /// The API key of a metadata source; for Trakt the client id of the user's app, and its secret if it needs one.
    Source(Provider),
    /// API key, token, or user name and password.
    Server(MediaServer),
    /// The API key of OpenSubtitles.com.
    Subtitles,
    /// User name and password at OpenSubtitles.com, with a space between them.
    SubtitleAccount,
}

impl Secret {
    /// For [`SecretStore`].
    pub(crate) fn name(&self) -> String {
        match self {
            Self::Source(provider) => secret_name(provider),
            Self::Server(server) => format!("server-{}", server.name().to_lowercase()),
            Self::Subtitles => "api-key-opensubtitles".to_owned(),
            Self::SubtitleAccount => "opensubtitles-login".to_owned(),
        }
    }
}

impl From<Provider> for Secret {
    fn from(provider: Provider) -> Self {
        Self::Source(provider)
    }
}

impl From<MediaServer> for Secret {
    fn from(server: MediaServer) -> Self {
        Self::Server(server)
    }
}

/// The place for the secrets could not be used. The cause goes to the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the stored keys cannot be used")]
pub struct SecretError;

/// Where API keys are kept. Calls may block.
pub trait SecretStore: Send + Sync {
    /// # Errors
    /// The store cannot be read. A secret that was never set is no error.
    fn get(&self, name: &str) -> std::result::Result<Option<String>, SecretError>;

    /// # Errors
    /// The store cannot be written.
    fn set(&self, name: &str, secret: &str) -> std::result::Result<(), SecretError>;

    /// # Errors
    /// The store cannot be written. A secret that was never set is no error.
    fn remove(&self, name: &str) -> std::result::Result<(), SecretError>;
}

impl From<SecretError> for Error {
    fn from(_: SecretError) -> Self {
        Self::Secrets
    }
}

impl App {
    pub fn settings(&self) -> Reply<Settings> {
        self.run(|core| Ok(core.settings()?))
    }

    /// They must come from the user: what is allowed in them is allowed from now on.
    pub fn save_settings(&self, settings: Settings) -> Reply<()> {
        self.run(move |core| {
            let before = core.store.settings()?;
            core.store.save_settings(&settings)?;
            core.consents.keep(&before, &settings).map_err(Error::DataFolder)?;
            // Other templates make other names.
            core.events.note_change();
            core.events.watch().refresh();
            Ok(())
        })
    }

    pub fn has_api_key(&self, secret: impl Into<Secret>) -> Reply<bool> {
        let name = secret.into().name();
        self.run(move |core| Ok(core.secrets.get(&name)?.is_some()))
    }

    /// Stores the key; a blank one removes it.
    pub fn set_api_key(&self, secret: impl Into<Secret>, key: String) -> Reply<()> {
        let secret = secret.into();
        self.run(move |core| {
            let (name, key) = (secret.name(), key.trim());
            // A login belongs to the app it was made with.
            let mut login = (secret == Secret::Source(Provider::Trakt)).then(|| core.trakt_login());
            if let Some(awaited) = &mut login {
                **awaited = None;
                core.secrets.remove(TRAKT_TOKENS)?;
            }
            Ok(if key.is_empty() { core.secrets.remove(&name) } else { core.secrets.set(&name, key) }?)
        })
    }
}

/// For `SecretStore`.
pub(crate) fn secret_name(provider: &Provider) -> String {
    format!("api-key-{}", provider.as_str())
}

const FILE: &str = "keys.json";
/// The entry of the keychain that had all secrets for a while.
const ALL: &str = "all-keys";

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Keys {
    secrets: BTreeMap<String, String>,
    /// Entries of the keychain that count no more: taken over, replaced or never there.
    moved: BTreeSet<String>,
}

/// Keeps all secrets in one file that only this user can read, because macOS asks about the keychain after each update of
/// an app without a certificate of Apple. What older versions left in the keychain (`old`) moves here when it is needed.
pub(crate) struct KeyFile<S> {
    folder: PathBuf,
    old: S,
    /// Whether the keychain refused. It is not asked again before the next start. Held while macOS asks, so that several
    /// threads lead to one question.
    is_refused: Mutex<bool>,
}

type Answer<T> = std::result::Result<T, SecretError>;

impl<S: SecretStore> KeyFile<S> {
    /// `folder`: not that of the data, which can be on a drive that goes to others.
    pub fn new(folder: &Path, old: S) -> Self {
        Self { folder: folder.to_owned(), old, is_refused: Mutex::default() }
    }

    fn lock(&self) -> MutexGuard<'_, bool> {
        self.is_refused.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn read(&self) -> Answer<Keys> {
        let failed = |error: &io::Error| {
            tracing::error!(%error, "the file with the keys cannot be read");
            SecretError
        };
        match fs::read(self.folder.join(FILE)) {
            // The cause could show a part of a secret.
            Ok(content) => serde_json::from_slice(&content).map_err(|_| failed(&io::ErrorKind::InvalidData.into())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Keys::default()),
            Err(error) => Err(failed(&error)),
        }
    }

    fn write(&self, keys: &Keys) -> Answer<()> {
        let written = || {
            fs::create_dir_all(&self.folder)?;
            // Such a file is only for its owner from the start.
            let file = NamedTempFile::new_in(&self.folder)?;
            serde_json::to_writer_pretty(&file, keys)?;
            file.as_file().sync_all()?;
            file.persist(self.folder.join(FILE))?;
            io::Result::Ok(())
        };
        written().map_err(|error| {
            tracing::error!(%error, "the file with the keys cannot be written");
            SecretError
        })
    }

    /// Takes `name` over from the keychain, and all that is in one entry with it.
    fn take_over(&self, mut keys: Keys, name: &str) -> Answer<Option<String>> {
        let mut taken = Vec::new();
        if !keys.moved.contains(ALL) {
            if let Some(text) = self.old.get(ALL)? {
                let all: BTreeMap<String, String> = serde_json::from_str(&text).map_err(|_| {
                    tracing::error!("the entry in the keychain is damaged");
                    SecretError
                })?;
                for (name, secret) in all {
                    if keys.moved.insert(name.clone()) {
                        keys.secrets.insert(name, secret);
                    }
                }
                taken.push(ALL);
            }
            keys.moved.insert(ALL.to_owned());
        }
        if keys.moved.insert(name.to_owned())
            && let Some(secret) = self.old.get(name)?
        {
            keys.secrets.insert(name.to_owned(), secret);
            taken.push(name);
        }
        self.write(&keys)?;
        for entry in taken {
            // It counts no more, also when it stays.
            let _ = self.old.remove(entry);
        }
        Ok(keys.secrets.remove(name))
    }

    fn change(&self, name: &str, change: impl FnOnce(&mut BTreeMap<String, String>)) -> Answer<()> {
        let _lock = self.lock();
        let mut keys = self.read()?;
        change(&mut keys.secrets);
        let may_have_entry = keys.moved.insert(name.to_owned());
        self.write(&keys)?;
        if may_have_entry {
            let _ = self.old.remove(name);
        }
        Ok(())
    }
}

impl<S: SecretStore> SecretStore for KeyFile<S> {
    fn get(&self, name: &str) -> Answer<Option<String>> {
        let mut is_refused = self.lock();
        let mut keys = self.read()?;
        if let Some(secret) = keys.secrets.remove(name) {
            return Ok(Some(secret));
        }
        if keys.moved.contains(name) {
            return Ok(None);
        }
        if *is_refused {
            return Err(SecretError);
        }
        let taken = self.take_over(keys, name);
        *is_refused = taken.is_err();
        taken
    }

    fn set(&self, name: &str, secret: &str) -> Answer<()> {
        self.change(name, |secrets| _ = secrets.insert(name.to_owned(), secret.to_owned()))
    }

    fn remove(&self, name: &str) -> Answer<()> {
        self.change(name, |secrets| _ = secrets.remove(name))
    }
}

/// The keychain of the system, where older versions kept the secrets.
pub(crate) struct Keychain;

impl Keychain {
    fn entry(name: &str) -> std::result::Result<Entry, SecretError> {
        Entry::new("MediaManager", name).map_err(|error| failed(&error))
    }
}

impl SecretStore for Keychain {
    fn get(&self, name: &str) -> std::result::Result<Option<String>, SecretError> {
        match Self::entry(name)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::v1::Error::NoEntry) => Ok(None),
            Err(error) => Err(failed(&error)),
        }
    }

    fn set(&self, name: &str, secret: &str) -> std::result::Result<(), SecretError> {
        Self::entry(name)?.set_password(secret).map_err(|error| failed(&error))
    }

    fn remove(&self, name: &str) -> std::result::Result<(), SecretError> {
        match Self::entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::v1::Error::NoEntry) => Ok(()),
            Err(error) => Err(failed(&error)),
        }
    }
}

/// Some errors carry the secret, so only their kind is logged.
fn failed(error: &keyring::v1::Error) -> SecretError {
    use keyring::v1::Error as E;
    let cause = match error {
        E::PlatformFailure(cause) | E::NoStorageAccess(cause) => cause.to_string(),
        _ => "unexpected answer".to_owned(),
    };
    tracing::error!(cause, "the keychain cannot be used");
    SecretError
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Entries, and the names of those that were read and found: macOS may ask for each.
    #[derive(Default)]
    struct Entries(Mutex<(BTreeMap<String, String>, Vec<String>)>);

    impl SecretStore for &Entries {
        fn get(&self, name: &str) -> std::result::Result<Option<String>, SecretError> {
            let (entries, read) = &mut *self.0.lock().unwrap();
            let found = entries.get(name).cloned();
            read.extend(found.iter().map(|_| name.to_owned()));
            Ok(found)
        }

        fn set(&self, name: &str, secret: &str) -> std::result::Result<(), SecretError> {
            self.0.lock().unwrap().0.insert(name.to_owned(), secret.to_owned());
            Ok(())
        }

        fn remove(&self, name: &str) -> std::result::Result<(), SecretError> {
            self.0.lock().unwrap().0.remove(name);
            Ok(())
        }
    }

    impl Entries {
        fn names(&self) -> Vec<String> {
            self.0.lock().unwrap().0.keys().cloned().collect()
        }

        fn take_read(&self) -> Vec<String> {
            std::mem::take(&mut self.0.lock().unwrap().1)
        }
    }

    #[test]
    fn all_secrets_move_from_the_keychain_into_a_file_of_the_user() {
        let folder = tempfile::tempdir().unwrap();
        let entries = Entries::default();
        (&entries).set(ALL, r#"{"one": "1", "two": "2", "three": "3"}"#).unwrap();
        for (name, secret) in [("two", "old"), ("four", "4")] {
            (&entries).set(name, secret).unwrap();
        }
        let store = KeyFile::new(folder.path(), &entries);
        store.set("three", "new").unwrap();
        assert_eq!(entries.take_read(), [""; 0], "what is replaced needs no question");
        assert_eq!((store.get("one"), store.get("two")), (Ok(Some("1".to_owned())), Ok(Some("2".to_owned()))));
        assert_eq!((store.get("three"), store.get("four")), (Ok(Some("new".to_owned())), Ok(Some("4".to_owned()))));
        assert_eq!(store.get("none"), Ok(None));
        store.remove("one").unwrap();
        assert_eq!(entries.names(), ["two"], "never read, so nobody was asked about it");

        entries.take_read();
        let next = KeyFile::new(folder.path(), &entries);
        assert_eq!(
            ["one", "two", "four", "none"].map(|name| next.get(name)),
            [Ok(None), Ok(Some("2".to_owned())), Ok(Some("4".to_owned())), Ok(None)]
        );
        assert_eq!(entries.take_read(), [""; 0]);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(folder.path().join(FILE)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
    }

    /// Asks the user, who says no.
    #[derive(Default)]
    struct Refusing(Mutex<usize>);

    impl SecretStore for &Refusing {
        fn get(&self, _: &str) -> Answer<Option<String>> {
            *self.0.lock().unwrap() += 1;
            Err(SecretError)
        }

        fn set(&self, _: &str, _: &str) -> Answer<()> {
            Err(SecretError)
        }

        fn remove(&self, _: &str) -> Answer<()> {
            Err(SecretError)
        }
    }

    #[test]
    fn a_refusal_is_no_reason_to_ask_again_or_to_forget_the_old_keys() {
        let folder = tempfile::tempdir().unwrap();
        let refusing = Refusing::default();
        let store = KeyFile::new(folder.path(), &refusing);
        assert_eq!((store.get("one"), store.get("two")), (Err(SecretError), Err(SecretError)));
        assert_eq!(*refusing.0.lock().unwrap(), 1);
        store.set("one", "new").unwrap();
        assert_eq!(store.get("one"), Ok(Some("new".to_owned())));

        let entries = Entries::default();
        (&entries).set(ALL, r#"{"one": "1", "two": "2"}"#).unwrap();
        let next = KeyFile::new(folder.path(), &entries);
        assert_eq!((next.get("one"), next.get("two")), (Ok(Some("new".to_owned())), Ok(Some("2".to_owned()))));
    }

    #[test]
    fn a_damaged_file_or_entry_is_never_overwritten() {
        let folder = tempfile::tempdir().unwrap();
        let entries = Entries::default();
        (&entries).set(ALL, "{").unwrap();
        let store = KeyFile::new(folder.path(), &entries);
        assert_eq!(store.get("one"), Err(SecretError));
        assert_eq!(entries.names(), [ALL]);
        fs::write(folder.path().join(FILE), "{").unwrap();
        assert_eq!((store.get("one"), store.set("one", "1")), (Err(SecretError), Err(SecretError)));
        assert_eq!(fs::read(folder.path().join(FILE)).unwrap(), b"{");
    }
}
