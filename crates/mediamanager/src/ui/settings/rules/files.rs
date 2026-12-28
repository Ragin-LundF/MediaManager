//! The files a profile writes for an invented movie or series. All names come from `mm-naming`.

use std::collections::BTreeSet;

use mm_app::names::{
    Image, MoviePlace, actor_image, episode_artwork, episode_nfo, movie_artwork, movie_nfo, season_artwork, season_nfo,
    set_artwork, set_nfo, show_artwork, show_nfo,
};
use mm_domain::artwork::ArtworkKind;
use mm_domain::movies::MovieLayout;
use mm_domain::profile::{MediaServer, Profile};

pub const SERVERS: [MediaServer; 4] = [MediaServer::Plex, MediaServer::Emby, MediaServer::Jellyfin, MediaServer::Kodi];

pub const KINDS: [ArtworkKind; 12] = [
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sample {
    Movie,
    Series,
    /// The folder of a set inside the set folder of a library.
    Set,
}

impl Sample {
    pub fn folder(self) -> &'static str {
        match self {
            Self::Movie => "Halogen (2016)",
            Self::Series => "Tidewater (2016)",
            Self::Set => "Halogen Collection",
        }
    }

    /// The files that are there already.
    fn own(self) -> &'static [&'static str] {
        match self {
            Self::Movie => &["Halogen (2016).mkv", "Halogen (2016).de.srt"],
            Self::Series => &["Season 01/Tidewater - S01E01.mkv"],
            Self::Set => &[],
        }
    }
}

const MOVIE: &str = "Halogen (2016)";
const SEASON: &str = "Season 01";
const EPISODE: &str = "Tidewater - S01E01";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub depth: usize,
    pub name: String,
    /// Below the folder of the movie, series or set; unique within a tree.
    pub path: String,
    pub what: What,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum What {
    Folder,
    /// It belongs to the user and stays as it is.
    Own,
    /// It is written. Nobody is known to read a name the user made up.
    Nfo(Vec<MediaServer>),
    Image(Vec<MediaServer>),
}

/// What lies in the folder of `sample` once everything is written: first the files, then the subfolders.
pub fn tree(profile: &Profile, sample: Sample) -> Vec<Line> {
    let mut files: Vec<(String, What)> = sample.own().iter().map(|path| ((*path).to_owned(), What::Own)).collect();
    if !profile.servers.is_empty() {
        if profile.write_nfo {
            files.extend(nfo(profile, sample).into_iter().map(|path| {
                let readers = readers(profile, |one| nfo(one, sample).contains(&path));
                (path, What::Nfo(readers))
            }));
        }
        for kind in KINDS.into_iter().filter(|kind| profile.artwork.contains(kind)) {
            files.extend(images(profile, sample, kind).into_iter().map(|path| {
                let readers = readers(profile, |one| images(one, sample, kind).contains(&path));
                (path, What::Image(readers))
            }));
        }
    }
    if profile.actor_images && sample != Sample::Set {
        files.extend(actor_image(profile, "Ada Marlow", "jpg").map(|path| {
            let readers = readers(profile, |one| actor_image(one, "Ada Marlow", "jpg").is_some());
            (path, What::Image(readers))
        }));
    }
    let folder = sample.folder().to_owned();
    let mut lines = vec![Line { depth: 0, name: folder, path: String::new(), what: What::Folder }];
    let mut folders: Vec<&str> = files.iter().filter_map(|(path, _)| Some(path.rsplit_once('/')?.0)).collect();
    folders.sort_unstable();
    folders.dedup();
    for folder in std::iter::once("").chain(folders) {
        let depth = if folder.is_empty() { 1 } else { 2 };
        if !folder.is_empty() {
            lines.push(Line { depth: 1, name: folder.to_owned(), path: folder.to_owned(), what: What::Folder });
        }
        for (path, what) in &files {
            let (parent, name) = path.rsplit_once('/').unwrap_or(("", path));
            if parent == folder {
                lines.push(Line { depth, name: name.to_owned(), path: path.clone(), what: what.clone() });
            }
        }
    }
    lines
}

/// The names of a kind of image, as they are for the movie and the series of the example.
pub fn image_names(profile: &Profile, kind: ArtworkKind) -> Vec<String> {
    let mut names = images(profile, Sample::Movie, kind);
    for name in images(profile, Sample::Series, kind) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// The servers that look for a file under this name by themselves.
fn readers(profile: &Profile, writes: impl Fn(&Profile) -> bool) -> Vec<MediaServer> {
    let reads = |server: &MediaServer| {
        let alone = Profile { servers: BTreeSet::from([*server]), artwork_names: [].into(), ..profile.clone() };
        writes(&alone)
    };
    profile.servers.iter().copied().filter(reads).collect()
}

fn nfo(profile: &Profile, sample: Sample) -> Vec<String> {
    match sample {
        Sample::Movie => movie_nfo(profile, &movie()),
        Sample::Series => std::iter::once(show_nfo().to_owned())
            .chain(season_nfo(profile, Some(SEASON)))
            .chain([format!("{SEASON}/{}", episode_nfo(EPISODE))])
            .collect(),
        Sample::Set => set_nfo(profile),
    }
}

fn images(profile: &Profile, sample: Sample, kind: ArtworkKind) -> Vec<String> {
    let image = Image { kind, extension: extension(kind), number: 1 };
    match sample {
        Sample::Movie => movie_artwork(profile, &movie(), image),
        Sample::Series => {
            let episode = episode_artwork(profile, EPISODE, image);
            show_artwork(profile, image)
                .into_iter()
                .chain(season_artwork(profile, 1, Some(SEASON), image))
                .chain(episode.into_iter().map(|name| format!("{SEASON}/{name}")))
                .collect()
        }
        Sample::Set => set_artwork(profile, image),
    }
}

fn movie() -> MoviePlace {
    MoviePlace { layout: MovieLayout::OwnFolder, bases: vec![MOVIE.to_owned()] }
}

/// Images with a transparent background are PNG files.
fn extension(kind: ArtworkKind) -> &'static str {
    match kind {
        ArtworkKind::Clearlogo | ArtworkKind::Clearart | ArtworkKind::Disc | ArtworkKind::Characterart => "png",
        _ => "jpg",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(servers: impl IntoIterator<Item = MediaServer>) -> Profile {
        Profile { servers: servers.into_iter().collect(), ..Profile::default() }
    }

    fn written(profile: &Profile, sample: Sample) -> Vec<String> {
        let lines = tree(profile, sample).into_iter();
        lines.filter(|line| matches!(line.what, What::Nfo(_) | What::Image(_))).map(|line| line.path).collect()
    }

    #[test]
    fn letters_name_exactly_the_servers_that_read_a_file() {
        let lines = tree(&profile([MediaServer::Plex, MediaServer::Kodi]), Sample::Series);
        let line = |path: &str| lines.iter().find(|line| line.path == path).unwrap_or_else(|| panic!("no {path}"));
        assert_eq!(line("tvshow.nfo").what, What::Nfo(vec![MediaServer::Plex, MediaServer::Kodi]));
        assert_eq!(line("Season 01/Season01.jpg").what, What::Image(vec![MediaServer::Plex]));
        assert_eq!(line("season01-poster.jpg").what, What::Image(vec![MediaServer::Kodi]));
        assert_eq!(line("Season 01/Tidewater - S01E01.mkv").what, What::Own);
        assert_eq!((line("Season 01").depth, line("Season 01/Season01.jpg").depth), (1, 2));
    }

    #[test]
    fn nothing_is_written_without_a_server_or_when_all_is_off() {
        assert_eq!(written(&profile([]), Sample::Movie), Vec::<String>::new());
        let off = Profile { write_nfo: false, artwork: BTreeSet::new(), ..Profile::default() };
        assert_eq!(written(&off, Sample::Series), Vec::<String>::new());
        assert_eq!(tree(&off, Sample::Movie).len(), 3, "the folder and the user's own files stay");
    }

    #[test]
    fn images_of_actors_are_for_kodi_only() {
        let mut all = profile([MediaServer::Plex]);
        all.actor_images = true;
        assert!(!written(&all, Sample::Movie).iter().any(|path| path.starts_with(".actors/")));
        all.servers.insert(MediaServer::Kodi);
        for sample in [Sample::Movie, Sample::Series] {
            let lines = tree(&all, sample);
            let line = lines.iter().find(|line| line.path == ".actors/Ada_Marlow.jpg").unwrap();
            assert_eq!(line.what, What::Image(vec![MediaServer::Kodi]));
        }
    }

    #[test]
    fn a_made_up_name_replaces_the_usual_ones_and_has_no_reader() {
        let mut own = profile([MediaServer::Plex]);
        own.artwork_names.insert(ArtworkKind::Poster, vec!["cover".to_owned()]);
        let lines = tree(&own, Sample::Movie);
        assert!(lines.iter().any(|line| line.path == "cover.jpg" && line.what == What::Image(Vec::new())));
        assert!(!lines.iter().any(|line| line.path == "poster.jpg"));
    }
}
