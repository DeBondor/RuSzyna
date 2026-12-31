// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): signalling/signallingsystem.h, signalling/signallingsystem.cpp, signalling/edition.h
//! The signalling system of a country.

use super::indication::{Aspect, Head, Indication, Intent, Lamps, ShuntOrder};
use super::polish::PolishSignals;

/// A day: the year, the month and the day of the month.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Day(pub i32, pub u8, pub u8);

/// The aspects of the signals of a country, what they mean, and which of them a signal shows for what is asked of it. All
/// else speaks to the signals only through this.
pub trait SignallingSystem: Send + Sync {
    /// The name by which sceneries know it: `pl.ie1`. The editions of one instruction share it.
    fn id(&self) -> &str;

    /// The first day the edition of the instruction is in force.
    fn valid_from(&self) -> Day;

    /// The last day it was in force. Nothing while it still is.
    fn valid_to(&self) -> Option<Day> {
        None
    }

    /// Whether the head can show the aspect of the name, by its lamps, its stripes, its arms and its kind.
    fn can_show(&self, name: &str, head: &Head) -> bool;

    /// What the aspect means on this head.
    fn interpret(&self, shown: &Aspect, head: &Head) -> Indication;

    /// The aspect the head shows for what is asked, with the indication of the next signal on the route where the head
    /// depends on it. Nothing where the head can't show it at all: it then stays at what it showed.
    fn compose(&self, asked: &Intent, next: Option<&Indication>, head: &Head) -> Option<Aspect>;

    /// The aspect a warning disc or a repeater shows for the indication of the signal it tells of.
    fn repeat(&self, repeated: &Indication, head: &Head) -> Aspect;

    /// What a dark or a doubtful head means.
    fn dark(&self, head: &Head) -> Indication;

    /// The lamps of a head which shows the aspect.
    fn lamps_of(&self, shown: &Aspect, head: &Head) -> Lamps;

    /// The order which the hand signal of the name gives.
    fn hand_signal(&self, name: &str) -> Option<ShuntOrder>;

    /// The hand signal for the order. Nothing where the system has none, and the order goes by radio.
    fn hand_signal_of(&self, order: ShuntOrder) -> Option<&'static str>;
}

/// Of the editions, the one of the system in force on the day: the newest one which has begun and hasn't ended. With none in
/// force the newest one which has begun, and for a day before them all the oldest one.
pub fn edition_on<'a>(
    editions: &[&'a dyn SignallingSystem],
    id: &str,
    day: Day,
) -> Option<&'a dyn SignallingSystem> {
    let ours = editions.iter().copied().filter(|edition| edition.id() == id);
    in_force_on(ours, day, |edition| (edition.valid_from(), edition.valid_to()))
}

/// The same choice for any other instruction: of its editions, with the first and the last day each is in force.
pub fn in_force_on<T: Copy>(
    editions: impl Iterator<Item = T> + Clone,
    day: Day,
    days: impl Fn(&T) -> (Day, Option<Day>),
) -> Option<T> {
    // of those of one day the first counts
    let newest = |a: T, b: T| if days(&b).0 > days(&a).0 { b } else { a };
    let begun = || editions.clone().filter(|edition| days(edition).0 <= day);
    begun()
        .filter(|edition| days(edition).1.is_none_or(|to| day <= to))
        .reduce(newest)
        .or_else(|| begun().reduce(newest))
        .or_else(|| editions.clone().min_by_key(|edition| days(edition).0))
}

/// The system of the name, in the edition of the day of the scenery.
pub fn system_on(id: &str, day: Day) -> Option<&'static dyn SignallingSystem> {
    edition_on(&[&PolishSignals], id, day)
}

/// The system of the name, in its newest edition.
pub fn system(id: &str) -> Option<&'static dyn SignallingSystem> {
    system_on(id, Day(i32::MAX, 12, 31))
}

#[cfg(test)]
mod tests;
