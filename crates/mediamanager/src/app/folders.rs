//! The folders on disk that the titles of a library lie in, one level at a time. All of it comes from the last scan.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use mm_domain::ids::RootId;
use mm_domain::library::LibraryRoot;

use super::arrange::{Filter, search};
use super::criteria::Criterion;
use super::title::{Title, fold};

/// A folder of a library. The default is the library itself, above its root folders.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Place {
    pub root: Option<RootId>,
    /// Relative to the root.
    pub folder: PathBuf,
}

impl Place {
    /// Whether something at `folder` lies in here or further below.
    pub fn holds(&self, root: RootId, folder: &Path) -> bool {
        self.root.is_none_or(|own| own == root) && folder.starts_with(&self.folder)
    }

    /// The way from the first level to this place. With one root folder that root is the first level.
    pub fn path(&self, roots: &[LibraryRoot]) -> Vec<Self> {
        let mut path: Vec<Self> = match self.root {
            Some(_) => {
                self.folder.ancestors().map(|folder| Self { root: self.root, folder: folder.to_owned() }).collect()
            }
            None => Vec::new(),
        };
        if roots.len() != 1 {
            path.push(Self::default());
        }
        path.reverse();
        path
    }

    /// The name of the folder, or the path of a root. `None` for the library itself.
    pub fn name(&self, roots: &[LibraryRoot]) -> Option<String> {
        if let Some(name) = self.folder.file_name() {
            return Some(name.to_string_lossy().into_owned());
        }
        let root = roots.iter().find(|root| Some(root.id) == self.root)?;
        Some(root.path.display().to_string())
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Folder {
    pub name: String,
    pub place: Place,
    /// Indices of the fitting titles in it, at any depth.
    pub titles: Vec<usize>,
}

/// What one open folder shows.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Level {
    /// The folder that was asked for, or the nearest one above that still exists.
    pub open: Place,
    /// By name; only those with fitting titles.
    pub folders: Vec<Folder>,
    /// Indices of all fitting titles in the open folder, at any depth.
    pub below: Vec<usize>,
    /// Those of them that are listed one by one: what lies directly in the folder, or every hit of a search.
    pub listed: Vec<usize>,
    /// Of a search: where each of `listed` lies.
    pub homes: Vec<String>,
}

/// The folder that a search for `text` starts in, and its hits: the open one, or the whole library when only that has any.
pub fn search_start(titles: &[Title], text: &str, open: &Place) -> (Place, usize) {
    let hits = |place: &Place| {
        let inside = titles.iter().filter(|title| place.holds(title.home().root, &title.home().folder));
        search(inside, text, 0).1
    };
    match (hits(open), hits(&Place::default())) {
        (0, all) if all > 0 => (Place::default(), all),
        (inside, _) => (open.clone(), inside),
    }
}

/// `fitting` are indices into `titles`, in the order they are shown. Runs on a worker, like the arranging before it.
pub fn level(titles: &[Title], fitting: &[usize], roots: &[LibraryRoot], wanted: &Place, filter: &Filter) -> Level {
    let homes = homes(titles);
    let shows_unlisted = filter.criteria.iter().any(|one| matches!(one, Criterion::Hidden | Criterion::VideoGone));
    let open = nearest(titles, &homes, roots, wanted, shows_unlisted);
    let below: Vec<usize> =
        fitting.iter().copied().filter(|index| open.holds(titles[*index].home().root, homes[*index])).collect();
    let mut listed = Vec::new();
    let mut in_roots: BTreeMap<i64, Vec<usize>> = BTreeMap::new();
    let mut in_folders: BTreeMap<&OsStr, Vec<usize>> = BTreeMap::new();
    for &index in &below {
        let next = homes[index].strip_prefix(&open.folder).ok().and_then(|rest| rest.iter().next());
        match (open.root, next) {
            (None, _) => in_roots.entry(titles[index].home().root.0).or_default().push(index),
            (Some(_), Some(name)) => in_folders.entry(name).or_default().push(index),
            (Some(_), None) => listed.push(index),
        }
    }
    let folder = |place: Place, titles| Folder { name: place.name(roots).unwrap_or_default(), place, titles };
    let mut folders: Vec<Folder> = in_roots
        .into_iter()
        .map(|(root, titles)| folder(Place { root: Some(RootId(root)), folder: PathBuf::new() }, titles))
        .chain(
            in_folders
                .into_iter()
                .map(|(name, titles)| folder(Place { root: open.root, folder: open.folder.join(name) }, titles)),
        )
        .collect();
    folders.sort_by_cached_key(|folder| fold(&folder.name));
    let mut home_texts = Vec::new();
    if !filter.text.is_empty() {
        listed.clone_from(&below);
        home_texts.extend(listed.iter().map(|index| {
            let root = roots.iter().find(|root| root.id == titles[*index].home().root);
            let path = match root {
                Some(root) if open.root.is_none() || homes[*index].as_os_str().is_empty() => {
                    root.path.join(homes[*index])
                }
                _ => homes[*index].to_owned(),
            };
            // Joining nothing leaves a slash at the end.
            path.components().collect::<PathBuf>().display().to_string()
        }));
    }
    Level { open, folders, below, listed, homes: home_texts }
}

/// The folder that each title is listed in. One that belongs to a title alone is the title itself, not a level.
fn homes(titles: &[Title]) -> Vec<&Path> {
    let place = |index: usize| {
        let home = titles[index].home();
        (home.root, home.folder.as_path())
    };
    let mut order: Vec<usize> = (0..titles.len()).collect();
    order.sort_by(|a, b| place(*a).cmp(&place(*b)));
    let mut homes = vec![Path::new(""); titles.len()];
    for (position, &index) in order.iter().enumerate() {
        let (root, folder) = place(index);
        // Sorted like this, everything in a folder follows it directly.
        let before = position.checked_sub(1).map(|before| place(order[before]));
        let after = order.get(position + 1).map(|after| place(*after));
        let has_others = before == Some((root, folder))
            || after.is_some_and(|(other, below)| other == root && below.starts_with(folder));
        homes[index] = match folder.parent() {
            Some(parent) if !has_others && !titles[index].home().is_shared => parent,
            _ => folder,
        };
    }
    homes
}

/// A folder is there as long as a title lies in it, even if the filter shows none of them. Hidden titles and
/// those that are gone count only when they are what the page shows.
fn nearest(titles: &[Title], homes: &[&Path], roots: &[LibraryRoot], wanted: &Place, shows_unlisted: bool) -> Place {
    let exists = |place: &Place| {
        let mut all = titles.iter().zip(homes);
        all.any(|(title, home)| (shows_unlisted || title.is_listed()) && place.holds(title.home().root, home))
    };
    let first = match roots {
        [root] => Place { root: Some(root.id), folder: PathBuf::new() },
        _ => Place::default(),
    };
    let is_known = |root: &RootId| roots.iter().any(|known| known.id == *root);
    let Some(root) = wanted.root.filter(is_known) else { return first };
    let mut places = wanted.folder.ancestors().map(|folder| Place { root: Some(root), folder: folder.to_owned() });
    places.find(exists).unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use mm_domain::rows::Home;

    use super::*;
    use crate::app::demo;
    use crate::app::title::TitleRow;

    const SHARED: bool = true;

    fn roots(paths: &[&str]) -> Vec<LibraryRoot> {
        let ids = (1..).map(RootId);
        ids.zip(paths).map(|(id, path)| LibraryRoot { id, path: PathBuf::from(path) }).collect()
    }

    fn titles(homes: &[(i64, &str, bool)]) -> Vec<Title> {
        let mut titles = demo::movies();
        titles.truncate(homes.len());
        for (title, (root, folder, is_shared)) in titles.iter_mut().zip(homes) {
            let TitleRow::Movie(row) = &mut title.row else { continue };
            row.home = Home { root: RootId(*root), folder: PathBuf::from(folder), is_shared: *is_shared };
        }
        titles
    }

    fn at(root: i64, folder: &str) -> Place {
        Place { root: Some(RootId(root)), folder: PathBuf::from(folder) }
    }

    fn open(titles: &[Title], roots: &[LibraryRoot], place: &Place) -> Level {
        level(titles, &(0..titles.len()).collect::<Vec<_>>(), roots, place, &Filter::default())
    }

    fn names(level: &Level) -> Vec<(&str, usize)> {
        level.folders.iter().map(|folder| (folder.name.as_str(), folder.titles.len())).collect()
    }

    #[test]
    fn folders_of_one_title_are_no_levels_and_shared_ones_are() {
        let titles = titles(&[
            (1, "Heat (1995)", false),
            (1, "", SHARED),
            // Alone in there, but the scan says that the folder is for several.
            (1, "comedy", SHARED),
            (1, "Drama/Old/Up (2009)", false),
            (1, "Drama/Old/Dune (1984)", false),
            // A video beside the folders of others.
            (1, "Drama", false),
            // Two titles that both think the folder is theirs.
            (1, "Box", false),
            (1, "Box", false),
            // Sorts between a folder and its content when names are compared as text.
            (1, "Drama-X/Alien (1979)", false),
        ]);
        let roots = roots(&["/media/Movies"]);
        let top = open(&titles, &roots, &Place::default());
        assert_eq!(top.open, at(1, ""));
        assert_eq!(names(&top), [("Box", 2), ("comedy", 1), ("Drama", 3), ("Drama-X", 1)]);
        assert_eq!((top.listed.as_slice(), top.below.len()), (&[0, 1][..], 9));

        let drama = open(&titles, &roots, &at(1, "Drama"));
        assert_eq!((names(&drama), drama.listed.clone()), (vec![("Old", 2)], vec![5]));
        let old = open(&titles, &roots, &at(1, "Drama/Old"));
        assert_eq!((names(&old), old.listed.clone()), (vec![], vec![3, 4]));
        let names: Vec<_> = old.open.path(&roots).iter().map(|place| place.name(&roots).unwrap()).collect();
        assert_eq!(names, ["/media/Movies", "Drama", "Old"]);
    }

    #[test]
    fn several_roots_are_the_first_level_even_with_the_same_folders() {
        let titles =
            titles(&[(2, "Drama/Heat", false), (1, "Drama/Up", false), (1, "Drama/Dune", false), (2, "Alien", false)]);
        let roots = roots(&["/b/Movies", "/a/Movies", "/c/Empty"]);
        let top = open(&titles, &roots, &Place::default());
        assert_eq!((names(&top), top.listed.len()), (vec![("/a/Movies", 2), ("/b/Movies", 2)], 0));
        let first = open(&titles, &roots, &top.folders[0].place);
        assert_eq!((names(&first), first.listed.clone()), (vec![("Drama", 1)], vec![3]));
        assert_eq!(open(&titles, &roots, &at(1, "Drama")).listed, [1, 2]);
        assert_eq!(at(1, "Drama").path(&roots), [Place::default(), at(1, ""), at(1, "Drama")]);
        assert_eq!(open(&titles, &roots, &at(9, "Drama")).open, Place::default(), "that root is gone");
    }

    #[test]
    fn a_filter_counts_and_a_search_lists_everything_below() {
        let titles = titles(&[(1, "A/One", false), (1, "A/B/Two", false), (1, "C/Three", false), (1, "Four", false)]);
        let roots = roots(&["/media/Movies"]);
        let all = Filter::default();
        let filtered = level(&titles, &[3, 1], &roots, &Place::default(), &all);
        assert_eq!((names(&filtered), filtered.listed.clone()), (vec![("A", 1)], vec![3]));
        // Nothing fits in here, but the folder is still there.
        assert_eq!(level(&titles, &[2], &roots, &at(1, "A/B"), &all).open, at(1, "A/B"));

        let search = Filter { text: "x".to_owned(), ..Filter::default() };
        let found = level(&titles, &[3, 1, 0], &roots, &Place::default(), &search);
        assert_eq!((names(&found), found.listed.clone()), (vec![("A", 2)], vec![3, 1, 0]));
        assert_eq!(found.homes, ["/media/Movies", "A/B", "A"]);
        assert_eq!(level(&titles, &[3, 1, 0], &roots, &at(1, "A"), &search).listed, [1, 0]);
    }

    #[test]
    fn a_folder_that_is_gone_leads_to_the_nearest_one_above() {
        let mut titles = titles(&[(1, "A/B/One", false), (1, "A/Two", false)]);
        let roots = roots(&["/media/Movies"]);
        assert_eq!(open(&titles, &roots, &at(1, "A/B/C/D")).open, at(1, "A/B"));
        let TitleRow::Movie(row) = &mut titles[0].row else { panic!() };
        row.hidden = true;
        assert_eq!(open(&titles, &roots, &at(1, "A/B")).open, at(1, "A"));
        let hidden = Filter { criteria: vec![Criterion::Hidden], ..Filter::default() };
        assert_eq!(level(&titles, &[], &roots, &at(1, "A/B"), &hidden).open, at(1, "A/B"), "the hidden ones are shown");
        assert_eq!(open(&[], &roots, &at(1, "A")).open, at(1, ""));
    }

    #[test]
    fn five_thousand_titles_are_sorted_into_folders_fast() {
        let titles = demo::movies();
        let roots = roots(&["/media/Movies"]);
        let start = Instant::now();
        let top = open(&titles, &roots, &Place::default());
        println!("{} titles in {} folders in {:?}", titles.len(), top.folders.len(), start.elapsed());
        assert_eq!(top.folders.iter().map(|folder| folder.titles.len()).sum::<usize>() + top.listed.len(), 5214);
        assert!(start.elapsed().as_millis() < 200);
    }
}
