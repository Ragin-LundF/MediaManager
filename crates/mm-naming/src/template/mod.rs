//! Rename templates.
//!
//! - `${token}`: a value; `${token[0]}`: its first character, or the first entry of a list
//! - `${prefix,token,suffix}`: prefix and suffix only appear when the value is not empty
//! - `${if token}a${else}b${end}`
//! - `/` in a folder template starts a subfolder; a slash in a value never does, except in `${parent}`

mod media;
mod parser;
mod sample;
mod token;
mod values;

use mm_domain::profile::RenameTemplates;
use thiserror::Error;

pub use media::resolution_name;
pub use sample::example;
pub use token::tokens;

use crate::sanitize;
use parser::Node;
pub(crate) use token::Token;
pub(crate) use values::{AlbumValues, ArtistValues, EpisodeValues, MovieValues, SeasonValues, TrackValues};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TemplateKind {
    MovieFolder,
    MovieFile,
    ShowFolder,
    SeasonFolder,
    EpisodeFile,
    ArtistFolder,
    AlbumFolder,
    TrackFile,
}

impl TemplateKind {
    /// Whether it gives one name and no path.
    fn is_name(self) -> bool {
        matches!(self, Self::MovieFile | Self::EpisodeFile | Self::AlbumFolder | Self::TrackFile)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TemplateError {
    #[error("unknown token \"{0}\"")]
    UnknownToken(String),
    #[error("the token \"{0}\" has no value in this template")]
    TokenNotAllowed(String),
    #[error("\"${{{0}}}\" is not a valid placeholder")]
    BadPlaceholder(String),
    #[error("a \"${{\" is not closed")]
    MissingBrace,
    #[error("an \"${{if ...}}\" has no \"${{end}}\"")]
    MissingEnd,
    #[error("\"${{{0}}}\" without \"${{if ...}}\"")]
    MissingIf(String),
    #[error("the name of a file or an album cannot contain \"/\"")]
    FolderInFileName,
}

/// A value of a token. Lists are joined with a comma.
pub(crate) enum Value {
    Text(String),
    List(Vec<String>),
    /// Episodes of one file, with the least number of digits.
    Numbers(Vec<u32>, usize),
}

pub(crate) trait Values {
    /// Empty when unknown.
    fn value(&self, token: Token) -> Value;
}

/// A checked template.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    kind: TemplateKind,
    nodes: Vec<Node>,
}

impl Template {
    /// Checks a template; `${...}` with an unknown token, or one that has no meaning for `kind`, is an error.
    ///
    /// # Errors
    /// The first mistake in the text.
    pub fn parse(kind: TemplateKind, text: &str) -> Result<Self, TemplateError> {
        Ok(Self { kind, nodes: parser::parse(kind, text.trim())? })
    }

    /// An empty template leaves the name as it is.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    /// The name, or for folders the path with `/` between them. Empty when the values leave nothing.
    pub(crate) fn render(&self, values: &dyn Values) -> String {
        let mut text = String::new();
        render(&self.nodes, values, &mut text);
        if self.kind.is_name() {
            return sanitize(&text);
        }
        // Folders that exist keep their names, even those this crate would not choose.
        let parent = text_of(values, Token::Parent, false, "");
        let name =
            |name: &str| if parent.split('/').any(|known| known == name) { name.to_owned() } else { sanitize(name) };
        let folders: Vec<String> = text.split('/').map(name).filter(|name| !name.is_empty()).collect();
        folders.join("/")
    }
}

fn render(nodes: &[Node], values: &dyn Values, text: &mut String) {
    for node in nodes {
        match node {
            Node::Text(literal) => text.push_str(literal),
            Node::Value { prefix, token, first, suffix } => {
                let value = text_of(values, *token, *first, text);
                if !value.is_empty() {
                    text.extend([prefix.as_str(), &value, suffix]);
                }
            }
            Node::If { token, first, then, otherwise } => {
                let is_set = !text_of(values, *token, *first, "").is_empty();
                render(if is_set { then } else { otherwise }, values, text);
            }
        }
    }
}

fn text_of(values: &dyn Values, token: Token, first: bool, before: &str) -> String {
    let value = match values.value(token) {
        Value::List(entries) if first => entries.into_iter().next().unwrap_or_default(),
        Value::List(entries) => entries.join(", "),
        Value::Numbers(numbers, width) => join_numbers(&numbers, width, before),
        Value::Text(text) if first => return sanitize(&text).chars().take(1).collect(),
        Value::Text(text) => text,
    };
    if token == Token::Parent { value } else { value.replace(['/', '\\'], "") }
}

/// Several episodes in the form the parser reads back: `S01E01-E04`, `1x01-04`, and `S01E01E03` for a gap.
fn join_numbers(numbers: &[u32], width: usize, before: &str) -> String {
    // The parser takes a longer range for something else.
    const LONGEST_RANGE: u32 = 5;
    let is_range = numbers.windows(2).all(|pair| pair[1] == pair[0] + 1);
    let (dash, separator) = if before.ends_with(['x', 'X']) { ("-", "x") } else { ("-E", "E") };
    match numbers {
        [first, .., last] if is_range && last - first <= LONGEST_RANGE => {
            format!("{first:0width$}{dash}{last:0width$}")
        }
        // shortcut: the parser reads only two numbers of `1x01x03x05`; `S01E01E03E05` is fine.
        _ => numbers.iter().map(|number| format!("{number:0width$}")).collect::<Vec<_>>().join(separator),
    }
}

/// The templates of a profile, checked.
pub(crate) struct Templates {
    pub movie_folder: Template,
    pub movie_file: Template,
    pub show_folder: Template,
    pub season_folder: Template,
    pub episode_file: Template,
    pub artist_folder: Template,
    pub album_folder: Template,
    pub track_file: Template,
}

impl Templates {
    pub fn parse(templates: &RenameTemplates) -> Result<Self, TemplateError> {
        Ok(Self {
            movie_folder: Template::parse(TemplateKind::MovieFolder, &templates.movie_folder)?,
            movie_file: Template::parse(TemplateKind::MovieFile, &templates.movie_file)?,
            show_folder: Template::parse(TemplateKind::ShowFolder, &templates.show_folder)?,
            season_folder: Template::parse(TemplateKind::SeasonFolder, &templates.season_folder)?,
            episode_file: Template::parse(TemplateKind::EpisodeFile, &templates.episode_file)?,
            artist_folder: Template::parse(TemplateKind::ArtistFolder, &templates.artist_folder)?,
            album_folder: Template::parse(TemplateKind::AlbumFolder, &templates.album_folder)?,
            track_file: Template::parse(TemplateKind::TrackFile, &templates.track_file)?,
        })
    }
}
