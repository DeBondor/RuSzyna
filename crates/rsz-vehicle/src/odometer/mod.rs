// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/odometer.cpp, vehicle/odometer.h
//! The odometers of the vehicles, kept between the sessions in the player's folder.
//!
//! The state itself ([`Odometer`]) is in the physics of a vehicle. Here is the store which outlives the session: a text
//! file with a line for every vehicle, in the format of the original, so that a player can take his file along.

pub mod file;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::fmt;

pub use file::{SaveError, Saved, save};
use rsz_physics::cab::state::{Odometer, OdometerSource};

/// How many days a state stays in the file with its vehicle not run, unless the player sets another number.
pub const EXPIRY: i32 = 365;

/// The start of the line which gives the day the states after it were last updated.
const STAMP: &str = "# updated ";

/// The longest name of a vehicle taken from a file or kept, in bytes.
const LONGEST_NAME: usize = 1024;

/// A day of the calendar, UTC, as the number of days since 1970-01-01.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Day(pub i32);

impl Day {
    /// The day of a date, `None` when the calendar has no such one.
    pub fn of(year: i32, month: u32, day: u32) -> Option<Self> {
        let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
        let length = match month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if leap => 29,
            2 => 28,
            _ => return None,
        };
        if !(0..=9999).contains(&year) || day == 0 || day > length {
            return None;
        }
        // years counted from March, so the leap day ends one
        let shifted = if month <= 2 { year - 1 } else { year };
        let era = shifted.div_euclid(400);
        let year_of_era = shifted.rem_euclid(400);
        let from_march = (month as i32 + 9) % 12;
        let day_of_year = (153 * from_march + 2) / 5 + day as i32 - 1;
        let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
        Some(Self(era * 146_097 + day_of_era - 719_468))
    }

    /// The day of a moment given in seconds since 1970-01-01 00:00 UTC, as the clock of the computer tells it.
    pub fn of_unix_time(seconds: i64) -> Self {
        let days = seconds.div_euclid(86_400);
        Self(days.clamp(-719_468, 2_932_896) as i32)
    }

    /// The date of it: year, month, day.
    pub fn date(self) -> (i32, u32, u32) {
        let shifted = i64::from(self.0) + 719_468;
        let era = shifted.div_euclid(146_097);
        let day_of_era = shifted.rem_euclid(146_097);
        let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
        let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
        let from_march = (5 * day_of_year + 2) / 153;
        let day = day_of_year - (153 * from_march + 2) / 5 + 1;
        let month = if from_march < 10 {
            from_march + 3
        } else {
            from_march - 9
        };
        let year = year_of_era + era * 400 + i64::from(month <= 2);
        (year as i32, month as u32, day as u32)
    }

    /// The day a stamp line gives, `None` for a malformed one.
    fn parse(text: &str) -> Option<Self> {
        let bytes = text.as_bytes();
        if bytes.len() != 10 || bytes[4] != b'-' || bytes[7] != b'-' {
            return None;
        }
        let number = |range: std::ops::Range<usize>| -> Option<u32> {
            let digits = bytes.get(range)?;
            digits.iter().try_fold(0u32, |sum, digit| {
                digit.is_ascii_digit().then(|| sum * 10 + u32::from(digit - b'0'))
            })
        };
        Self::of(number(0..4)? as i32, number(5..7)?, number(8..10)?)
    }
}

impl fmt::Display for Day {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (year, month, day) = self.date();
        write!(formatter, "{year:04}-{month:02}-{day:02}")
    }
}

/// What is kept of a vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    km: f64,
    /// Counted from a made up state, so a known one replaces it, whatever it says.
    guessed: bool,
    updated: Day,
}

impl State {
    /// Whether this state is to replace another one of the same vehicle.
    fn is_newer_than(&self, other: &Self) -> bool {
        if self.guessed == other.guessed {
            self.km > other.km
        } else {
            other.guessed
        }
    }
}

/// The states of the odometers of all vehicles the player has run.
#[derive(Clone, Debug, Default)]
pub struct Store {
    states: BTreeMap<String, State>,
    /// The latest day in what was read; states expire counted from it, not from a clock that may be wrong.
    read_latest: Option<Day>,
    modified: bool,
    unconfirmed: bool,
}

/// Whether a text can be a state: finite and not below zero.
fn is_valid(km: f64) -> bool {
    km.is_finite() && km >= 0.0
}

/// The number making up all of a text, blanks round it aside.
fn number(text: &str) -> Option<f64> {
    let km: f64 = text.trim_matches([' ', '\t', '\r', '\n']).parse().ok()?;
    is_valid(km).then_some(km)
}

impl Store {
    /// Takes the states of a text in; returns how many. Malformed lines are skipped, a later line of a vehicle replaces
    /// an earlier one. States before the first stamp count as updated `today`, for files of the builds without stamps.
    pub fn read(&mut self, text: &str, today: Day) -> usize {
        let mut count = 0;
        let mut stamp = today;
        for line in text.split('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if let Some(day) = line.strip_prefix(STAMP) {
                // a malformed stamp must not make the states after it expire; one in the future is kept as it is, or
                // a session with a clock set back would lose them later
                stamp = Day::parse(day.trim_end_matches([' ', '\t'])).unwrap_or(today);
            }
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((km, name)) = line.split_once([' ', '\t']) else {
                continue;
            };
            let (guessed, km) = match km.strip_prefix('~') {
                Some(rest) => (true, rest),
                None => (false, km),
            };
            let Some(km) = number(km) else {
                continue;
            };
            if name.is_empty() || name.len() > LONGEST_NAME || name.contains('\r') {
                continue;
            }
            self.states.insert(
                name.to_owned(),
                State {
                    km,
                    guessed,
                    updated: stamp,
                },
            );
            self.read_latest = Some(self.read_latest.map_or(stamp, |latest| latest.max(stamp)));
            count += 1;
        }
        count
    }

    /// The text of the file: the states grouped by the day, the oldest first, by the name in a group.
    pub fn write(&self) -> String {
        use fmt::Write as _;
        let mut text = String::from(
            "# odometer states of the vehicles: <km> <vehicle name>, ~<km> for one counted from a made up state\n\
             # the states after a line \"# updated <yyyy-mm-dd>\" were last updated on that day (UTC)\n",
        );
        let mut entries: Vec<_> = self.states.iter().collect();
        entries.sort_by_key(|(_, state)| state.updated);
        let mut group = None;
        for (name, state) in entries {
            if group != Some(state.updated) {
                group = Some(state.updated);
                // writing to a string cannot fail
                let _ = writeln!(text, "{STAMP}{}", state.updated);
            }
            let guessed = if state.guessed { "~" } else { "" };
            let _ = writeln!(text, "{guessed}{:.4} {name}", state.km);
        }
        text
    }

    /// The state of a vehicle \[km\].
    pub fn find(&self, vehicle: &str) -> Option<f64> {
        self.states.get(vehicle).map(|state| state.km)
    }

    /// Whether the state of a vehicle is counted from a made up one.
    pub fn is_guessed(&self, vehicle: &str) -> bool {
        self.states.get(vehicle).is_some_and(|state| state.guessed)
    }

    /// The day the state of a vehicle was last updated.
    pub fn updated(&self, vehicle: &str) -> Option<Day> {
        self.states.get(vehicle).map(|state| state.updated)
    }

    /// How many vehicles there are.
    pub fn len(&self) -> usize {
        self.states.len()
    }

    /// Whether there is no vehicle.
    pub fn is_empty(&self) -> bool {
        self.states.is_empty()
    }

    /// Whether something was recorded since the last save.
    pub fn is_modified(&self) -> bool {
        self.modified
    }

    /// Takes the state of a vehicle over when it is newer: known instead of made up, else the larger one. A vehicle not
    /// in the store gets in once it has run.
    pub fn record(&mut self, vehicle: &str, odometer: &Odometer, today: Day) {
        if vehicle.is_empty()
            || vehicle.len() > LONGEST_NAME
            || vehicle.contains(['\n', '\r'])
            || !is_valid(odometer.km)
        {
            return;
        }
        let recorded = State {
            km: odometer.km,
            guessed: odometer.source == OdometerSource::Guessed,
            updated: today,
        };
        match self.states.get_mut(vehicle) {
            None => {
                if !odometer.moved() {
                    return;
                }
                self.states.insert(vehicle.to_owned(), recorded);
            }
            Some(state) => {
                if !recorded.is_newer_than(state) {
                    return;
                }
                // a clock set back doesn't move the day back
                *state = State {
                    updated: state.updated.max(today),
                    ..recorded
                };
            }
        }
        self.modified = true;
    }

    /// Takes over what is newer in another store; of the days the later one stays.
    pub fn merge(&mut self, other: &Self) {
        for (name, theirs) in &other.states {
            match self.states.get_mut(name) {
                None => {
                    self.states.insert(name.clone(), *theirs);
                }
                Some(mine) => {
                    let updated = mine.updated.max(theirs.updated);
                    if theirs.is_newer_than(mine) {
                        *mine = *theirs;
                    }
                    mine.updated = updated;
                }
            }
        }
    }

    /// Drops the states not updated for more than so many days, 0 or less keeps them all; returns how many went.
    pub fn expire(&mut self, today: Day, period: i32) -> usize {
        if period <= 0 {
            return 0;
        }
        // not from a later today alone: a clock set forward, or the first save after a break, doesn't drop every state
        // not run in this session
        let since = self.read_latest.map_or(today, |latest| latest.min(today));
        let before = self.states.len();
        self.states
            .retain(|_, state| i64::from(since.0) - i64::from(state.updated.0) <= i64::from(period));
        before - self.states.len()
    }

    /// Whether this store has all states of the other one, the same or newer.
    fn holds(&self, other: &Self) -> bool {
        other.states.iter().all(|(name, theirs)| {
            self.states
                .get(name)
                .is_some_and(|mine| !theirs.is_newer_than(mine))
        })
    }
}

/// Whether the odometer of a vehicle is worth keeping: it has a cab of a driver, or a cab shows it.
pub fn is_kept(has_cab: bool, odometer: &Odometer) -> bool {
    has_cab || odometer.shown || odometer.source == OdometerSource::Counter
}

/// The state read from a file the screens in Python kept: a number and nothing else.
pub fn read_legacy(text: &str) -> Option<f64> {
    number(text)
}

/// The files the screens in Python could have kept the state of a vehicle in, relative to the folder of the vehicle and
/// to that of the scripts.
pub fn legacy_files(vehicle: &str) -> LegacyFiles {
    // a part of the name of a file, not a path
    if vehicle.contains(['/', '\\', ':', '\0']) {
        return LegacyFiles {
            in_vehicle_folder: None,
            in_scripts: None,
        };
    }
    // the renderers of the units drop the letter of the car, the file is the unit's
    let mut unit = vehicle.to_owned();
    unit.pop();
    let of = |name: &str| format!("kilometry/{name}_przebieg.txt");
    LegacyFiles {
        in_vehicle_folder: (!unit.is_empty()).then(|| of(&unit)),
        in_scripts: (!vehicle.is_empty()).then(|| of(vehicle)),
    }
}

/// Where the screens in Python kept a state; the first of the two that is there counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LegacyFiles {
    /// In the folder of the vehicle.
    pub in_vehicle_folder: Option<String>,
    /// In the folder of the scripts.
    pub in_scripts: Option<String>,
}

/// The name of the unit a car is of: its name without the letters of the car, one or two after a digit, which stand before the
/// number of the overhaul if there is one (`EN57-2062RA'21`). Any other name stays as it is.
pub fn unit_name(vehicle: &str) -> String {
    let name = vehicle.as_bytes();
    let before = |end: usize, is: fn(&u8) -> bool| {
        name[..end]
            .iter()
            .rposition(|byte| !is(byte))
            .map_or(0, |last| last + 1)
    };
    let overhaul = before(name.len(), u8::is_ascii_digit);
    let end = if overhaul < name.len() && overhaul > 0 && name[overhaul - 1] == b'\'' {
        overhaul - 1
    } else {
        name.len()
    };
    let begin = before(end, u8::is_ascii_alphabetic);
    let is_car = (1..=2).contains(&(end - begin)) && begin > 0 && name[begin - 1].is_ascii_digit();
    if is_car {
        // the letters cut out are of ASCII, and so the rest is whole
        format!("{}{}", &vehicle[..begin], &vehicle[end..])
    } else {
        vehicle.to_owned()
    }
}

/// The made up state of a vehicle \[km\], always the same for the same name, and for all the cars of a unit.
pub fn guessed_state(vehicle: &str) -> f64 {
    name_state(&unit_name(vehicle))
}

/// The made up state a saved one was counted from. Before the cars of a unit shared one it was made up of the whole name of the
/// car: of the two it is the larger one the saved one can have been counted from, for vehicles run less than they start with.
fn saved_guess(vehicle: &str, saved: f64) -> f64 {
    let (unit, car) = (guessed_state(vehicle), name_state(vehicle));
    let larger = unit.max(car);
    saved.min(if larger <= saved { larger } else { unit.min(car) })
}

/// The made up state of a name \[km\].
fn name_state(name: &str) -> f64 {
    let hash = name.bytes().fold(14_695_981_039_346_656_037u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211)
    });
    10_000.0 + (hash % 490_000) as f64
}

/// An odometer which starts the session at a state.
pub fn started(km: f64, source: OdometerSource) -> Odometer {
    Odometer {
        km,
        start: km,
        source,
        guess: km,
        shown: false,
    }
}

/// The odometer a vehicle starts the session with: as saved, else as the screens in Python kept it (`legacy`), else made
/// up.
pub fn starting_state(store: &Store, vehicle: &str, legacy: Option<f64>) -> Odometer {
    match (store.find(vehicle), legacy) {
        (Some(saved), _) if store.is_guessed(vehicle) => Odometer {
            // it ran with a made up state before a cab with a known one loaded it; that part of it stays replaceable
            guess: saved_guess(vehicle, saved),
            ..started(saved, OdometerSource::Guessed)
        },
        (Some(saved), _) => started(saved, OdometerSource::Saved),
        (None, Some(legacy)) => started(legacy, OdometerSource::Legacy),
        (None, None) => started(guessed_state(vehicle), OdometerSource::Guessed),
    }
}

/// The state the counter of a cab starts at \[km\], from the offset and the scale of its gauge.
pub fn counter_seed(offset: f32, scale: f32) -> Option<f64> {
    if offset == 0.0 || scale == 0.0 {
        return None;
    }
    let km = f64::from(offset) / f64::from(scale);
    is_valid(km).then_some(km)
}

/// Puts the state the counter of a cab starts at in place of a made up one; what the vehicle has run stays.
pub fn seed(odometer: &mut Odometer, km: f64) {
    if odometer.source != OdometerSource::Guessed || !is_valid(km) {
        return;
    }
    let shift = km - odometer.guess;
    odometer.km += shift;
    odometer.start += shift;
    odometer.guess = km;
    odometer.source = OdometerSource::Counter;
}
