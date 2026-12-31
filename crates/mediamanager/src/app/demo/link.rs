//! The start page and look that demo mode takes from its environment variable.

use gpui_kit::Keystroke;
use mm_domain::artwork::ArtworkKind;
use mm_domain::ids::{AlbumId, ArtistId, ItemRef, LibraryId, MovieId, MovieSetId, ShowId};
use mm_domain::settings::{AppearanceSettings, ColorMode, UiLanguage};

use super::{DOCUMENTARIES, KIDS, MOVIES, MUSIC, SERIES, music, titles};
use crate::app::field::Field;
use crate::app::library_look::Layout;
use crate::app::route::{Route, Show};
use crate::app::title::Gap;

const VARIABLE: &str = "MEDIAMANAGER_DEMO";

#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub route: Route,
    pub appearance: AppearanceSettings,
    pub layout: Layout,
    pub sort: Field,
    /// `loading`, `empty`, `error`, `offline` or `unassigned`, for the movies; `none`, `key`, `offline` or `limit` for matching and
    /// artwork, `searching` for matching.
    pub state: Option<String>,
    pub cover_width: Option<f32>,
    pub window: Option<(f32, f32)>,
    /// What to open on top: `palette`, `activity`, `confirm`, `export`, `save` or `settings`; for pictures also
    /// `versions` or `merge`.
    pub overlay: Option<String>,
    /// Keys to press at the start, separated by commas: `down,right,x`.
    pub keys: Vec<Keystroke>,
    /// Draws a few frames even if macOS asks for none, as while the screen is locked.
    pub draws_unasked: bool,
}

impl Link {
    /// `None` outside demo mode.
    pub fn from_env() -> Option<Self> {
        std::env::var(VARIABLE).ok().map(|link| Self::parse(&link))
    }

    /// The other pictures and tests go without the library with music.
    pub fn shows_music(&self) -> bool {
        match self.route {
            Route::Library { id, .. } | Route::Match(id, _) | Route::Rename(id, _) => id == MUSIC,
            Route::Artists(_)
            | Route::Album(_)
            | Route::Artist(_)
            | Route::WriteTags(..)
            | Route::Artwork(ItemRef::Album(_) | ItemRef::Artist(_), _)
            | Route::Edit(ItemRef::Album(_) | ItemRef::Artist(_)) => true,
            _ => self.state.as_deref() == Some("tags"),
        }
    }

    /// Unknown parts are ignored: this is a tool for screenshots, not a public interface.
    pub fn parse(link: &str) -> Self {
        let (path, query) = link.trim_start_matches(['#', '/']).split_once('?').unwrap_or((link, ""));
        let query: Vec<(&str, &str)> = query.split('&').filter_map(|pair| pair.split_once('=')).collect();
        let value = |key: &str| query.iter().find(|(name, _)| *name == key).map(|(_, value)| *value);
        let text = value("q").unwrap_or_default().replace('+', " ");
        let show = Show { gap: value("gap").and_then(gap), text, ..Show::default() };
        let size = |key| value(key).and_then(|value| value.parse().ok());
        Self {
            route: route(path, show),
            appearance: AppearanceSettings {
                theme: value("theme").unwrap_or_default().to_owned(),
                color_mode: match value("mode") {
                    Some("dark") => ColorMode::Dark,
                    Some("system") => ColorMode::System,
                    _ => ColorMode::Light,
                },
                language: if value("lang") == Some("de") { UiLanguage::German } else { UiLanguage::English },
                text_scale: value("text").and_then(|value| value.parse().ok()).unwrap_or(100),
                spines_read_up: value("dir") == Some("up"),
                ..Default::default()
            },
            layout: match value("layout") {
                Some("shelf") => Layout::Shelf,
                Some("table") => Layout::Table,
                Some("folders") => Layout::Folders,
                _ => Layout::Posters,
            },
            sort: match value("sort") {
                Some("title") => Field::Title,
                Some("year") => Field::Year,
                Some("rating") => Field::Rating,
                Some("runtime") => Field::Runtime,
                Some("artist") => Field::Artist,
                _ => Field::Added,
            },
            state: value("state").map(str::to_owned),
            cover_width: size("size"),
            window: size("width").zip(size("height")),
            overlay: value("open").map(str::to_owned),
            keys: value("keys")
                .unwrap_or_default()
                .split(',')
                .filter_map(|key| Keystroke::parse(key.to_owned().leak()).ok())
                .collect(),
            draws_unasked: value("draw").is_some(),
        }
    }
}

fn gap(name: &str) -> Option<Gap> {
    Some(match name {
        "damaged" => Gap::Damaged,
        "match" => Gap::Match,
        "poster" => Gap::Poster,
        "nfo" => Gap::Nfo,
        "name" => Gap::Name,
        "fanart" => Gap::Backdrop,
        "ep" => Gap::Episodes,
        "tags" => Gap::Tags,
        _ => return None,
    })
}

fn route(path: &str, show: Show) -> Route {
    let (page, argument) = path.split_once('/').unwrap_or((path, ""));
    // `movies-9` is the tenth title of the movies.
    let (library, index) = argument.split_once('-').unwrap_or((argument, "0"));
    let index = index.split('/').next().and_then(|index| index.parse().ok()).unwrap_or(0);
    let library = library_id(library);
    let id = titles::item_id(library, index);
    let item = match library {
        SERIES | KIDS => ItemRef::Show(ShowId(id)),
        MUSIC => ItemRef::Album(AlbumId(id)),
        _ => ItemRef::Movie(MovieId(id)),
    };
    match page {
        "movie" => Route::Movie(MovieId(id)),
        "show" => Route::Show(ShowId(id)),
        "artists" => Route::Artists(library),
        "album" => Route::Album(AlbumId(id)),
        "tags" => Route::WriteTags(AlbumId(id), None),
        "artist" => Route::Artist(ArtistId(music::artist_id(index))),
        "sets" => Route::Sets(library),
        // `movies-2` is the second set; 0 stands for a new one.
        "set" => Route::Set(library, MovieSetId(index_of(argument))),
        "editset" => Route::EditSet(library, MovieSetId(index_of(argument))),
        "match" => Route::Match(library, None),
        "edit" => Route::Edit(item),
        "editmany" => {
            let items = (0..8).map(|index| ItemRef::Movie(MovieId(titles::item_id(library, index))));
            Route::EditMany(library, items.collect())
        }
        // `artwork/set-2` for a set, `artwork/movies-9/fanart` for another kind.
        "artwork" if argument.starts_with("set-") => {
            Route::Artwork(ItemRef::MovieSet(MovieSetId(index_of(argument))), ArtworkKind::Poster)
        }
        "artwork" if argument.ends_with("/fanart") => Route::Artwork(item, ArtworkKind::Fanart),
        "artwork" if argument.ends_with("/extrafanart") => Route::Artwork(item, ArtworkKind::Extrafanart),
        "artwork" => Route::Artwork(item, ArtworkKind::Poster),
        "rename" if argument == "music" => Route::Rename(MUSIC, None),
        "rename" => Route::Rename(library, None),
        "duplicates" => Route::Duplicates,
        "storage" => Route::Storage,
        "cleanup" => Route::CleanUp,
        "log" => Route::Log,
        "history" => Route::RenameHistory,
        "welcome" => Route::FirstRun,
        _ => Route::Library { id: library, show: Some(show) },
    }
}

fn index_of(argument: &str) -> i64 {
    argument.split_once('-').and_then(|(_, index)| index.parse().ok()).unwrap_or_default()
}

fn library_id(name: &str) -> LibraryId {
    match name {
        "series" => SERIES,
        "kids" => KIDS,
        "docs" => DOCUMENTARIES,
        "music" => MUSIC,
        _ => MOVIES,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_picks_page_and_look() {
        let link =
            Link::parse("#/lib/series?theme=vorspann&mode=dark&lang=de&layout=shelf&gap=ep&width=1000&height=700");
        assert_eq!(
            link.route,
            Route::Library { id: SERIES, show: Some(Show { gap: Some(Gap::Episodes), ..Show::default() }) }
        );
        assert_eq!((link.appearance.theme.as_str(), link.appearance.color_mode), ("vorspann", ColorMode::Dark));
        assert_eq!((link.layout, link.window), (Layout::Shelf, Some((1000., 700.))));
        assert_eq!(Link::parse("movie/movies-9").route, Route::Movie(MovieId(titles::item_id(MOVIES, 9))));
        assert!(matches!(Link::parse("").route, Route::Library { id: MOVIES, .. }));
    }
}
