//! The login at Trakt. The app key and the tokens are with the other secrets.

use std::sync::{MutexGuard, PoisonError};
use std::time::Duration;

use mm_domain::ids::Timestamp;
use mm_domain::metadata::Provider;
use mm_providers::{DeviceCode, Login, ProviderError, Tokens, Trakt};
use tokio::time::sleep;

use crate::app::{Core, now};
use crate::jobs::JobContext;
use crate::settings::{Secret, TRAKT_TOKENS};
use crate::{App, Error, Reply, Result};

/// Tokens are renewed this many seconds before they end, so that none ends on its way.
const EARLY: i64 = 600;
const STOP_INTERVAL: Duration = Duration::from_millis(100);

/// How far a login is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoginState {
    Waiting,
    /// Like waiting, but the pauses between the questions have to be longer.
    SlowDown,
    Done,
    /// The user refused or cancelled, or it took too long: a new code is needed.
    Ended,
}

impl App {
    /// Whether the user has logged in. The login may have ended meanwhile; then the next sync says so.
    pub fn is_logged_in_at_trakt(&self) -> Reply<bool> {
        self.run(|core| Ok(core.secrets.get(TRAKT_TOKENS)?.is_some()))
    }

    /// Starts a login. The user has to confirm the code in the browser; [`Self::try_trakt_login`] tells when.
    pub fn trakt_code(&self) -> Reply<DeviceCode> {
        self.run(|core| {
            let code = core.jobs.runtime().block_on(client(core)?.device_code())?;
            *core.trakt_login() = Some(code.user_code.clone());
            Ok(code)
        })
    }

    /// Asks once whether the user has confirmed. To be called again after the interval of the code.
    pub fn try_trakt_login(&self, code: DeviceCode) -> Reply<LoginState> {
        self.run(move |core| {
            let trakt = client(core)?;
            Ok(match core.jobs.runtime().block_on(trakt.login(&code))? {
                Login::Waiting => LoginState::Waiting,
                Login::SlowDown => LoginState::SlowDown,
                Login::Ended => LoginState::Ended,
                Login::Done(tokens) => {
                    let mut awaited = core.trakt_login();
                    if awaited.as_ref() == Some(&code.user_code) {
                        store(core, &tokens)?;
                        *awaited = None;
                        LoginState::Done
                    } else {
                        drop(awaited);
                        revoke(core, &trakt, &tokens);
                        LoginState::Ended
                    }
                }
            })
        })
    }

    /// Nobody waits for the user any more. A login that is there already stays.
    pub fn cancel_trakt_login(&self) -> Reply<()> {
        self.run(|core| {
            *core.trakt_login() = None;
            Ok(())
        })
    }

    /// Forgets the login, also when Trakt cannot be told.
    pub fn leave_trakt(&self) -> Reply<()> {
        self.run(|core| {
            let tokens = {
                let mut awaited = core.trakt_login();
                *awaited = None;
                let tokens = core.secrets.get(TRAKT_TOKENS)?;
                core.secrets.remove(TRAKT_TOKENS)?;
                tokens
            };
            if let (Some(tokens), Ok(trakt)) = (tokens.as_deref().and_then(read), client(core)) {
                revoke(core, &trakt, &tokens);
            }
            Ok(())
        })
    }
}

impl Core {
    /// To be held by whoever stores or removes the tokens of Trakt, so that nobody brings back what another one removed.
    pub fn trakt_login(&self) -> MutexGuard<'_, Option<String>> {
        self.trakt_login.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn revoke(core: &Core, trakt: &Trakt, tokens: &Tokens) {
    if let Err(error) = core.jobs.runtime().block_on(trakt.revoke(&tokens.access)) {
        tracing::info!(%error, "Trakt does not know that the login has ended");
    }
}

fn client(core: &Core) -> Result<Trakt> {
    let app = core.secrets.get(&Secret::Source(Provider::Trakt).name())?;
    Ok(core.services.trakt(&app.ok_or(ProviderError::MissingKey)?)?)
}

type Answer<T> = std::result::Result<T, ProviderError>;

/// Asks Trakt for the user, with a token that works.
pub struct Session<'a> {
    core: &'a Core,
    trakt: Trakt,
    job: Option<&'a JobContext>,
}

impl<'a> Session<'a> {
    /// `job` can be cancelled while it waits for an answer.
    pub fn new(core: &'a Core, job: Option<&'a JobContext>) -> Result<Self> {
        Ok(Self { core, trakt: client(core)?, job })
    }

    /// Blocks. A refused token is renewed once.
    pub fn ask<T>(&self, ask: &impl AsyncFn(&Trakt, &str) -> Answer<T>) -> Result<T> {
        let token = self.token(None)?;
        match self.wait(ask(&self.trakt, &token)) {
            Err(ProviderError::RejectedKey) => {
                let token = self.token(Some(&token))?;
                Ok(self.wait(ask(&self.trakt, &token))?)
            }
            answer => Ok(answer?),
        }
    }

    fn wait<T>(&self, work: impl Future<Output = Answer<T>>) -> Answer<T> {
        let stopped = async {
            while !self.core.jobs.is_closed() && !self.job.is_some_and(JobContext::is_cancelled) {
                sleep(STOP_INTERVAL).await;
            }
        };
        self.core.jobs.runtime().block_on(async {
            tokio::select! {
                result = work => result,
                () = stopped => Err(ProviderError::Unavailable),
            }
        })
    }

    /// Renews the token when it is about to end, or when it is the `rejected` one. Never cut short: the old refresh token
    /// is worthless once Trakt has answered, so the new one must be stored.
    fn token(&self, rejected: Option<&str>) -> Result<String> {
        let _only_one = self.core.trakt_login();
        let tokens = self.core.secrets.get(TRAKT_TOKENS)?;
        let tokens = tokens.as_deref().and_then(read).ok_or(ProviderError::MissingKey)?;
        if Some(tokens.access.as_str()) != rejected && tokens.expires.0 > now().0 + EARLY {
            return Ok(tokens.access);
        }
        match self.core.jobs.runtime().block_on(self.trakt.refresh(&tokens.refresh)) {
            Ok(tokens) => {
                store(self.core, &tokens)?;
                Ok(tokens.access)
            }
            Err(error) => {
                if error == ProviderError::RejectedKey {
                    // Only a new login helps.
                    self.core.secrets.remove(TRAKT_TOKENS)?;
                }
                Err(Error::Provider(error))
            }
        }
    }
}

fn store(core: &Core, tokens: &Tokens) -> Result<()> {
    let text = format!("{} {} {}", tokens.expires.0, tokens.access, tokens.refresh);
    Ok(core.secrets.set(TRAKT_TOKENS, &text)?)
}

fn read(text: &str) -> Option<Tokens> {
    let mut parts = text.split(' ').map(str::to_owned);
    let expires = Timestamp(parts.next()?.parse().ok()?);
    Some(Tokens { expires, access: parts.next()?, refresh: parts.next()? })
}
