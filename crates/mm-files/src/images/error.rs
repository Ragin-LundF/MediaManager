use std::io;

use mm_domain::jobs::ErrorCode;

use crate::error::io_code;

/// Why an image, or a subtitle from the internet, cannot be used.
#[derive(Debug, thiserror::Error)]
pub enum ImageError {
    #[error("not a JPEG, PNG or WebP image, no subtitle, or a broken one")]
    Unreadable,
    #[error("too many bytes or pixels")]
    TooLarge,
    #[error("this kind of link is not allowed")]
    InvalidUrl,
    /// It would let a link in a foreign NFO file reach devices in the home network.
    #[error("the link leads to a private address")]
    PrivateAddress,
    #[error("the server answered with status {0}")]
    Status(u16),
    /// Without the URL.
    #[error("network error: {0}")]
    Network(String),
    #[error(transparent)]
    Io(#[from] io::Error),
}

impl ImageError {
    #[must_use]
    pub fn code(&self) -> ErrorCode {
        match self {
            Self::Unreadable | Self::TooLarge | Self::InvalidUrl | Self::PrivateAddress => ErrorCode::InvalidData,
            Self::Status(404 | 410) => ErrorCode::NotFound,
            Self::Status(401 | 403) => ErrorCode::Unauthorized,
            Self::Status(429) => ErrorCode::RateLimited,
            Self::Status(_) | Self::Network(_) => ErrorCode::Network,
            Self::Io(error) => io_code(error),
        }
    }
}
