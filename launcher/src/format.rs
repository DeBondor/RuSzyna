// SPDX-License-Identifier: MPL-2.0
//! Numbers, lengths of time, days and sizes as people of the two languages write them.

use std::time::{SystemTime, UNIX_EPOCH};

use rsz_launcher_core::date::Date;
use rsz_launcher_core::text::Language;

/// A thin space which doesn't break the line.
const THIN: char = '\u{202f}';
/// A space which doesn't break the line.
const SPACE: char = '\u{a0}';

/// A whole number with its thousands apart: `12 345`.
pub fn whole(number: u64) -> String {
    let digits = number.to_string();
    let mut text = String::with_capacity(digits.len() + 4);
    for (place, digit) in digits.chars().enumerate() {
        // four digits are read at once
        if place > 0 && digits.len() > 4 && (digits.len() - place).is_multiple_of(3) {
            text.push(THIN);
        }
        text.push(digit);
    }
    text
}

/// A number with so many digits after the point, which is a comma in Polish. What isn't a number is a dash.
pub fn decimal(number: f64, digits: usize, language: Language) -> String {
    if !number.is_finite() {
        return "–".to_owned();
    }
    let text = format!("{:.digits$}", number.abs());
    let (whole_part, rest) = text.split_once('.').unwrap_or((&text, ""));
    let mut text = match whole_part.parse() {
        Ok(number) => whole(number),
        Err(_) => whole_part.to_owned(),
    };
    if !rest.is_empty() {
        text.push(if language == Language::Polish { ',' } else { '.' });
        text.push_str(rest);
    }
    if number < 0.0 && text.chars().any(|letter| ('1'..='9').contains(&letter)) {
        text.insert(0, '−');
    }
    text
}

/// A number with its unit: `12,5 t`.
pub fn with_unit(number: f64, digits: usize, unit: &str, language: Language) -> String {
    format!("{}{SPACE}{unit}", decimal(number, digits, language))
}

/// Kilograms as tonnes: `1 234 t`, or `82,5 t` for little.
pub fn tonnes(kilograms: f64, language: Language) -> String {
    let tonnes = kilograms / 1000.0;
    with_unit(tonnes, usize::from(tonnes.abs() < 100.0), "t", language)
}

/// Metres: `245 m`, or `16,2 m` for little.
pub fn metres(metres: f64, language: Language) -> String {
    with_unit(metres, usize::from(metres.abs() < 100.0), "m", language)
}

/// Kilometres: `1 234 km`, or `12,3 km` for little.
pub fn kilometres(kilometres: f64, language: Language) -> String {
    with_unit(kilometres, usize::from(kilometres.abs() < 100.0), "km", language)
}

/// Bytes: `12,3 MB`.
pub fn size(bytes: u64, language: Language) -> String {
    const UNITS: [&str; 4] = ["kB", "MB", "GB", "TB"];
    let mut number = bytes as f64 / 1000.0;
    let mut unit = 0;
    // as the number is shown, not as it is: 999.96 would be 1000.0
    while number >= 999.95 && unit + 1 < UNITS.len() {
        number /= 1000.0;
        unit += 1;
    }
    with_unit(number, usize::from(number < 99.95), UNITS[unit], language)
}

/// How much memory a computer has: `16 GB`. Its makers count in powers of two, so files, which are counted in tens, would give
/// another number than the one on the box.
pub fn memory(bytes: u64, language: Language) -> String {
    let number = bytes as f64 / f64::from(1_u32 << 30);
    with_unit(
        number,
        usize::from(number.fract() > 0.05 && number < 9.95),
        "GB",
        language,
    )
}

/// How long something took: `2 h 05 min`, `12 min`, `40 s`.
pub fn duration(seconds: u64) -> String {
    match (seconds / 3600, seconds / 60 % 60) {
        (0, 0) => format!("{seconds}{SPACE}s"),
        (0, minutes) => format!("{minutes}{SPACE}min"),
        (hours, minutes) => format!("{}{SPACE}h{SPACE}{minutes:02}{SPACE}min", whole(hours)),
    }
}

/// A time of the day: `06:05`.
pub fn clock(hour: i64, minute: i64) -> String {
    format!("{:02}:{:02}", hour.rem_euclid(24), minute.rem_euclid(60))
}

/// Seconds since 1970, now.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs())
}

/// The hour and the minute of now, where the player is.
pub fn time_of_day() -> (u8, u8) {
    use chrono::Timelike as _;
    let now = chrono::Local::now();
    (now.hour() as u8, now.minute() as u8)
}

/// A day: `20.12.2026` in Polish, `20 Dec 2026` in English.
pub fn date(date: Date, language: Language) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    match language {
        Language::Polish => format!("{:02}.{:02}.{}", date.day, date.month, date.year),
        Language::English => {
            let month = MONTHS
                .get(usize::from(date.month).wrapping_sub(1))
                .unwrap_or(&"?");
            format!("{} {month} {}", date.day, date.year)
        }
    }
}

/// A moment written as `2026-12-23 07:15`, with the day as it is written elsewhere. Anything else stays as it is.
pub fn moment(written: &str, language: Language) -> String {
    let parts = || {
        let (day, time) = written.split_once(' ')?;
        let mut numbers = day.split('-');
        let day = Date {
            year: numbers.next()?.parse().ok()?,
            month: numbers.next()?.parse().ok()?,
            day: numbers.next()?.parse().ok()?,
        };
        numbers
            .next()
            .is_none()
            .then(|| format!("{}, {time}", date(day, language)))
    };
    parts().unwrap_or_else(|| written.to_owned())
}

/// A day of this year in words: `23 grudnia`, `23 December`.
fn day_of_year(date: Date, language: Language) -> String {
    const MONTHS: [(&str, &str); 12] = [
        ("January", "stycznia"),
        ("February", "lutego"),
        ("March", "marca"),
        ("April", "kwietnia"),
        ("May", "maja"),
        ("June", "czerwca"),
        ("July", "lipca"),
        ("August", "sierpnia"),
        ("September", "września"),
        ("October", "października"),
        ("November", "listopada"),
        ("December", "grudnia"),
    ];
    let month = MONTHS.get(usize::from(date.month).wrapping_sub(1));
    let month = month.map_or("?", |(en, pl)| match language {
        Language::Polish => pl,
        Language::English => en,
    });
    format!("{} {month}", date.day)
}

/// The day of a moment, or "today" and "yesterday". `today` and `yesterday` are the words for them.
pub fn day(at: u64, now: u64, language: Language, today: &str, yesterday: &str) -> String {
    let (day, this) = (Date::of(at), Date::of(now));
    match this.days() - day.days() {
        0 => today.to_owned(),
        1 => yesterday.to_owned(),
        _ if day.year == this.year => day_of_year(day, language),
        _ => date(day, language),
    }
}

/// A part of a whole in per cent: `87%`, with a space before the sign in Polish.
pub fn percent(part: f64, language: Language) -> String {
    let number = decimal((part * 100.0).round(), 0, language);
    match language {
        Language::Polish => format!("{number}{SPACE}%"),
        Language::English => format!("{number}%"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PL: Language = Language::Polish;
    const EN: Language = Language::English;

    #[test]
    fn numbers() {
        assert_eq!(whole(0), "0");
        assert_eq!(whole(1234), "1234");
        assert_eq!(whole(12345), "12\u{202f}345");
        assert_eq!(whole(1_234_567), "1\u{202f}234\u{202f}567");
        assert_eq!(decimal(12.34, 1, PL), "12,3");
        assert_eq!(decimal(-12.34, 1, EN), "−12.3");
        assert_eq!(decimal(-0.01, 1, EN), "0.0");
        assert_eq!(decimal(f64::NAN, 1, EN), "–");
        assert_eq!(decimal(1e300, 0, EN).chars().next(), Some('1'));
    }

    #[test]
    fn units() {
        assert_eq!(tonnes(82_500.0, PL), "82,5\u{a0}t");
        assert_eq!(tonnes(1_234_567.0, EN), "1235\u{a0}t");
        assert_eq!(metres(245.4, EN), "245\u{a0}m");
        assert_eq!(size(1_500, EN), "1.5\u{a0}kB");
        assert_eq!(memory(17_179_869_184, PL), "16\u{a0}GB");
        assert_eq!(memory(1_610_612_736, PL), "1,5\u{a0}GB");
        assert_eq!(memory(25_600_000_000, EN), "24\u{a0}GB");
        assert_eq!(size(999_999, EN), "1.0\u{a0}MB");
        assert_eq!(size(123_456_789, PL), "123\u{a0}MB");
        assert_eq!(size(u64::MAX, EN), "18\u{202f}446\u{202f}744\u{a0}TB");
        assert_eq!(percent(0.873, PL), "87\u{a0}%");
        assert_eq!(percent(1.0, EN), "100%");
    }

    #[test]
    fn times() {
        assert_eq!(duration(42), "42\u{a0}s");
        assert_eq!(duration(720), "12\u{a0}min");
        assert_eq!(duration(7500), "2\u{a0}h\u{a0}05\u{a0}min");
        assert_eq!(clock(6, 5), "06:05");
        assert_eq!(clock(-1, 61), "23:01");
    }

    #[test]
    fn days() {
        let noon = 1_766_232_000; // 2025-12-20
        assert_eq!(day(noon, noon + 60, PL, "dziś", "wczoraj"), "dziś");
        assert_eq!(day(noon, noon + 86_400, PL, "dziś", "wczoraj"), "wczoraj");
        assert_eq!(day(noon, noon + 5 * 86_400, PL, "dziś", "wczoraj"), "20 grudnia");
        assert_eq!(day(noon, noon + 25 * 86_400, PL, "dziś", "wczoraj"), "20.12.2025");
        assert_eq!(
            day(noon, noon + 5 * 86_400, EN, "today", "yesterday"),
            "20 December"
        );
        assert_eq!(day(noon + 86_400, noon, EN, "today", "yesterday"), "21 December");
        assert_eq!(
            day(noon, noon + 25 * 86_400, EN, "today", "yesterday"),
            "20 Dec 2025"
        );
    }

    #[test]
    fn moments_of_recordings() {
        let written = "2026-12-03 07:15";
        assert_eq!(moment(written, Language::Polish), "03.12.2026, 07:15");
        assert_eq!(moment(written, Language::English), "3 Dec 2026, 07:15");
        for odd in ["", "2026-12 07:15", "2026-12-03-04 07:15", "x"] {
            assert_eq!(moment(odd, Language::Polish), odd);
        }
    }
}
