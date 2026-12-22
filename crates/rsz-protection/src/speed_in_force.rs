// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): signalling/indication.h, signalling/signallingsystem.cpp
//! The speed in force for a train: of the track, the restrictions along its route, the signal it passed last and the
//! timetable. What the signals show and mean isn't here.

use serde::{Deserialize, Serialize};

/// A speed a signal or a restriction gives.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SpeedLimit {
    /// The highest speed the train is allowed on the line.
    #[default]
    Line,
    /// \[km/h\]
    Kmh(i32),
}

impl SpeedLimit {
    /// The lower of two speeds; the line speed is higher than any number.
    pub fn lower(self, other: Self) -> Self {
        match (self, other) {
            (Self::Line, limit) | (limit, Self::Line) => limit,
            (Self::Kmh(a), Self::Kmh(b)) => Self::Kmh(a.min(b)),
        }
    }
}

/// What the restriction of the speed is, of the kinds of a country.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum RestrictionKind {
    /// The speed of the line from a place on (Ie-1 W27a).
    LineSpeed,
    /// A permanent restriction (Ie-1 W8 and W9).
    #[default]
    PermanentWarning,
    /// A temporary one (Ie-1 D6 and W14, the written order "O").
    TemporaryWarning,
    /// A level crossing whose warning devices don't work (Ie-1 Osp1), until the head passes it: [`Release::Head`].
    Crossing,
}

/// Whose passing ends a restriction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Release {
    /// The end of the train.
    #[default]
    Tail,
    /// The head (Ie-1 W9 and W14 with the letter C).
    Head,
}

/// A restriction of the speed along the route of a train: the places \[m\] are along that route.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrackRestriction {
    /// \[km/h\]
    pub speed: i32,
    /// Where it starts.
    pub from: f64,
    /// Where it ends, for the head; for the end of the train with [`Release::Tail`].
    pub to: f64,
    /// Where it is announced (Ie-1 W8, D6).
    pub announce: Option<f64>,
    /// What it is of.
    pub kind: RestrictionKind,
    /// Whose passing ends it.
    pub release: Release,
}

impl TrackRestriction {
    /// In force for a train whose head is at `head` \[m\], `length` \[m\] long.
    pub fn holds(&self, head: f64, length: f64) -> bool {
        let end = match self.release {
            Release::Head => head,
            Release::Tail => head - length,
        };
        head >= self.from && end < self.to
    }
}

/// The speed in force for a train whose head is at `head` \[m\], `length` \[m\] long: the lowest of the track, the
/// restrictions holding there, the signal passed last and the timetable.
pub fn speed_in_force(
    track: SpeedLimit,
    restrictions: &[TrackRestriction],
    head: f64,
    length: f64,
    signal: SpeedLimit,
    timetable: SpeedLimit,
) -> SpeedLimit {
    restrictions
        .iter()
        .filter(|restriction| restriction.holds(head, length))
        .fold(track.lower(signal).lower(timetable), |limit, restriction| {
            limit.lower(SpeedLimit::Kmh(restriction.speed))
        })
}

#[cfg(test)]
mod tests {
    use super::SpeedLimit::{Kmh, Line};
    use super::*;

    fn restriction(speed: i32, from: f64, to: f64) -> TrackRestriction {
        TrackRestriction {
            speed,
            from,
            to,
            ..TrackRestriction::default()
        }
    }

    #[test]
    fn the_lower_of_two_speeds_the_line_speed_above_any_number() {
        assert_eq!(Line.lower(Kmh(40)), Kmh(40));
        assert_eq!(Kmh(60).lower(Line), Kmh(60));
        assert_eq!(Kmh(60).lower(Kmh(40)), Kmh(40));
        assert_eq!(Line.lower(Line), Line);
    }

    #[test]
    fn a_restriction_holds_until_the_end_of_the_train_leaves_it_or_the_head_with_the_letter_c() {
        let tail = restriction(60, 100.0, 200.0);
        let length = 50.0;
        assert!(!tail.holds(99.0, length));
        assert!(tail.holds(100.0, length));
        // the end of the train at 190 m
        assert!(tail.holds(240.0, length));
        assert!(!tail.holds(250.0, length));
        let head = TrackRestriction {
            release: Release::Head,
            ..tail
        };
        assert!(head.holds(199.0, length));
        assert!(!head.holds(200.0, length));
    }

    #[test]
    fn the_lowest_of_the_track_the_restrictions_the_signal_and_the_timetable() {
        let restrictions = [restriction(60, 100.0, 200.0), restriction(80, 150.0, 400.0)];
        let at = |head, timetable| speed_in_force(Kmh(120), &restrictions, head, 100.0, Kmh(100), timetable);
        assert_eq!(at(50.0, Line), Kmh(100));
        assert_eq!(at(160.0, Line), Kmh(60));
        assert_eq!(at(350.0, Line), Kmh(80));
        assert_eq!(at(600.0, Kmh(90)), Kmh(90));
        assert_eq!(speed_in_force(Line, &[], 0.0, 100.0, Line, Line), Line);
    }

    #[test]
    fn a_lower_one_from_the_head_a_higher_one_from_the_end_of_the_train() {
        let at = |signs: &[TrackRestriction], head| speed_in_force(Line, signs, head, 200.0, Line, Line);
        // W27a 120, 60 and 100 along the line, each until the next one
        let line = [
            restriction(120, 0.0, 1000.0),
            restriction(60, 1000.0, 1100.0),
            restriction(100, 1100.0, 5000.0),
        ];
        assert_eq!(at(&line, 999.0), Kmh(120));
        assert_eq!(at(&line, 1000.0), Kmh(60));
        assert_eq!(at(&line, 1299.0), Kmh(60));
        assert_eq!(at(&line, 1300.0), Kmh(100));
        // W9 40 over 300 m
        let section = [restriction(40, 500.0, 800.0)];
        assert_eq!(at(&section, 499.0), Line);
        assert_eq!(at(&section, 999.0), Kmh(40));
        assert_eq!(at(&section, 1000.0), Line);
    }
}
