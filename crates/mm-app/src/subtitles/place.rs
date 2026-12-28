//! A video with what is known of it, and the place of its subtitles.

use std::path::{Path, PathBuf};

use mm_domain::files::{FileRole, MediaFile, SubtitleTags};
use mm_domain::ids::{ItemRef, MediaFileId, RootId};
use mm_domain::languages::{REGIONAL, is_wanted_language, to_subtitle_language};
use mm_domain::metadata::ExternalId;
use mm_domain::movies::MovieLayout;
use mm_domain::tv::EpisodeNumber;
use mm_files::LibraryRoot;
use mm_naming::names::{MoviePlace, subtitle_name};
use mm_parser::is_subtitle_tags;
use mm_providers::SubtitleQuery;

use super::{hash::hash_of, stem_of};
use crate::app::Core;
use crate::items::{Scope, videos, write_file};
use crate::series::Series;
use crate::{Error, Result};

pub struct Video {
    pub item: ItemRef,
    pub scope: Scope,
    pub file: MediaFile,
    /// It has its subtitles inside, and no name that others could follow.
    pub is_disc: bool,
    root: LibraryRoot,
    root_id: RootId,
    /// Of the movie or show.
    title: String,
    year: Option<u16>,
    ids: Vec<ExternalId>,
    episode: Option<EpisodeNumber>,
    /// All of the item.
    files: Vec<MediaFile>,
}

impl Video {
    pub fn load(core: &Core, item: ItemRef, video: MediaFileId) -> Result<Self> {
        let store = &core.store;
        let (library, root_id, title, year, ids, episode, files, is_disc) = match item {
            ItemRef::Movie(id) => {
                let movie = store.movie(id)?.ok_or(Error::NotFound)?;
                let layout = MoviePlace::of(&movie).layout;
                let is_disc = !matches!(layout, MovieLayout::OwnFolder | MovieLayout::SharedFolder);
                let (library, root, metadata) = (movie.library_id, movie.root_id, movie.metadata);
                (library, root, metadata.title, metadata.year, metadata.ids, None, movie.files, is_disc)
            }
            ItemRef::Episode(id) => {
                let episode = store.episode(id)?.ok_or(Error::NotFound)?;
                let show = store.show_of(item)?.ok_or(Error::NotFound)?;
                let show = store.show(show)?.ok_or(Error::NotFound)?;
                // The only number that means the same to the server, whatever the user sorts by.
                let number = episode.numbers.aired;
                let metadata = show.metadata;
                let library = show.library_id;
                (library, show.root_id, metadata.title, metadata.year, metadata.ids, number, episode.files, false)
            }
            _ => return Err(Error::NotFound),
        };
        let file = videos(&files).find(|file| file.id == video).ok_or(Error::NotFound)?.clone();
        let scope = Scope::load(store, library)?;
        let root = scope.open_root(root_id)?;
        let is_disc = is_disc || root.resolve(&file.path)?.is_dir();
        Ok(Self { item, scope, file, is_disc, root, root_id, title, year, ids, episode, files })
    }

    /// Whether the movie goes on in another file.
    pub fn is_part(&self) -> bool {
        self.file.part.is_some()
    }

    pub fn query(&self, languages: Vec<String>) -> SubtitleQuery {
        let hash = self.root.resolve(&self.file.path).ok().filter(|_| !self.is_disc).and_then(|path| {
            hash_of(&path).inspect_err(|error| tracing::debug!(%error, "no hash of a video")).ok().flatten()
        });
        let (title, ids) = (self.title.clone(), self.ids.clone());
        let is_episode = matches!(self.item, ItemRef::Episode(_));
        SubtitleQuery { hash, ids, title, year: self.year, is_episode, episode: self.episode, languages }
    }

    /// Whether there is a subtitle in this language for the whole video: in a file or inside the video.
    pub fn has(&self, core: &Core, language: &str) -> bool {
        let info = self.file.info.iter().flat_map(|info| &info.subtitles);
        let mut inside = info.filter(|track| !track.forced).filter_map(|track| track.language.as_deref());
        // Of a file that does not name its region, nobody knows whether it is the wrong one.
        let is_it =
            |code: &str| is_wanted_language(language, code) || (code.len() == 2 && is_wanted_language(code, language));
        let is_alone = videos(&self.files).count() == 1;
        let start = format!("{}.", stem_of(&self.file.path));
        let is_named_like_it = |path: &Path| match stem_of(path).strip_prefix(&start) {
            Some(rest) => is_alone || is_subtitle_tags(rest),
            None => is_alone,
        };
        let mut next_to_it = self.files.iter().filter(|file| !file.missing).filter(|file| match &file.role {
            FileRole::Subtitle(tags) => {
                !tags.forced && tags.language.as_deref().is_some_and(is_it) && is_named_like_it(&file.path)
            }
            _ => false,
        });
        // Also one the library does not know yet.
        let is_there = |code: &str| {
            [false, true].into_iter().any(|sdh| {
                let tags = SubtitleTags { language: Some(code.to_owned()), forced: false, sdh };
                core.has_file(&self.root, &self.path(&tags))
            })
        };
        inside.any(|code| is_it(&to_subtitle_language(code)))
            || next_to_it.next().is_some()
            || is_there(language)
            || REGIONAL.into_iter().filter(|code| is_wanted_language(language, code)).any(is_there)
    }

    fn path(&self, tags: &SubtitleTags) -> PathBuf {
        self.folder().join(subtitle_name(&stem_of(&self.file.path), tags, "srt"))
    }

    fn folder(&self) -> &Path {
        self.file.path.parent().unwrap_or(Path::new(""))
    }

    /// The caller holds `Core::change_items`.
    pub fn save(&self, core: &Core, tags: &SubtitleTags, content: &[u8]) -> Result<()> {
        if self.is_disc {
            return Err(Error::File(mm_domain::jobs::ErrorCode::InvalidPath));
        }
        core.note_title(&self.title);
        // A preview has no content yet, so none counts when it is compared.
        let content = if core.is_rehearsal() { &[] } else { content };
        let role = FileRole::Subtitle(tags.clone());
        let (path, mut files) = (self.path(tags), self.files.clone());
        let name = path.strip_prefix(self.folder()).unwrap_or(&path);
        write_file(core, (&self.root, self.root_id), self.folder(), name, role, content, &mut files)?;
        let Some(new) = files.into_iter().find(|file| file.path == path) else { return Ok(()) };
        let store = &core.store;
        if let ItemRef::Movie(id) = self.item {
            let mut movie = store.movie(id)?.ok_or(Error::NotFound)?;
            list(&mut movie.files, new);
            store.save_movies(&[movie])?;
        } else {
            let show = store.show_of(self.item)?.ok_or(Error::NotFound)?;
            let mut series = Series::load(store, show)?.ok_or(Error::NotFound)?;
            // All episodes in the file have it.
            series.episodes.retain(|episode| episode.files.iter().any(|file| file.path == self.file.path));
            series.episodes.iter_mut().for_each(|episode| list(&mut episode.files, new.clone()));
            store.save_episodes(&series.episodes)?;
        }
        Ok(())
    }
}

fn list(files: &mut Vec<MediaFile>, new: MediaFile) {
    files.retain(|file| file.path != new.path);
    files.push(new);
}
