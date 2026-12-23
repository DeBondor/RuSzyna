// SPDX-License-Identifier: MPL-2.0
//! `os.time`, `os.date` and the like on the clock of the simulation, in English on every system. The time of the scenery is
//! taken as it is: there are no time zones and no daylight saving.

use mlua::{Lua, Table, Value};

use super::number;
use crate::world::SimulationTime;

const DAY: i64 = 86_400;
const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];
const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];
/// The conversions of `strftime` in C89, those LuaJIT lets a script use safely.
const CONVERSIONS: &str = "aAbBcdHIjmMpSUwWxXyYZ%";
/// About ten thousand years either way.
const FARTHEST: i64 = 400_000_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Date {
    year: i64,
    /// From 1.
    month: i64,
    day: i64,
    hour: i64,
    minute: i64,
    second: i64,
    /// From 0, Sunday.
    weekday: i64,
    /// From 0.
    yearday: i64,
}

/// The days from 1 January 1970 to the first day of a month; the month may be out of its year.
fn days_to(year: i64, month: i64) -> i64 {
    let year = year + (month - 1).div_euclid(12);
    let month = (month - 1).rem_euclid(12) + 1;
    // the year taken from March, so that the day a leap year has more is its last
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

impl Date {
    fn of(time: i64) -> Self {
        let days = time.div_euclid(DAY);
        let second = time.rem_euclid(DAY);
        // not after the year it is
        let mut year = 1970 + days.div_euclid(if days < 0 { 365 } else { 366 });
        while days_to(year + 1, 1) <= days {
            year += 1;
        }
        let yearday = days - days_to(year, 1);
        let mut month = 1;
        while days_to(year, month + 1) <= days {
            month += 1;
        }
        Self {
            year,
            month,
            day: days - days_to(year, month) + 1,
            hour: second / 3600,
            minute: second / 60 % 60,
            second: second % 60,
            weekday: (days + 4).rem_euclid(7),
            yearday,
        }
    }

    fn name(names: &[&'static str], index: i64) -> &'static str {
        usize::try_from(index)
            .ok()
            .and_then(|index| names.get(index))
            .copied()
            .unwrap_or_default()
    }

    /// One conversion of `strftime`.
    fn write(&self, conversion: char) -> String {
        let hour = (self.hour + 11) % 12 + 1;
        let day = Self::name(&DAYS, self.weekday);
        let month = Self::name(&MONTHS, self.month - 1);
        match conversion {
            'a' => day[..3].to_owned(),
            'A' => day.to_owned(),
            'b' => month[..3].to_owned(),
            'B' => month.to_owned(),
            'c' => format!(
                "{} {} {:>2} {} {}",
                &day[..3],
                &month[..3],
                self.day,
                self.write('X'),
                self.year
            ),
            'd' => format!("{:02}", self.day),
            'H' => format!("{:02}", self.hour),
            'I' => format!("{hour:02}"),
            'j' => format!("{:03}", self.yearday + 1),
            'm' => format!("{:02}", self.month),
            'M' => format!("{:02}", self.minute),
            'p' => if self.hour < 12 { "AM" } else { "PM" }.to_owned(),
            'S' => format!("{:02}", self.second),
            'U' => format!("{:02}", (self.yearday + 7 - self.weekday) / 7),
            'w' => self.weekday.to_string(),
            'W' => format!("{:02}", (self.yearday + 7 - (self.weekday + 6) % 7) / 7),
            'x' => format!(
                "{:02}/{:02}/{:02}",
                self.month,
                self.day,
                self.year.rem_euclid(100)
            ),
            'X' => format!("{:02}:{:02}:{:02}", self.hour, self.minute, self.second),
            'y' => format!("{:02}", self.year.rem_euclid(100)),
            'Y' => self.year.to_string(),
            // the time zone has no name
            'Z' => String::new(),
            other => other.to_string(),
        }
    }
}

/// A number of a script as a whole one.
fn whole(value: f64) -> Option<i64> {
    let limit = FARTHEST as f64;
    (-limit..=limit).contains(&value).then_some(value as i64)
}

/// `os.date(format, time)`.
pub fn date(lua: &Lua, format: &[u8], time: f64) -> mlua::Result<Result<Value, String>> {
    let Some(time) = whole(time) else {
        return Ok(Err("os.date: the time is out of range".into()));
    };
    let date = Date::of(time);
    // `!` asks for the time in Greenwich, which is the same here
    let format = format.strip_prefix(b"!").unwrap_or(format);
    if format.starts_with(b"*t") {
        let table = lua.create_table()?;
        for (name, value) in [
            ("year", date.year),
            ("month", date.month),
            ("day", date.day),
            ("hour", date.hour),
            ("min", date.minute),
            ("sec", date.second),
            ("wday", date.weekday + 1),
            ("yday", date.yearday + 1),
        ] {
            table.raw_set(name, value)?;
        }
        table.raw_set("isdst", false)?;
        return Ok(Ok(Value::Table(table)));
    }
    let mut text = Vec::new();
    let mut bytes = format.iter();
    while let Some(&byte) = bytes.next() {
        if byte != b'%' {
            text.push(byte);
            continue;
        }
        match bytes.next() {
            // a lone % at the end is text
            None => text.push(b'%'),
            Some(&conversion) if CONVERSIONS.contains(char::from(conversion)) => {
                text.extend(date.write(char::from(conversion)).bytes());
            }
            Some(conversion) => {
                return Ok(Err(format!(
                    "os.date: unknown conversion '%{}'",
                    conversion.escape_ascii()
                )));
            }
        }
    }
    Ok(Ok(Value::String(lua.create_string(text)?)))
}

/// `os.time(table)`: the fields may be out of their ranges, as with `mktime`. Nothing asked: the time now.
pub fn time(now: SimulationTime, table: Option<&Table>) -> mlua::Result<Result<f64, String>> {
    let Some(table) = table else {
        return Ok(Ok(now.date as f64));
    };
    let field = |name: &str, default: Option<i64>| -> mlua::Result<Result<i64, String>> {
        let value = match table.raw_get::<Value>(name)? {
            Value::Integer(value) => Some(value as f64),
            Value::Number(value) => Some(value),
            Value::String(text) => number::parse(&text.as_bytes()),
            _ => None,
        };
        Ok(match value {
            Some(value) => {
                whole(value).ok_or_else(|| format!("field '{name}' is out of range in date table"))
            }
            None => default.ok_or_else(|| format!("field '{name}' missing in date table")),
        })
    };
    let fields = [
        field("year", None)?,
        field("month", None)?,
        field("day", None)?,
        field("hour", Some(12))?,
        field("min", Some(0))?,
        field("sec", Some(0))?,
    ];
    let mut values = [0; 6];
    for (value, field) in values.iter_mut().zip(fields) {
        match field {
            Ok(field) => *value = field,
            Err(problem) => return Ok(Err(problem)),
        }
    }
    let [year, month, day, hour, minute, second] = values;
    // a year this far fits with months, days and seconds as far
    if year.abs() > 100_000 || month.abs() > 1_000_000 {
        return Ok(Err("os.time: the time is out of range".into()));
    }
    let days = i128::from(days_to(year, month)) + i128::from(day) - 1;
    let seconds =
        days * i128::from(DAY) + i128::from(hour) * 3600 + i128::from(minute) * 60 + i128::from(second);
    Ok(Ok(seconds as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_of_the_calendar() {
        // 23 December 2026 was a Wednesday, the 357th day of its year
        let date = Date::of(1_798_016_400 + 45);
        assert_eq!((date.year, date.month, date.day), (2026, 12, 23));
        assert_eq!((date.hour, date.minute, date.second), (9, 0, 45));
        assert_eq!((date.weekday, date.yearday), (3, 356));
        let leap = Date::of(days_to(2000, 3) * DAY - 1);
        assert_eq!((leap.month, leap.day, leap.hour), (2, 29, 23));
        let before = Date::of(-1);
        assert_eq!(
            (before.year, before.month, before.day, before.weekday),
            (1969, 12, 31, 3)
        );
        assert_eq!(days_to(2025, 14), days_to(2026, 2));
        assert_eq!(days_to(2025, -1), days_to(2024, 11));
        for time in (-FARTHEST..FARTHEST).step_by(7_777_777_777) {
            let date = Date::of(time);
            let days = days_to(date.year, date.month) + date.day - 1;
            assert_eq!(
                days * DAY + date.hour * 3600 + date.minute * 60 + date.second,
                time
            );
            assert!(
                (0..366).contains(&date.yearday) && (1..=31).contains(&date.day),
                "{date:?}"
            );
        }
    }

    #[test]
    fn every_conversion() {
        let lua = Lua::new();
        let written = |format: &str| match date(&lua, format.as_bytes(), 1_798_016_405.0).unwrap() {
            Ok(Value::String(text)) => text.to_string_lossy(),
            Ok(other) => format!("{other:?}"),
            Err(problem) => problem,
        };
        for (format, expected) in [
            ("%a %A %b %B", "Wed Wednesday Dec December"),
            ("%c", "Wed Dec 23 09:00:05 2026"),
            ("%d.%m.%Y %y", "23.12.2026 26"),
            ("%H %I %M %S %p", "09 09 00 05 AM"),
            ("%j %U %W %w", "357 51 51 3"),
            ("%x %X[%Z]%%", "12/23/26 09:00:05[]%"),
            ("!%H", "09"),
            ("%", "%"),
            ("%Q", "os.date: unknown conversion '%Q'"),
        ] {
            assert_eq!(written(format), expected, "{format}");
        }
        assert!(date(&lua, b"%c", f64::NAN).unwrap().is_err());
        assert!(date(&lua, b"%c", 1e300).unwrap().is_err());
    }
}
