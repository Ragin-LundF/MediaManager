//! ISO 639-2 and ISO 639-1 language codes.

/// The terminology code is the one written.
const TERMINOLOGY: &[(&str, &str)] = &[
    ("aar", "aa"),
    ("abk", "ab"),
    ("afr", "af"),
    ("aka", "ak"),
    ("amh", "am"),
    ("ara", "ar"),
    ("arg", "an"),
    ("asm", "as"),
    ("ava", "av"),
    ("ave", "ae"),
    ("aym", "ay"),
    ("aze", "az"),
    ("bak", "ba"),
    ("bam", "bm"),
    ("bel", "be"),
    ("ben", "bn"),
    ("bis", "bi"),
    ("bod", "bo"),
    ("bos", "bs"),
    ("bre", "br"),
    ("bul", "bg"),
    ("cat", "ca"),
    ("ces", "cs"),
    ("cha", "ch"),
    ("che", "ce"),
    ("chu", "cu"),
    ("chv", "cv"),
    ("cor", "kw"),
    ("cos", "co"),
    ("cre", "cr"),
    ("cym", "cy"),
    ("dan", "da"),
    ("deu", "de"),
    ("div", "dv"),
    ("dzo", "dz"),
    ("ell", "el"),
    ("eng", "en"),
    ("epo", "eo"),
    ("est", "et"),
    ("eus", "eu"),
    ("ewe", "ee"),
    ("fao", "fo"),
    ("fas", "fa"),
    ("fij", "fj"),
    ("fin", "fi"),
    ("fra", "fr"),
    ("fry", "fy"),
    ("ful", "ff"),
    ("gla", "gd"),
    ("gle", "ga"),
    ("glg", "gl"),
    ("glv", "gv"),
    ("grn", "gn"),
    ("guj", "gu"),
    ("hat", "ht"),
    ("hau", "ha"),
    ("hbs", "sh"),
    ("heb", "he"),
    ("her", "hz"),
    ("hin", "hi"),
    ("hmo", "ho"),
    ("hrv", "hr"),
    ("hun", "hu"),
    ("hye", "hy"),
    ("ibo", "ig"),
    ("ido", "io"),
    ("iii", "ii"),
    ("iku", "iu"),
    ("ile", "ie"),
    ("ina", "ia"),
    ("ind", "id"),
    ("ipk", "ik"),
    ("isl", "is"),
    ("ita", "it"),
    ("jav", "jv"),
    ("jpn", "ja"),
    ("kal", "kl"),
    ("kan", "kn"),
    ("kas", "ks"),
    ("kat", "ka"),
    ("kau", "kr"),
    ("kaz", "kk"),
    ("khm", "km"),
    ("kik", "ki"),
    ("kin", "rw"),
    ("kir", "ky"),
    ("kom", "kv"),
    ("kon", "kg"),
    ("kor", "ko"),
    ("kua", "kj"),
    ("kur", "ku"),
    ("lao", "lo"),
    ("lat", "la"),
    ("lav", "lv"),
    ("lim", "li"),
    ("lin", "ln"),
    ("lit", "lt"),
    ("ltz", "lb"),
    ("lub", "lu"),
    ("lug", "lg"),
    ("mah", "mh"),
    ("mal", "ml"),
    ("mar", "mr"),
    ("mkd", "mk"),
    ("mlg", "mg"),
    ("mlt", "mt"),
    ("mon", "mn"),
    ("mri", "mi"),
    ("msa", "ms"),
    ("mya", "my"),
    ("nau", "na"),
    ("nav", "nv"),
    ("nbl", "nr"),
    ("nde", "nd"),
    ("ndo", "ng"),
    ("nep", "ne"),
    ("nld", "nl"),
    ("nno", "nn"),
    ("nob", "nb"),
    ("nor", "no"),
    ("nya", "ny"),
    ("oci", "oc"),
    ("oji", "oj"),
    ("ori", "or"),
    ("orm", "om"),
    ("oss", "os"),
    ("pan", "pa"),
    ("pli", "pi"),
    ("pol", "pl"),
    ("por", "pt"),
    ("pus", "ps"),
    ("que", "qu"),
    ("roh", "rm"),
    ("ron", "ro"),
    ("run", "rn"),
    ("rus", "ru"),
    ("sag", "sg"),
    ("san", "sa"),
    ("sin", "si"),
    ("slk", "sk"),
    ("slv", "sl"),
    ("sme", "se"),
    ("smo", "sm"),
    ("sna", "sn"),
    ("snd", "sd"),
    ("som", "so"),
    ("sot", "st"),
    ("spa", "es"),
    ("sqi", "sq"),
    ("srd", "sc"),
    ("srp", "sr"),
    ("ssw", "ss"),
    ("sun", "su"),
    ("swa", "sw"),
    ("swe", "sv"),
    ("tah", "ty"),
    ("tam", "ta"),
    ("tat", "tt"),
    ("tel", "te"),
    ("tgk", "tg"),
    ("tgl", "tl"),
    ("tha", "th"),
    ("tir", "ti"),
    ("ton", "to"),
    ("tsn", "tn"),
    ("tso", "ts"),
    ("tuk", "tk"),
    ("tur", "tr"),
    ("twi", "tw"),
    ("uig", "ug"),
    ("ukr", "uk"),
    ("urd", "ur"),
    ("uzb", "uz"),
    ("ven", "ve"),
    ("vie", "vi"),
    ("vol", "vo"),
    ("wln", "wa"),
    ("wol", "wo"),
    ("xho", "xh"),
    ("yid", "yi"),
    ("yor", "yo"),
    ("zha", "za"),
    ("zho", "zh"),
    ("zul", "zu"),
];

/// Older codes that are only read.
const BIBLIOGRAPHIC: &[(&str, &str)] = &[
    ("alb", "sq"),
    ("arm", "hy"),
    ("baq", "eu"),
    ("bur", "my"),
    ("chi", "zh"),
    ("cze", "cs"),
    ("dut", "nl"),
    ("fre", "fr"),
    ("geo", "ka"),
    ("ger", "de"),
    ("gre", "el"),
    ("ice", "is"),
    ("mac", "mk"),
    ("mao", "mi"),
    ("may", "ms"),
    ("per", "fa"),
    ("rum", "ro"),
    ("slo", "sk"),
    ("tib", "bo"),
    ("wel", "cy"),
];

/// "de" and "de-AT" become "deu". Unknown languages stay as they are.
#[must_use]
pub fn to_three_letters(language: &str) -> String {
    let primary = language.split(['-', '_']).next().unwrap_or(language);
    let known = TERMINOLOGY.iter().find(|(_, short)| short.eq_ignore_ascii_case(primary));
    known.map_or(language, |(long, _)| long).to_owned()
}

/// The languages offered for texts and subtitles, by code.
pub const LANGUAGES: [&str; 22] = [
    "de", "en", "fr", "es", "it", "nl", "pt", "pl", "cs", "da", "sv", "no", "fi", "hu", "tr", "ru", "uk", "ar", "hi",
    "ja", "ko", "zh",
];

/// [`LANGUAGES`], each with its regions of [`REGIONAL`].
pub fn subtitle_languages() -> impl Iterator<Item = &'static str> {
    let regions = |code| REGIONAL.into_iter().filter(move |region| is_wanted_language(code, region));
    LANGUAGES.into_iter().flat_map(move |code| std::iter::once(code).chain(regions(code)))
}

/// Languages whose subtitles differ so much between regions that the region belongs to the code.
pub const REGIONAL: [&str; 4] = ["pt-BR", "pt-PT", "zh-CN", "zh-TW"];

/// The code of a subtitle: two letters, with the region for those of [`REGIONAL`]. `pt_br` becomes `pt-BR`, "de-AT"
/// becomes "de".
#[must_use]
pub fn to_subtitle_language(language: &str) -> String {
    let code = language.to_lowercase().replace('_', "-");
    // The two ways to write Chinese.
    let code = match code.as_str() {
        "zh-hans" => "zh-cn",
        "zh-hant" => "zh-tw",
        code => code,
    };
    if let Some(regional) = REGIONAL.iter().find(|known| known.eq_ignore_ascii_case(code)) {
        return (*regional).to_owned();
    }
    to_two_letters(code.split('-').next().unwrap_or_default())
}

/// Whether a subtitle in `language` is what somebody wants who asks for `wanted`. Without a region, any one does.
#[must_use]
pub fn is_wanted_language(wanted: &str, language: &str) -> bool {
    language == wanted || language.split_once('-').is_some_and(|(primary, _)| primary == wanted)
}

/// Whether a track or file in `found` may be what somebody misses who asks for `wanted`. Of one that does not name its
/// region, nobody knows whether it is the wrong one.
#[must_use]
pub fn is_covered(wanted: &str, found: &str) -> bool {
    // Tags and settings know single languages by the name of all of them: Bokmål as Norwegian, Mandarin as Chinese.
    let general = |code: String| match code.as_str() {
        "nb" | "nn" => "no".to_owned(),
        "cmn" | "yue" => "zh".to_owned(),
        _ => code,
    };
    let (wanted, found) = (general(wanted.to_owned()), general(to_subtitle_language(found)));
    is_wanted_language(&wanted, &found) || (found.len() == 2 && is_wanted_language(&found, &wanted))
}

/// "deu" and "ger" become "de". Unknown languages stay as they are.
#[must_use]
pub fn to_two_letters(language: &str) -> String {
    let known = TERMINOLOGY.iter().chain(BIBLIOGRAPHIC).find(|(long, _)| long.eq_ignore_ascii_case(language));
    known.map_or(language, |(_, short)| short).to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_is_covered_by_its_other_names_and_kinds() {
        let covers = [
            ("no", "nob"),
            ("no", "nb"),
            ("no", "nno"),
            ("no", "nb-NO"),
            ("nb", "nb"),
            ("zh", "cmn"),
            ("zh", "yue"),
            ("zh-CN", "cmn"),
            ("de", "ger"),
            ("de", "de-AT"),
            ("pt-BR", "por"),
            ("pt", "pt-BR"),
        ];
        for (wanted, found) in covers {
            assert!(is_covered(wanted, found), "{wanted} by {found}");
        }
        for (wanted, found) in [("no", "sv"), ("zh-CN", "zh-TW"), ("pt-BR", "pt-PT"), ("de", "und")] {
            assert!(!is_covered(wanted, found), "{wanted} by {found}");
        }
    }
}
