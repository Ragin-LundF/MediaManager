//! Which sources fail, and what follows from it for the next titles of a job.

use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::metadata::Provider;
use mm_providers::ProviderError;

/// After this many failures in a row a source is mostly left out. More than titles run side by side, because one short
/// failure hits all of those.
const LOST: u32 = 10;
/// Of a source that is left out, every title with this distance asks again, in case it is back.
const PROBE: u32 = 20;

/// The sources that failed at least once.
#[derive(Default)]
pub struct Outages(Mutex<BTreeMap<Provider, Failure>>);

struct Failure {
    /// The last one.
    error: ProviderError,
    in_a_row: u32,
    /// Titles since then for which the source was left out.
    left_out: u32,
}

impl Outages {
    async fn ask<T>(
        &self,
        provider: &Provider,
        answer: impl Future<Output = Result<T, ProviderError>>,
    ) -> Result<T, ProviderError> {
        if let Some(error) = self.left_out(provider) {
            return Err(error);
        }
        let answer = answer.await;
        match &answer {
            // Whoever asks tries again without a connection. An id it cannot look up asks nothing.
            Err(ProviderError::Offline | ProviderError::UnsupportedId) => {}
            Ok(_) | Err(ProviderError::NotFound) => {
                let mut failed = self.failed();
                if let Some(last) = failed.get_mut(provider) {
                    last.in_a_row = 0;
                }
            }
            Err(error) => self.note(provider, *error),
        }
        answer
    }

    /// Why this source is not asked for this title.
    fn left_out(&self, provider: &Provider) -> Option<ProviderError> {
        let mut failed = self.failed();
        let last = failed.get_mut(provider)?;
        let is_final = match last.error {
            ProviderError::MissingKey | ProviderError::RejectedKey => true,
            // The limit of a day; that of the others passes.
            ProviderError::RateLimited => *provider == Provider::Omdb,
            _ => false,
        };
        if is_final {
            return Some(last.error);
        }
        if last.in_a_row < LOST {
            return None;
        }
        last.left_out += 1;
        (!last.left_out.is_multiple_of(PROBE)).then_some(last.error)
    }

    fn note(&self, provider: &Provider, error: ProviderError) {
        tracing::warn!(source = provider.as_str(), %error, "a source did not answer");
        let mut failed = self.failed();
        let last = failed.entry(provider.clone()).or_insert(Failure { error, in_a_row: 0, left_out: 0 });
        last.error = error;
        last.in_a_row += 1;
    }

    /// One problem for each source that failed.
    pub fn problems(&self) -> Vec<ItemError> {
        let failed = self.failed();
        let problem = |(provider, failure): (&Provider, &Failure)| ItemError {
            item: None,
            label: name(provider).to_owned(),
            code: failure.error.code(),
        };
        failed.iter().map(problem).collect()
    }

    fn failed(&self) -> MutexGuard<'_, BTreeMap<Provider, Failure>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The answers of several sources about one title.
pub struct Answers<'a> {
    outages: &'a Outages,
    /// One of them answered, so there is a connection.
    is_connected: bool,
    offline: Vec<Provider>,
    first_error: Option<ProviderError>,
    missed: Vec<(Provider, ErrorCode)>,
}

impl<'a> Answers<'a> {
    pub fn new(outages: &'a Outages, is_connected: bool) -> Self {
        Self { outages, is_connected, offline: Vec::new(), first_error: None, missed: Vec::new() }
    }

    /// `None`: this source does not know the title, or failed.
    pub async fn ask<T>(
        &mut self,
        provider: &Provider,
        answer: impl Future<Output = Result<T, ProviderError>>,
    ) -> Option<T> {
        match self.outages.ask(provider, answer).await {
            Ok(found) => {
                self.is_connected = true;
                return Some(found);
            }
            Err(ProviderError::NotFound) => self.is_connected = true,
            Err(ProviderError::UnsupportedId) => {}
            Err(error) => {
                if error == ProviderError::Offline {
                    self.offline.push(provider.clone());
                }
                if is_passing(error) {
                    self.missed.push((provider.clone(), error.code()));
                }
                self.first_error.get_or_insert(error);
            }
        }
        None
    }

    /// The sources that can have an answer another time. Like [`Self::first_error`].
    pub fn missed(mut self) -> Vec<(Provider, ErrorCode)> {
        let missed = std::mem::take(&mut self.missed);
        let _ = self.first_error();
        missed
    }

    /// Call it when all have answered: a source that alone cannot be reached is itself the problem.
    pub fn first_error(self) -> Option<ProviderError> {
        if !self.is_connected {
            return self.first_error;
        }
        for provider in &self.offline {
            self.outages.note(provider, ProviderError::Unavailable);
        }
        self.first_error.map(|error| if error == ProviderError::Offline { ProviderError::Unavailable } else { error })
    }
}

/// Another try later can help.
pub fn is_passing(error: ProviderError) -> bool {
    use ProviderError as E;
    matches!(error, E::Offline | E::Unavailable | E::Busy | E::RateLimited)
}

/// How a source calls itself.
pub fn name(provider: &Provider) -> &str {
    match provider {
        Provider::Tmdb => "TMDB",
        Provider::Tvdb => "TheTVDB",
        Provider::Tvmaze => "TVmaze",
        Provider::FanartTv => "fanart.tv",
        Provider::Omdb => "OMDb",
        Provider::MusicBrainz => "MusicBrainz",
        Provider::TheAudioDb => "TheAudioDB",
        Provider::Discogs => "Discogs",
        other => other.as_str(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the source was asked for a title.
    async fn is_asked(outages: &Outages, provider: &Provider, answer: Result<(), ProviderError>) -> bool {
        let mut is_asked = false;
        let ask = async {
            is_asked = true;
            answer
        };
        let _ = outages.ask(provider, ask).await;
        is_asked
    }

    #[tokio::test]
    async fn a_lost_source_is_asked_now_and_then_until_it_is_back() {
        let (outages, tmdb) = (Outages::default(), Provider::Tmdb);
        for error in [ProviderError::Unavailable, ProviderError::RateLimited].repeat(5) {
            assert!(is_asked(&outages, &tmdb, Err(error)).await);
        }
        for _ in 1..PROBE {
            assert!(!is_asked(&outages, &tmdb, Ok(())).await);
        }
        assert!(is_asked(&outages, &tmdb, Err(ProviderError::NotFound)).await);
        assert!(is_asked(&outages, &tmdb, Ok(())).await, "not to know a title is an answer");
        assert_eq!(outages.problems().len(), 1);
    }

    #[tokio::test]
    async fn a_used_up_day_and_a_wrong_key_are_final() {
        let outages = Outages::default();
        for (provider, error) in
            [(Provider::Omdb, ProviderError::RateLimited), (Provider::Tmdb, ProviderError::RejectedKey)]
        {
            assert!(is_asked(&outages, &provider, Err(error)).await);
            for _ in 0..=PROBE {
                assert!(!is_asked(&outages, &provider, Ok(())).await);
            }
        }
    }
}
