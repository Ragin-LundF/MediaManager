use super::TemplateKind;

macro_rules! tokens {
    ($($name:ident = $text:literal),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Token {
            $($name,)+
        }

        impl Token {
            fn name(self) -> &'static str {
                match self {
                    $(Self::$name => $text,)+
                }
            }

            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $($text => Some(Self::$name),)+
                    _ => None,
                }
            }
        }
    };
}

tokens! {
    Title = "title",
    OriginalTitle = "originalTitle",
    OriginalFilename = "originalFilename",
    SortTitle = "sorttitle",
    TitleSortable = "titleSortable",
    Year = "year",
    ReleaseDate = "releaseDate",
    Rating = "rating",
    Certification = "certification",
    Language = "language",
    Genres = "genres",
    Tags = "tags",
    Directors = "directors",
    Writers = "writers",
    Actors = "actors",
    ProductionCompany = "productionCompany",
    Edition = "edition",
    Parent = "parent",
    Note = "note",
    DecadeLong = "decadeLong",
    DecadeShort = "decadeShort",
    MovieSet = "movieSet",
    MovieSetIndex = "movieSetIndex",
    MovieSetIndex2 = "movieSetIndex2",
    Imdb = "imdb",
    Tmdb = "tmdb",
    VideoCodec = "videoCodec",
    VideoFormat = "videoFormat",
    VideoResolution = "videoResolution",
    AspectRatio = "aspectRatio",
    VideoBitDepth = "videoBitDepth",
    FrameRate = "framerate",
    Hdr = "hdr",
    HdrFormat = "hdrformat",
    ThreeD = "3Dformat",
    AudioCodec = "audioCodec",
    AudioCodecList = "audioCodecList",
    AudioChannels = "audioChannels",
    AudioChannelsDot = "audioChannelsDot",
    AudioLanguage = "audioLanguage",
    AudioLanguageList = "audioLanguageList",
    SubtitleLanguageList = "subtitleLanguageList",
    MediaSource = "mediaSource",
    FileSize = "filesize",
    ShowTitle = "showTitle",
    ShowOriginalTitle = "showOriginalTitle",
    ShowTitleSortable = "showTitleSortable",
    ShowYear = "showYear",
    ShowStatus = "showStatus",
    ShowImdb = "showImdb",
    ShowTmdb = "showTmdb",
    ShowTvdb = "showTvdb",
    SeasonName = "seasonName",
    SeasonNr = "seasonNr",
    SeasonNr2 = "seasonNr2",
    EpisodeNr = "episodeNr",
    EpisodeNr2 = "episodeNr2",
    EpisodeNrDvd = "episodeNrDvd",
    EpisodeNrDvd2 = "episodeNrDvd2",
    AbsoluteNr = "absoluteNr",
    AiredDate = "airedDate",
    AlbumArtist = "albumArtist",
    AlbumArtistSortable = "albumArtistSortable",
    Album = "album",
    TrackNr = "trackNr",
    TrackNr2 = "trackNr2",
    DiscNr = "discNr",
    Artist = "artist",
}

const MOVIE: &[Token] = &[
    Token::Title,
    Token::OriginalTitle,
    Token::OriginalFilename,
    Token::SortTitle,
    Token::TitleSortable,
    Token::Year,
    Token::ReleaseDate,
    Token::Rating,
    Token::Certification,
    Token::Language,
    Token::Genres,
    Token::Tags,
    Token::Directors,
    Token::Writers,
    Token::Actors,
    Token::ProductionCompany,
    Token::Edition,
    Token::Parent,
    Token::Note,
    Token::DecadeLong,
    Token::DecadeShort,
    Token::MovieSet,
    Token::MovieSetIndex,
    Token::MovieSetIndex2,
    Token::Imdb,
    Token::Tmdb,
];
const MEDIA: &[Token] = &[
    Token::VideoCodec,
    Token::VideoFormat,
    Token::VideoResolution,
    Token::AspectRatio,
    Token::VideoBitDepth,
    Token::FrameRate,
    Token::Hdr,
    Token::HdrFormat,
    Token::ThreeD,
    Token::AudioCodec,
    Token::AudioCodecList,
    Token::AudioChannels,
    Token::AudioChannelsDot,
    Token::AudioLanguage,
    Token::AudioLanguageList,
    Token::SubtitleLanguageList,
    Token::MediaSource,
    Token::FileSize,
];
const SHOW: &[Token] = &[
    Token::ShowTitle,
    Token::ShowOriginalTitle,
    Token::ShowTitleSortable,
    Token::ShowYear,
    Token::ShowStatus,
    Token::ShowImdb,
    Token::ShowTmdb,
    Token::ShowTvdb,
];
const SEASON: &[Token] = &[Token::SeasonName, Token::SeasonNr, Token::SeasonNr2];
const EPISODE: &[Token] = &[
    Token::EpisodeNr,
    Token::EpisodeNr2,
    Token::EpisodeNrDvd,
    Token::EpisodeNrDvd2,
    Token::AbsoluteNr,
    Token::Title,
    Token::OriginalTitle,
    Token::OriginalFilename,
    Token::AiredDate,
];
const ARTIST: &[Token] = &[Token::AlbumArtist, Token::AlbumArtistSortable];
const ALBUM: &[Token] = &[Token::Album, Token::Year, Token::Genres];
const TRACK: &[Token] = &[Token::DiscNr, Token::TrackNr, Token::TrackNr2, Token::Title, Token::Artist];

fn groups(kind: TemplateKind) -> &'static [&'static [Token]] {
    match kind {
        TemplateKind::MovieFolder | TemplateKind::MovieFile => &[MOVIE, MEDIA],
        TemplateKind::ShowFolder => &[SHOW, &[Token::Parent]],
        TemplateKind::SeasonFolder => &[SHOW, SEASON],
        TemplateKind::EpisodeFile => &[EPISODE, SEASON, SHOW, MEDIA],
        TemplateKind::ArtistFolder => &[ARTIST, &[Token::Parent]],
        TemplateKind::AlbumFolder => &[ALBUM, ARTIST],
        TemplateKind::TrackFile => &[TRACK, ALBUM, ARTIST],
    }
}

pub fn is_allowed(kind: TemplateKind, token: Token) -> bool {
    groups(kind).iter().any(|group| group.contains(&token))
}

/// The names of all tokens a template can use, for the settings page.
pub fn tokens(kind: TemplateKind) -> impl Iterator<Item = &'static str> {
    groups(kind).iter().flat_map(|group| group.iter()).map(|token| token.name())
}
