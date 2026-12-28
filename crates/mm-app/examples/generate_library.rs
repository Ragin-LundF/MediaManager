//! Writes a library to try the app on: invented titles, tiny real videos, NFO files and posters. Needs `ffmpeg`.
//!
//! `cargo run --release -p mm-app --example generate_library -- <new folder> [movies] [shows] [episodes]`
//!
//! Writes below the given folder only, which must be new or empty: movies into `Filme`, series into `Serien` and
//! `Kinderserien`. `tests/end_to_end.rs` uses this file as a module.

use std::error::Error;
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::process::Command;

type Result<T, E = Box<dyn Error>> = std::result::Result<T, E>;

/// 32 x 32 x 5 titles: more than anybody asks for.
const MAX_TITLES: usize = 5120;
const PICTURES: usize = 48;

const WORDS: [&str; 33] = [
    "Nebel",
    "Bärenklau",
    "Mühlrad",
    "Glühwurm",
    "Hafenlicht",
    "Kompass",
    "Ziegeldach",
    "Moorhuhn",
    "Sägewerk",
    "Uhrturm",
    "Fährmann",
    "Dachboden",
    "Laterne",
    "Schneefall",
    "Regenbogen",
    "Käuzchen",
    "Brückenzoll",
    "Steinbruch",
    "Apfelbaum",
    "Windrose",
    "Güterzug",
    "Leuchtturm",
    "Salzmühle",
    "Krähennest",
    "Tintenfass",
    "Hügelland",
    "Bernstein",
    "Postkutsche",
    "Weißdorn",
    "Kohlmeise",
    "Drehorgel",
    "Fröhlich",
    "Zwieback",
];
const JOINTS: [&str; 5] = ["über", "und", "ohne", "gegen", "für"];

/// How many items a scan has to find.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Counts {
    pub movies: usize,
    pub shows: usize,
    pub kids_shows: usize,
    /// Of both kinds of shows.
    pub episodes: usize,
}

fn main() -> Result<()> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (Some(folder), 1..=4) = (arguments.first(), arguments.len()) else {
        return Err("usage: generate_library <new folder> [movies] [shows] [episodes]".into());
    };
    let size = |index: usize, default: usize| arguments.get(index).map_or(Ok(default), |text| text.parse());
    let (movies, shows) = (size(1, 200)?, size(2, 24)?);
    let counts = generate(Path::new(folder), movies, shows, size(3, shows * 30)?)?;
    println!("{counts:?} in {folder}");
    Ok(())
}

/// # Errors
/// When the folder is not empty, a size is out of range, or a file cannot be written.
pub fn generate(folder: &Path, movies: usize, shows: usize, episodes: usize) -> Result<Counts> {
    if movies > MAX_TITLES || shows > MAX_TITLES || episodes < shows {
        return Err(format!("at most {MAX_TITLES} movies and shows, and at least one episode per show").into());
    }
    fs::create_dir_all(folder)?;
    if fs::read_dir(folder)?.next().is_some() {
        return Err(format!("{} is not empty", folder.display()).into());
    }
    let mut disk = Disk::new(folder)?;
    for index in 0..movies {
        movie(&mut disk, index)?;
    }
    let kids_shows = shows / 4;
    for index in 0..shows {
        // The first ones get the episodes that are left over.
        let count = episodes / shows + usize::from(index < episodes % shows);
        show(&mut disk, index, if index < kids_shows { "Kinderserien" } else { "Serien" }, count)?;
    }
    fs::remove_dir_all(&disk.models)?;
    Ok(Counts { movies, shows: shows - kids_shows, kids_shows, episodes })
}

fn title(index: usize) -> String {
    let (first, joint, second) = (index % 32, index / 32 % 5, index / 160);
    // Shifted, so that neighbours differ in both words. The 33rd word keeps the two apart.
    format!("{} {} {}", WORDS[first], JOINTS[joint], WORDS[(second + first + 1) % 33])
}

fn year(index: usize) -> usize {
    1950 + index * 7 % 75
}

/// Ten kinds of movies; six of them are tidy folders with NFO and posters.
fn movie(disk: &mut Disk, index: usize) -> Result<()> {
    let (title, year) = (title(index), year(index));
    let name = format!("{title} ({year})");
    let base = format!("Filme/{name}/{name}");
    match index % 10 {
        1 => {
            let release = format!("{}.{year}.German.DL.1080p.BluRay.x264-DEMO", release_words(&title));
            return disk.video(&format!("Filme/{release}/{}.mkv", release.to_lowercase()));
        }
        3 if index % 20 == 3 => {
            for file in ["VIDEO_TS.IFO", "VTS_01_0.IFO", "VTS_01_1.VOB", "VTS_01_2.VOB"] {
                disk.video(&format!("Filme/{name}/VIDEO_TS/{file}"))?;
            }
            return disk.picture(&format!("Filme/{name}/poster.jpg"), index);
        }
        3 => {
            disk.write(&format!("Filme/{name}/BDMV/index.bdmv"), "INDX0200")?;
            disk.video(&format!("Filme/{name}/BDMV/STREAM/00001.m2ts"))?;
            return disk.write(&format!("Filme/{name}/movie.nfo"), &movie_nfo(index));
        }
        4 => {
            disk.video(&format!("{base} cd1.mkv"))?;
            disk.video(&format!("{base} cd2.mkv"))?;
        }
        5 => {
            disk.video(&format!("{base}.mkv"))?;
            for language in ["de", "en.forced"] {
                disk.write(&format!("{base}.{language}.srt"), "1\n00:00:00,000 --> 00:00:01,000\nGrüße\n")?;
            }
        }
        6 => {
            let base = format!("Filme/Kurzfilme/{name}");
            disk.video(&format!("{base}.mkv"))?;
            disk.write(&format!("{base}.nfo"), &movie_nfo(index))?;
            return disk.picture(&format!("{base}-poster.jpg"), index);
        }
        7 => {
            disk.video(&format!("{base} - 1080p.mkv"))?;
            disk.video(&format!("{base} - 2160p.mkv"))?;
            disk.video(&format!("{base}-trailer.mkv"))?;
            return disk.picture(&format!("Filme/{name}/poster.jpg"), index);
        }
        _ => disk.video(&format!("{base}.mkv"))?,
    }
    disk.write(&format!("{base}.nfo"), &movie_nfo(index))?;
    disk.picture(&format!("{base}-poster.jpg"), index)?;
    disk.picture(&format!("{base}-fanart.jpg"), index + 1)
}

fn movie_nfo(index: usize) -> String {
    let (title, year) = (title(index), year(index));
    let genre = ["Drama", "Komödie", "Krimi", "Abenteuer"][index % 4];
    let rating = 4 + index % 6;
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<movie>\n  <title>{title}</title>\n  \
         <year>{year}</year>\n  <rating>{rating}.5</rating>\n  <plot>Früher war alles stiller. {}</plot>\n  \
         <genre>{genre}</genre>\n{}  <myskin>keep me {index}</myskin>\n</movie>\n",
        "Dann kam jemand über den Hügel. ".repeat(12),
        actors(index),
    )
}

fn actors(index: usize) -> String {
    let actor = |number| {
        let name = format!("{} {}", WORDS[(index + number) % 32], WORDS[(index * 3 + number) % 32]);
        format!("  <actor><name>{name}</name><role>Rolle {number}</role></actor>\n")
    };
    (0..12).map(actor).collect()
}

/// Ten episodes per season. Every third show has names of a release, every fifth file of the others holds two episodes.
fn show(disk: &mut Disk, index: usize, library: &str, episodes: usize) -> Result<()> {
    // Not the titles of the movies.
    let title = format!("{} {}", ["Haus", "Villa", "Gasthof", "Revier"][index % 4], title(MAX_TITLES - 1 - index));
    let year = year(index);
    let folder = format!("{library}/{title} ({year})");
    let is_release = index % 3 == 1;
    let mut number = 0;
    while number < episodes {
        let (season, episode) = (number / 10 + 1, number % 10 + 1);
        let is_double = !is_release && episode == 5 && number + 1 < episodes;
        let base = if is_release {
            format!(
                "{folder}/Season {season}/{}.S{season:02}E{episode:02}.German.720p.WEB.h264-DEMO",
                release_words(&title)
            )
        } else {
            let end = if is_double { format!("-E{:02}", episode + 1) } else { String::new() };
            format!("{folder}/Staffel {season:02}/{title} - S{season:02}E{episode:02}{end}")
        };
        disk.video(&format!("{base}.mkv"))?;
        if !is_release {
            let last = episode + usize::from(is_double);
            let nfo: String = (episode..=last).map(|episode| episode_nfo(season, episode)).collect();
            disk.write(&format!("{base}.nfo"), &nfo)?;
            disk.picture(&format!("{base}-thumb.jpg"), number)?;
        }
        number += 1 + usize::from(is_double);
    }
    disk.write(
        &format!("{folder}/tvshow.nfo"),
        &format!(
            "<tvshow>\n  <title>{title}</title>\n  <year>{year}</year>\n  <plot>Alle kennen sich.</plot>\n{}</tvshow>\n",
            actors(index)
        ),
    )?;
    disk.picture(&format!("{folder}/poster.jpg"), index)?;
    disk.picture(&format!("{folder}/season01-poster.jpg"), index + 1)
}

fn episode_nfo(season: usize, episode: usize) -> String {
    let title = title(season * 40 + episode);
    format!(
        "<episodedetails>\n  <title>{title}</title>\n  <season>{season}</season>\n  <episode>{episode}</episode>\n  \
         <plot>Es wird spät.</plot>\n</episodedetails>\n"
    )
}

/// As release groups write a title.
fn release_words(title: &str) -> String {
    let pairs = [("ä", "ae"), ("ö", "oe"), ("ü", "ue"), ("ß", "ss"), (" ", ".")];
    pairs.iter().fold(title.to_owned(), |text, (from, to)| text.replace(from, to))
}

struct Disk {
    root: PathBuf,
    models: PathBuf,
    video: Vec<u8>,
    videos: usize,
}

impl Disk {
    fn new(root: &Path) -> Result<Self> {
        for library in ["Filme", "Serien", "Kinderserien"] {
            fs::create_dir(root.join(library))?;
        }
        let models = root.join(".models");
        fs::create_dir(&models)?;
        let clip = models.join("clip.mkv");
        ffmpeg(
            &["testsrc2=s=1280x720:r=2:d=2", "anullsrc=r=8000:cl=mono"],
            &[
                "-shortest",
                "-c:v",
                "libx264",
                "-crf",
                "51",
                "-c:a",
                "aac",
                "-b:a",
                "8k",
                "-metadata:s:a:0",
                "language=ger",
            ],
            &clip,
        )?;
        for index in 0..PICTURES {
            let colors = [index * 0x05_1F3B % 0xFF_FFFF, (index + 7) * 0x0B_35A1 % 0xFF_FFFF];
            let source = format!("gradients=s=1000x1500:c0=0x{:06x}:c1=0x{:06x}:nb_colors=2:d=1", colors[0], colors[1]);
            ffmpeg(&[&source], &["-frames:v", "1"], &models.join(format!("{index}.jpg")))?;
        }
        Ok(Self { root: root.to_owned(), video: fs::read(clip)?, models, videos: 0 })
    }

    fn create(&self, path: &str) -> io::Result<PathBuf> {
        let path = self.root.join(path);
        fs::create_dir_all(path.parent().unwrap_or(&self.root))?;
        Ok(path)
    }

    fn write(&self, path: &str, text: &str) -> Result<()> {
        Ok(fs::write(self.create(path)?, text)?)
    }

    /// Every video has another size, as real ones do: the app follows files by size and time.
    fn video(&mut self, path: &str) -> Result<()> {
        self.videos += 1;
        let filling = self.videos % 6000;
        let mut file = fs::File::create_new(self.create(path)?)?;
        file.write_all(&self.video)?;
        // A Matroska element for unused space: its id, its length in eight bytes, and zeros.
        file.write_all(&[0xEC, 1])?;
        file.write_all(&(filling as u64).to_be_bytes()[1..])?;
        Ok(file.write_all(&vec![0; filling])?)
    }

    fn picture(&self, path: &str, index: usize) -> Result<()> {
        fs::copy(self.models.join(format!("{}.jpg", index % PICTURES)), self.create(path)?)?;
        Ok(())
    }
}

fn ffmpeg(inputs: &[&str], options: &[&str], output: &Path) -> Result<()> {
    let mut command = Command::new("ffmpeg");
    command.args(["-v", "error", "-nostdin"]);
    for input in inputs {
        command.args(["-f", "lavfi", "-i", input]);
    }
    let status =
        command.args(options).arg(output).status().map_err(|error| format!("ffmpeg does not start: {error}"))?;
    if status.success() { Ok(()) } else { Err("ffmpeg failed".into()) }
}
