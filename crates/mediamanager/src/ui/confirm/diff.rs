//! The changes in a text, line by line.

use std::time::Duration;

use gpui_kit::SharedString;
use similar::{ChangeTag, DiffOp, TextDiff};

/// Unchanged lines around a change.
const CONTEXT: usize = 3;
/// After that the rest of a very long text is shown as replaced.
const PATIENCE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq)]
pub enum Line {
    Same(SharedString),
    Added(SharedString),
    Removed(SharedString),
    /// So many unchanged lines are left out here.
    Hidden(usize),
}

/// Without an old text every line is new.
pub fn lines(old: Option<&str>, new: &str) -> Vec<Line> {
    let old = old.unwrap_or_default();
    let diff = TextDiff::configure().timeout(PATIENCE).diff_lines(old, new);
    let mut lines = Vec::new();
    let mut shown = 0;
    for group in diff.grouped_ops(CONTEXT) {
        let start = group.first().map_or(shown, |op| op.old_range().start);
        hide(start - shown, &mut lines);
        shown = group.last().map_or(shown, |op: &DiffOp| op.old_range().end);
        lines.extend(group.iter().flat_map(|op| diff.iter_changes(op)).map(|change| {
            let text = SharedString::from(change.value().trim_end_matches(['\r', '\n']).to_owned());
            match change.tag() {
                ChangeTag::Equal => Line::Same(text),
                ChangeTag::Insert => Line::Added(text),
                ChangeTag::Delete => Line::Removed(text),
            }
        }));
    }
    hide(diff.old_slices().len() - shown, &mut lines);
    lines
}

fn hide(count: usize, lines: &mut Vec<Line>) {
    if count > 0 {
        lines.push(Line::Hidden(count));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unchanged_lines_are_folded_except_three_around_a_change() {
        let old: Vec<String> = (1..=20).map(|line| format!("line {line}")).collect();
        let old = old.join("\n");
        let new = old.replace("line 10\n", "line ten\n");
        let same = |line: i32| Line::Same(format!("line {line}").into());
        let expected = [
            Line::Hidden(6),
            same(7),
            same(8),
            same(9),
            Line::Removed("line 10".into()),
            Line::Added("line ten".into()),
            same(11),
            same(12),
            same(13),
            Line::Hidden(7),
        ];
        assert_eq!(lines(Some(&old), &new), expected);
    }

    #[test]
    fn a_new_file_has_only_new_lines_and_the_same_text_none() {
        assert_eq!(lines(None, "<movie>\r\n</movie>"), [Line::Added("<movie>".into()), Line::Added("</movie>".into())]);
        assert_eq!(lines(Some("a\nb"), "a\nb"), [Line::Hidden(2)]);
    }
}
