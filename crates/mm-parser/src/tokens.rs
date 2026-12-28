//! Splits names into words.

/// A word of a name with its position in it.
#[derive(Debug, Clone)]
pub struct Token<'a> {
    pub text: &'a str,
    pub lower: String,
    pub start: usize,
    pub end: usize,
    /// Inside `[...]` or `{...}`, where release groups put their tags.
    pub is_tag: bool,
}

fn is_delimiter(character: char) -> bool {
    character.is_whitespace() || matches!(character, '[' | ']' | '(' | ')' | '{' | '}' | '_' | '.' | ',' | '-')
}

/// Words without any letter or digit are left out, except `&` and `+`.
pub fn tokenize(name: &str) -> Vec<Token<'_>> {
    let mut tokens = Vec::new();
    let mut word_start = None;
    // Position of the bracket that closes the current tag.
    let mut tag_end = 0;
    for (position, character) in name.char_indices() {
        if !is_delimiter(character) {
            word_start.get_or_insert(position);
            continue;
        }
        if let Some(start) = word_start.take() {
            push_word(&mut tokens, name, start, position, tag_end);
        }
        let closing = match character {
            '[' => ']',
            '{' => '}',
            _ => continue,
        };
        if position >= tag_end
            && let Some(length) = name[position..].find(closing)
        {
            tag_end = position + length;
        }
    }
    if let Some(start) = word_start {
        push_word(&mut tokens, name, start, name.len(), tag_end);
    }
    tokens
}

fn push_word<'a>(tokens: &mut Vec<Token<'a>>, name: &'a str, start: usize, end: usize, tag_end: usize) {
    let text = &name[start..end];
    if text.chars().any(char::is_alphanumeric) || matches!(text, "&" | "+") {
        tokens.push(Token { text, lower: text.to_lowercase(), start, end, is_tag: start < tag_end });
    }
}

/// Removes the user's bad words. A bad word may consist of several words (`www.site.org`). Keeps everything when
/// nothing would be left.
pub fn remove_bad_words<'a>(tokens: Vec<Token<'a>>, bad_words: &[String]) -> Vec<Token<'a>> {
    let mut is_bad = vec![false; tokens.len()];
    for bad_word in bad_words {
        let words = tokenize(bad_word);
        if words.is_empty() {
            continue;
        }
        for (position, window) in tokens.windows(words.len()).enumerate() {
            if window.iter().zip(&words).all(|(token, word)| token.lower == word.lower) {
                is_bad[position..position + words.len()].fill(true);
            }
        }
    }
    if is_bad.iter().all(|bad| *bad) {
        return tokens;
    }
    tokens.into_iter().zip(is_bad).filter_map(|(token, bad)| (!bad).then_some(token)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unclosed_brackets_do_not_hide_the_rest() {
        let tokens = tokenize("[Group] Some [Name");
        let tags: Vec<_> = tokens.iter().map(|token| (token.text, token.is_tag)).collect();
        assert_eq!(tags, [("Group", true), ("Some", false), ("Name", false)]);
    }
}
