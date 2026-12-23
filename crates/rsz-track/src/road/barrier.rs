// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadBarrier.h, world/RoadBarrier.cpp
//! Safety barriers along a road. A piece of a road knows only its own barriers: where along its axis each starts and ends. Whether
//! one goes on along the next piece is found by the ends of the lines they stand on, see [`super::Roads::barriers`].
//!
//! `barrier <side>:<kind>:<offset>:<from>:<to>:<start>:<length>:<end>:<length>:<material>`

use rsz_core::glam::DVec3;
use rsz_text::leading_f64;

use super::axis::Frame;
use crate::num::clamp;

/// The most barriers a piece keeps.
const MOST: usize = 16;
/// The length of a barrier cut short, metres, and how far its end is bent away from the road.
const CAP: (f64, f64) = (0.5, 0.25);
/// Metres along the road for a metre away from it.
const FLARE_RATE: f64 = 20.0;
/// How far along a barrier its end is looked for; past that it doesn't matter where it is, metres.
pub const REACH: f64 = 32.0;
/// A barrier this close to an end of the axis starts or ends there, metres.
const SNAP: f64 = 0.25;
/// The shortest barrier, metres.
const SHORTEST: f64 = 0.5;
/// The ends of the lines of two barriers this close are one barrier going on, metres.
pub(super) const MEETING: f64 = 0.3;

/// Where a barrier stands, for who looks along the axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[allow(missing_docs)]
pub enum BarrierSide {
    Left,
    Right,
    /// Between the directions of a road which keeps them apart.
    Middle,
}

/// What it is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BarrierKind {
    /// A steel rail on posts, facing the road.
    Rail,
    /// Rails on both sides of the posts.
    DoubleRail,
    /// A wall of concrete.
    Concrete,
}

/// What it is like where it ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    /// Led down into the ground.
    Ramp,
    /// The same, and away from the road.
    Flare,
    /// Cut short and bent away.
    Cap,
}

const SIDES: [(&str, BarrierSide); 3] = [
    ("left", BarrierSide::Left),
    ("right", BarrierSide::Right),
    ("middle", BarrierSide::Middle),
];
const KINDS: [(&str, BarrierKind); 3] = [
    ("wbeam", BarrierKind::Rail),
    ("wbeam2", BarrierKind::DoubleRail),
    ("concrete", BarrierKind::Concrete),
];
const ENDINGS: [(&str, Ending); 3] = [
    ("ramp", Ending::Ramp),
    ("flare", Ending::Flare),
    ("cap", Ending::Cap),
];

fn named<T: Copy>(names: &[(&str, T)], name: &str) -> Option<T> {
    names
        .iter()
        .find(|(known, _)| *known == name)
        .map(|(_, value)| *value)
}

fn name_of<T: PartialEq>(names: &[(&'static str, T)], value: &T) -> &'static str {
    names
        .iter()
        .find(|(_, known)| known == value)
        .map_or("", |(name, _)| name)
}

/// A barrier of a piece of a road.
#[derive(Clone, Debug, PartialEq)]
pub struct Barrier {
    /// Where it stands.
    pub side: BarrierSide,
    /// What it is.
    pub kind: BarrierKind,
    /// From the edge of the lanes to the face of the rail, metres.
    pub offset: f32,
    /// Where it starts along the axis, metres.
    pub from: f32,
    /// Where it ends. None: at the end of the axis.
    pub to: Option<f32>,
    /// What it is like at its start and at its end, where it really ends there.
    pub endings: [Ending; 2],
    /// How long those are, metres.
    pub lengths: [f32; 2],
    /// `none`: the plain colour of galvanised steel.
    pub material: String,
}

impl Default for Barrier {
    fn default() -> Self {
        Self {
            side: BarrierSide::Right,
            kind: BarrierKind::Rail,
            offset: 1.0,
            from: 0.0,
            to: None,
            endings: [Ending::Flare; 2],
            lengths: [12.0; 2],
            material: "none".into(),
        }
    }
}

impl Barrier {
    /// Reads the text it is kept as in a scenery. None: it isn't one.
    pub fn parse(text: &str) -> Option<Self> {
        let fields: Vec<&str> = text.split(':').collect();
        let [side, kind, offset, from, to, start, first, end, last, material] = fields[..] else {
            return None;
        };
        let number = |field: &str| -> Option<f32> {
            let (value, rest) = leading_f64(field)?;
            let value = value as f32;
            let whole = rest.is_empty() && !field.starts_with(['+', ' ']);
            (whole && value.is_finite()).then_some(value)
        };
        let mut barrier = Self {
            side: named(&SIDES, side)?,
            kind: named(&KINDS, kind)?,
            offset: number(offset)?,
            from: number(from)?,
            to: Some(number(to)?),
            endings: [named(&ENDINGS, start)?, named(&ENDINGS, end)?],
            lengths: [number(first)?, number(last)?],
            material: Some(material).filter(|material| !material.is_empty())?.to_owned(),
        };
        barrier.confine();
        Some(barrier)
    }

    /// The text it is kept as.
    pub fn to_text(&self) -> String {
        let material = if self.material.is_empty() {
            "none"
        } else {
            &self.material
        };
        format!(
            "{}:{}:{}:{}:{}:{}:{}:{}:{}:{material}",
            name_of(&SIDES, &self.side),
            name_of(&KINDS, &self.kind),
            self.offset,
            self.from,
            self.to.unwrap_or(-1.0),
            name_of(&ENDINGS, &self.endings[0]),
            self.lengths[0],
            name_of(&ENDINGS, &self.endings[1]),
            self.lengths[1],
        )
    }

    /// Its values within their limits; the length of the axis isn't known here.
    fn confine(&mut self) {
        let or = |value: f32, other: f32| if value.is_finite() { value } else { other };
        self.offset = clamp(or(self.offset, 1.0), 0.25, 50.0);
        self.lengths = self.lengths.map(|length| clamp(or(length, 12.0), 0.0, 30.0));
        if !self.from.is_finite() || f64::from(self.from) <= SNAP {
            self.from = 0.0;
        }
        self.to = self.to.filter(|to| to.is_finite() && *to >= 0.0);
        if self.material.is_empty() {
            self.material = "none".into();
        }
    }

    /// Where it ends along an axis of a length, metres.
    pub fn end(&self, length: f64) -> f64 {
        self.to.map_or(length, |to| f64::from(to).min(length))
    }

    /// Whether it gets to the start (0) or the end (1) of its axis.
    pub fn reaches(&self, end: usize) -> bool {
        if end == 0 {
            self.from <= 0.0
        } else {
            self.to.is_none()
        }
    }

    fn is_alike(&self, other: &Self) -> bool {
        self.side == other.side
            && self.kind == other.kind
            && self.offset == other.offset
            && self.material == other.material
    }

    fn order(&self, other: &Self) -> std::cmp::Ordering {
        (self.side.cmp(&other.side))
            .then(self.kind.cmp(&other.kind))
            .then(self.offset.total_cmp(&other.offset))
            .then_with(|| self.material.cmp(&other.material))
            .then(self.from.total_cmp(&other.from))
    }
}

/// Brings the barriers of a piece to the form they are kept in: within the piece and their limits, those which touch made one, in a
/// set order. `length` is that of the axis, 0 if it isn't known.
pub fn normalize(barriers: &mut Vec<Barrier>, length: f64) {
    barriers.iter_mut().for_each(Barrier::confine);
    if length >= SHORTEST {
        for barrier in barriers.iter_mut() {
            // one which gets to the end of the axis, or nearly, ends with it whatever its length
            barrier.to = barrier.to.filter(|to| f64::from(*to) < length - SNAP);
        }
        barriers.retain(|barrier| barrier.end(length) - f64::from(barrier.from) >= SHORTEST);
        barriers.sort_by(Barrier::order);
        let mut merged: Vec<Barrier> = Vec::new();
        for next in barriers.drain(..) {
            match merged.last_mut() {
                Some(last) if last.is_alike(&next) && f64::from(next.from) <= last.end(length) + 0.01 => {
                    // the one which gets further is where the barrier ends
                    if next.end(length) >= last.end(length) {
                        last.to = next.to;
                        last.endings[1] = next.endings[1];
                        last.lengths[1] = next.lengths[1];
                    }
                }
                _ => merged.push(next),
            }
        }
        *barriers = merged;
    }
    barriers.truncate(MOST);
}

/// The barriers of a part of a piece, between two distances from the start of its axis.
pub fn part(barriers: &[Barrier], length: f64, from: f64, to: f64) -> Vec<Barrier> {
    let mut result = Vec::new();
    for barrier in barriers {
        let (low, high) = (f64::from(barrier.from).max(from), barrier.end(length).min(to));
        if high - low >= SHORTEST {
            result.push(Barrier {
                from: if low - from <= SNAP {
                    0.0
                } else {
                    (low - from) as f32
                },
                to: (high < to - SNAP).then_some((high - from) as f32),
                ..barrier.clone()
            });
        }
    }
    normalize(&mut result, to - from);
    result
}

/// The same barriers for the axis laid the other way.
pub fn flipped(barriers: &[Barrier], length: f64) -> Vec<Barrier> {
    let mut result: Vec<_> = (barriers.iter())
        .map(|barrier| {
            let end = barrier.end(length);
            let from = f64::from(barrier.from);
            Barrier {
                side: match barrier.side {
                    BarrierSide::Left => BarrierSide::Right,
                    BarrierSide::Right => BarrierSide::Left,
                    BarrierSide::Middle => BarrierSide::Middle,
                },
                from: if end >= length - SNAP {
                    0.0
                } else {
                    (length - end) as f32
                },
                to: (from > SNAP).then_some((length - from) as f32),
                endings: [barrier.endings[1], barrier.endings[0]],
                lengths: [barrier.lengths[1], barrier.lengths[0]],
                ..barrier.clone()
            }
        })
        .collect();
    normalize(&mut result, length);
    result
}

/// The barriers of two pieces made one, the second going on from the end of the first. `length` is that of the new axis.
pub fn joined(first: &[Barrier], first_length: f64, second: &[Barrier], length: f64) -> Vec<Barrier> {
    let mut result: Vec<_> = (first.iter())
        .map(|barrier| Barrier {
            // what ended with the first piece ends where that one did, unless the second takes it further
            to: Some(barrier.end(first_length) as f32),
            ..barrier.clone()
        })
        .collect();
    let moved = |at: f32| (f64::from(at) + first_length) as f32;
    result.extend(second.iter().map(|barrier| Barrier {
        from: moved(barrier.from),
        to: barrier.to.map(moved),
        ..barrier.clone()
    }));
    normalize(&mut result, length);
    result
}

/// What is known of an end of a barrier.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarrierEnd {
    /// How much of the barrier lies past the piece on the way to its end, metres. None: farther than [`REACH`].
    pub beyond: Option<f64>,
    /// What it is like there.
    pub style: Ending,
    /// How long that is, metres.
    pub length: f64,
}

/// A barrier of a piece, with all it takes to make its shape.
#[derive(Clone, Debug, PartialEq)]
pub struct BarrierLine {
    /// What it is.
    pub kind: BarrierKind,
    /// Its material.
    pub material: String,
    /// To the left of the axis.
    pub on_left: bool,
    /// From the edge of the lanes, metres.
    pub offset: f64,
    /// Where it starts along the axis, metres.
    pub from: f64,
    /// Where it ends, metres.
    pub to: f64,
    /// Its ends.
    pub ends: [BarrierEnd; 2],
    /// A post stands at that end of the range. Where the barrier goes on, the next piece may put it.
    pub posted: [bool; 2],
}

/// How a barrier stands at a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Profile {
    /// How much of its height it has, 0 to 1.
    pub rise: f64,
    /// How far it is led away from the road, metres.
    pub away: f64,
}

impl BarrierLine {
    /// How the barrier stands at a distance from the start of the axis.
    pub fn profile(&self, distance: f64) -> Profile {
        let mut lengths = self.ends.map(|end| {
            if end.style == Ending::Cap {
                CAP.0
            } else {
                end.length
            }
        });
        if let [Some(before), Some(after)] = self.ends.map(|end| end.beyond) {
            // one shorter than its two ends has them both made shorter
            let whole = before + (self.to - self.from) + after;
            let ends = lengths[0] + lengths[1];
            if ends > whole && ends > 0.0 {
                lengths = lengths.map(|length| length * whole / ends);
            }
        }
        let gone = [distance - self.from, self.to - distance];
        let [start, end] = [0, 1].map(|index| {
            let (end, length) = (&self.ends[index], lengths[index]);
            let part = match end.beyond {
                Some(beyond) if length > 0.0 => clamp((beyond + gone[index]) / length, 0.0, 1.0),
                _ => 1.0,
            };
            let rest = 1.0 - part;
            match end.style {
                Ending::Cap => Profile {
                    rise: 1.0,
                    away: CAP.1 * rest * rest,
                },
                Ending::Flare => Profile {
                    rise: part,
                    away: rest * length / FLARE_RATE,
                },
                Ending::Ramp => Profile {
                    rise: part,
                    away: 0.0,
                },
            }
        });
        Profile {
            rise: start.rise.min(end.rise),
            away: start.away + end.away,
        }
    }

    /// The point of the line the face of the rail follows, in the plane of the road. `frame` is the cross-section there and `edge`
    /// the distance from the axis to the edge of the lanes, metres.
    pub fn point(&self, frame: &Frame, edge: f64, distance: f64) -> DVec3 {
        let sign = if self.on_left { 1.0 } else { -1.0 };
        let across = DVec3::new(frame.left.x, 0.0, frame.left.z)
            .try_normalize()
            .unwrap_or(DVec3::X);
        frame.position
            + frame.left * sign * (edge + self.offset)
            + across * sign * self.profile(distance).away
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn barrier(side: BarrierSide, from: f32, to: f32) -> Barrier {
        Barrier {
            side,
            from,
            to: (to >= 0.0).then_some(to),
            ..Barrier::default()
        }
    }

    use BarrierSide::{Left, Right};

    #[test]
    fn a_barrier_is_read_from_its_text() {
        let written = Barrier {
            side: Left,
            offset: 1.25,
            from: 40.0,
            to: Some(120.5),
            endings: [Ending::Ramp, Ending::Cap],
            lengths: [8.0, 16.0],
            material: "steel/galvanised".into(),
            ..Barrier::default()
        };
        let text = "left:wbeam:1.25:40:120.5:ramp:8:cap:16:steel/galvanised";
        assert_eq!(written.to_text(), text);
        assert_eq!(Barrier::parse(text), Some(written));
        let limits = Barrier::parse("right:wbeam:0:-5:-3:flare:500:ramp:-2:none").unwrap();
        assert_eq!((limits.offset, limits.from, limits.to), (0.25, 0.0, None));
        assert_eq!(limits.lengths, [30.0, 0.0]);
    }

    #[test]
    fn what_is_no_barrier() {
        for text in [
            "",
            "right:wbeam:1:0:-1:flare:12:flare:12",
            "right:wbeam:1:0:-1:flare:12:flare:12:none:more",
            "median:wbeam:1:0:-1:flare:12:flare:12:none",
            "right:rope:1:0:-1:flare:12:flare:12:none",
            "right:wbeam:1:0:-1:bent:12:flare:12:none",
            "right:wbeam:one:0:-1:flare:12:flare:12:none",
            "right:wbeam:1:0:nan:flare:12:flare:12:none",
            "right:wbeam:1:0:inf:flare:12:flare:12:none",
            "right:wbeam:1:0:-1:flare:12:flare:12:",
        ] {
            assert_eq!(Barrier::parse(text), None, "{text}");
        }
    }

    #[test]
    fn the_barriers_of_a_piece_are_kept_in_one_form() {
        let mut barriers = vec![
            barrier(Right, 60.0, 99.9),
            barrier(Right, 0.2, 60.0),
            barrier(Left, 10.0, 10.3),
            barrier(Left, 20.0, 150.0),
        ];
        normalize(&mut barriers, 100.0);
        assert_eq!(barriers, [barrier(Left, 20.0, -1.0), barrier(Right, 0.0, -1.0)]);
        let mut again = barriers.clone();
        normalize(&mut again, 100.0);
        assert_eq!(again, barriers);
        // no axis to fit them to
        let mut loose = vec![barrier(Right, 40.0, 80.0)];
        normalize(&mut loose, 0.0);
        assert_eq!(loose, [barrier(Right, 40.0, 80.0)]);
        // those which differ stay two
        let mut further = barrier(Right, 50.0, -1.0);
        further.offset = 2.0;
        let mut two = vec![barrier(Right, 0.0, 50.0), further];
        normalize(&mut two, 100.0);
        assert_eq!(two.len(), 2);
    }

    #[test]
    fn a_piece_cut_in_two_and_joined_again() {
        let whole = [barrier(Left, 0.0, -1.0), barrier(Right, 30.0, 70.0)];
        for cut in [10.0, 35.0, 50.0, 65.0, 90.0] {
            let first = part(&whole, 100.0, 0.0, cut);
            let second = part(&whole, 100.0, cut, 100.0);
            for piece in [&first, &second] {
                assert_eq!((piece[0].from, piece[0].to), (0.0, None));
            }
            let back = joined(&first, cut, &second, 100.0);
            assert_eq!((back.len(), &back[0]), (2, &whole[0]));
            assert!((back[1].from - 30.0).abs() < 0.03 && (back[1].to.unwrap() - 70.0).abs() < 0.07);
        }
        let right = &whole[1..];
        assert!(part(right, 100.0, 0.0, 29.8).is_empty() && part(right, 100.0, 70.2, 100.0).is_empty());
        assert_eq!(part(right, 100.0, 40.0, 60.0), [barrier(Right, 0.0, -1.0)]);
    }

    #[test]
    fn turned_around_twice_they_are_what_they_were() {
        let one = Barrier {
            endings: [Ending::Ramp, Ending::Flare],
            lengths: [4.0, 16.0],
            ..barrier(Left, 0.0, 40.0)
        };
        let barriers = [one, barrier(Right, 25.0, -1.0)];
        let turned = flipped(&barriers, 100.0);
        assert_eq!(
            (turned[0].side, turned[0].from, turned[0].to),
            (Left, 0.0, Some(75.0))
        );
        assert_eq!(
            (turned[1].side, turned[1].from, turned[1].to),
            (Right, 60.0, None)
        );
        assert_eq!(
            (turned[1].endings[0], turned[1].lengths[0]),
            (Ending::Flare, 16.0)
        );
        assert_eq!(flipped(&turned, 100.0), barriers);
    }

    fn line(from: f64, to: f64) -> BarrierLine {
        let end = BarrierEnd {
            beyond: Some(0.0),
            style: Ending::Flare,
            length: 12.0,
        };
        BarrierLine {
            kind: BarrierKind::Rail,
            material: "none".into(),
            on_left: false,
            offset: 1.0,
            from,
            to,
            ends: [end; 2],
            posted: [true; 2],
        }
    }

    #[test]
    fn where_it_ends_it_goes_into_the_ground_and_away_from_the_road() {
        let mut line = line(0.0, 100.0);
        (line.ends[1].style, line.ends[1].length) = (Ending::Ramp, 8.0);
        let rise = [0.0, 6.0, 50.0, 100.0].map(|at| line.profile(at).rise);
        assert_eq!(rise, [0.0, 0.5, 1.0, 0.0]);
        let away = [0.0, 12.0, 100.0].map(|at| line.profile(at).away);
        assert_eq!(away, [0.6, 0.0, 0.0]);
        let frame = Frame {
            position: DVec3::ZERO,
            tangent: DVec3::Z,
            left: DVec3::X,
            roll: 0.0,
        };
        assert!((line.point(&frame, 3.5, 0.0).x + 5.1).abs() < 1e-12);
    }

    #[test]
    fn an_end_on_another_piece_and_one_too_short() {
        // it ends 5 m past the end of the piece
        let mut line = line(0.0, 20.0);
        line.ends[0].beyond = None;
        line.ends[1] = BarrierEnd {
            beyond: Some(5.0),
            style: Ending::Ramp,
            length: 12.0,
        };
        let rise = [0.0, 13.0, 20.0].map(|at| line.profile(at).rise);
        assert_eq!(rise, [1.0, 1.0, 5.0 / 12.0]);
        // shorter than its ends: they are made shorter, not crossed
        let short = self::line(0.0, 6.0);
        for step in 0..=12 {
            let profile = short.profile(0.5 * f64::from(step));
            assert!((0.0..=1.0).contains(&profile.rise) && profile.away >= 0.0);
        }
        assert_eq!((short.profile(3.0).rise, short.profile(0.0).rise), (1.0, 0.0));
    }

    proptest! {
        #[test]
        fn garbage_is_no_barrier_or_a_sound_one(text in "(left|right|middle|x)?:(wbeam|concrete)?(:[-0-9.a-z]{0,6}){0,9}", length in -5.0..500.0) {
            if let Some(barrier) = Barrier::parse(&text) {
                let mut barriers = vec![barrier; 3];
                normalize(&mut barriers, length);
                prop_assert!(barriers.len() <= 3);
            }
        }
    }
}
