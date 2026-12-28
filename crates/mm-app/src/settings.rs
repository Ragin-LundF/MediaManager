//! Settings in the database and API keys in the keychain of the system.

use keyring::v1::Entry;
use mm_domain::metadata::Provider;
use mm_domain::profile::MediaServer;
use mm_domain::settings::Settings;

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

/// The keychain could not be used. The cause goes to the log.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the keychain cannot be used")]
pub struct KeychainError;

/// Where API keys are kept. Calls may block.
pub trait SecretStore: Send + Sync {
    /// # Errors
    /// The store cannot be read. A secret that was never set is no error.
    fn get(&self, name: &str) -> std::result::Result<Option<String>, KeychainError>;

    /// # Errors
    /// The store cannot be written.
    fn set(&self, name: &str, secret: &str) -> std::result::Result<(), KeychainError>;

    /// # Errors
    /// The store cannot be written. A secret that was never set is no error.
    fn remove(&self, name: &str) -> std::result::Result<(), KeychainError>;
}

impl From<KeychainError> for Error {
    fn from(_: KeychainError) -> Self {
        Self::Keychain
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

/// The keychain of the system.
pub(crate) struct Keychain;

impl Keychain {
    fn entry(name: &str) -> std::result::Result<Entry, KeychainError> {
        Entry::new("MediaManager", name).map_err(|error| failed(&error))
    }
}

impl SecretStore for Keychain {
    fn get(&self, name: &str) -> std::result::Result<Option<String>, KeychainError> {
        match Self::entry(name)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::v1::Error::NoEntry) => Ok(None),
            Err(error) => Err(failed(&error)),
        }
    }

    fn set(&self, name: &str, secret: &str) -> std::result::Result<(), KeychainError> {
        Self::entry(name)?.set_password(secret).map_err(|error| failed(&error))
    }

    fn remove(&self, name: &str) -> std::result::Result<(), KeychainError> {
        match Self::entry(name)?.delete_credential() {
            Ok(()) | Err(keyring::v1::Error::NoEntry) => Ok(()),
            Err(error) => Err(failed(&error)),
        }
    }
}

/// Some errors carry the secret, so only their kind is logged.
fn failed(error: &keyring::v1::Error) -> KeychainError {
    use keyring::v1::Error as E;
    let cause = match error {
        E::PlatformFailure(cause) | E::NoStorageAccess(cause) => cause.to_string(),
        _ => "unexpected answer".to_owned(),
    };
    tracing::error!(cause, "the keychain cannot be used");
    KeychainError
}
