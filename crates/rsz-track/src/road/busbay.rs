// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadBusBay.h, world/RoadBusBay.cpp
//! Bays for the buses beside a road. The edge of the surface is led away along one, with all that lines it, the line along the edge is
//! broken where the bay opens, and so are the barriers on that side. A bay near an end of its piece goes on along the next one, see
//! [`super::Roads::bays`]. REF has none of it: this follows entry 201 of the newer original.
//!
//! `busbay <side>:<at>:<start>:<length>:<end>:<depth>:<gap>:<shelter>[:nostop]`

use rsz_text::leading_f64;

use super::Roads;
use super::barrier::{BarrierLine, Ending};
use crate::num::clamp;

/// The most bays a piece keeps.
const MOST: usize = 64;
/// The longest way in or out of a bay, the longest place for the buses, and the deepest bay, metres.
const LONGEST_TAPER: f32 = 60.0;
const LONGEST_STOP: f32 = 100.0;
const DEEPEST: f32 = 10.0;
/// The furthest a bay gets past the piece it belongs to, metres.
const REACH: f64 = LONGEST_TAPER as f64 + 0.5 * LONGEST_STOP as f64;
/// Two sections nearer than this are one, metres.
const SAME_STATION: f64 = 0.01;
/// Of the line between the lanes and a bay, half of it painted, metres.
const DASHES: f64 = 2.0;
/// The ends of two pieces this close are joined, metres.
const JOINT: f64 = 0.25;

/// A bay as the scenery has it.
#[derive(Clone, Debug, PartialEq)]
pub struct BusBay {
    /// To the left of who looks along the axis.
    pub on_left: bool,
    /// Where the middle of the place for the buses is along the axis, metres.
    pub at: f32,
    /// How long the way in is for who goes along the axis, metres.
    pub start: f32,
    /// How long the place for the buses is, metres.
    pub length: f32,
    /// How long the way out is, metres.
    pub end: f32,
    /// How far the edge of the surface is led away, metres.
    pub depth: f32,
    /// From the edge of the bay to the shelter, metres: for the editor, which keeps the shelter as a model of its own.
    pub gap: f32,
    /// The model of the shelter, `none` for none.
    pub shelter: String,
    /// The buses stop in it.
    pub stops: bool,
}

impl BusBay {
    /// Reads the text it is kept as in a scenery. None: it isn't one.
    pub fn parse(text: &str) -> Option<Self> {
        let mut fields: Vec<&str> = text.split(':').collect();
        // the shelter comes before the word, so a shelter of that name isn't taken for it
        let passed = fields.len() == 9 && fields[8] == "nostop";
        if passed {
            fields.pop();
        }
        let [side, at, start, length, end, depth, gap, shelter] = fields[..] else {
            return None;
        };
        let on_left = match side {
            "left" => true,
            "right" => false,
            _ => return None,
        };
        let number = |field: &str| -> Option<f32> {
            let (value, rest) = leading_f64(field)?;
            let value = value as f32;
            let whole = rest.is_empty() && !field.starts_with(['+', ' ']);
            (whole && value.is_finite()).then_some(value)
        };
        let mut bay = Self {
            on_left,
            at: number(at)?,
            start: number(start)?,
            length: number(length)?,
            end: number(end)?,
            depth: number(depth)?,
            gap: number(gap)?,
            shelter: Some(shelter).filter(|shelter| !shelter.is_empty())?.to_owned(),
            stops: !passed,
        };
        bay.confine();
        Some(bay)
    }

    fn confine(&mut self) {
        self.start = clamp(self.start, 1.0, LONGEST_TAPER);
        self.end = clamp(self.end, 1.0, LONGEST_TAPER);
        self.length = clamp(self.length, 5.0, LONGEST_STOP);
        self.depth = clamp(self.depth, 1.0, DEEPEST);
        self.gap = clamp(self.gap, 0.0, 20.0);
        self.at = self.at.max(0.0);
    }

    /// Where it lies along the axis of its piece.
    pub fn placed(&self) -> BaySpan {
        BaySpan {
            on_left: self.on_left,
            from: f64::from(self.at) - 0.5 * f64::from(self.length) - f64::from(self.start),
            start: self.start.into(),
            length: self.length.into(),
            end: self.end.into(),
            depth: self.depth.into(),
        }
    }
}

/// Brings the bays of a piece within their limits. `length` is that of the axis, 0 if it isn't known.
pub fn normalize(bays: &mut Vec<BusBay>, length: f64) {
    bays.truncate(MOST);
    for bay in bays {
        bay.confine();
        if length > 0.0 {
            bay.at = bay.at.min(length as f32);
        }
    }
}

/// Where a bay lies along the axis of a piece, its own or another one it reaches over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaySpan {
    /// To the left of the axis.
    pub on_left: bool,
    /// Where it opens, metres from the start of the axis; below 0 before it.
    pub from: f64,
    /// The way in, metres.
    pub start: f64,
    /// The place for the buses, metres.
    pub length: f64,
    /// The way out, metres.
    pub end: f64,
    /// Metres.
    pub depth: f64,
}

impl BaySpan {
    /// Where it is closed again, metres from the start of the axis.
    pub fn to(&self) -> f64 {
        self.from + self.start + self.length + self.end
    }

    fn push(&self, station: f64) -> f64 {
        if station <= self.from || station >= self.to() {
            return 0.0;
        }
        let rising = (station - self.from) / self.start;
        let falling = (self.to() - station) / self.end;
        self.depth * rising.min(falling).min(1.0)
    }

    /// The same bay along the axis of another piece. `turned`: that one is laid the other way.
    fn moved(&self, shift: f64, turned: bool) -> Self {
        if turned {
            Self {
                on_left: !self.on_left,
                from: shift - self.to(),
                start: self.end,
                end: self.start,
                ..*self
            }
        } else {
            Self {
                from: self.from + shift,
                ..*self
            }
        }
    }
}

/// How far the edge of a side is led away at a distance from the start of the axis, metres.
pub fn push(bays: &[BaySpan], on_left: bool, station: f64) -> f64 {
    (bays.iter())
        .filter(|bay| bay.on_left == on_left)
        .fold(0.0, |most, bay| bay.push(station).max(most))
}

/// Adds the bends of the edges to the distances a part of a piece is cut at.
pub(super) fn add_bends(stations: &mut Vec<f64>, bays: &[BaySpan], from: f64, to: f64) {
    if bays.is_empty() {
        return;
    }
    for bay in bays {
        for bend in [bay.from, bay.from + bay.start, bay.to() - bay.end, bay.to()] {
            let known = |station: &f64| (station - bend).abs() < SAME_STATION;
            if bend > from && bend < to && !stations.iter().any(known) {
                stations.push(bend);
            }
        }
    }
    stations.sort_by(f64::total_cmp);
}

/// The bays of a side in their order along it.
fn beside(bays: &[BaySpan], on_left: bool) -> Vec<BaySpan> {
    let mut own: Vec<BaySpan> = bays
        .iter()
        .filter(|bay| bay.on_left == on_left)
        .copied()
        .collect();
    own.sort_by(|a, b| a.from.total_cmp(&b.from));
    own
}

/// The parts of the edge line which are painted: whole beside the lanes, dashes along a bay.
pub(super) fn line_parts(bays: &[BaySpan], on_left: bool, length: f64) -> Vec<(f64, f64)> {
    let mut parts = Vec::new();
    let mut add = |from: f64, to: f64| {
        let (from, to) = (from.max(0.0), to.min(length));
        if to > from {
            parts.push((from, to));
        }
    };
    let mut done = 0.0_f64;
    for bay in beside(bays, on_left) {
        add(done, bay.from);
        // fitted to the bay, so they come out the same whichever end they are counted from, and on whichever piece
        let whole = bay.to() - bay.from;
        let count = (whole / DASHES).round().max(1.0);
        let period = whole / count;
        for dash in 0..count as usize {
            let dash = dash as f64;
            add(
                done.max(bay.from + (dash + 0.25) * period),
                bay.from + (dash + 0.75) * period,
            );
        }
        done = done.max(bay.to());
    }
    add(done, length);
    parts
}

/// The parts of a range with no bay beside them.
fn clear_parts(bays: &[BaySpan], on_left: bool, range: (f64, f64)) -> Vec<(f64, f64)> {
    let mut parts = Vec::new();
    let mut done = range.0;
    for bay in beside(bays, on_left) {
        let to = bay.from.min(range.1);
        if to > done {
            parts.push((done, to));
        }
        done = done.max(bay.to());
    }
    if range.1 > done {
        parts.push((done, range.1));
    }
    parts
}

/// How much of a range is clear of bays from its start, or from its end, metres.
pub(super) fn first_clear(bays: &[BaySpan], on_left: bool, range: (f64, f64), from_end: bool) -> f64 {
    let parts = clear_parts(bays, on_left, range);
    let (Some(first), Some(last)) = (parts.first(), parts.last()) else {
        return 0.0;
    };
    match from_end {
        true if last.1 < range.1 => 0.0,
        true => range.1 - last.0,
        false if first.0 > range.0 => 0.0,
        false => first.1 - range.0,
    }
}

/// The parts of a barrier which stand: it is broken along the bays on its side, and led down into the ground at each of them.
/// `lengths` are those of its two ends.
pub(super) fn barrier_parts(whole: BarrierLine, lengths: [f32; 2], bays: &[BaySpan]) -> Vec<BarrierLine> {
    if bays.iter().all(|bay| bay.on_left != whole.on_left) {
        return vec![whole];
    }
    clear_parts(bays, whole.on_left, (whole.from, whole.to))
        .into_iter()
        .map(|(from, to)| {
            let mut part = BarrierLine {
                from,
                to,
                ..whole.clone()
            };
            for (end, cut) in [from > whole.from, to < whole.to].into_iter().enumerate() {
                if cut {
                    part.ends[end].beyond = Some(0.0);
                    part.ends[end].style = Ending::Ramp;
                    part.ends[end].length = lengths[end].into();
                    part.posted[end] = true;
                }
            }
            part
        })
        .collect()
}

/// A piece a bay reaches over, and how the bay is moved to lie along it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Place {
    piece: usize,
    shift: f64,
    turned: bool,
}

/// The piece a road goes on to.
#[derive(Clone, Copy, Debug)]
pub(super) struct NextPiece {
    /// Its number.
    pub piece: usize,
    /// It is joined by the end of its axis.
    pub at_end: bool,
    /// The length of its axis, metres.
    pub length: f64,
}

/// From a distance along the axis of a piece to that along the next one, whose near end is at `edge` of the first.
fn shift_past(forward: bool, edge: f64, length: f64, turned: bool) -> f64 {
    match (forward, turned) {
        (true, true) => edge + length,
        (true, false) => -edge,
        (false, true) => edge,
        (false, false) => length - edge,
    }
}

/// Follows the road past an end of a piece for as long as a bay goes on, `excess` metres of it. A ring is gone round once.
fn follow(
    own: usize,
    length: f64,
    forward: bool,
    mut excess: f64,
    places: &mut Vec<Place>,
    next: &dyn Fn(usize, bool) -> Option<NextPiece>,
) -> f64 {
    let (mut at, mut at_end) = (own, forward);
    let mut edge = if forward { length } else { 0.0 };
    while excess > 0.0 {
        let Some(next) = next(at, at_end) else { break };
        if next.piece == own || places.iter().any(|place| place.piece == next.piece) {
            break;
        }
        let turned = next.at_end == forward;
        places.push(Place {
            piece: next.piece,
            shift: shift_past(forward, edge, next.length, turned),
            turned,
        });
        edge += if forward { next.length } else { -next.length };
        excess -= next.length;
        (at, at_end) = (next.piece, !next.at_end);
    }
    excess
}

impl Roads {
    /// The piece a road goes on to from an end of another. None where it ends, or where more than two pieces meet.
    pub(super) fn piece_past(&self, road: usize, at_end: bool) -> Option<NextPiece> {
        let ends = |road: usize| {
            let axis = &self.roads[road].definition.axis;
            [axis.start, axis.end]
        };
        let tip = ends(road)[usize::from(at_end)];
        let mut found = None;
        for other in (0..self.roads.len()).filter(|other| *other != road) {
            for (end, point) in ends(other).into_iter().enumerate() {
                if point.distance(tip) < JOINT && found.replace((other, end == 1)).is_some() {
                    return None;
                }
            }
        }
        found.map(|(piece, at_end)| NextPiece {
            piece,
            at_end,
            length: self.roads[piece].definition.length(),
        })
    }

    /// The bays along a piece: its own, and those of the pieces near it which reach over it.
    pub fn bays(&self, road: usize) -> Vec<BaySpan> {
        let Some(piece) = self.roads.get(road).filter(|_| !self.with_bays.is_empty()) else {
            return Vec::new();
        };
        let own = &piece.definition;
        let mut bays: Vec<BaySpan> = own.busbays.iter().map(BusBay::placed).collect();
        let tips = [own.axis.start, own.axis.end];
        for other in self.with_bays.iter().filter(|other| **other != road) {
            let definition = &self.roads[*other].definition;
            let near = [definition.axis.start, definition.axis.end];
            if !(tips.iter()).any(|tip| near.iter().any(|end| end.distance(*tip) < REACH + 1.0)) {
                continue;
            }
            let length = definition.length();
            for bay in &definition.busbays {
                let span = bay.placed();
                let mut places = Vec::new();
                let next = |at: usize, at_end: bool| self.piece_past(at, at_end);
                follow(*other, length, false, -span.from, &mut places, &next);
                follow(*other, length, true, span.to() - length, &mut places, &next);
                let here = places.iter().find(|place| place.piece == road);
                bays.extend(here.map(|place| span.moved(place.shift, place.turned)));
            }
        }
        bays
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    /// 10 m in, 20 m along, 5 m out, 3 m deep.
    fn bay(on_left: bool, at: f32) -> BusBay {
        BusBay {
            on_left,
            at,
            start: 10.0,
            length: 20.0,
            end: 5.0,
            depth: 3.0,
            gap: 2.5,
            shelter: "none".into(),
            stops: true,
        }
    }

    fn near(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn an_entry_is_read() {
        let read = BusBay::parse("left:41.5:10:20:5:3.25:1.75:busshelter_3").expect("a bay");
        let expected = BusBay {
            depth: 3.25,
            gap: 1.75,
            shelter: "busshelter_3".into(),
            ..bay(true, 41.5)
        };
        assert_eq!(read, expected);
        let passed = BusBay::parse("right:40:10:20:5:3:2.5:none:nostop").expect("a bay");
        assert_eq!(
            passed,
            BusBay {
                stops: false,
                ..bay(false, 40.0)
            }
        );
        // a shelter which has the name of the word stays a shelter
        let named = BusBay::parse("right:40:10:20:5:3:2.5:nostop").expect("a bay");
        assert!(named.stops && named.shelter == "nostop");
    }

    #[test]
    fn what_is_not_an_entry_is_refused() {
        for text in [
            "",
            "left",
            "middle:1:2:3:4:5:6:none",
            "left:1:2:3:4:5:none",
            "left:1:2:3:4:5:6:7:none",
            "left:x:2:3:4:5:6:none",
            "left:nan:2:3:4:5:6:none",
            "left:1:2:3:4:5:6:",
            "left:1:2:3:4:5:6m:none",
            "right:40:10:20:5:3:2.5:none:stop",
        ] {
            assert_eq!(BusBay::parse(text), None, "{text}");
        }
    }

    #[test]
    fn values_are_brought_within_their_limits() {
        let mut bays = vec![BusBay::parse("right:500:0:0:-3:99:-1:none").expect("a bay")];
        normalize(&mut bays, 100.0);
        let one = &bays[0];
        assert_eq!(
            [one.at, one.start, one.length, one.end, one.depth, one.gap],
            [100.0, 1.0, 5.0, 1.0, 10.0, 0.0]
        );
        let once = bays.clone();
        normalize(&mut bays, 100.0);
        assert_eq!(bays, once);
    }

    #[test]
    fn the_edge_is_led_away_along_and_back() {
        let spans = [bay(false, 50.0).placed()];
        for (station, expected) in [
            (30.0, 0.0),
            (35.0, 1.5),
            (40.0, 3.0),
            (60.0, 3.0),
            (62.5, 1.5),
            (65.0, 0.0),
        ] {
            assert!(near(push(&spans, false, station), expected), "{station}");
        }
        assert_eq!(push(&spans, true, 50.0), 0.0);
        let mut stations = vec![0.0, 40.0, 55.0];
        add_bends(&mut stations, &[bay(true, 50.0).placed()], 0.0, 55.0);
        assert_eq!(stations, [0.0, 30.0, 40.0, 55.0]);
    }

    #[test]
    fn a_bay_along_the_next_piece_is_the_same_bay() {
        let own = bay(false, 95.0).placed();
        // the next piece starts 100 m along the first one and is 40 m long
        let ahead = own.moved(shift_past(true, 100.0, 40.0, false), false);
        let turned = own.moved(shift_past(true, 100.0, 40.0, true), true);
        assert!(!ahead.on_left && turned.on_left);
        for station in [75.0, 80.0, 100.0, 107.0, 109.0, 120.0] {
            let expected = push(&[own], false, station);
            assert!(
                near(push(&[ahead], false, station - 100.0), expected),
                "{station}"
            );
            assert!(
                near(push(&[turned], true, 140.0 - station), expected),
                "{station}"
            );
        }
        // and the piece before, 40 m long, goes from -40 to 0 m of this one
        let own = bay(false, 5.0).placed();
        let behind = own.moved(shift_past(false, 0.0, 40.0, false), false);
        let turned = own.moved(shift_past(false, 0.0, 40.0, true), true);
        for station in [-14.0, -10.0, -7.0, -2.0] {
            let expected = push(&[own], false, station);
            assert!(expected > 0.0);
            assert!(
                near(push(&[behind], false, station + 40.0), expected),
                "{station}"
            );
            assert!(near(push(&[turned], true, -station), expected), "{station}");
        }
    }

    #[test]
    fn the_line_along_the_edge_is_dashed_along_a_bay() {
        let whole = [(0.0, 100.0)];
        assert_eq!(line_parts(&[], true, 100.0), whole);
        // from 30 to 65 m, so it gets 18 dashes
        let spans = [bay(true, 50.0).placed()];
        assert_eq!(line_parts(&spans, false, 100.0), whole);
        let parts = line_parts(&spans, true, 100.0);
        assert_eq!(parts.len(), 20);
        assert_eq!((parts[0], parts[19]), ((0.0, 30.0), (65.0, 100.0)));
        assert!(parts.windows(2).all(|two| two[1].0 > two[0].1));
        let painted: f64 = parts[1..19].iter().map(|(from, to)| to - from).sum();
        assert!(near(painted, 17.5), "{painted}");
        let short = line_parts(&spans, true, 40.0);
        assert!(short.iter().all(|(from, to)| *from >= 0.0 && *to <= 40.0));
    }

    #[test]
    fn a_barrier_is_broken_along_the_bays_on_its_side() {
        // from 30 to 65 m, and from 85 to 120 m, past the end of the piece
        let spans = [bay(true, 105.0).placed(), bay(true, 50.0).placed()];
        let whole = (0.0, 100.0);
        assert_eq!(clear_parts(&spans, true, whole), [(0.0, 30.0), (65.0, 85.0)]);
        assert_eq!(clear_parts(&spans, false, whole), [whole]);
        assert!(clear_parts(&spans, true, (35.0, 60.0)).is_empty());
        assert_eq!(clear_parts(&spans, true, (40.0, 80.0)), [(65.0, 80.0)]);
        for (on_left, range, from_end, expected) in [
            (true, whole, false, 30.0),
            (true, whole, true, 0.0),
            (true, (0.0, 80.0), true, 15.0),
            (false, whole, true, 100.0),
            (true, (35.0, 60.0), false, 0.0),
        ] {
            assert_eq!(first_clear(&spans, on_left, range, from_end), expected);
        }
    }

    /// Pieces one after another, each 40 m long; true: laid the other way.
    fn chain(pieces: &[bool], closed: bool) -> impl Fn(usize, bool) -> Option<NextPiece> {
        move |at, at_end| {
            let ahead = at_end != pieces[at];
            let count = pieces.len() as i64;
            let mut next = at as i64 + if ahead { 1 } else { -1 };
            if closed {
                next = next.rem_euclid(count);
            }
            let piece = usize::try_from(next).ok().filter(|next| *next < pieces.len())?;
            Some(NextPiece {
                piece,
                at_end: ahead == pieces[piece],
                length: 40.0,
            })
        }
    }

    #[test]
    fn a_bay_longer_than_its_piece_goes_on_past_both_ends() {
        for (own_turned, next_turned) in [(false, false), (false, true), (true, false), (true, true)] {
            let pieces = [next_turned, own_turned, next_turned, false];
            let next = chain(&pieces, false);
            // from -40 to 75 m of its piece
            let span = BusBay {
                length: 100.0,
                ..bay(false, 20.0)
            }
            .placed();
            let mut places = Vec::new();
            assert!(follow(1, 40.0, false, -span.from, &mut places, &next) <= 0.0);
            assert!(follow(1, 40.0, true, span.to() - 40.0, &mut places, &next) <= 0.0);
            assert_eq!(places.len(), 2);
            for place in places {
                let moved = span.moved(place.shift, place.turned);
                let turned = pieces[place.piece];
                for along in [1.0, 12.0, 34.0, 39.0] {
                    let road = 40.0 * place.piece as f64 + if turned { 40.0 - along } else { along };
                    let own = if own_turned { 80.0 - road } else { road - 40.0 };
                    let found = push(&[moved], turned != own_turned, along);
                    assert!(near(found, push(&[span], false, own)), "{road}");
                }
            }
        }
    }

    #[test]
    fn a_ring_is_gone_round_once() {
        let pieces = [false, false];
        let mut places = Vec::new();
        assert!(near(
            follow(0, 40.0, true, 50.0, &mut places, &chain(&pieces, false)),
            10.0
        ));
        assert_eq!(places.len(), 1);
        places.clear();
        assert!(near(
            follow(0, 40.0, true, 500.0, &mut places, &chain(&pieces, true)),
            460.0
        ));
        assert_eq!(places.len(), 1);
    }

    proptest! {
        #[test]
        fn any_text_is_read_or_refused(text in "(left|right|[a-z]{0,3})(:(-?[0-9]{1,40}|nan|inf|1e99|[a-z]{0,3})){0,10}", length in -1.0..1e7) {
            if let Some(bay) = BusBay::parse(&text) {
                let mut bays = vec![bay];
                normalize(&mut bays, length);
                let span = bays[0].placed();
                prop_assert!(span.from.is_finite() && span.to() > span.from);
                prop_assert!(line_parts(&[span], span.on_left, length).len() < 200);
            }
        }
    }
}
