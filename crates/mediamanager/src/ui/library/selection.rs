//! Which titles are chosen for a common action.

use std::collections::HashSet;

use mm_domain::ids::ItemRef;

/// `position` always counts in the list of shown titles, which `item_at` reads.
#[derive(Debug, Default)]
pub struct Selection {
    items: HashSet<ItemRef>,
    /// Where a range with Shift started; `None` after a plain move.
    anchor: Option<usize>,
}

impl Selection {
    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn contains(&self, item: ItemRef) -> bool {
        self.items.contains(&item)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn set(&mut self, items: impl IntoIterator<Item = ItemRef>) {
        self.items = items.into_iter().collect();
        self.anchor = None;
    }

    pub fn toggle(&mut self, item: ItemRef) {
        if !self.items.remove(&item) {
            self.items.insert(item);
        }
        self.anchor = None;
    }

    /// Takes `items` out when all of them are selected, else adds the missing ones.
    pub fn toggle_all(&mut self, items: &[ItemRef]) {
        if items.iter().all(|item| self.items.contains(item)) {
            for item in items {
                self.items.remove(item);
            }
        } else {
            self.items.extend(items);
        }
        self.anchor = None;
    }

    /// The next range starts at the cursor again.
    pub fn forget_anchor(&mut self) {
        self.anchor = None;
    }

    /// Moves the end of the range from `from` to `to`; what an earlier step took too much is released.
    pub fn extend(&mut self, from: usize, to: usize, item_at: impl Fn(usize) -> Option<ItemRef>) {
        let anchor = *self.anchor.get_or_insert(from);
        for position in between(anchor, from) {
            if let Some(item) = item_at(position) {
                self.items.remove(&item);
            }
        }
        self.items.extend(between(anchor, to).filter_map(item_at));
    }

    /// Drops what is not shown any more, so that no action hits a title nobody sees.
    pub fn keep(&mut self, shown: impl IntoIterator<Item = ItemRef>) {
        self.anchor = None;
        if !self.items.is_empty() {
            let shown: HashSet<ItemRef> = shown.into_iter().collect();
            self.items.retain(|item| shown.contains(item));
        }
    }
}

fn between(a: usize, b: usize) -> std::ops::RangeInclusive<usize> {
    a.min(b)..=a.max(b)
}

#[cfg(test)]
mod tests {
    use mm_domain::ids::MovieId;

    use super::*;

    #[expect(clippy::unnecessary_wraps, clippy::cast_possible_wrap, reason = "stands in for a list")]
    fn item(position: usize) -> Option<ItemRef> {
        Some(ItemRef::Movie(MovieId(position as i64)))
    }

    #[test]
    fn a_range_grows_shrinks_and_turns_around_its_start() {
        let mut selection = Selection::default();
        selection.toggle(item(20).unwrap());
        selection.extend(5, 8, item);
        assert_eq!(selection.len(), 5);
        selection.extend(8, 6, item);
        assert_eq!(selection.len(), 3);
        selection.extend(6, 3, item);
        assert!(selection.contains(item(3).unwrap()) && !selection.contains(item(6).unwrap()));
        assert_eq!(selection.len(), 4, "3 to 5, and 20 from before");
        selection.keep([item(4).unwrap(), item(9).unwrap()]);
        assert_eq!(selection.len(), 1);
    }
}
