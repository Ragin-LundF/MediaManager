//! File and folder names that work on macOS, Windows and SMB shares.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// File systems allow 255 bytes; the rest is room for endings like `-landscape.webp`.
const MAX_BYTES: usize = 240;

/// Makes one file or folder name out of any text. Empty when nothing usable is left, e.g. for `..`.
#[must_use]
pub fn sanitize(text: &str) -> String {
    let composed: String = text.nfc().collect();
    let allowed: String = composed.replace(": ", " - ").chars().filter(|character| !is_forbidden(*character)).collect();
    let mut name = allowed.split_whitespace().collect::<Vec<_>>().join(" ");
    // Removing one empty pair can empty the one around it.
    while let Some((start, length)) = empty_brackets(&name) {
        name.replace_range(start..start + length, "");
        name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    let name = escape_reserved(trim(&name));
    // Cutting can bring a space or dot to the end.
    trim(cut(&name)).to_owned()
}

fn is_forbidden(character: char) -> bool {
    matches!(character, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        || (character.is_control() && !character.is_whitespace())
        // Invisible characters and those that reverse the text, which can disguise a name.
        || matches!(character, '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}')
        || matches!(character, '\u{2060}'..='\u{2069}' | '\u{feff}')
}

fn empty_brackets(name: &str) -> Option<(usize, usize)> {
    ["()", "( )", "[]", "[ ]", "{}", "{ }"].iter().find_map(|pair| Some((name.find(pair)?, pair.len())))
}

/// Drops spaces and dots at both ends, and separators whose neighbour was empty (`Show - S01E01 - `).
fn trim(name: &str) -> &str {
    let mut name = name;
    loop {
        let trimmed = name.trim_matches([' ', '.']);
        let trimmed = trimmed.strip_suffix(" -").unwrap_or(trimmed);
        let trimmed = trimmed.strip_prefix("- ").unwrap_or(trimmed);
        let trimmed = if trimmed == "-" { "" } else { trimmed };
        if trimmed == name {
            return name;
        }
        name = trimmed;
    }
}

/// Windows keeps some names for devices, with any extension: `con.mkv` cannot be created.
fn escape_reserved(name: &str) -> String {
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let upper = stem.to_uppercase();
    let is_port = |prefix| {
        upper.strip_prefix(prefix).is_some_and(|port| {
            let mut characters = port.chars();
            matches!((characters.next(), characters.next()), (Some('1'..='9' | '¹' | '²' | '³'), None))
        })
    };
    if matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL") || is_port("COM") || is_port("LPT") {
        format!("{stem}_{}", &name[stem.len()..])
    } else {
        name.to_owned()
    }
}

fn cut(name: &str) -> &str {
    if name.len() <= MAX_BYTES {
        return name;
    }
    let mut end = name.floor_char_boundary(MAX_BYTES);
    // An accent must not lose its letter.
    while name[end..].starts_with(is_combining_mark) {
        end = name.floor_char_boundary(end - 1);
    }
    &name[..end]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_valid_on_every_system() {
        let cases = [
            ("Star Wars: Episode IV", "Star Wars - Episode IV"),
            ("Face/Off", "FaceOff"),
            ("What? <\"Now\"> | a*b\\c", "What Now abc"),
            ("  Too \t many\nspaces ", "Too many spaces"),
            ("S.W.A.T.", "S.W.A.T"),
            ("...", ""),
            ("..", ""),
            ("../../etc/passwd", "etcpasswd"),
            ("Unknown ()", "Unknown"),
            ("Unknown ([ ]) (1999)", "Unknown (1999)"),
            ("Show - S01E01 - ", "Show - S01E01"),
            ("con", "con_"),
            ("NUL.txt", "NUL_.txt"),
            ("COM1", "COM1_"),
            ("Lpt9 .x", "Lpt9_ .x"),
            ("Con Air", "Con Air"),
            ("Com10", "Com10"),
            ("a\u{202e}gpj.exe\0", "agpj.exe"),
        ];
        for (text, expected) in cases {
            assert_eq!(sanitize(text), expected, "{text:?}");
        }
    }

    #[test]
    fn long_names_are_cut_between_characters() {
        // Decomposed input: "u" + diaeresis becomes one letter of two bytes.
        let name = sanitize(&"u\u{308}".repeat(300));
        assert_eq!(name, "ü".repeat(120));
        assert_eq!(sanitize(&format!("a{}", "ü".repeat(300))).len(), 239);
        // "q" with a diaeresis has no composed form; three bytes per letter.
        assert_eq!(sanitize(&"q\u{308}".repeat(100)), "q\u{308}".repeat(80));
        assert_eq!(sanitize(&format!("a{}", "q\u{308}".repeat(100))), format!("a{}", "q\u{308}".repeat(79)));
        assert_eq!(sanitize(&format!("{} tail", "x".repeat(239))), "x".repeat(239));
    }

    #[test]
    fn a_sanitized_name_stays_the_same() {
        for text in ["- . Heat: (  ) .", "con.", "CON ().", "x - ()", ". - ."] {
            let once = sanitize(text);
            assert_eq!(sanitize(&once), once, "{text:?}");
        }
    }
}
