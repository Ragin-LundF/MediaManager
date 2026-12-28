use mm_domain::files::{FileRole, MediaFile};
use mm_domain::ids::ItemRef;
use mm_domain::jobs::{ErrorCode, ItemError};
use mm_domain::movies::{Movie, MovieLayout};
use mm_domain::streams::{MediaInfo, SubtitleStream};
use mm_naming::names::{MoviePlace, movie_nfo};
use mm_nfo::movies::{MovieNfo, read, write};

use super::{NfoMode, Writer};
use crate::app::Core;
use crate::items::{Scope, problem, videos};
use crate::scan::offset_at;

/// Stores a movie, and writes its NFO files first when `mode` says so. Gives what went wrong with the files; the movie is
/// stored nevertheless.
pub fn save(core: &Core, scope: &Scope, mut movie: Movie, mode: NfoMode) -> mm_store::Result<Vec<ItemError>> {
    let mut problems = Vec::new();
    core.note_title(&movie.metadata.title);
    if mode.writes(core, scope)
        && let Err(code) = write_files(core, scope, &mut movie, mode)
    {
        problems.push(problem(ItemRef::Movie(movie.id), &movie.metadata.title, code));
    }
    core.store.save_movies(&[movie])?;
    Ok(problems)
}

fn write_files(core: &Core, scope: &Scope, movie: &mut Movie, mode: NfoMode) -> Result<(), ErrorCode> {
    let root = scope.open_root(movie.root_id).map_err(|error| error.code())?;
    let writer = Writer { core, scope, root: &root, root_id: movie.root_id, mode };
    let mut files = movie.files.clone();
    let mut result = Ok(());
    for name in movie_nfo(scope.profile(), &MoviePlace::of(movie)) {
        let nfo = nfo_of(movie, &name);
        let is_damaged = |bytes: &[u8]| read(bytes, offset_at).map(|read| read.damaged);
        let written =
            writer.write(&movie.folder, &name, &mut files, is_damaged, |old, options| write(&nfo, old, options));
        result = result.and(written);
    }
    movie.files = files;
    result
}

fn nfo_of(movie: &Movie, name: &str) -> MovieNfo {
    let is_disc = !matches!(movie.layout, MovieLayout::OwnFolder | MovieLayout::SharedFolder);
    MovieNfo {
        metadata: movie.metadata.clone(),
        user: movie.user.clone(),
        locked: movie.locked.all,
        added: Some(movie.added),
        edition: movie.edition.clone(),
        source: movie.source,
        original_filename: movie.original_filename.clone(),
        artwork: Vec::new(),
        media_info: media_info(&movie.files, if is_disc { None } else { name.strip_suffix(".nfo") }),
    }
}

/// The technical data of the video with this name, or of any without a name.
pub fn media_info(files: &[MediaFile], base: Option<&str>) -> Option<MediaInfo> {
    let has_name = |file: &&MediaFile| {
        let name = file.path.file_name().unwrap_or_default().to_string_lossy();
        base.is_none_or(|base| name.starts_with(base))
    };
    let parts: Vec<&MediaInfo> = videos(files).filter(has_name).filter_map(|file| file.info.as_ref()).collect();
    let mut info = (*parts.first()?).clone();
    // Discs hold several versions of the film, menus and bonus.
    info.duration_secs = base.and_then(|_| parts.iter().map(|part| part.duration_secs).sum());
    for file in files.iter().filter(|file| !file.missing).filter(has_name) {
        if let FileRole::Subtitle(tags) = &file.role {
            info.subtitles.push(SubtitleStream {
                codec: file.path.extension().unwrap_or_default().to_string_lossy().to_lowercase(),
                language: tags.language.clone(),
                title: None,
                default: false,
                forced: tags.forced,
            });
        }
    }
    Some(info)
}
