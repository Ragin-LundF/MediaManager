//! One change on one item, without files.

use mm_domain::ids::Timestamp;
use mm_domain::locks::{LockableField, LockedFields};
use mm_domain::metadata::{Certification, UserState};
use mm_domain::movies::{Movie, SetReference};

use super::{BulkChange, WordList};
use crate::items::Picked;
use crate::series::Series;

pub(super) fn change_movie(
    movie: &mut Movie,
    change: &BulkChange,
    set: Option<&SetReference>,
    locks_edits: bool,
    at: Timestamp,
) {
    let data = &mut movie.metadata;
    match change {
        BulkChange::Watched(watched) => set_watched(&mut movie.user, *watched, at),
        BulkChange::Rating(rating) => movie.user.rating = *rating,
        BulkChange::Lock(all) => movie.locked.all = *all,
        BulkChange::MovieSet(id) => {
            data.set = set.cloned();
            movie.set_id = *id;
            if locks_edits {
                movie.locked.fields.insert(LockableField::MovieSet);
            }
        }
        _ => {
            let lists = Lists {
                genres: Some(&mut data.genres),
                tags: &mut data.tags,
                studios: Some(&mut data.studios),
                certification: Some(&mut data.certification),
            };
            lists.change(change, locks_edits.then_some(&mut movie.locked));
        }
    }
}

pub(super) fn change_series(
    series: &mut Series,
    picked: &Picked,
    change: &BulkChange,
    locks_edits: bool,
    at: Timestamp,
) {
    let with_episodes = series.resolve(picked);
    if picked.show {
        let show = &mut series.show;
        match change {
            BulkChange::Rating(rating) => show.user_rating = *rating,
            BulkChange::Lock(all) => show.locked.all = *all,
            _ => {
                let data = &mut show.metadata;
                let lists = Lists {
                    genres: Some(&mut data.genres),
                    tags: &mut data.tags,
                    studios: Some(&mut data.studios),
                    certification: Some(&mut data.certification),
                };
                lists.change(change, locks_edits.then_some(&mut show.locked));
            }
        }
    }
    if let BulkChange::Lock(all) = change {
        let seasons = series.seasons.iter_mut().filter(|season| picked.seasons.contains(&season.id));
        seasons.for_each(|season| season.locked.all = *all);
    }
    for episode in &mut series.episodes {
        if let BulkChange::Watched(watched) = change {
            if with_episodes.episodes.contains(&episode.id) && !episode.files.is_empty() {
                set_watched(&mut episode.user, *watched, at);
            }
        } else if picked.episodes.contains(&episode.id) {
            match change {
                BulkChange::Rating(rating) => episode.user.rating = *rating,
                BulkChange::Lock(all) => episode.locked.all = *all,
                _ => {
                    let lists =
                        Lists { genres: None, tags: &mut episode.metadata.tags, studios: None, certification: None };
                    lists.change(change, locks_edits.then_some(&mut episode.locked));
                }
            }
        }
    }
}

fn set_watched(user: &mut UserState, watched: bool, at: Timestamp) {
    if user.watched == watched {
        return;
    }
    user.watched = watched;
    if watched {
        user.play_count = user.play_count.max(1);
        user.last_played = Some(at);
    } else {
        (user.play_count, user.last_played) = (0, None);
    }
}

/// What movies, shows and episodes have in common here.
struct Lists<'a> {
    genres: Option<&'a mut Vec<String>>,
    tags: &'a mut Vec<String>,
    studios: Option<&'a mut Vec<String>>,
    certification: Option<&'a mut Option<Certification>>,
}

impl Lists<'_> {
    /// Locks what is different then. `locked` is `None` if edits lock nothing.
    fn change(self, change: &BulkChange, locked: Option<&mut LockedFields>) {
        let changed = match change {
            BulkChange::Add(list, words) => self.edit(*list, |old| add(old, words)),
            BulkChange::Remove(list, words) => {
                self.edit(*list, |old| old.retain(|word| !words.iter().any(|gone| is_same(gone, word))))
            }
            BulkChange::Replace(list, words) => self.edit(*list, |old| {
                old.clear();
                add(old, words);
            }),
            BulkChange::Certification(value) => self.certification.and_then(|old| {
                let country = old.as_ref().and_then(|old| old.country.clone());
                let new = value.clone().map(|value| Certification { country, value });
                let is_changed = *old != new;
                *old = new;
                is_changed.then_some(LockableField::Certification)
            }),
            _ => None,
        };
        if let Some((field, locked)) = changed.zip(locked) {
            locked.fields.insert(field);
        }
    }

    /// The lock of the list if it is different after `edit`.
    fn edit(self, list: WordList, edit: impl FnOnce(&mut Vec<String>)) -> Option<LockableField> {
        let (words, field) = match list {
            WordList::Genres => (self.genres?, LockableField::Genres),
            WordList::Tags => (self.tags, LockableField::Tags),
            WordList::Studios => (self.studios?, LockableField::Studios),
        };
        let old = words.clone();
        edit(words);
        (*words != old).then_some(field)
    }
}

/// A word that is there in another spelling gets the new one and keeps its place.
fn add(words: &mut Vec<String>, new: &[String]) {
    for word in new.iter().map(|word| word.trim()).filter(|word| !word.is_empty()) {
        let place = words.iter().position(|known| is_same(known, word)).unwrap_or(words.len());
        words.retain(|known| !is_same(known, word));
        words.insert(place, word.to_owned());
    }
}

/// A word that is also added is never removed, whatever the order.
pub(super) fn keep_added(changes: &mut [BulkChange]) {
    let added: Vec<_> = changes
        .iter()
        .filter_map(|change| match change {
            BulkChange::Add(list, words) | BulkChange::Replace(list, words) => Some((*list, words.clone())),
            _ => None,
        })
        .collect();
    for change in changes {
        if let BulkChange::Remove(list, gone) = change {
            let stays = |word: &str| {
                added.iter().any(|(to, words)| to == list && words.iter().any(|added| is_same(added, word)))
            };
            gone.retain(|word| !stays(word));
        }
    }
}

fn is_same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}
