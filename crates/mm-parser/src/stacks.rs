//! Videos that are split into several files: `Movie CD1.avi`, `Movie CD2.avi`.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::{Captures, Regex};

use crate::extensions;
use crate::text::pattern;

/// `Part 1 of 2`, `1of2`
static COUNTED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(
        r"(?i)^(.*?)[ _.\-(]+(?:(?:cd|dvd|part|pt|dis[ck])[ _.-]?)?([1-9][0-9]?) ?of ?[1-9][0-9]?[ )]?((?:[ _.-].*)?)$",
    )
});
/// `CD1`, `part b`. The last marker counts: "Harry Potter 7 - Part 2 CD1" is a part of "Part 2".
static NAMED: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?i)^(.*)[ _.\-(]+(?:cd|dvd|part|pt|dis[ck])[ _.-]?([1-9][0-9]?|[a-d])[ )]?((?:[ _.-].*)?)$")
});
/// `Movie-a`
static LETTER: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)^(.+)-([a-d])()$"));
/// Markers that are clear without a sibling. DVD5 and DVD9 are disc sizes; `DVD.5.1` is a sound format.
static DISC: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"(?i)^(.+?)[ _.\-(]+(?:(?:cd|dis[ck])[ _-]?([1-9][0-9]?)|dvd[ _-]?([1-4]))[ )]?((?:[ _.-].*)?)$")
});

/// Parts of one movie or episode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stack {
    /// The common name without the marker, for [`crate::parse_movie`].
    pub name: String,
    /// Index in the given list and number of the part, in the order of the parts.
    pub members: Vec<(usize, u8)>,
}

/// Finds the stacks among the videos (or folders) of one folder. Names without a sibling are not part of a stack.
#[must_use]
pub fn find_stacks(names: &[&str]) -> Vec<Stack> {
    let mut stacks: Vec<Stack> = Vec::new();
    let mut known = HashMap::new();
    for (index, name) in names.iter().enumerate() {
        let Some((pattern_index, base, part)) = split_marker(extensions::split(name).0) else {
            continue;
        };
        let stack = *known.entry((pattern_index, base.to_lowercase())).or_insert_with(|| {
            stacks.push(Stack { name: base, members: Vec::new() });
            stacks.len() - 1
        });
        stacks[stack].members.push((index, part));
    }
    for stack in &mut stacks {
        stack.members.sort_by_key(|(_, part)| *part);
    }
    // Two files with the same number are copies, not parts.
    stacks.retain(|stack| stack.members.len() > 1 && stack.members.windows(2).all(|pair| pair[0].1 != pair[1].1));
    stacks
}

fn split_marker(name: &str) -> Option<(usize, String, u8)> {
    [&COUNTED, &NAMED, &LETTER].iter().enumerate().find_map(|(index, regex)| {
        let captures = regex.captures(name)?;
        Some((index, base_of(&captures, 3), part_number(&captures[2])?))
    })
}

/// Name without marker and number of the part, for markers that need no sibling (`CD1`, `Disc 2`).
pub fn disc_marker(name: &str) -> Option<(String, u8)> {
    let captures = DISC.captures(name)?;
    let part = captures.get(2).or(captures.get(3))?;
    Some((base_of(&captures, 4), part_number(part.as_str())?))
}

fn base_of(captures: &Captures, rest: usize) -> String {
    let base = captures[1].trim_end_matches([' ', '_', '.', '-', '(']);
    format!("{base}{}", &captures[rest])
}

fn part_number(text: &str) -> Option<u8> {
    match text.as_bytes() {
        [letter] if letter.is_ascii_alphabetic() => Some(letter.to_ascii_lowercase() - b'a' + 1),
        _ => text.parse().ok(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stacks(names: &[&str]) -> Vec<(String, Vec<(usize, u8)>)> {
        find_stacks(names).into_iter().map(|stack| (stack.name, stack.members)).collect()
    }

    #[test]
    fn parts_with_the_same_rest_are_one_stack() {
        let cases: [(&[&str], &str); 6] = [
            (&["Braveheart DVD1", "Braveheart DVD2"], "Braveheart"),
            (&["Amelie-a.avi", "Amelie-b.avi"], "Amelie"),
            (&["Harry Potter 7 - Part 2 CD1.mkv", "Harry Potter 7 - Part 2 CD2.mkv"], "Harry Potter 7 - Part 2"),
            (&["Film Part 1 of 2.avi", "Film Part 2 of 2.avi"], "Film"),
            (&["Film 1of2.avi", "Film 2of2.avi"], "Film"),
            (&["Film.2001.cd1.German.avi", "film.2001.CD2.german.avi"], "Film.2001.German"),
        ];
        for (names, expected) in cases {
            assert_eq!(stacks(names), [(expected.to_owned(), vec![(0, 1), (1, 2)])], "{names:?}");
        }
    }

    #[test]
    fn members_are_sorted_by_part_and_keep_their_index() {
        assert_eq!(stacks(&["x cd10.avi", "other.avi", "x cd2.avi"]), [("x".to_owned(), vec![(2, 2), (0, 10)])]);
    }

    #[test]
    fn unrelated_files_are_not_stacked() {
        assert_eq!(stacks(&["Harry Potter 7 - Part 1.mkv", "Heat.mkv"]).len(), 0);
        assert_eq!(stacks(&["Film A CD1.avi", "Film B CD2.avi"]).len(), 0);
        assert_eq!(stacks(&["Film CD1.avi", "Film CD1.mkv"]).len(), 0);
    }
}
