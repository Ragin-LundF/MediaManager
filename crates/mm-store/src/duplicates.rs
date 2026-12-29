use std::collections::HashMap;

use mm_domain::files::MediaFile;
use mm_domain::ids::{EpisodeId, ItemRef, LibraryId, MediaFileId, MovieId, ShowId};
use mm_domain::metadata::ExternalId;
use mm_domain::rows::VideosRow;
use mm_domain::tv::EpisodeNumbers;

use crate::set_lists::plain;
use crate::sql::{Json, json};
use crate::{Result, Store, files};

/// The title as letters and digits, and the year.
type Name = (String, Option<i32>);

struct Known {
    id: MovieId,
    name: Name,
    ids: Vec<ExternalId>,
}

impl Store {
    /// Movies of all libraries that are the same title, in groups of at least two. A common id decides, and so do
    /// different ones of the same provider. Else title and year must be the same, unless that name stands for several
    /// titles. Hidden movies are left out.
    pub fn duplicate_movies(&self) -> Result<Vec<Vec<MovieId>>> {
        self.read(|tx| {
            // From the index: reading the metadata of all movies would take long.
            let mut statement = tx.prepare_cached("SELECT id, metadata -> '$.ids' FROM movies")?;
            let ids = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
            let mut ids: HashMap<i64, Json<Vec<ExternalId>>> = ids.collect::<rusqlite::Result<_>>()?;
            let mut statement = tx.prepare_cached("SELECT id, title, year FROM movies WHERE NOT hidden ORDER BY id")?;
            let mut rows = statement.query([])?;
            let mut movies = Vec::new();
            while let Some(row) = rows.next()? {
                let id: i64 = row.get(0)?;
                let name = (plain(&row.get::<_, String>(1)?), row.get(2)?);
                movies.push(Known { id: MovieId(id), name, ids: ids.remove(&id).map_or_default(|ids| ids.0) });
            }
            Ok(group(&movies))
        })
    }

    /// Movies with more than one video, hidden ones left out. Parts count as well: only their names tell.
    pub fn movies_with_videos(&self) -> Result<Vec<VideosRow>> {
        self.read(|tx| {
            let source = "(SELECT movie_id FROM media_files WHERE role = ?1 AND NOT missing AND movie_id IS NOT NULL
                           GROUP BY movie_id HAVING count(*) > 1) v
                          CROSS JOIN movies m ON m.id = v.movie_id CROSS JOIN media_files f ON f.movie_id = m.id
                          WHERE f.role = ?1 AND NOT f.missing AND NOT m.hidden";
            let mut videos = files::load(tx, "f.movie_id", source, [files::VIDEO])?;
            let mut statement = tx.prepare_cached("SELECT library_id, title, year FROM movies WHERE id = ?1")?;
            let mut ids: Vec<i64> = videos.keys().copied().collect();
            ids.sort_unstable();
            let rows = ids.into_iter().map(|id| {
                statement.query_row([id], |row| {
                    let title: String = row.get("title")?;
                    let year: Option<i32> = row.get("year")?;
                    let item = ItemRef::Movie(MovieId(id));
                    Ok(VideosRow {
                        library_id: LibraryId(row.get("library_id")?),
                        item,
                        page: item,
                        name: year.map_or(title.clone(), |year| format!("{title} ({year})")),
                        videos: videos.remove(&id).unwrap_or_default(),
                    })
                })
            });
            Ok(rows.collect::<rusqlite::Result<_>>()?)
        })
    }

    /// The same for episodes. Those with the very same videos are one row.
    pub fn episodes_with_videos(&self) -> Result<Vec<VideosRow>> {
        self.read(|tx| {
            // CROSS JOIN keeps the order: SQLite would look at the files of whole libraries for each episode.
            let source = "(SELECT l.episode_id FROM episode_files l JOIN media_files f ON f.id = l.file_id
                           WHERE f.role = ?1 AND NOT f.missing GROUP BY l.episode_id HAVING count(*) > 1) m
                          CROSS JOIN episodes e ON e.id = m.episode_id CROSS JOIN shows s ON s.id = e.show_id
                          CROSS JOIN episode_files l ON l.episode_id = e.id
                          CROSS JOIN media_files f ON f.id = l.file_id
                          WHERE f.role = ?1 AND NOT f.missing AND NOT s.hidden";
            let mut videos = files::load(tx, "l.episode_id", source, [files::VIDEO])?;
            let mut statement = tx.prepare_cached(
                "SELECT e.numbers, e.title, e.show_id, s.title AS show, s.episode_order, s.library_id
                 FROM episodes e JOIN shows s ON s.id = e.show_id WHERE e.id = ?1",
            )?;
            let mut episodes = Vec::with_capacity(videos.len());
            for id in videos.keys() {
                episodes.push(statement.query_row([id], |row| {
                    let numbers: EpisodeNumbers = json(row, "numbers")?;
                    let show = ShowId(row.get("show_id")?);
                    let number = numbers.in_order(json(row, "episode_order")?);
                    let code = number.map(|number| format!("S{:02}E{:02}", number.season, number.episode));
                    let library = LibraryId(row.get("library_id")?);
                    let titles: (String, String) = (row.get("show")?, row.get("title")?);
                    Ok(((show, number.is_none(), number, *id), code, library, titles))
                })?);
            }
            episodes.sort_unstable_by_key(|(place, ..)| *place);
            let mut rows: Vec<VideosRow> = Vec::new();
            let mut row_of: HashMap<Vec<MediaFileId>, usize> = HashMap::new();
            for ((show, .., id), code, library_id, (show_title, title)) in episodes {
                let videos: Vec<MediaFile> = videos.remove(&id).unwrap_or_default();
                let same = videos.iter().map(|video| video.id).collect();
                if let Some(row) = row_of.get(&same) {
                    // The titles of all would be too long.
                    let known = &mut rows[*row];
                    known.name = [known.name.clone(), code.unwrap_or(title)].join(", ");
                    continue;
                }
                row_of.insert(same, rows.len());
                rows.push(VideosRow {
                    library_id,
                    item: ItemRef::Episode(EpisodeId(id)),
                    page: ItemRef::Show(show),
                    name: format!("{show_title} {}", code.unwrap_or(title)),
                    videos,
                });
            }
            Ok(rows)
        })
    }
}

/// Copies of one title, with all ids they have.
#[derive(Default)]
struct Group<'a> {
    movies: Vec<usize>,
    ids: Vec<&'a ExternalId>,
}

impl Group<'_> {
    /// Whether they can be the same title. A common id would have joined them already.
    fn fits(&self, other: &Self) -> bool {
        !self.ids.iter().any(|id| other.ids.iter().any(|known| known.provider == id.provider))
    }
}

struct Groups<'a> {
    groups: Vec<Group<'a>>,
    /// Of each movie.
    group_of: Vec<usize>,
}

impl Groups<'_> {
    fn join(&mut self, target: usize, other: usize) {
        if target == other {
            return;
        }
        let mut moved = std::mem::take(&mut self.groups[other]);
        moved.movies.iter().for_each(|movie| self.group_of[*movie] = target);
        self.groups[target].movies.append(&mut moved.movies);
        self.groups[target].ids.append(&mut moved.ids);
    }
}

fn group(movies: &[Known]) -> Vec<Vec<MovieId>> {
    let mut all = Groups { groups: Vec::with_capacity(movies.len()), group_of: (0..movies.len()).collect() };
    for (index, movie) in movies.iter().enumerate() {
        all.groups.push(Group { movies: vec![index], ids: movie.ids.iter().collect() });
    }
    let mut first_with: HashMap<&ExternalId, usize> = HashMap::new();
    let mut by_name: HashMap<&Name, Vec<usize>> = HashMap::new();
    for (index, movie) in movies.iter().enumerate() {
        for id in &movie.ids {
            let first = *first_with.entry(id).or_insert(index);
            all.join(all.group_of[first], all.group_of[index]);
        }
        if !movie.name.0.is_empty() {
            by_name.entry(&movie.name).or_default().push(index);
        }
    }
    let mut names: Vec<_> = by_name.into_values().filter(|movies| movies.len() > 1).collect();
    names.sort_unstable();
    for same in names {
        // Those without any id have nothing but their name.
        let mut plain = same.iter().copied().filter(|movie| movies[*movie].ids.is_empty());
        if let Some(first) = plain.next() {
            plain.for_each(|movie| all.join(all.group_of[first], all.group_of[movie]));
        }
        let mut groups: Vec<usize> = same.iter().map(|movie| all.group_of[*movie]).collect();
        groups.sort_unstable();
        groups.dedup();
        let fits = |a: &usize, b: &usize| a != b && all.groups[*a].fits(&all.groups[*b]);
        let fitting = groups.iter().map(|a| groups.iter().copied().filter(|b| fits(a, b)).collect::<Vec<_>>());
        let fitting: Vec<_> = fitting.collect();
        if fitting.iter().all(|others| others.len() + 1 == groups.len()) {
            groups.iter().skip(1).for_each(|other| all.join(groups[0], *other));
            continue;
        }
        // The name stands for several titles: only two that fit nothing else belong together.
        let place = |group: usize| groups.binary_search(&group).unwrap_or_default();
        for (group, others) in groups.iter().zip(&fitting) {
            if let [other] = others[..]
                && fitting[place(other)] == [*group]
            {
                all.join(*group.min(&other), *group.max(&other));
            }
        }
    }
    let groups = all.groups.into_iter().filter(|group| group.movies.len() > 1);
    let mut groups: Vec<Vec<usize>> = groups.map(|group| group.movies).collect();
    for group in &mut groups {
        group.sort_unstable();
    }
    groups.sort_unstable();
    groups.into_iter().map(|group| group.into_iter().map(|movie| movies[movie].id).collect()).collect()
}
