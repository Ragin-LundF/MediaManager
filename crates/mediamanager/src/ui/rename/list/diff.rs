//! The parts of an old and a new name that differ, by words and the marks between them.

use std::ops::Range;

/// Byte ranges of `old` that go away, and of `new` that are added.
pub fn changed(old: &str, new: &str) -> (Vec<Range<usize>>, Vec<Range<usize>>) {
    let (before, after) = (words(old), words(new));
    // Longest common run of words from each pair of positions to the ends.
    let width = after.len() + 1;
    let mut common = vec![0_u16; (before.len() + 1) * width];
    for a in (0..before.len()).rev() {
        for b in (0..after.len()).rev() {
            common[a * width + b] = if before[a].1 == after[b].1 {
                common[(a + 1) * width + b + 1] + 1
            } else {
                common[(a + 1) * width + b].max(common[a * width + b + 1])
            };
        }
    }
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let (mut a, mut b) = (0, 0);
    while a < before.len() || b < after.len() {
        if a < before.len() && b < after.len() && before[a].1 == after[b].1 {
            (a, b) = (a + 1, b + 1);
        } else if b == after.len() || (a < before.len() && common[(a + 1) * width + b] >= common[a * width + b + 1]) {
            mark(&mut removed, before[a]);
            a += 1;
        } else {
            mark(&mut added, after[b]);
            b += 1;
        }
    }
    // Dots that became spaces would litter the row with slivers of colour beside the words that count.
    let is_word = |text: &str| !text.chars().all(|character| matches!(character, '.' | '_' | ' '));
    if removed.iter().any(|range| is_word(&old[range.clone()]))
        || added.iter().any(|range| is_word(&new[range.clone()]))
    {
        removed.retain(|range| is_word(&old[range.clone()]));
        added.retain(|range| is_word(&new[range.clone()]));
    }
    (removed, added)
}

fn mark(ranges: &mut Vec<Range<usize>>, (start, word): (usize, &str)) {
    match ranges.last_mut() {
        Some(last) if last.end == start => last.end += word.len(),
        _ => ranges.push(start..start + word.len()),
    }
}

/// Words and, one by one, the characters between them, with their places.
fn words(text: &str) -> Vec<(usize, &str)> {
    let mut words = Vec::new();
    let mut start = None;
    for (index, character) in text.char_indices() {
        if character.is_alphanumeric() {
            start.get_or_insert(index);
            continue;
        }
        if let Some(start) = start.take() {
            words.push((start, &text[start..index]));
        }
        words.push((index, &text[index..index + character.len_utf8()]));
    }
    if let Some(start) = start {
        words.push((start, &text[start..]));
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_whole_words_and_keeps_what_stays() {
        let parts = |old: &'static str, new: &'static str| {
            let (removed, added) = changed(old, new);
            let cut: Vec<_> = removed.into_iter().map(|range| &old[range]).collect();
            let fresh: Vec<_> = added.into_iter().map(|range| &new[range]).collect();
            (cut, fresh)
        };
        assert_eq!(parts("heat.1995.GRP.mkv", "Heat (1995).mkv"), (vec!["heat.", ".GRP"], vec!["Heat (", ")"]));
        assert_eq!(parts("a.man.of.mkv", "A man of.mkv"), (vec!["a."], vec!["A "]), "no slivers");
        assert_eq!(parts("the.man", "the man"), (vec!["."], vec![" "]), "nothing else differs");
        assert_eq!(changed("Über.mkv", "Über.mkv"), (Vec::new(), Vec::new()));
    }
}
