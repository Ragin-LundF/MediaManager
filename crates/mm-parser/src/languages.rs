//! Language names and codes as they appear in file names.

/// ISO 639-1 code, then the three-letter codes and the English, German and own names.
const LANGUAGES: &[(&str, &[&str])] = &[
    ("de", &["ger", "deu", "german", "deutsch"]),
    ("en", &["eng", "english", "englisch"]),
    ("fr", &["fra", "fre", "french", "französisch", "franzoesisch", "francais", "français"]),
    ("it", &["ita", "italian", "italienisch", "italiano"]),
    ("es", &["spa", "esp", "spanish", "spanisch", "castellano", "español"]),
    ("pt", &["por", "portuguese", "portugiesisch"]),
    ("nl", &["nld", "dut", "dutch", "niederländisch", "niederlaendisch", "holländisch"]),
    ("da", &["dan", "danish", "dänisch", "daenisch"]),
    ("sv", &["swe", "swedish", "schwedisch"]),
    ("no", &["nor", "nob", "norwegian", "norwegisch"]),
    ("fi", &["fin", "finnish", "finnisch"]),
    ("is", &["isl", "ice", "icelandic", "isländisch"]),
    ("pl", &["pol", "polish", "polnisch"]),
    ("cs", &["ces", "cze", "czech", "tschechisch"]),
    ("sk", &["slk", "slo", "slovak", "slowakisch"]),
    ("sl", &["slv", "slovenian", "slowenisch"]),
    ("hu", &["hun", "hungarian", "ungarisch"]),
    ("ro", &["ron", "rum", "romanian", "rumänisch", "rumaenisch"]),
    ("bg", &["bul", "bulgarian", "bulgarisch"]),
    ("hr", &["hrv", "croatian", "kroatisch"]),
    ("sr", &["srp", "serbian", "serbisch"]),
    ("el", &["ell", "gre", "greek", "griechisch"]),
    ("tr", &["tur", "turkish", "türkisch", "tuerkisch"]),
    ("ru", &["rus", "russian", "russisch"]),
    ("uk", &["ukr", "ukrainian", "ukrainisch"]),
    ("et", &["est", "estonian", "estnisch"]),
    ("lv", &["lav", "latvian", "lettisch"]),
    ("lt", &["lit", "lithuanian", "litauisch"]),
    ("he", &["heb", "hebrew", "hebräisch"]),
    ("ar", &["ara", "arabic", "arabisch"]),
    ("fa", &["fas", "per", "persian", "persisch"]),
    ("hi", &["hin", "hindi"]),
    ("ja", &["jpn", "japanese", "japanisch"]),
    ("ko", &["kor", "korean", "koreanisch"]),
    ("zh", &["zho", "chi", "chinese", "chinesisch"]),
    ("th", &["tha", "thai", "thailändisch"]),
    ("vi", &["vie", "vietnamese", "vietnamesisch"]),
    ("id", &["ind", "indonesian", "indonesisch"]),
];

/// The ISO 639-1 code of a code or name in lower case.
pub fn code_of(word: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|(code, names)| *code == word || names.contains(&word)).map(|(code, _)| *code)
}

/// Like [`code_of`], but only what release names use: names, and the few short codes that are no common words.
pub fn code_in_release(word: &str) -> Option<&'static str> {
    let is_usual = word.len() > 3 || matches!(word, "ger" | "deu" | "eng" | "fra" | "fre" | "ita" | "spa");
    if is_usual { code_of(word) } else { None }
}
