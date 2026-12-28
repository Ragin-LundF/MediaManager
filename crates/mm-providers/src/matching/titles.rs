//! Compares titles without regard to spelling variants.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

const ARTICLES: [&str; 16] =
    ["the", "a", "an", "der", "die", "das", "ein", "eine", "le", "la", "les", "un", "une", "el", "los", "il"];

/// The same title up to a leading article: "Matrix" and "The Matrix".
const SAME_WITHOUT_ARTICLE: f32 = 0.97;
/// "Toy Story 2" is close to "Toy Story 3" in letters only.
const OTHER_NUMBER: f32 = 0.6;

/// From this similarity on two titles count as the same.
pub const SAME: f32 = SAME_WITHOUT_ARTICLE;

/// 0 for nothing in common, 1 for the same title. Case, punctuation, accents and Roman numerals make no
/// difference, and "ü" equals both "ue" and "u".
pub fn similarity(left: &str, right: &str) -> f32 {
    // Titles without a word to compare, such as "!!!" or "Und".
    if !left.trim().is_empty() && left.trim() == right.trim() {
        return 1.0;
    }
    let compare = |spell_umlauts| words_similarity(&words(left, spell_umlauts), &words(right, spell_umlauts));
    f32::max(compare(true), compare(false))
}

fn words_similarity(left: &[String], right: &[String]) -> f32 {
    if left.is_empty() || right.is_empty() {
        return 0.0;
    }
    if left.concat() == right.concat() {
        return 1.0;
    }
    if without_article(left).concat() == without_article(right).concat() {
        return SAME_WITHOUT_ARTICLE;
    }
    // Below "same" whatever the letters say, e.g. for swapped words.
    let similarity = dice(&left.join(" "), &right.join(" ")).min(SAME_WITHOUT_ARTICLE - 0.01);
    if numbers(left).eq(numbers(right)) { similarity } else { similarity.min(OTHER_NUMBER) }
}

fn words(title: &str, spell_umlauts: bool) -> Vec<String> {
    let mut text = String::with_capacity(title.len());
    for letter in title.nfc().flat_map(char::to_lowercase) {
        match letter {
            'ä' if spell_umlauts => text.push_str("ae"),
            'ö' if spell_umlauts => text.push_str("oe"),
            'ü' if spell_umlauts => text.push_str("ue"),
            'ß' => text.push_str("ss"),
            'æ' => text.push_str("ae"),
            'œ' => text.push_str("oe"),
            'ø' => text.push('o'),
            'ł' => text.push('l'),
            '\'' | '’' | '`' | '´' => {}
            letter if letter.is_alphanumeric() => text.extend(letter.nfd().filter(|part| !is_combining_mark(*part))),
            _ => text.push(' '),
        }
    }
    text.split_whitespace().filter(|word| !matches!(*word, "and" | "und")).map(roman_to_arabic).collect()
}

/// Without "I", "V" and "X", which are words or names as often.
fn roman_to_arabic(word: &str) -> String {
    let arabic = match word {
        "ii" => "2",
        "iii" => "3",
        "iv" => "4",
        "vi" => "6",
        "vii" => "7",
        "viii" => "8",
        "ix" => "9",
        word => word,
    };
    arabic.to_owned()
}

/// Also finds the article in "Matrix, The".
fn without_article(words: &[String]) -> &[String] {
    let is_article = |word: &String| ARTICLES.contains(&word.as_str());
    match words {
        [first, rest @ ..] if !rest.is_empty() && is_article(first) => rest,
        [rest @ .., last] if !rest.is_empty() && is_article(last) => rest,
        words => words,
    }
}

fn numbers(words: &[String]) -> impl Iterator<Item = &String> {
    words.iter().filter(|word| word.chars().all(|letter| letter.is_ascii_digit()))
}

/// Share of common letter pairs (Sørensen-Dice).
fn dice(left: &str, right: &str) -> f32 {
    let pairs = |text: &str| text.chars().zip(text.chars().skip(1)).collect::<Vec<_>>();
    let left = pairs(left);
    let mut right = pairs(right);
    let total = left.len() + right.len();
    if total == 0 {
        return 0.0;
    }
    let mut common = 0_usize;
    for pair in left {
        if let Some(index) = right.iter().position(|other| *other == pair) {
            right.swap_remove(index);
            common += 1;
        }
    }
    #[expect(clippy::cast_precision_loss, reason = "titles are short")]
    let share = 2.0 * common as f32 / total as f32;
    share
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spelling_variants_are_the_same_title() {
        for (left, right) in [
            ("Für immer Shrek", "Fuer immer Shrek"),
            ("Für immer Shrek", "fur immer shrek"),
            ("Fu\u{308}r immer Shrek", "Für immer Shrek"),
            ("Der große Diktator", "Der grosse Diktator"),
            ("Amélie", "Amelie"),
            ("Ocean's Eleven", "Oceans Eleven"),
            ("Spider-Man", "Spider Man"),
            ("Spider-Man", "Spiderman"),
            ("Fast & Furious", "Fast and Furious"),
            ("Rocky II", "Rocky 2"),
            ("The Matrix", "Matrix"),
            ("Matrix, The", "The Matrix"),
            ("Le Fabuleux Destin", "Fabuleux Destin"),
            ("M", "m"),
            ("!!!", "!!!"),
            ("千と千尋の神隠し", "千と千尋の神隠し"),
        ] {
            assert!(similarity(left, right) >= SAME, "{left} / {right}: {}", similarity(left, right));
        }
    }

    #[test]
    fn different_titles_stay_apart() {
        for (left, right) in [
            ("Toy Story 2", "Toy Story 3"),
            ("Toy Story", "Toy Story 3"),
            ("Dark", "Dark Matter"),
            ("Alien", "Aliens"),
            ("Heat", "Hate"),
            ("The", "Die"),
            ("", ""),
            ("!!!", "???"),
        ] {
            assert!(similarity(left, right) < SAME, "{left} / {right}");
        }
        assert!(similarity("Dark", "Dark Matter") > similarity("Dark", "Light"));
    }
}
