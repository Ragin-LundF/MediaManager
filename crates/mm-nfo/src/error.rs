#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NfoError {
    #[error("the file is too large for an NFO")]
    TooLarge,
    #[error("the elements are nested too deeply")]
    TooDeep,
    #[error("the file holds neither NFO elements nor a link to a known site")]
    NotAnNfo,
    /// Valid XML for something else, e.g. an episode where a movie was expected.
    #[error("unexpected root element <{0}>")]
    WrongRoot(String),
}
