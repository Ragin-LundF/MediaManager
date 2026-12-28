//! Settings in the database and API keys in the keychain of the system.

use keyring::v1::Entry;
use mm_domain::metadata::Provider;
use mm_domain::settings::Settings;

use crate::{App, Error, Reply};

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
        self.run(|core| Ok(core.store.settings()?))
    }

    pub fn save_settings(&self, settings: Settings) -> Reply<()> {
        self.run(move |core| {
            core.store.save_settings(&settings)?;
            // Other templates make other names.
            core.events.note_change();
            core.events.watch().refresh();
            Ok(())
        })
    }

    pub fn has_api_key(&self, provider: Provider) -> Reply<bool> {
        self.run(move |core| Ok(core.secrets.get(&secret_name(&provider))?.is_some()))
    }

    /// Stores the key; a blank one removes it.
    pub fn set_api_key(&self, provider: Provider, key: String) -> Reply<()> {
        self.run(move |core| {
            let (name, key) = (secret_name(&provider), key.trim());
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
