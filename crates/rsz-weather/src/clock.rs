// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationtime.cpp, simulation/simulationenvironment.cpp
//! The date and the time of the world, and what follows from them: the day of the year, the season, the time zone.

use serde::{Deserialize, Serialize};

const DAY: f64 = 86400.0;
/// The days from 1 March of the year 0 to 1 January 1970.
const EPOCH: i64 = 719_468;

/// The date and the local time, without a leap second and without the jump of the summer time: the hour goes on as it began.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clock {
    /// Days since 1 January 1970.
    day: i32,
    /// Seconds since midnight, 0..86400.
    seconds: f64,
    /// The local time less the universal one \[hours\].
    zone: i8,
}

/// A day of the calendar.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Date {
    /// The year.
    pub year: i32,
    /// 1..=12.
    pub month: u8,
    /// 1..=31.
    pub day: u8,
}

/// The season of a day of the year, as the textures, the leaves and the animals of a scenery go by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Season {
    /// To 6 March and from 8 December.
    Winter,
    /// To 7 June.
    Spring,
    /// To 9 September.
    Summer,
    /// To 7 December.
    Autumn,
}

impl Season {
    /// The season of a day of the year (1 is 1 January).
    pub fn of(year_day: u16) -> Self {
        match year_day {
            ..=65 => Season::Winter,
            66..=158 => Season::Spring,
            159..=252 => Season::Summer,
            253..=341 => Season::Autumn,
            _ => Season::Winter,
        }
    }

    /// The season for whoever has no winter textures: the winter is the autumn with the snow on it to the end of January, the
    /// spring from February.
    pub fn without_winter(year_day: u16) -> Self {
        match (Season::of(year_day), year_day) {
            (Season::Winter, 32..=65) => Season::Spring,
            (Season::Winter, _) => Season::Autumn,
            (season, _) => season,
        }
    }

    /// The word of the files and the memory cells (`winter`); the original writes a colon after it.
    pub fn name(self) -> &'static str {
        match self {
            Season::Winter => "winter",
            Season::Spring => "spring",
            Season::Summer => "summer",
            Season::Autumn => "autumn",
        }
    }
}

pub(crate) fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

fn days_before(month: u8, leap: bool) -> u16 {
    const BEFORE: [u16; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    BEFORE[usize::from(month.clamp(1, 12)) - 1] + u16::from(leap && month > 2)
}

fn days_in(year: i32, month: u8) -> u8 {
    match month {
        2 => 28 + u8::from(is_leap(year)),
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

impl Date {
    /// The years a date may have.
    pub const YEARS: std::ops::RangeInclusive<i32> = 1583..=9999;

    /// A date, `None` when the calendar has none such.
    pub fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        let sound = Self::YEARS.contains(&year)
            && (1..=12).contains(&month)
            && (1..=days_in(year, month)).contains(&day);
        sound.then_some(Self { year, month, day })
    }

    /// The day of a year by its number (1 is 1 January); past the end of the year its last one.
    pub fn of_year_day(year: i32, year_day: u16) -> Self {
        let year = year.clamp(*Self::YEARS.start(), *Self::YEARS.end());
        let leap = is_leap(year);
        let number = year_day.clamp(1, 365 + u16::from(leap));
        let month = (1..=12)
            .rev()
            .find(|month| days_before(*month, leap) < number)
            .unwrap_or(1);
        Self {
            year,
            month,
            day: (number - days_before(month, leap)) as u8,
        }
    }

    /// Its number in the year, 1 for 1 January.
    pub fn year_day(self) -> u16 {
        days_before(self.month, is_leap(self.year)) + u16::from(self.day)
    }

    /// Days since 1 January 1970.
    fn number(self) -> i32 {
        // the years counted from March, which puts the leap day at the end
        let year = i64::from(self.year) - i64::from(self.month <= 2);
        let (era, month) = (year.div_euclid(400), i64::from(self.month));
        let of_era = year.rem_euclid(400);
        let of_year = (153 * ((month + 9) % 12) + 2) / 5 + i64::from(self.day) - 1;
        (era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - EPOCH) as i32
    }

    fn from_number(number: i32) -> Self {
        let days = i64::from(number) + EPOCH;
        let (era, of_era) = (days.div_euclid(146_097), days.rem_euclid(146_097));
        let years = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * years + years / 4 - years / 100);
        let shifted = (5 * of_year + 2) / 153;
        let day = (of_year - (153 * shifted + 2) / 5 + 1) as u8;
        let month = (if shifted < 10 { shifted + 3 } else { shifted - 9 }) as u8;
        let year = (years + era * 400) as i32 + i32::from(month <= 2);
        Self { year, month, day }
    }

    /// The hours the local time of Poland is ahead of the universal one: 2 from the last Sunday of March to the last Sunday of
    /// October, 1 in the rest of the year. The rule of today, whatever the year, as the original has it.
    pub fn zone(self) -> i8 {
        let last_sunday = |month| {
            let last = Date {
                year: self.year,
                month,
                day: 31,
            }
            .number();
            // 1 January 1970 was a Thursday
            last - (last + 4).rem_euclid(7)
        };
        if (last_sunday(3)..last_sunday(10)).contains(&self.number()) {
            2
        } else {
            1
        }
    }
}

impl Clock {
    /// A date and a time of it \[s since midnight\], in the zone of Poland; the time wraps round within the day.
    pub fn new(date: Date, seconds: f64) -> Self {
        let seconds = if seconds.is_finite() {
            seconds.rem_euclid(DAY)
        } else {
            0.0
        };
        // a tiny negative time wraps to the very end, which rounding makes the next day
        let seconds = if seconds >= DAY { 0.0 } else { seconds };
        Self {
            day: date.number(),
            seconds,
            zone: date.zone(),
        }
    }

    /// The date.
    pub fn date(&self) -> Date {
        Date::from_number(self.day)
    }

    /// Seconds since midnight.
    pub fn seconds(&self) -> f64 {
        self.seconds
    }

    /// Hours since midnight.
    pub fn hours(&self) -> f64 {
        self.seconds / 3600.0
    }

    /// The hour, the minute and the second, whole.
    pub fn time(&self) -> (u8, u8, u8) {
        let whole = self.seconds as u32;
        ((whole / 3600) as u8, (whole / 60 % 60) as u8, (whole % 60) as u8)
    }

    /// The hours the local time is ahead of the universal one.
    pub fn zone(&self) -> i8 {
        self.zone
    }

    /// The number of the day in the year, 1 for 1 January.
    pub fn year_day(&self) -> u16 {
        self.date().year_day()
    }

    /// The season.
    pub fn season(&self) -> Season {
        Season::of(self.year_day())
    }

    /// `dt` seconds later.
    pub fn advance(&mut self, dt: f64) {
        self.seconds += dt;
        if self.seconds >= DAY || self.seconds < 0.0 {
            let days = (self.seconds / DAY).floor();
            self.seconds = (self.seconds - days * DAY).max(0.0);
            self.day = self.day.saturating_add(days as i32);
        }
    }

    /// The date and the seconds since midnight so many seconds later.
    pub fn later(mut self, seconds: f64) -> (Date, f64) {
        self.advance(seconds);
        (self.date(), self.seconds)
    }

    /// Whether the numbers make sense; what comes from outside may not.
    pub(crate) fn is_sound(&self) -> bool {
        (0.0..DAY).contains(&self.seconds)
            && (-12..=14).contains(&self.zone)
            && (-142_000..=3_000_000).contains(&self.day)
    }

    /// The number of days the orbits of the sun and the moon are counted in: from 31 December 1999, 0 h universal time.
    pub(crate) fn orbital_days(&self) -> f64 {
        // the whole seconds, as the original's clock has them
        let hours = self.seconds.floor() / 3600.0;
        f64::from(self.day - 10_956) + (hours - f64::from(self.zone)) / 24.0
    }

    /// The universal time \[hours\], below 0 or over 24 where its date is another one.
    pub(crate) fn universal_hours(&self) -> f64 {
        self.seconds.floor() / 3600.0 - f64::from(self.zone)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u8, day: u8) -> Date {
        Date::new(year, month, day).unwrap()
    }

    #[test]
    fn dates_go_to_numbers_and_back() {
        assert_eq!(date(1970, 1, 1).number(), 0);
        assert_eq!(date(1999, 12, 31).number(), 10_956);
        for number in (-140_000..2_900_000).step_by(37) {
            assert_eq!(Date::from_number(number).number(), number);
        }
        assert_eq!(Date::new(2023, 2, 29), None);
        assert_eq!(Date::new(2024, 13, 1), None);
    }

    #[test]
    fn every_day_a_date_can_have_is_sound() {
        for day in [date(1583, 1, 1), date(9999, 12, 31)] {
            let mut clock = Clock::new(day, 86399.0);
            assert!(clock.is_sound() && clock.date() == day);
            // a drive goes on over the end of the calendar
            clock.advance(7.0 * DAY);
            assert!(clock.is_sound());
        }
    }

    #[test]
    fn the_day_of_the_year_goes_there_and_back() {
        for year in [2023, 2024] {
            for number in 1..=365 {
                assert_eq!(Date::of_year_day(year, number).year_day(), number);
            }
        }
        // where the original gives 0 February
        assert_eq!(Date::of_year_day(2023, 31), date(2023, 1, 31));
        assert_eq!(Date::of_year_day(2023, 999), date(2023, 12, 31));
    }

    #[test]
    fn midnight_makes_the_next_day() {
        let mut clock = Clock::new(date(2023, 12, 31), 86399.5);
        clock.advance(1.0);
        assert_eq!(clock.date(), date(2024, 1, 1));
        assert!((clock.seconds() - 0.5).abs() < 1e-9);
        clock.advance(3.0 * DAY + 3661.0);
        assert_eq!((clock.date(), clock.time()), (date(2024, 1, 4), (1, 1, 1)));
    }

    #[test]
    fn the_summer_time_is_between_the_last_sundays() {
        assert_eq!([date(2023, 3, 25).zone(), date(2023, 3, 26).zone()], [1, 2]);
        assert_eq!([date(2023, 10, 28).zone(), date(2023, 10, 29).zone()], [2, 1]);
    }

    #[test]
    fn the_seasons_go_by_the_day() {
        assert_eq!(date(2023, 1, 20).year_day(), 20);
        let seasons = [65, 66, 158, 159, 252, 253, 341, 342].map(Season::of);
        use Season::{Autumn, Spring, Summer, Winter};
        assert_eq!(
            seasons,
            [Winter, Spring, Spring, Summer, Summer, Autumn, Autumn, Winter]
        );
        assert_eq!(
            [31, 32, 350, 200].map(Season::without_winter),
            [Autumn, Spring, Autumn, Summer]
        );
    }
}
