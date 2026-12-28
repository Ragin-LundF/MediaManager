use mm_domain::jobs::ErrorCode;

/// Why a provider gave no answer. Never holds a URL or any text of the HTTP library, as those may contain the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("the provider needs an API key")]
    MissingKey,
    #[error("the provider rejects the API key")]
    RejectedKey,
    #[error("no connection to the provider")]
    Offline,
    /// A timeout, a broken connection or a server error, also after the retries.
    #[error("the provider does not answer at the moment")]
    Unavailable,
    #[error("too many requests to the provider")]
    RateLimited,
    #[error("the provider does not know this item")]
    NotFound,
    #[error("the provider cannot look up this kind of id")]
    UnsupportedId,
    #[error("the answer of the provider cannot be read")]
    InvalidAnswer,
}

impl ProviderError {
    #[must_use]
    pub fn code(self) -> ErrorCode {
        match self {
            Self::MissingKey | Self::RejectedKey => ErrorCode::Unauthorized,
            Self::Offline | Self::Unavailable => ErrorCode::Network,
            Self::RateLimited => ErrorCode::RateLimited,
            Self::NotFound => ErrorCode::NotFound,
            Self::UnsupportedId | Self::InvalidAnswer => ErrorCode::InvalidData,
        }
    }
}
