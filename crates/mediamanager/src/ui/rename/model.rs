//! A rename plan as the preview shows it: one entry per movie, show, album or artist, with old and new paths.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use mm_domain::ids::{ItemRef, RootId};
use mm_domain::rename::{ConflictReason, ItemRename, RenameConflict, RenameOperation, RenamePlan};

use crate::app::title::fold;

/// Endings of files; a path without one of them is a folder. A folder name often has dots, so any ending is not enough.
const FILES: [&str; 63] = [
    "mkv", "mp4", "m4v", "avi", "mov", "wmv", "mpg", "mpeg", "ts", "m2ts", "iso", "img", "vob", "ifo", "bup", "webm",
    "flv", "divx", "ogm", "strm", "disc", "nfo", "xml", "jpg", "jpeg", "png", "gif", "tbn", "webp", "bmp", "srt",
    "sub", "idx", "ass", "ssa", "sup", "vtt", "smi", "mp3", "txt", "flac", "m4a", "ogg", "opus", "wav", "ape", "wma",
    "aac", "aif", "aiff", "aifc", "dsf", "dff", "mpc", "mp+", "mpp", "mp2", "spx", "wv", "lrc", "elrc", "alac", "m4b",
];

/// One old and new path, both relative to the folder of the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PathChange {
    pub from: PathBuf,
    pub to: PathBuf,
    pub is_folder: bool,
    /// Part of an item that cannot be renamed.
    pub conflicted: bool,
}

pub struct TitleChange {
    /// The movie, show or album, or the artist when their folder gets another name.
    pub item: ItemRef,
    pub name: String,
    /// Places in the plan.
    items: Vec<usize>,
    pub changes: Vec<PathChange>,
    pub conflicts: Vec<RenameConflict>,
    /// Files that do not come along.
    pub stays: Vec<PathBuf>,
    /// Unwanted files that go to the Trash, where they are now.
    pub trash: Vec<PathBuf>,
}

/// Titles with a conflict come first, then by name. A show and its episodes are one title, so taking it out never
/// leaves episodes behind that count on the new folder of their show. `owners` tells what belongs together like this.
pub fn titles(
    plan: &RenamePlan,
    owners: &HashMap<ItemRef, ItemRef>,
    names: &HashMap<ItemRef, String>,
) -> Vec<TitleChange> {
    let title_of = |item: ItemRef| owners.get(&item).copied().unwrap_or(item);
    let mut places: HashMap<ItemRef, usize> = HashMap::new();
    let mut groups: Vec<(ItemRef, Vec<usize>)> = Vec::new();
    for (index, item) in plan.items.iter().enumerate() {
        let title = title_of(item.item);
        let place = *places.entry(title).or_insert_with(|| {
            groups.push((title, Vec::new()));
            groups.len() - 1
        });
        groups[place].1.push(index);
    }
    let mut titles: Vec<TitleChange> = groups
        .into_iter()
        .map(|(title, items)| {
            let mut owners = vec![title];
            owners.extend(items.iter().flat_map(|index| &plan.items[*index].also).map(|item| title_of(*item)));
            let mut seen = HashSet::new();
            owners.retain(|owner| seen.insert(*owner));
            let mut changes = changes(items.iter().map(|index| &plan.items[*index]));
            let trash = trash(items.iter().map(|index| &plan.items[*index]), &changes);
            let name = owners.iter().filter_map(|owner| names.get(owner).map(String::as_str)).collect::<Vec<_>>();
            let name = if name.is_empty() {
                let first = changes.first().map(|change| &change.to).or(trash.first());
                first.map_or_default(|path| path.display().to_string())
            } else {
                name.join(", ")
            };
            let mut conflicts: Vec<RenameConflict> = Vec::new();
            for conflict in items.iter().flat_map(|index| &plan.items[*index].conflicts) {
                if !conflicts.contains(conflict) {
                    conflicts.push(conflict.clone());
                }
            }
            let stays = items.iter().flat_map(|index| plan.items[*index].stays.iter().cloned());
            let stays = stays.filter(|file| !trash.contains(file)).collect();
            // Their new names are only for a moment.
            changes.retain(|change| !trash.contains(&change.from));
            TitleChange { item: title, name, items, changes, conflicts, stays, trash }
        })
        .collect();
    titles.sort_by_cached_key(|title| (title.conflicts.is_empty(), fold(&title.name)));
    titles
}

/// The moves of `items`, each from where the file is now to where it ends up, without the steps between.
pub fn changes<'a>(items: impl Iterator<Item = &'a ItemRename>) -> Vec<PathChange> {
    let mut changes: Vec<PathChange> = Vec::new();
    // Where a change has its file at this point of the plan.
    let mut at: HashMap<PathBuf, usize> = HashMap::new();
    let mut folders: Vec<usize> = Vec::new();
    for item in items {
        let conflicted = !item.conflicts.is_empty();
        for operation in &item.operations {
            let RenameOperation::Move { from, to } = operation else { continue };
            let index = if let Some(index) = at.remove(from) {
                changes[index].to.clone_from(to);
                index
            } else {
                let moved = folders.iter().find_map(|folder| {
                    let folder = &changes[*folder];
                    let rest = from.strip_prefix(&folder.to).ok()?;
                    Some(folder.from.join(rest))
                });
                let original = moved.unwrap_or_else(|| from.clone());
                let is_folder = !is_file(from);
                changes.push(PathChange { from: original, to: to.clone(), is_folder, conflicted });
                if is_folder {
                    folders.push(changes.len() - 1);
                }
                changes.len() - 1
            };
            at.insert(to.clone(), index);
            if changes[index].is_folder {
                for (other, change) in changes.iter_mut().enumerate() {
                    if other != index
                        && let Ok(rest) = change.to.strip_prefix(from)
                        && !rest.as_os_str().is_empty()
                    {
                        at.remove(&change.to);
                        change.to = to.join(rest);
                        at.insert(change.to.clone(), other);
                    }
                }
            }
        }
    }
    changes.retain(|change| change.from != change.to);
    changes
}

/// The files for the Trash under the names they have now. `changes` are those of the same items.
fn trash<'a>(items: impl Iterator<Item = &'a ItemRename>, changes: &[PathChange]) -> Vec<PathBuf> {
    let operations = items.flat_map(|item| &item.operations);
    let paths = operations.filter_map(|operation| match operation {
        RenameOperation::Trash { path, .. } => Some(path),
        _ => None,
    });
    let now = |path: &PathBuf| {
        // The file itself or the innermost folder around it.
        let moved = changes.iter().filter_map(|change| Some((change, path.strip_prefix(&change.to).ok()?)));
        let moved = moved.max_by_key(|(change, _)| change.to.iter().count());
        moved.map_or_else(|| path.clone(), |(change, rest)| change.from.iter().chain(rest.iter()).collect())
    };
    paths.map(now).collect()
}

fn is_file(path: &Path) -> bool {
    path.extension()
        .and_then(|ending| ending.to_str())
        .is_some_and(|ending| FILES.iter().any(|known| ending.eq_ignore_ascii_case(known)))
}

/// How the two sides of `change`, one of `changes`, read: names alone while the file stays in its folder, else whole
/// paths.
pub fn sides(changes: &[PathChange], change: &PathChange) -> (String, String) {
    let folder = change.from.parent().unwrap_or(Path::new(""));
    let moved = changes
        .iter()
        .filter(|other| other.is_folder)
        .find_map(|other| Some(other.to.join(folder.strip_prefix(&other.from).ok()?)));
    let stays = moved.as_deref().unwrap_or(folder) == change.to.parent().unwrap_or(Path::new(""));
    match (change.from.file_name(), change.to.file_name()) {
        (Some(from), Some(to)) if stays && !change.is_folder => {
            (from.to_string_lossy().into_owned(), to.to_string_lossy().into_owned())
        }
        _ => (change.from.display().to_string(), change.to.display().to_string()),
    }
}

impl TitleChange {
    /// See [`sides`].
    pub fn sides(&self, change: &PathChange) -> (String, String) {
        sides(&self.changes, change)
    }

    /// The item that cannot be renamed because of `conflict`, and the folder of the library it is in.
    pub fn owner_of(&self, plan: &RenamePlan, conflict: &RenameConflict) -> Option<(ItemRef, RootId)> {
        let mut items = self.items.iter().map(|index| &plan.items[*index]);
        items.find(|item| item.conflicts.contains(conflict)).map(|item| (item.item, item.root_id))
    }

    /// What runs of it, and its place in the plan.
    pub fn running<'a>(&'a self, plan: &'a RenamePlan) -> impl Iterator<Item = (usize, ItemRef)> + 'a {
        let items = self.items.iter().map(|index| (*index, &plan.items[*index]));
        items.filter(|(_, item)| item.conflicts.is_empty()).map(|(index, item)| (index, item.item))
    }

    /// Whether any part of it can be renamed.
    pub fn can_run(&self, plan: &RenamePlan) -> bool {
        self.items.iter().any(|index| plan.items[*index].conflicts.is_empty())
    }

    /// Files that get a new name or place when it runs.
    pub fn file_count(&self) -> usize {
        self.changes.iter().filter(|change| !change.is_folder && !change.conflicted).count()
    }
}

/// `plan` without the titles in `left_out` and without what has a conflict, in its order.
pub fn wanted(plan: &RenamePlan, titles: &[TitleChange], left_out: &HashSet<usize>) -> RenamePlan {
    let kept: HashSet<usize> = titles
        .iter()
        .enumerate()
        .filter(|(index, _)| !left_out.contains(index))
        .flat_map(|(_, title)| title.items.iter().copied())
        .collect();
    let items = plan.items.iter().enumerate();
    let items = items.filter(|(index, item)| kept.contains(index) && item.conflicts.is_empty());
    let items = items.map(|(_, item)| item.clone()).collect();
    RenamePlan { items, asked: plan.asked.clone(), keeps_unwanted: plan.keeps_unwanted }
}

/// The key of the sentence that says why something cannot be renamed.
pub fn reason_key(reason: ConflictReason) -> &'static str {
    match reason {
        ConflictReason::TargetExists => "rename.why_exists",
        ConflictReason::DuplicateTarget => "rename.why_duplicate",
        ConflictReason::EmptyName => "rename.why_empty",
        ConflictReason::SourceMissing => "rename.why_missing",
        ConflictReason::PathTooLong => "rename.why_long",
        ConflictReason::OutsideRoot => "rename.why_outside",
        ConflictReason::CannotMove => "rename.why_stuck",
        ConflictReason::NotOneAlbum => "rename.why_not_one",
        ConflictReason::MisleadingName => "rename.why_misleading",
        ConflictReason::LosesDisc => "rename.why_disc",
        ConflictReason::Listed => "rename.why_listed",
    }
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::{EpisodeId, MovieId, ShowId, Timestamp};

    use super::*;

    fn step(from: &str, to: &str) -> RenameOperation {
        RenameOperation::Move { from: from.into(), to: to.into() }
    }

    fn item(item: ItemRef, operations: Vec<RenameOperation>, conflicts: Vec<RenameConflict>) -> ItemRename {
        ItemRename { item, also: Vec::new(), root_id: RootId(1), operations, conflicts, stays: Vec::new(), stamp: 0 }
    }

    #[test]
    fn detours_and_folder_moves_read_as_one_step_from_the_old_name() {
        let mut plan = RenamePlan {
            asked: Vec::new(),
            keeps_unwanted: false,
            items: vec![
                item(
                    ItemRef::Show(ShowId(1)),
                    vec![step("dark.2017", "Dark (2017)"), step("Dark (2017)/s1", "Dark (2017)/Season 1")],
                    Vec::new(),
                ),
                item(
                    ItemRef::Episode(EpisodeId(7)),
                    vec![
                        step("Dark (2017)/Season 1/a.mkv", "Dark (2017)/Season 1/tmp.mkv"),
                        step("Dark (2017)/Season 1/tmp.mkv", "Dark (2017)/Season 1/b.mkv"),
                    ],
                    Vec::new(),
                ),
            ],
        };
        plan.items[1].stays.push("old/poster.jpg".into());
        let shows = HashMap::from([(ItemRef::Episode(EpisodeId(7)), ItemRef::Show(ShowId(1)))]);
        let names = HashMap::from([(ItemRef::Show(ShowId(1)), "Dark".to_owned())]);
        let titles = titles(&plan, &shows, &names);
        assert_eq!(titles.len(), 1);
        let sides: Vec<_> = titles[0].changes.iter().map(|change| titles[0].sides(change)).collect();
        let pair = |from: &str, to: &str| (from.to_owned(), to.to_owned());
        assert_eq!(
            sides,
            [pair("dark.2017", "Dark (2017)"), pair("dark.2017/s1", "Dark (2017)/Season 1"), pair("a.mkv", "b.mkv")]
        );
        assert_eq!(titles[0].file_count(), 1);
        assert_eq!(titles[0].stays, [Path::new("old/poster.jpg")]);
    }

    #[test]
    fn a_file_for_the_trash_has_the_name_it_has_now() {
        let gone = |path: &str| RenameOperation::Trash { path: path.into(), size: 1, modified: Timestamp(1) };
        let mut heat = item(
            ItemRef::Movie(MovieId(1)),
            vec![
                step("heat.1995", "Heat (1995)"),
                step("Heat (1995)/heat.mkv", "Heat (1995)/Heat (1995).mkv"),
                step("Heat (1995)/heat.txt", "Heat (1995)/Heat (1995).txt"),
                gone("Heat (1995)/Heat (1995).txt"),
                gone("Heat (1995)/Proof/a.txt"),
            ],
            Vec::new(),
        );
        heat.stays = vec!["heat.1995/heat.txt".into(), "heat.1995/kept.nfo".into()];
        let plan = RenamePlan { items: vec![heat], ..RenamePlan::default() };
        let title = titles(&plan, &HashMap::new(), &HashMap::new()).remove(0);
        assert_eq!(title.trash, [Path::new("heat.1995/heat.txt"), Path::new("heat.1995/Proof/a.txt")]);
        assert_eq!((title.changes.len(), title.file_count()), (2, 1), "its new name is not shown");
        assert_eq!(title.stays, [Path::new("heat.1995/kept.nfo")]);
    }

    #[test]
    fn conflicts_come_first_and_never_run() {
        let conflict = RenameConflict { path: "b.mkv".into(), reason: ConflictReason::TargetExists };
        let plan = RenamePlan {
            asked: Vec::new(),
            keeps_unwanted: false,
            items: vec![
                item(ItemRef::Movie(MovieId(1)), vec![step("x.mkv", "Alpha.mkv")], Vec::new()),
                item(ItemRef::Movie(MovieId(2)), vec![step("y.mkv", "b.mkv")], vec![conflict]),
                item(ItemRef::Movie(MovieId(3)), vec![step("z.mkv", "Gamma.mkv")], Vec::new()),
            ],
        };
        let titles = titles(&plan, &HashMap::new(), &HashMap::new());
        let order: Vec<_> = titles.iter().map(|title| title.name.as_str()).collect();
        assert_eq!(order, ["b.mkv", "Alpha.mkv", "Gamma.mkv"]);
        assert!(!titles[0].can_run(&plan));
        let left_out = HashSet::from([2]);
        assert_eq!(wanted(&plan, &titles, &left_out).items, [plan.items[0].clone()]);
    }
}
