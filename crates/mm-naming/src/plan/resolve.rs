//! Turns units into a plan: an order in which no move hits a file, detours for swaps, and conflicts for the rest.

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};

use mm_domain::ids::RootId;
use mm_domain::rename::{ConflictReason, DETOUR_PREFIX, ItemRename, RenameConflict, RenameOperation, RenamePlan};

use super::tree::{Tree, is_at_or_below};
use super::unit::{Step, Unit};
use crate::paths::{is_same_spelling, path_key};

/// A move that cannot be done.
struct Blocked {
    target: PathBuf,
    /// The file in the way.
    by: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum State {
    Pending,
    Done,
    Failed,
}

struct Resolver {
    units: Vec<Unit>,
    states: Vec<State>,
    tree: Tree,
    detours: u32,
    /// Folders that are there in another case, with the wanted path and the unit that wants it.
    recased: BTreeMap<(RootId, String), (PathBuf, usize)>,
    plan: RenamePlan,
}

pub fn resolve(units: Vec<Unit>, tree: Tree) -> RenamePlan {
    let states = vec![State::Pending; units.len()];
    let mut resolver =
        Resolver { units, states, tree, detours: 0, recased: BTreeMap::new(), plan: RenamePlan::default() };
    resolver.mark_duplicates();
    for index in 0..resolver.units.len() {
        if !resolver.units[index].conflicts.is_empty() {
            resolver.fail(index);
        }
    }
    loop {
        let blocked = resolver.run_all();
        if blocked.is_empty() {
            break;
        }
        resolver.settle(blocked);
    }
    resolver.recase();
    resolver.plan
}

impl Resolver {
    fn mark_duplicates(&mut self) {
        let mut wanted: HashMap<(RootId, String), Vec<(usize, PathBuf)>> = HashMap::new();
        for (index, unit) in self.units.iter().enumerate() {
            for target in unit.steps().map(|step| &step.to).chain(&unit.claim) {
                wanted.entry((unit.root, path_key(target))).or_default().push((index, target.clone()));
            }
        }
        let mut duplicates: Vec<(usize, PathBuf)> =
            wanted.into_values().filter(|users| users.len() > 1).flatten().collect();
        duplicates.sort();
        duplicates.dedup();
        for (index, target) in duplicates {
            self.units[index].conflict(&target, ConflictReason::DuplicateTarget);
        }
    }

    /// Runs units until no more can be done; returns those with a file in the way.
    fn run_all(&mut self) -> Vec<(usize, Blocked)> {
        let mut order: Vec<usize> = (0..self.units.len()).collect();
        loop {
            let mut has_progress = false;
            let mut blocked = Vec::new();
            for &index in &order {
                let is_ready = self.units[index].parent.is_none_or(|parent| self.states[parent] == State::Done);
                if self.states[index] != State::Pending || !is_ready {
                    continue;
                }
                match self.run(&[index]) {
                    Ok(()) => has_progress = true,
                    Err(obstacle) => blocked.push((index, obstacle)),
                }
            }
            if !has_progress || blocked.is_empty() {
                return blocked;
            }
            // Numbers that all move up by one are done in one pass from the end.
            order.reverse();
        }
    }

    /// Every given unit waits for a file. A file that stays makes a conflict, also for those who wait for that unit.
    /// The others wait for each other in a circle.
    fn settle(&mut self, blocked: Vec<(usize, Blocked)>) {
        let owners = self.owners(&blocked);
        let mut waits_for: HashMap<usize, usize> = HashMap::new();
        let mut failed = Vec::new();
        for (index, obstacle) in &blocked {
            match owner_of(&owners, self.units[*index].root, &obstacle.by) {
                Some(owner) => {
                    waits_for.insert(*index, owner);
                }
                None => failed.push(*index),
            }
        }
        if failed.is_empty() {
            self.run_circle(&waits_for, &blocked);
            return;
        }
        let mut waiting: HashMap<usize, Vec<usize>> = HashMap::new();
        for (index, owner) in &waits_for {
            waiting.entry(*owner).or_default().push(*index);
        }
        let mut queue = failed;
        let mut has_failed: HashSet<usize> = HashSet::new();
        while let Some(index) = queue.pop() {
            if has_failed.insert(index) {
                queue.extend(waiting.remove(&index).unwrap_or_default());
            }
        }
        for (index, obstacle) in blocked {
            if has_failed.contains(&index) {
                self.fail_blocked(index, &obstacle);
            }
        }
    }

    fn run_circle(&mut self, waits_for: &HashMap<usize, usize>, blocked: &[(usize, Blocked)]) {
        let mut path = vec![blocked[0].0];
        let start = loop {
            let next = waits_for[&path[path.len() - 1]];
            if let Some(start) = path.iter().position(|index| *index == next) {
                break start;
            }
            path.push(next);
        };
        let mut circle = path.split_off(start);
        while let Err(obstacle) = self.run(&circle) {
            // A second file of the circle can be in the way of one more unit.
            let owners = self.owners(blocked);
            match owner_of(&owners, self.units[circle[0]].root, &obstacle.by) {
                Some(owner) if !circle.contains(&owner) => circle.push(owner),
                _ => {
                    for index in circle {
                        self.fail_blocked(index, &obstacle);
                    }
                    return;
                }
            }
        }
    }

    /// The unit that will move each path.
    fn owners(&self, units: &[(usize, Blocked)]) -> HashMap<(RootId, String), usize> {
        let mut owners = HashMap::new();
        for (index, _) in units {
            let unit = &self.units[*index];
            for step in unit.steps() {
                owners.insert((unit.root, path_key(&step.from)), *index);
            }
        }
        owners
    }

    fn fail(&mut self, index: usize) {
        self.states[index] = State::Failed;
        let unit = &self.units[index];
        let moves = unit.steps().map(|step| RenameOperation::Move { from: step.from.clone(), to: step.to.clone() });
        let operations = moves.collect();
        let conflicts = unit.conflicts.clone();
        self.push(&[index], operations, conflicts);
    }

    fn fail_blocked(&mut self, index: usize, obstacle: &Blocked) {
        self.units[index].conflict(&obstacle.target, ConflictReason::TargetExists);
        self.fail(index);
    }

    fn push(&mut self, indices: &[usize], operations: Vec<RenameOperation>, conflicts: Vec<RenameConflict>) {
        let items: Vec<_> = indices.iter().flat_map(|index| self.units[*index].items.iter().copied()).collect();
        let stays = indices.iter().flat_map(|index| self.units[*index].stays.iter().cloned()).collect();
        self.plan.items.push(ItemRename {
            item: items[0],
            also: items[1..].to_vec(),
            root_id: self.units[indices[0]].root,
            operations,
            conflicts,
            stays,
            stamp: 0,
        });
    }

    /// Gives folders the wanted case. This comes after all moves in and out of a folder, so that no other item counts on
    /// it: the user can take each item out of the plan, and each can fail.
    fn recase(&mut self) {
        // What is inside of a folder comes first.
        while let Some(((root, key), (wanted, unit))) = self.recased.pop_last() {
            let from = self.tree.spelled(root, &wanted);
            if !self.tree.exists(root, &key) || is_same_spelling(&from, &wanted) {
                continue;
            }
            let to = from.with_file_name(wanted.file_name().unwrap_or_default());
            if is_same_spelling(&from, &to) {
                continue;
            }
            self.tree.rename(root, &from, &to);
            let is_inside = |operation: &RenameOperation| match operation {
                RenameOperation::Move { from, to } => {
                    [from, to].iter().any(|path| is_at_or_below(&path_key(path), &key))
                }
                RenameOperation::CreateFolder { path }
                | RenameOperation::RemoveEmptyFolder { path }
                | RenameOperation::Trash { path, .. } => is_at_or_below(&path_key(path), &key),
            };
            let runs = |item: &&mut ItemRename| item.root_id == root && item.conflicts.is_empty();
            let mut items = self.plan.items.iter_mut().filter(runs).rev();
            let step = RenameOperation::Move { from, to };
            match items.find(|item| item.operations.iter().any(is_inside)) {
                Some(last) => last.operations.push(step),
                None => self.push(&[unit], vec![step], Vec::new()),
            }
        }
    }

    /// Does all moves of the units together, or none.
    fn run(&mut self, indices: &[usize]) -> Result<(), Blocked> {
        let root = self.units[indices[0]].root;
        let units: Vec<&Unit> = indices.iter().map(|index| &self.units[*index]).collect();
        let mut run = Run {
            tree: &mut self.tree,
            root,
            detours: self.detours,
            done: Vec::new(),
            recased: Vec::new(),
            operations: Vec::new(),
        };
        let result = units.iter().try_for_each(|unit| run.check_claim(unit, &units)).and_then(|()| {
            (0..3).try_for_each(|phase| run.phase(units.iter().flat_map(|unit| &unit.phases[phase]).cloned().collect()))
        });
        if let Err(blocked) = result {
            run.revert();
            return Err(blocked);
        }
        let sources = run.sources();
        run.remove_empty(sources.iter().filter_map(|from| from.parent()));
        self.detours = run.detours;
        let (operations, recased) = (run.operations, run.recased);
        for index in indices {
            self.states[*index] = State::Done;
        }
        for folder in recased {
            self.recased.entry((root, path_key(&folder))).or_insert((folder, indices[0]));
        }
        if !operations.is_empty() {
            self.push(indices, operations, Vec::new());
        }
        Ok(())
    }
}

fn owner_of(owners: &HashMap<(RootId, String), usize>, root: RootId, file: &str) -> Option<usize> {
    let folders = file.match_indices('/').map(|(end, _)| &file[..end]);
    folders.chain([file]).find_map(|path| owners.get(&(root, path.to_owned())).copied())
}

struct Run<'a> {
    tree: &'a mut Tree,
    root: RootId,
    detours: u32,
    /// New paths with the files as they were.
    done: Vec<(PathBuf, Vec<(String, PathBuf)>)>,
    /// Wanted folders that are there in another case.
    recased: Vec<PathBuf>,
    operations: Vec<RenameOperation>,
}

impl Run<'_> {
    /// The claimed folder may only hold files that will leave it.
    fn check_claim(&self, unit: &Unit, all: &[&Unit]) -> Result<(), Blocked> {
        let Some(claim) = &unit.claim else {
            return Ok(());
        };
        let sources: Vec<String> = all.iter().flat_map(|unit| unit.steps()).map(|step| path_key(&step.from)).collect();
        let key = path_key(claim);
        let mut files = self.tree.files_at(self.root, &key);
        match files.find(|file| !sources.iter().any(|source| is_at_or_below(file, source))) {
            Some(file) => Err(Blocked { target: claim.clone(), by: file.to_owned() }),
            None => Ok(()),
        }
    }

    fn phase(&mut self, steps: VecDeque<Step>) -> Result<(), Blocked> {
        let mut waiting = steps;
        while !waiting.is_empty() {
            let mut obstacles = Vec::new();
            let mut next = VecDeque::new();
            for step in waiting {
                match self.tree.obstacle(self.root, &path_key(&step.from), &path_key(&step.to)) {
                    None => self.apply(&step.from, &step.to),
                    Some(by) => {
                        obstacles.push(Blocked { target: step.to.clone(), by });
                        next.push_back(step);
                    }
                }
            }
            if obstacles.is_empty() {
                return Ok(());
            }
            let sources: Vec<String> = next.iter().map(|step| path_key(&step.from)).collect();
            let is_leaving = |file: &str| sources.iter().any(|source| is_at_or_below(file, source));
            let is_known = |file: &str| is_leaving(file) || !self.tree.exists(self.root, file);
            if let Some(index) = obstacles.iter().position(|obstacle| !is_known(&obstacle.by)) {
                return Err(obstacles.swap_remove(index));
            }
            // All wait for each other: one steps aside.
            if obstacles.iter().all(|obstacle| self.tree.exists(self.root, &obstacle.by))
                && let Some(step) = next.pop_front()
            {
                // Out of any folder whose name is wanted, or it would still be in the way there.
                let from = path_key(&step.from);
                let wanted = next.iter().chain([&step]).map(|step| &step.to);
                let wanted =
                    wanted.filter(|to| is_at_or_below(&from, &path_key(to))).min_by_key(|to| to.iter().count());
                let aside = self.free_name(wanted.unwrap_or(&step.from));
                let is_inside = wanted.is_some();
                self.apply(&step.from, &aside);
                if is_inside {
                    let from = self.sources().pop();
                    self.remove_empty(from.as_deref().and_then(Path::parent));
                }
                next.push_back(Step { from: aside, to: step.to });
            }
            waiting = next;
        }
        Ok(())
    }

    fn free_name(&mut self, path: &Path) -> PathBuf {
        loop {
            self.detours += 1;
            let name = path.with_file_name(format!("{DETOUR_PREFIX}{}", self.detours));
            if !self.tree.exists(self.root, &path_key(&name)) {
                return name;
            }
        }
    }

    /// The folder of the target keeps its case for now.
    fn apply(&mut self, from: &Path, to: &Path) {
        let from = &self.tree.spelled(self.root, from);
        let (folder, name) = (to.parent().unwrap_or(Path::new("")), to.file_name().unwrap_or_default());
        let spelled = self.tree.spelled(self.root, folder);
        for (wanted, now) in folder.ancestors().zip(spelled.ancestors()) {
            if wanted.file_name() != now.file_name() {
                self.recased.push(wanted.to_owned());
            }
        }
        let to = &spelled.join(name);
        if is_same_spelling(from, to) {
            return;
        }
        self.clear(to);
        let mut missing: Vec<&Path> = to.ancestors().skip(1).filter(|folder| !self.has_files(folder)).collect();
        missing.reverse();
        self.operations.extend(missing.into_iter().map(|path| RenameOperation::CreateFolder { path: path.to_owned() }));
        let files = self.tree.rename(self.root, from, to);
        self.done.push((to.clone(), files));
        self.operations.push(RenameOperation::Move { from: from.to_owned(), to: to.to_owned() });
    }

    /// Removes what is left of a folder with the wanted name, once this run has moved its files away.
    fn clear(&mut self, to: &Path) {
        let key = path_key(to);
        let sources = self.sources();
        let folders = sources.iter().flat_map(|from| from.ancestors().skip(1));
        self.remove_if_empty(folders.filter(|folder| is_at_or_below(&path_key(folder), &key)).collect());
    }

    /// Where the files that moved so far were.
    fn sources(&self) -> Vec<PathBuf> {
        let source = |done: &RenameOperation| match done {
            RenameOperation::Move { from, .. } => Some(from.clone()),
            _ => None,
        };
        self.operations.iter().filter_map(source).collect()
    }

    fn revert(&mut self) {
        while let Some((to, files)) = self.done.pop() {
            self.tree.restore(self.root, &to, files);
        }
    }

    /// Removes the folders, and those above them, that have no files any more.
    fn remove_empty<'a>(&mut self, folders: impl IntoIterator<Item = &'a Path>) {
        self.remove_if_empty(folders.into_iter().flat_map(Path::ancestors).collect());
    }

    fn remove_if_empty(&mut self, mut empty: Vec<&Path>) {
        empty.retain(|folder| !self.has_files(folder));
        empty.sort_by_key(|folder| std::cmp::Reverse(folder.iter().count()));
        let mut known = HashSet::new();
        empty.retain(|folder| known.insert(*folder));
        // A detour may have removed some already.
        let removed = |path: &Path| {
            self.operations
                .iter()
                .any(|done| matches!(done, RenameOperation::RemoveEmptyFolder { path: known } if known == path))
        };
        empty.retain(|folder| !removed(folder));
        self.operations
            .extend(empty.into_iter().map(|path| RenameOperation::RemoveEmptyFolder { path: path.to_owned() }));
    }

    /// The root itself always counts as filled.
    fn has_files(&self, folder: &Path) -> bool {
        folder.as_os_str().is_empty() || self.tree.exists(self.root, &path_key(folder))
    }
}
