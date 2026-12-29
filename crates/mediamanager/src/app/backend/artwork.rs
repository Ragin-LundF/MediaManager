//! The images of one item, whatever kind of item it is, and what could take their place.

use gpui_kit::{App, AppContext as _, AsyncApp, Task};
use mm_app::names::{
    Image, MoviePlace, album_artwork, artist_artwork, episode_artwork, movie_artwork, season_artwork,
    set_artwork as set_names, show_artwork, video_bases,
};
use mm_app::{Error, Files, ImageChoice, Result, ShowDetail};
use mm_domain::artwork::{ArtworkCandidate, ArtworkKind};
use mm_domain::files::MediaFile;
use mm_domain::ids::{ItemRef, LibraryId};
use mm_domain::profile::Profile;
use mm_domain::tv::EpisodeNumber;

use super::{Backend, album, artist, episode, movie, movie_sets, show, show_of_season};
use crate::app::demo;
use crate::app::i18n::tr;
use crate::app::library_data::LibraryData;
use crate::app::settings_model::SettingsModel;

/// In the order they are offered.
const KINDS: [ArtworkKind; 12] = [
    ArtworkKind::Poster,
    ArtworkKind::Fanart,
    ArtworkKind::Clearlogo,
    ArtworkKind::Banner,
    ArtworkKind::Landscape,
    ArtworkKind::Thumb,
    ArtworkKind::Clearart,
    ArtworkKind::Disc,
    ArtworkKind::Squareart,
    ArtworkKind::Characterart,
    ArtworkKind::Keyart,
    ArtworkKind::Extrafanart,
];

/// The item whose images are chosen.
#[derive(Debug, Clone)]
pub struct Owner {
    pub name: String,
    pub library: LibraryId,
    pub files: Vec<MediaFile>,
    /// What the media servers of the library read for such an item.
    pub kinds: Vec<ArtworkKind>,
}

pub fn artwork_owner(item: ItemRef, cx: &App) -> Task<Result<Owner>> {
    cx.spawn(async move |cx| {
        let found = find(item, cx).await?.ok_or(Error::NotFound)?;
        Ok(cx.update(|cx| found.owner(cx)))
    })
}

pub fn artwork_candidates(item: ItemRef, cx: &App) -> Task<Result<Vec<ArtworkCandidate>>> {
    match Backend::app(cx) {
        Some(app) => cx.background_spawn(async move { app.artwork_candidates(item).await }),
        None => Task::ready(demo::scrape::artwork(item, cx)),
    }
}

/// The work goes on when the task is dropped. The demo keeps nothing.
pub fn set_artwork(item: ItemRef, kind: ArtworkKind, image: ImageChoice, files: Files, cx: &App) -> Task<Result<()>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Err(Error::Internal)) };
    let saved = app.set_artwork(item, kind, image, files);
    cx.background_spawn(saved)
}

/// Moves the image to the trash.
pub fn remove_artwork(item: ItemRef, kind: ArtworkKind, files: Files, cx: &App) -> Task<Result<()>> {
    let Some(app) = Backend::app(cx) else { return Task::ready(Err(Error::Internal)) };
    let removed = app.remove_artwork(item, kind, files);
    cx.background_spawn(removed)
}

/// An item as far as its images are concerned.
struct Found {
    name: String,
    library: LibraryId,
    files: Vec<MediaFile>,
    place: Place,
}

/// What decides which images are read.
enum Place {
    Movie(MoviePlace),
    Set,
    Show,
    Season(u32),
    /// The name its files start with.
    Episode(String),
    Album,
    Artist,
}

impl Found {
    fn owner(self, cx: &App) -> Owner {
        let default = &cx.global::<SettingsModel>().0.default_profile;
        let library = LibraryData::global(cx).library(self.library);
        let profile = library.map_or(default, |library| library.effective_profile(default));
        let kinds = KINDS.into_iter().filter(|kind| self.place.reads(profile, *kind)).collect();
        Owner { name: self.name, library: self.library, files: self.files, kinds }
    }
}

impl Place {
    fn reads(&self, profile: &Profile, kind: ArtworkKind) -> bool {
        let image = Image { kind, extension: "jpg", number: 1 };
        let names = match self {
            Self::Movie(place) => movie_artwork(profile, place, image),
            Self::Set => set_names(profile, image),
            Self::Show => show_artwork(profile, image),
            Self::Season(number) => season_artwork(profile, *number, None, image),
            Self::Episode(base) => episode_artwork(profile, base, image),
            Self::Album => album_artwork(profile, image).into_iter().collect(),
            Self::Artist => artist_artwork(profile, image).into_iter().collect(),
        };
        !names.is_empty()
    }
}

/// `None` when it was removed.
async fn find(item: ItemRef, cx: &mut AsyncApp) -> Result<Option<Found>> {
    Ok(match item {
        ItemRef::Movie(id) => cx.update(|cx| movie(id, cx)).await?.map(|movie| {
            let place = Place::Movie(MoviePlace::of(&movie));
            Found { name: movie.metadata.title, library: movie.library_id, files: movie.files, place }
        }),
        ItemRef::MovieSet(id) => {
            let sets = cx.update(|cx| movie_sets(cx)).await?;
            let Some(set) = sets.into_iter().find(|set| set.id == id) else { return Ok(None) };
            // A set lives where its movies are.
            let Some(first) = set.movies.first().copied() else { return Ok(None) };
            let first = cx.update(|cx| movie(first, cx)).await?;
            first.map(|first| Found { name: set.name, library: first.library_id, files: set.files, place: Place::Set })
        }
        ItemRef::Show(id) => cx.update(|cx| show(id, cx)).await?.map(|ShowDetail { show, .. }| Found {
            name: show.metadata.title,
            library: show.library_id,
            files: show.files,
            place: Place::Show,
        }),
        ItemRef::Season(id) => {
            let Some(detail) = cx.update(|cx| show_of_season(id, cx)).await? else { return Ok(None) };
            let Some(season) = detail.seasons.into_iter().find(|season| season.id == id) else { return Ok(None) };
            let name = tr("artwork.season", &[("name", &detail.show.metadata.title), ("n", &season.number)]);
            let place = Place::Season(season.number);
            Some(Found { name, library: detail.show.library_id, files: season.files, place })
        }
        ItemRef::Episode(id) => {
            let Some(episode) = cx.update(|cx| episode(id, cx)).await? else { return Ok(None) };
            let Some(detail) = cx.update(|cx| show(episode.show_id, cx)).await? else { return Ok(None) };
            let number = episode
                .numbers
                .in_order(detail.show.order)
                .map_or_else(String::new, |EpisodeNumber { season, episode }| format!(" S{season:02}E{episode:02}"));
            let base = video_bases(&episode.files).into_iter().next().unwrap_or_default();
            let name = format!("{}{number}", detail.show.metadata.title);
            Some(Found { name, library: detail.show.library_id, files: episode.files, place: Place::Episode(base) })
        }
        ItemRef::Album(id) => cx.update(|cx| album(id, cx)).await?.map(|(album, _)| Found {
            name: album.metadata.title,
            library: album.library_id,
            files: album.files,
            place: Place::Album,
        }),
        ItemRef::Artist(id) => cx.update(|cx| artist(id, cx)).await?.map(|artist| Found {
            name: artist.metadata.name,
            library: artist.library_id,
            files: artist.files,
            place: Place::Artist,
        }),
        ItemRef::Track(_) => None,
    })
}
