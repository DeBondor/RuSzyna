// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): signalling/shunting.h, signalling/systems/plir9.cpp
//! The cuts which roll off a hump or are flung: what may go, where to, and the list of them (Ir-9 § 11, § 19, annex 1).

use serde::{Deserialize, Serialize};

/// A wagon or a group of them uncoupled to roll on its own: a line of the list of cuts.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cut {
    /// How many.
    pub wagons: i32,
    /// How many of them are loaded.
    pub loaded: i32,
    /// The hand brakes to be manned.
    pub hand_brakes: i32,
    /// To be braked with two skids.
    pub two_skids: bool,
    /// Not to be rolled off or flung.
    pub no_release: bool,
    /// Not to go over the hump: out of the train before its crest.
    pub off_before_crest: bool,
    /// A long wagon: the points are set by hand.
    pub long_wagon: bool,
    /// The gross mass.
    pub gross_tonnes: i32,
    /// The sorting track it runs to. None for one taken out before the crest.
    pub track: Option<i32>,
}

/// A vehicle of a cut, as far as the rules of rolling it off care.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CutVehicle {
    /// With passengers, or a coach of a passenger train.
    pub passengers: bool,
    /// A saloon, a measuring coach, a crane, a snow plough and the like.
    pub special: bool,
    /// An engine which isn't working.
    pub inactive_traction: bool,
    /// Its gross mass.
    pub gross_tonnes: i32,
    /// It or its load is out of gauge.
    pub out_of_gauge: bool,
    /// A piece of over 60 t, or containers of 6 m and more.
    pub heavy_piece: bool,
    /// A heating van, a wagon with a fire, or one which isn't fit to run on its wheels.
    pub heated_or_damaged: bool,
    /// A long load lying on two wagons or more without bolsters.
    pub load_across_wagons: bool,
    /// The mark which forbids flinging and the hump (RID 15).
    pub no_release_mark: bool,
    /// The mark "shunt with care" (RID 13).
    pub caution_mark: bool,
}

impl CutVehicle {
    /// Whether it may never go off on its own, nor anything onto it (§ 11).
    pub(super) fn is_never_released(&self) -> bool {
        self.passengers
            || self.special
            || self.inactive_traction
            || self.gross_tonnes > 120
            || self.out_of_gauge
            || self.heavy_piece
            || self.heated_or_damaged
            || self.load_across_wagons
            || self.no_release_mark
    }
}

/// Where a cut rolls to.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ReleaseTarget {
    /// Towards a train route without protecting points or a derailer.
    pub towards_unprotected_train_route: bool,
    /// People work there.
    pub people_working: bool,
    /// Per mille, falling in the direction of the roll.
    pub gradient: f64,
    /// A siding, which may lie on 3.5 per mille either way.
    pub siding: bool,
    /// A sand drag shorter than 100 m.
    pub short_sand_drag: bool,
    /// A track for repairs.
    pub repair_track: bool,
    /// A track for loading.
    pub loading_track: bool,
    /// Towards a turntable, a traverser, a weighbridge, a building or a gate.
    pub turntable_or_building: bool,
    /// Over a level crossing without barriers or a guard.
    pub unprotected_crossing: bool,
}

impl ReleaseTarget {
    /// Whether the cut may roll there (§ 11, § 19).
    pub(super) fn is_allowed(&self) -> bool {
        let slopes = if self.siding {
            self.gradient.abs() <= 3.5
        } else {
            (-3.5..=2.5).contains(&self.gradient)
        };
        let forbidden = self.towards_unprotected_train_route
            || self.people_working
            || self.short_sand_drag
            || self.repair_track
            || self.loading_track
            || self.turntable_or_building
            || self.unprotected_crossing;
        slopes && !forbidden
    }
}

/// Whether a cut may be flung or rolled off a hump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseVerdict {
    /// It may.
    Allowed,
    /// Only braked by a hand brake, or else by two skids.
    Braked,
    /// It may not.
    Forbidden,
}

/// How wagons go off on their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReleaseWay {
    /// Flung off a moving shunting train.
    Fling,
    /// Rolled off a hump.
    Hump,
}

/// Reads the marks of a cut from left to right.
struct Marks<'a> {
    rest: &'a str,
    cut: Cut,
}

impl Marks<'_> {
    fn eat(&mut self, prefix: &str) -> bool {
        let rest = self.rest.strip_prefix(prefix);
        self.rest = rest.unwrap_or(self.rest);
        rest.is_some()
    }

    /// The number at the start of the rest. None without one; "000" is three marks and not a number.
    fn number(&mut self) -> Option<i32> {
        if !self.rest.starts_with(|digit: char| ('1'..='9').contains(&digit)) {
            return None;
        }
        let end = self.rest.find(|digit: char| !digit.is_ascii_digit());
        let (digits, rest) = self.rest.split_at(end.unwrap_or(self.rest.len()));
        let value = digits.parse().ok()?;
        self.rest = rest;
        Some(value)
    }

    fn add(&mut self, wagons: i32, loaded: bool) {
        self.cut.wagons = self.cut.wagons.saturating_add(wagons);
        if loaded {
            self.cut.loaded = self.cut.loaded.saturating_add(wagons);
        }
    }

    /// Takes the next mark. Nothing: there is none like it.
    fn step(&mut self) -> Option<()> {
        if self.eat("zp") {
            self.cut.off_before_crest = true;
        } else if self.eat("z") {
            self.cut.no_release = true;
        } else if self.eat("dł") {
            self.cut.long_wagon = true;
        } else if self.eat("u") {
            self.cut.two_skids = true;
        } else if self.eat("h") {
            let brakes = self.number().unwrap_or(1);
            self.cut.hand_brakes = self.cut.hand_brakes.saturating_add(brakes);
        } else if self.eat("/") {
            // a loaded wagon with two axles, or so many of them
            let wagons = self.number().unwrap_or(1);
            self.add(wagons, true);
        } else if self.eat("0") {
            let wagons = self.number().unwrap_or(1);
            self.add(wagons, false);
        } else if let Some(wagons) = self.number() {
            self.add(wagons, true);
        } else {
            // wagons of 3, 4, 6 and 8 axles, loaded and empty
            let mark = self.rest.chars().next()?;
            let loaded = match mark {
                'N' | 'X' | 'M' | 'T' => true,
                'Y' | 'V' | 'v' | 'P' | 'G' => false,
                _ => return None,
            };
            self.rest = &self.rest[mark.len_utf8()..];
            self.add(1, loaded);
        }
        Some(())
    }
}

/// A line of the list: the marks, the gross mass, and the sorting track if it goes to one.
pub(super) fn read(line: &str) -> Option<Cut> {
    let words: Vec<&str> = line.split(' ').filter(|word| !word.is_empty()).collect();
    let (marks, mass, track) = match words[..] {
        [marks, mass] => (marks, mass, None),
        [marks, mass, track] => (marks, mass, Some(track)),
        _ => return None,
    };
    // the original takes no plus before a number
    let whole = |word: &str| word.parse::<i32>().ok().filter(|_| !word.starts_with('+'));
    let mut reader = Marks {
        rest: marks,
        cut: Cut::default(),
    };
    while !reader.rest.is_empty() {
        reader.step()?;
    }
    if reader.cut.wagons == 0 {
        return None;
    }
    Some(Cut {
        gross_tonnes: whole(mass)?,
        track: match track {
            Some(track) => Some(whole(track)?),
            None => None,
        },
        ..reader.cut
    })
}
