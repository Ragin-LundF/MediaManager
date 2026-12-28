//! Numbers, sizes, dates and names of languages as the current language writes them.

use mm_domain::ids::Timestamp;
use time::{Date, OffsetDateTime, UtcOffset};

use super::{is_german, t};

/// A whole number with the separators of the current language: 5,214 or 5.214.
pub fn number(value: usize) -> String {
    let separator = if is_german() { '.' } else { ',' };
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() * 4 / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(separator);
        }
        out.push(digit);
    }
    out
}

/// One decimal place: 8.0 or 8,0.
pub fn decimal(value: f32) -> String {
    let text = format!("{value:.1}");
    if is_german() { text.replace('.', ",") } else { text }
}

/// A file size: 42.5 GB or 42,5 GB.
#[expect(clippy::cast_precision_loss, clippy::cast_possible_truncation, reason = "one decimal place is shown")]
pub fn size(bytes: u64) -> String {
    if bytes < 1_000_000 {
        return format!("{} KB", bytes.div_ceil(1000));
    }
    let (unit, name) = match bytes {
        0..1_000_000_000 => (1e6, "MB"),
        1_000_000_000..1_000_000_000_000 => (1e9, "GB"),
        _ => (1e12, "TB"),
    };
    format!("{} {name}", decimal((bytes as f64 / unit) as f32))
}

/// The day: 2026-12-28 or 28.12.2026.
pub fn date(time: Timestamp) -> String {
    OffsetDateTime::from_unix_timestamp(time.0).map_or_default(|time| day(time.date()))
}

fn day(date: Date) -> String {
    let (year, month, day) = (date.year(), u8::from(date.month()), date.day());
    if is_german() { format!("{day:02}.{month:02}.{year}") } else { format!("{year}-{month:02}-{day:02}") }
}

/// The time on the clock of the user: 14:20:05.
pub fn clock(time: Timestamp) -> String {
    let at = OffsetDateTime::from_unix_timestamp(time.0).map(local);
    at.map_or_default(|at| format!("{:02}:{:02}:{:02}", at.hour(), at.minute(), at.second()))
}

fn local(time: OffsetDateTime) -> OffsetDateTime {
    time.to_offset(UtcOffset::local_offset_at(time).unwrap_or(UtcOffset::UTC))
}

/// Day and time on the clock of the user: "today 14:20", 2026-12-28 14:20 or 28.12.2026 14:20.
pub fn moment(time: Timestamp) -> String {
    let Ok(at) = OffsetDateTime::from_unix_timestamp(time.0).map(local) else { return String::new() };
    let is_today = at.date() == local(OffsetDateTime::now_utc()).date();
    let day = if is_today { t("common.today").to_owned() } else { day(at.date()) };
    format!("{day} {:02}:{:02}", at.hour(), at.minute())
}

/// The name of a language by its code; rare ones show their code.
pub fn language(code: &str) -> String {
    const NAMES: &[(&str, &str, &str)] = &[
        ("ar", "Arabic", "Arabisch"),
        ("cs", "Czech", "Tschechisch"),
        ("da", "Danish", "Dänisch"),
        ("de", "German", "Deutsch"),
        ("en", "English", "Englisch"),
        ("es", "Spanish", "Spanisch"),
        ("fi", "Finnish", "Finnisch"),
        ("fr", "French", "Französisch"),
        ("hi", "Hindi", "Hindi"),
        ("hu", "Hungarian", "Ungarisch"),
        ("it", "Italian", "Italienisch"),
        ("ja", "Japanese", "Japanisch"),
        ("ko", "Korean", "Koreanisch"),
        ("nl", "Dutch", "Niederländisch"),
        ("no", "Norwegian", "Norwegisch"),
        ("pl", "Polish", "Polnisch"),
        ("pt", "Portuguese", "Portugiesisch"),
        ("pt-BR", "Portuguese (Brazil)", "Portugiesisch (Brasilien)"),
        ("pt-PT", "Portuguese (Portugal)", "Portugiesisch (Portugal)"),
        ("ru", "Russian", "Russisch"),
        ("sv", "Swedish", "Schwedisch"),
        ("tr", "Turkish", "Türkisch"),
        ("uk", "Ukrainian", "Ukrainisch"),
        ("zh", "Chinese", "Chinesisch"),
        ("zh-CN", "Chinese (simplified)", "Chinesisch (vereinfacht)"),
        ("zh-TW", "Chinese (traditional)", "Chinesisch (traditionell)"),
    ];
    let short = mm_domain::languages::to_two_letters(code);
    match NAMES.iter().find(|(known, ..)| *known == short) {
        Some((_, english, german)) => (*if is_german() { german } else { english }).to_owned(),
        None => code.to_uppercase(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_read_well() {
        assert_eq!(number(5_214), "5,214");
        assert_eq!(size(5_200), "6 KB");
        assert_eq!(size(734_003_200), "734.0 MB");
        assert_eq!(size(12_300_000_000), "12.3 GB");
        assert_eq!(date(Timestamp(1_798_416_000)), "2026-12-28");
        assert_eq!((language("deu"), language("xx")), ("German".to_owned(), "XX".to_owned()));
    }
}
