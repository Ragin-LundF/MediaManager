use mm_domain::jobs::ErrorCode;

/// Why a provider gave no answer. Never holds a URL or any text of the HTTP library, as those may contain the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ProviderError {
    #[error("the provider needs an API key")]
    MissingKey,
    #[error("the provider rejects the API key")]
    RejectedKey,
    /// It knows who asks, but does not let the app in: a new login would not help.
    #[error("the provider refuses the app")]
    Refused,
    #[error("no connection to the provider")]
    Offline,
    /// A timeout, a broken connection or a server error, also after the retries.
    #[error("the provider does not answer at the moment")]
    Unavailable,
    /// The server has too much to do, also after the retries.
    #[error("the provider is overloaded at the moment")]
    Busy,
    #[error("too many requests to the provider")]
    RateLimited,
    #[error("the provider does not know this item")]
    NotFound,
    #[error("the provider cannot look up this kind of id")]
    UnsupportedId,
    #[error("the account at the provider is full")]
    AccountLimit,
    #[error("the account has no downloads left for today")]
    QuotaUsed,
    #[error("no library of the server has these folders")]
    UnknownFolders,
    #[error("this is no address of a server")]
    InvalidAddress,
    #[error("the answer of the provider cannot be read")]
    InvalidAnswer,
}

impl ProviderError {
    #[must_use]
    pub fn code(self) -> ErrorCode {
        match self {
            Self::MissingKey | Self::RejectedKey | Self::Refused => ErrorCode::Unauthorized,
            Self::Offline | Self::Unavailable | Self::Busy => ErrorCode::Network,
            Self::RateLimited => ErrorCode::RateLimited,
            Self::NotFound => ErrorCode::NotFound,
            Self::UnknownFolders => ErrorCode::UnknownFolders,
            Self::AccountLimit => ErrorCode::AccountLimit,
            Self::QuotaUsed => ErrorCode::QuotaUsed,
            Self::UnsupportedId | Self::InvalidAddress | Self::InvalidAnswer => ErrorCode::InvalidData,
        }
    }
}
