//! Numbers, dates and times as text.

use mm_domain::ids::Timestamp;
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time};

use crate::links::leading_digits;
use crate::options::OffsetAt;

/// Reads the number at the start, so "117 min" is 117. Zero means "not set" in NFO files.
pub fn positive<T: std::str::FromStr + Default + PartialEq>(text: &str) -> Option<T> {
    leading_digits(text.trim()).parse().ok().filter(|number| *number != T::default())
}

/// Season and episode numbers: zero is a value, "-1" means "not set".
pub fn whole(text: &str) -> Option<u32> {
    leading_digits(text.trim()).parse().ok()
}

/// "7.4" and "7,4".
pub fn decimal(text: &str) -> Option<f32> {
    text.trim().replace(',', ".").parse().ok().filter(|number: &f32| number.is_finite())
}

/// "3,998" and "3.998" are both 3998.
pub fn count(text: &str) -> Option<u32> {
    text.trim().replace([',', '.', ' '], "").parse().ok()
}

pub fn flag(text: Option<String>) -> Option<bool> {
    text.map(|text| text.eq_ignore_ascii_case("true") || text == "1" || text.eq_ignore_ascii_case("yes"))
}

/// Reads `yyyy-MM-dd` at the start. Placeholders such as "0001-01-01" are no dates.
pub fn date(text: &str) -> Option<Date> {
    let mut parts = text.trim().get(..10)?.split('-');
    let year = parts.next()?.parse().ok().filter(|year| *year >= 1800)?;
    let month: u8 = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    Date::from_calendar_date(year, Month::try_from(month).ok()?, day).ok()
}

pub fn year(text: &str) -> Option<u16> {
    positive(text).filter(|year| *year >= 1800)
}

pub fn date_text(date: Date) -> String {
    format!("{:04}-{:02}-{:02}", date.year(), u8::from(date.month()), date.day())
}

/// Reads a local `yyyy-MM-dd HH:mm:ss`; the time may be missing.
pub fn timestamp(text: &str, offset_at: OffsetAt) -> Option<Timestamp> {
    let date = date(text)?;
    let mut parts = text.trim().get(11..).unwrap_or_default().split(':').map(leading_digits).map(str::parse::<u8>);
    let mut next = || parts.next().and_then(Result::ok).unwrap_or(0);
    let time = Time::from_hms(next(), next(), next()).ok()?;
    let as_if_utc = PrimitiveDateTime::new(date, time).assume_utc().unix_timestamp();
    // The offset depends on the time being looked for, so the first answer is refined once.
    let offset = |seconds| {
        let at = OffsetDateTime::from_unix_timestamp(seconds).ok()?;
        Some(i64::from(offset_at(at).whole_seconds()))
    };
    let guess = as_if_utc - offset(as_if_utc)?;
    Some(Timestamp(as_if_utc - offset(guess)?))
}

pub fn timestamp_text(timestamp: Timestamp, offset_at: OffsetAt) -> Option<String> {
    let utc = OffsetDateTime::from_unix_timestamp(timestamp.0).ok()?;
    let local = utc.checked_to_offset(offset_at(utc))?;
    let (hour, minute, second) = local.to_hms();
    Some(format!("{} {hour:02}:{minute:02}:{second:02}", date_text(local.date())))
}

#[cfg(test)]
mod tests {
    use time::UtcOffset;
    use time::macros::{date, datetime, offset};

    use super::*;

    /// Central European time around the changes of 2026.
    fn berlin(at: OffsetDateTime) -> UtcOffset {
        let summer = datetime!(2026-03-29 01:00 UTC)..datetime!(2026-10-25 01:00 UTC);
        if summer.contains(&at) { offset!(+2) } else { offset!(+1) }
    }

    #[test]
    fn local_times_survive_the_change_to_summer_time() {
        for text in ["2026-01-02 10:00:00", "2026-03-29 01:59:59", "2026-03-29 03:00:00", "2026-07-01 00:30:00"] {
            let read = timestamp(text, berlin).unwrap();
            assert_eq!(timestamp_text(read, berlin).as_deref(), Some(text));
        }
        assert_eq!(timestamp("2026-07-01 02:00:00", berlin), timestamp("2026-07-01T00:00:00Z", |_| UtcOffset::UTC));
        assert_eq!(timestamp("2016-12-29", |_| UtcOffset::UTC), Some(Timestamp(1_482_969_600)));
    }

    #[test]
    fn odd_values_are_read_or_ignored() {
        assert_eq!(date("2005-06-14T00:00:00"), Some(date!(2005 - 06 - 14)));
        for text in ["", "0001-01-01", "2005-13-01", "2005", "äöüäöüäöü"] {
            assert_eq!(date(text), None, "{text}");
        }
        assert_eq!((count("3,998"), decimal("7,4"), decimal("NaN")), (Some(3998), Some(7.4), None));
        assert_eq!(
            (positive("117 min"), positive::<u32>("0"), whole("-1"), whole("0")),
            (Some(117), None, None, Some(0))
        );
    }
}
