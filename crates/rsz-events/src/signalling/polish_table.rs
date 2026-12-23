// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): signalling/systems/plie1.cpp
//! The aspects of the Polish signals, and which head can show them.

use super::indication::{Head, LampState, SignalKind};

/// The speed an aspect gives from the signal on, from the highest to the lowest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum SpeedClass {
    Line,
    V100,
    V60,
    V40,
}

impl SpeedClass {
    pub const ALL: [Self; 4] = [Self::Line, Self::V100, Self::V60, Self::V40];

    pub fn speed(self) -> i32 {
        match self {
            Self::Line => 0,
            Self::V100 => 100,
            Self::V60 => 60,
            Self::V40 => 40,
        }
    }
}

/// The columns of annex 1 of the instruction: what an aspect tells of the next signal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Column {
    Line,
    V100,
    V40Or60,
    Stop,
    /// It isn't at stop, and its speed isn't told (§ 19). Never asked for, so never composed.
    Proceed,
}

impl Column {
    /// Those which are asked for, from the most permissive one.
    pub const ASKED: [Self; 4] = [Self::Line, Self::V100, Self::V40Or60, Self::Stop];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Family {
    /// S1, Sr1.
    Stop,
    /// S1a.
    AbsoluteStop,
    /// S2 to S13a.
    Main,
    /// Sr2, Sr3.
    Arm,
    /// Sz.
    Substitute,
    /// Ms2, M2.
    ShuntingPermitted,
    /// Ms1, M1.
    ShuntingForbidden,
    /// Os, Od, Ot, On.
    Distant,
    /// Sp.
    Repeater,
    /// Osp.
    Crossing,
    /// Z.
    Blocking,
    /// Rt.
    Hump,
}

/// A lamp by its colour and place. On a head with one lamp of the colour the upper and the lower one are the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Role {
    Red,
    LowerRed,
    /// The lowest one: that is the one lit alone on the old heads with two.
    Green,
    UpperGreen,
    UpperOrange,
    LowerOrange,
    White,
    LowerWhite,
    Blue,
}

impl Role {
    /// Its place among the lamps of the head.
    pub fn place(self, lamps: &str) -> Option<usize> {
        match self {
            Self::Red => lamps.find('c'),
            Self::LowerRed => lamps.rfind('c'),
            Self::Green => lamps.rfind('z'),
            Self::UpperGreen => lamps.find('z'),
            Self::UpperOrange => lamps.find('p'),
            Self::LowerOrange => lamps.rfind('p'),
            Self::White => lamps.find('b'),
            Self::LowerWhite => lamps.rfind('b'),
            Self::Blue => lamps.find('n'),
        }
    }
}

#[derive(Debug)]
pub(super) struct AspectSpec {
    pub name: &'static str,
    pub family: Family,
    pub speed: SpeedClass,
    pub column: Column,
    pub lamps: &'static [(Role, LampState)],
    /// The stripe it lights.
    pub stripe: Option<char>,
    /// The arms a semaphore needs for it, or the positions of a shaped disc.
    pub arms: u8,
}

const fn spec(
    name: &'static str,
    family: Family,
    speed: SpeedClass,
    column: Column,
    lamps: &'static [(Role, LampState)],
) -> AspectSpec {
    AspectSpec {
        name,
        family,
        speed,
        column,
        lamps,
        stripe: None,
        arms: 0,
    }
}

impl AspectSpec {
    const fn stripe(mut self, stripe: char) -> Self {
        self.stripe = Some(stripe);
        self
    }

    const fn arms(mut self, arms: u8) -> Self {
        self.arms = arms;
        self
    }
}

use Column as C;
use Family as F;
use Role::*;
use SpeedClass as V;

const ON: LampState = LampState::On;
const BLINK: LampState = LampState::Blinking;

/// The pairs of lamps of the aspects which give a speed below that of the line.
const GREEN: &[(Role, LampState)] = &[(Green, ON), (LowerOrange, ON)];
const GREEN_BLINKS: &[(Role, LampState)] = &[(Green, BLINK), (LowerOrange, ON)];
const ORANGE_BLINKS: &[(Role, LampState)] = &[(UpperOrange, BLINK), (LowerOrange, ON)];
const ORANGE: &[(Role, LampState)] = &[(UpperOrange, ON), (LowerOrange, ON)];

/// In the order in which one is chosen from those of the same meaning.
pub(super) static TABLE: [AspectSpec; 53] = [
    spec("S1", F::Stop, V::Line, C::Stop, &[(Red, ON)]),
    spec("S2", F::Main, V::Line, C::Line, &[(Green, ON)]),
    spec("S3", F::Main, V::Line, C::V100, &[(Green, BLINK)]),
    spec("S4", F::Main, V::Line, C::V40Or60, &[(UpperOrange, BLINK)]),
    spec("S5", F::Main, V::Line, C::Stop, &[(UpperOrange, ON)]),
    spec("S6", F::Main, V::V100, C::Line, GREEN).stripe('z'),
    spec("S7", F::Main, V::V100, C::V100, GREEN_BLINKS).stripe('z'),
    spec("S8", F::Main, V::V100, C::V40Or60, ORANGE_BLINKS).stripe('z'),
    spec("S9", F::Main, V::V100, C::Stop, ORANGE).stripe('z'),
    spec("S10", F::Main, V::V40, C::Line, GREEN),
    spec("S11", F::Main, V::V40, C::V100, GREEN_BLINKS),
    spec("S12", F::Main, V::V40, C::V40Or60, ORANGE_BLINKS),
    spec("S13", F::Main, V::V40, C::Stop, ORANGE),
    spec("S10a", F::Main, V::V60, C::Line, GREEN).stripe('p'),
    spec("S11a", F::Main, V::V60, C::V100, GREEN_BLINKS).stripe('p'),
    spec("S12a", F::Main, V::V60, C::V40Or60, ORANGE_BLINKS).stripe('p'),
    spec("S13a", F::Main, V::V60, C::Stop, ORANGE).stripe('p'),
    spec("Sz", F::Substitute, V::V40, C::Line, &[(Red, ON), (White, BLINK)]),
    spec("Ms1", F::ShuntingForbidden, V::Line, C::Stop, &[(Blue, ON)]),
    spec("Ms2", F::ShuntingPermitted, V::Line, C::Line, &[(White, ON)]),
    spec("Sr1", F::Stop, V::Line, C::Stop, &[(Red, ON)]).arms(1),
    spec("Sr2", F::Arm, V::Line, C::Line, &[(Green, ON)]).arms(1),
    spec("Sr3", F::Arm, V::V40, C::Line, GREEN).arms(2),
    spec("Os1", F::Distant, V::Line, C::Stop, &[(UpperOrange, ON)]),
    spec("Os2", F::Distant, V::Line, C::Line, &[(Green, ON)]),
    spec("Os3", F::Distant, V::Line, C::V100, &[(Green, BLINK)]),
    spec("Os4", F::Distant, V::Line, C::V40Or60, &[(UpperOrange, BLINK)]),
    spec(
        "Sp1",
        F::Repeater,
        V::Line,
        C::Stop,
        &[(UpperOrange, ON), (White, ON)],
    ),
    spec("Sp2", F::Repeater, V::Line, C::Line, &[(Green, ON), (White, ON)]),
    spec(
        "Sp3",
        F::Repeater,
        V::Line,
        C::V100,
        &[(Green, BLINK), (White, ON)],
    ),
    spec(
        "Sp4",
        F::Repeater,
        V::Line,
        C::V40Or60,
        &[(UpperOrange, BLINK), (White, ON)],
    ),
    // § 18: no passing at stop before a tunnel
    spec(
        "S1a",
        F::AbsoluteStop,
        V::Line,
        C::Stop,
        &[(Red, ON), (LowerRed, BLINK)],
    ),
    // § 19: the old aspects, allowed until they are revoked. None is composed: the first tells a column nobody asks for, the
    // others need more lamps than the aspect of today which means the same
    spec(
        "S-odw1",
        F::Main,
        V::V40,
        C::Proceed,
        &[(UpperGreen, ON), (Green, ON)],
    ),
    spec(
        "S-odw2",
        F::Main,
        V::Line,
        C::V40Or60,
        &[(UpperOrange, ON), (Green, ON)],
    ),
    spec(
        "Os-odw",
        F::Distant,
        V::Line,
        C::V40Or60,
        &[(UpperOrange, ON), (Green, ON)],
    ),
    spec(
        "Sp-odw",
        F::Repeater,
        V::Line,
        C::V40Or60,
        &[(UpperOrange, ON), (White, ON), (Green, ON)],
    ),
    // § 6: the shaped warning discs. Od2 tells of Sr2 or Sr3, which is read as a lower speed (Ir-1 § 64)
    spec("Od1", F::Distant, V::Line, C::Stop, &[]).arms(1),
    spec("Od2", F::Distant, V::Line, C::V40Or60, &[]).arms(1),
    spec("Ot1", F::Distant, V::Line, C::Stop, &[]).arms(2),
    spec("Ot2", F::Distant, V::Line, C::Line, &[]).arms(2),
    spec("Ot3", F::Distant, V::Line, C::V40Or60, &[]).arms(2),
    // the one which can't move: be able to stop before the signal, whatever it shows
    spec("On", F::Distant, V::Line, C::Stop, &[]),
    // § 7: the warning disc of a level crossing
    spec(
        "Osp1",
        F::Crossing,
        V::Line,
        C::Stop,
        &[(UpperOrange, ON), (LowerOrange, ON)],
    ),
    spec(
        "Osp2",
        F::Crossing,
        V::Line,
        C::Line,
        &[(White, ON), (LowerWhite, ON)],
    ),
    // § 8: the shaped shunting disc
    spec("M1", F::ShuntingForbidden, V::Line, C::Stop, &[]),
    spec("M2", F::ShuntingPermitted, V::Line, C::Line, &[]).arms(1),
    // § 10: Z2 lets the shunting go, and a train together with a signal at proceed
    spec("Z1", F::Blocking, V::Line, C::Stop, &[]),
    spec("Z2", F::Blocking, V::Line, C::Line, &[]).arms(1),
    // § 8: the disc at a hump. Rt4 and Rt5 are only shown with lights, whose rows belong to the model
    spec("Rt1", F::Hump, V::Line, C::Stop, &[]).arms(1),
    spec("Rt2", F::Hump, V::Line, C::Line, &[]).arms(1),
    spec("Rt3", F::Hump, V::Line, C::Line, &[]).arms(1),
    spec("Rt4", F::Hump, V::Line, C::Line, &[]),
    spec("Rt5", F::Hump, V::Line, C::Line, &[]),
];

impl AspectSpec {
    pub fn named(name: &str) -> Option<&'static Self> {
        TABLE.iter().find(|spec| spec.name == name)
    }

    /// The first aspect of the meaning which the head can show.
    fn of(family: Family, speed: SpeedClass, column: Column, head: &Head) -> Option<&'static Self> {
        TABLE.iter().find(|spec| {
            spec.family == family && spec.speed == speed && spec.column == column && spec.fits(head)
        })
    }

    /// The first aspect the head can show, from the one asked for towards those which allow less: they are always safe.
    pub fn best(family: Family, speed: SpeedClass, column: Column, head: &Head) -> Option<&'static Self> {
        let speeds = V::ALL.into_iter().filter(|other| *other >= speed);
        let columns = || C::ASKED.into_iter().filter(|other| *other >= column);
        speeds
            .flat_map(|speed| columns().map(move |column| (speed, column)))
            .find_map(|(speed, column)| Self::of(family, speed, column, head))
    }

    fn has_lamps(&self, head: &Head) -> bool {
        let lamps = lamps_of(head);
        let mut places = Vec::with_capacity(self.lamps.len());
        for (role, _) in self.lamps {
            match role.place(&lamps) {
                // two lamps of one colour need two places
                Some(place) if !places.contains(&place) => places.push(place),
                _ => return false,
            }
        }
        self.stripe.is_none_or(|stripe| head.stripes.contains(stripe))
    }

    /// Whether the head is of the kind which shows the aspects of this family.
    fn fits_kind(&self, head: &Head) -> bool {
        use SignalKind as Kind;
        match self.family {
            F::Distant => head.kind == Kind::Distant,
            F::Repeater => head.kind == Kind::Repeater,
            F::ShuntingForbidden => head.kind == Kind::Shunting,
            F::ShuntingPermitted => head.kind == Kind::Shunting || (head.kind == Kind::Main && head.shunting),
            F::AbsoluteStop => head.kind == Kind::Block,
            F::Crossing => head.kind == Kind::Crossing,
            F::Blocking => head.kind == Kind::Blocking,
            F::Hump => head.kind == Kind::Hump,
            F::Stop | F::Main | F::Arm | F::Substitute => matches!(head.kind, Kind::Main | Kind::Block),
        }
    }

    /// Whether the head can show it.
    pub fn fits(&self, head: &Head) -> bool {
        if !self.fits_kind(head) {
            return false;
        }
        match self.family {
            // with lights it shows all, a shaped one the first three
            F::Hump => head.arms == 0 || self.arms > 0,
            // a disc which moves shows its positions, one which can't only the most restrictive one
            F::Blocking | F::ShuntingForbidden | F::ShuntingPermitted
                if self.family == F::Blocking || self.lamps.is_empty() =>
            {
                head.lamps.is_empty() && self.arms <= head.arms
            }
            // by its white lamp, on a head with lights, alone, or on a semaphore
            F::Substitute => White.place(&lamps_of(head)).is_some(),
            F::Distant if self.arms > 0 || head.arms > 0 => self.arms == head.arms,
            _ if head.arms > 0 => self.arms > 0 && self.arms <= head.arms,
            _ if self.lamps.is_empty() => head.lamps.is_empty() && self.arms == 0,
            _ => self.arms == 0 && self.has_lamps(head),
        }
    }
}

/// The letters of the lamps of a head without the places which have none. The letters of other systems don't count.
pub(super) fn lamps_of(head: &Head) -> String {
    head.lamps
        .chars()
        .filter(|lamp| *lamp != 'x')
        .map(|lamp| if lamp.is_ascii() { lamp } else { '?' })
        .collect()
}
