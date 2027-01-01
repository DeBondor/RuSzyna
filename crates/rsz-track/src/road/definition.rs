// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Road.h, world/Road.cpp, world/RoadSurfaceType.h
//! A piece of a road as a scenery describes it: an axis, and a cross-section which stays the same along it but for getting evenly
//! wider or narrower, and for lanes it gains or loses.

use rsz_core::glam::DVec3;
use rsz_scenery::{Stretch, Surroundings};

use super::axis::{Axis, taper};
use super::barrier::{self, Barrier};
use super::bridge::{self, Bridge};
use super::busbay::{self, BusBay};
use crate::num::{clamp, lerp};

/// The most lanes of a direction.
pub const MOST_LANES: i32 = 8;
/// The length of the paths left of the lanes at the ends of a piece which gains or loses lanes, metres.
const LANE_LEAD: f64 = 2.0;
/// How much a rolled path is raised for each unit of the sine of its roll as it is laid, metres.
const ROLL_RAISE: f64 = 0.75;

/// What a road is made of, as far as laying it out goes. A dirt road turns tighter and leaves others at sharper angles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum SurfaceType {
    #[default]
    Paved,
    Dirt,
}

impl SurfaceType {
    /// The word of a scenery.
    pub fn name(self) -> &'static str {
        match self {
            Self::Paved => "paved",
            Self::Dirt => "dirt",
        }
    }

    /// The type of a word.
    pub fn named(name: &str) -> Option<Self> {
        [Self::Paved, Self::Dirt]
            .into_iter()
            .find(|surface| surface.name() == name)
    }

    /// The material its surface gets unless told otherwise.
    pub fn default_material(self) -> &'static str {
        match self {
            Self::Paved => "asphaltdark1",
            Self::Dirt => "droga_polna",
        }
    }
}

/// What lies beside the lanes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SideKind {
    /// Nothing.
    #[default]
    None,
    /// Level with the surface, closed with a bank.
    Shoulder,
    /// Raised on a kerb.
    Sidewalk,
}

/// A side of a road.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Side {
    /// What it is.
    pub kind: SideKind,
    /// Metres.
    pub width: f32,
    /// What it is covered with.
    pub material: String,
}

/// The paint of the markings.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Markings {
    None,
    #[default]
    White,
    Orange,
}

impl Markings {
    pub(super) fn named(name: &str) -> Option<Self> {
        match name {
            "none" => Some(Self::None),
            "white" => Some(Self::White),
            "orange" => Some(Self::Orange),
            _ => None,
        }
    }
}

/// What keeps the two directions of a road apart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MedianKind {
    /// Nothing: the ground shows between two roadways.
    Gap,
    /// The surface goes on, marked as closed to the traffic.
    #[default]
    Painted,
    /// Raised on a kerb.
    Island,
}

impl MedianKind {
    pub(super) fn named(name: &str) -> Option<Self> {
        match name {
            "gap" => Some(Self::Gap),
            "painted" => Some(Self::Painted),
            "island" => Some(Self::Island),
            _ => None,
        }
    }
}

/// The strip between the two directions of a road.
#[derive(Clone, Debug, PartialEq)]
pub struct Median {
    /// What it is.
    pub kind: MedianKind,
    /// At the start and at the end of the axis, metres.
    pub width: [f32; 2],
    /// What an island is covered with.
    pub material: String,
    /// The length of the rounded end of an island at the start and at the end, metres. 0: cut straight.
    pub round: [f32; 2],
}

impl Default for Median {
    fn default() -> Self {
        Self {
            kind: MedianKind::Painted,
            width: [0.0; 2],
            material: "none".into(),
            round: [0.0; 2],
        }
    }
}

/// A slope from the edge of a road to the ground.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bank {
    /// At the start and at the end of the axis, metres.
    pub width: [f32; 2],
    /// How far under the edge of the road it ends, metres; negative if it rises.
    pub drop: [f32; 2],
}

impl Bank {
    pub(super) fn normalize(&mut self) {
        self.width = self.width.map(|width| clamp(width, 0.0, 100.0));
        self.drop = self.drop.map(|drop| clamp(drop, -100.0, 100.0));
    }
}

/// A lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lane {
    /// Metres, before the taper.
    pub width: f32,
    /// The speed limit, km/h. Not above 0: none.
    pub velocity: f32,
}

/// Which of two neighbouring lanes may be left across the line they share, for who looks along the axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LaneChange {
    /// The left one for the right one.
    pub to_right: bool,
    /// The right one for the left one.
    pub to_left: bool,
}

impl LaneChange {
    /// Neither.
    pub const NONE: Self = Self {
        to_right: false,
        to_left: false,
    };
    /// Both.
    pub const BOTH: Self = Self {
        to_right: true,
        to_left: true,
    };
}

/// A piece of a road. Its lanes go left to right for who looks along the axis: those going against it, the outermost first, then
/// those going along it.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadDefinition {
    /// The axis, as the path of a track.
    pub axis: Stretch,
    /// The lanes going along the axis, where there are the most of them.
    pub forward: i32,
    /// The lanes going against it.
    pub backward: i32,
    /// Of a lane which isn't told otherwise, metres.
    pub lane_width: f32,
    /// Of a lane which isn't told otherwise, km/h. Not above 0: none.
    pub velocity: f32,
    /// The lanes.
    pub lanes: Vec<Lane>,
    /// Whether lanes may be changed, for each pair of neighbours.
    pub changes: Vec<LaneChange>,
    /// What the widths of the lanes are multiplied by at the start and at the end.
    pub taper: [f32; 2],
    /// The material of the surface.
    pub surface: String,
    /// What it is made of.
    pub surface_type: SurfaceType,
    /// Metres of the road one length of the texture covers.
    pub texture_length: f32,
    /// The texture lies flat over the world, turned by so many degrees. None: it goes along the road.
    pub texture_angle: Option<f32>,
    /// To the left and to the right.
    pub sides: [Side; 2],
    /// Metres.
    pub kerb_height: f32,
    /// The width and the drop of the bank which closes a shoulder, metres.
    pub slope: [f32; 2],
    /// The paint.
    pub markings: Markings,
    /// The friction of the lanes.
    pub friction: f32,
    /// The distance between the sounds of the wheels, metres.
    pub sound_distance: f32,
    /// The state of the lanes, as the tracks have it.
    pub quality: i32,
    /// What it runs through.
    pub surroundings: Surroundings,
    /// How willingly the drivers take the road when they leave a junction, next to the others they can take there.
    pub weight: f32,
    /// Between the directions.
    pub median: Median,
    /// A kerb runs along the edge of the surface, to the left and to the right.
    pub kerbs: [bool; 2],
    /// Metres.
    pub kerb_width: f32,
    /// What the kerbs are made of.
    pub kerb_material: String,
    /// The slopes to the ground, to the left and to the right. None: a shoulder has [`RoadDefinition::slope`], anything else none.
    pub banks: [Option<Bank>; 2],
    /// What a bank is covered with, other than one of a shoulder.
    pub bank_material: String,
    /// It is a part of a roundabout. Who joins one gives way by the priorities of the junctions along it.
    pub roundabout: bool,
    /// How far what is seen of it rises and falls, metres; see [`super::rough_lift`].
    pub rough: f32,
    /// How long the waves are, metres.
    pub rough_wave: f32,
    /// The lanes it is short of at the start and at the end: along the axis and against it. They are the outermost ones.
    pub missing: [[i32; 2]; 2],
    /// The safety barriers.
    pub barriers: Vec<Barrier>,
    /// The bays for the buses.
    pub busbays: Vec<BusBay>,
    /// The bridges which carry it.
    pub bridges: Vec<Bridge>,
}

impl Default for RoadDefinition {
    fn default() -> Self {
        Self {
            axis: Stretch::default(),
            forward: 1,
            backward: 1,
            lane_width: 3.5,
            velocity: -1.0,
            lanes: Vec::new(),
            changes: Vec::new(),
            taper: [1.0; 2],
            surface: SurfaceType::Paved.default_material().into(),
            surface_type: SurfaceType::Paved,
            texture_length: 4.0,
            texture_angle: None,
            sides: Default::default(),
            kerb_height: 0.12,
            slope: [1.0, 0.4],
            markings: Markings::White,
            friction: 0.85,
            sound_distance: 25.0,
            quality: 15,
            surroundings: Surroundings::Flat,
            weight: 100.0,
            median: Median::default(),
            kerbs: [false; 2],
            kerb_width: 0.15,
            kerb_material: "none".into(),
            banks: [None; 2],
            bank_material: "none".into(),
            roundabout: false,
            rough: 0.0,
            rough_wave: 6.0,
            missing: [[0; 2]; 2],
            barriers: Vec::new(),
            busbays: Vec::new(),
            bridges: Vec::new(),
        }
    }
}

/// The number of lanes as an index: never below 0 once a road is normalized.
fn count(lanes: i32) -> usize {
    usize::try_from(lanes).unwrap_or(0)
}

/// An empty name of a material means none.
pub(super) fn or_none(material: &mut String) {
    if material.is_empty() {
        material.push_str("none");
    }
}

impl RoadDefinition {
    /// Brings it to a usable form: the values within their limits, an entry for each lane and for each pair of neighbours.
    pub fn normalize(&mut self) {
        self.forward = clamp(self.forward, 0, MOST_LANES);
        self.backward = clamp(self.backward, 0, MOST_LANES);
        for direction in 0..2 {
            let lanes = if direction == 0 {
                &mut self.forward
            } else {
                &mut self.backward
            };
            for end in &mut self.missing {
                end[direction] = clamp(end[direction], 0, *lanes);
            }
            // lanes it has at neither of its ends aren't there at all
            let both = self.missing[0][direction].min(self.missing[1][direction]);
            *lanes -= both;
            self.missing[0][direction] -= both;
            self.missing[1][direction] -= both;
        }
        if self.forward + self.backward == 0 {
            self.forward = 1;
        }
        for end in &mut self.missing {
            // there has to be a lane at each end
            if self.forward - end[0] + self.backward - end[1] < 1 {
                if self.forward > 0 {
                    end[0] = self.forward - 1;
                } else {
                    end[1] = self.backward - 1;
                }
            }
        }
        self.lane_width = self.lane_width.max(1.0);
        self.weight = clamp(self.weight, 0.0, 10_000.0);
        self.median.width = self.median.width.map(|width| clamp(width, 0.0, 100.0));
        self.median.round = self.median.round.map(|round| clamp(round, 0.0, 100.0));
        self.kerb_width = clamp(self.kerb_width, 0.05, 2.0);
        for material in [
            &mut self.median.material,
            &mut self.kerb_material,
            &mut self.bank_material,
            &mut self.surface,
        ] {
            or_none(material);
        }
        self.banks.iter_mut().flatten().for_each(Bank::normalize);
        self.taper = self.taper.map(|end| clamp(end, 0.25, 4.0));
        if self.texture_length < 0.01 {
            self.texture_length = 4.0;
        }
        let lanes = count(self.forward + self.backward);
        if self.lanes.len() != lanes {
            let fresh = Lane {
                width: self.lane_width,
                velocity: self.velocity,
            };
            self.lanes = vec![fresh; lanes];
        }
        for lane in &mut self.lanes {
            lane.width = lane.width.max(1.0);
        }
        if self.changes.len() != lanes - 1 {
            self.changes = (0..lanes - 1)
                .map(|boundary| self.default_change(boundary))
                .collect();
        }
        if !self.barriers.is_empty() {
            let length = self.length();
            barrier::normalize(&mut self.barriers, length);
        }
        if !self.busbays.is_empty() {
            let length = self.length();
            busbay::normalize(&mut self.busbays, length);
        }
        if !self.bridges.is_empty() {
            let length = self.length();
            bridge::normalize(&mut self.bridges, length);
        }
    }

    /// Whether it has other lanes at its end than at its start.
    pub fn is_changing(&self) -> bool {
        self.missing != [[0; 2]; 2]
    }

    /// Sets the lanes at the start and at the end, along the axis and against it.
    pub fn set_lanes(&mut self, start: [i32; 2], end: [i32; 2]) {
        let most = [0, 1].map(|direction| clamp(start[direction].max(end[direction]), 0, MOST_LANES));
        if most != [self.forward, self.backward] {
            // another set of lanes starts with the common width and speed limit, and the default rules for changing them
            [self.forward, self.backward] = most;
            self.lanes.clear();
            self.changes.clear();
        }
        self.missing =
            [start, end].map(|end| [0, 1].map(|direction| most[direction] - end[direction].max(0)));
        self.normalize();
    }

    /// The lanes at the start (0) or the end (1) of the axis: those going along it, or those against it.
    pub fn lanes_at(&self, end: usize, along: bool) -> i32 {
        if along {
            self.forward - self.missing[end][0]
        } else {
            self.backward - self.missing[end][1]
        }
    }

    /// Whether it has a lane at an end of the axis.
    pub fn has_lane(&self, lane: usize, end: usize) -> bool {
        // counted outwards from where the directions meet, it is the outermost ones it is short of
        let against = count(self.backward);
        if lane < against {
            lane >= count(self.missing[end][1])
        } else {
            lane - against < count(self.forward - self.missing[end][0])
        }
    }

    /// Whether a lane goes along the axis.
    pub fn is_along(&self, lane: usize) -> bool {
        lane >= count(self.backward)
    }

    /// The name of a lane: `f1` to `fn` go along the axis and `b1` to `bn` against it, both counted outwards from where the
    /// directions meet.
    pub fn lane_name(&self, lane: usize) -> String {
        let against = count(self.backward);
        if lane < against {
            format!("b{}", against - lane)
        } else {
            format!("f{}", lane - against + 1)
        }
    }

    /// The number of a lane by its direction and its number from where the directions meet, from 1.
    pub fn lane_number(&self, along: bool, number: i32) -> Option<usize> {
        let lanes = if along { self.forward } else { self.backward };
        (1..=lanes).contains(&number).then(|| {
            count(if along {
                self.backward + number - 1
            } else {
                self.backward - number
            })
        })
    }

    /// The number of a lane by its name.
    pub fn lane_named(&self, name: &str) -> Option<usize> {
        let (direction, digits) = name.split_at_checked(1)?;
        let along = match direction {
            "f" => true,
            "b" => false,
            _ => return None,
        };
        let digits = Some(digits).filter(|digits| {
            (1..=2).contains(&digits.len()) && digits.bytes().all(|digit| digit.is_ascii_digit())
        })?;
        self.lane_number(along, digits.parse().ok()?)
    }

    /// Whether the lanes on the two sides of a boundary may be changed, where the scenery doesn't say.
    pub fn default_change(&self, boundary: usize) -> LaneChange {
        let opposite = self.backward > 0 && self.forward > 0 && boundary + 1 == count(self.backward);
        // overtaking over the oncoming lane is left for simple roads of two lanes
        if !opposite || (self.forward == 1 && self.backward == 1) {
            LaneChange::BOTH
        } else {
            LaneChange::NONE
        }
    }

    /// The width of the lanes at an end of the axis, before the taper, metres.
    pub fn width(&self, end: usize) -> f64 {
        self.lanes_before(self.lanes.len(), end)
    }

    /// The width of the lanes to the left of one, at an end of the axis.
    fn lanes_before(&self, lane: usize, end: usize) -> f64 {
        (self.lanes.iter().enumerate().take(lane))
            .filter(|(lane, _)| self.has_lane(*lane, end))
            .map(|(_, lane)| f64::from(lane.width))
            .sum()
    }

    /// From the axis to the middle of a lane at an end of the axis, positive to the left, before the taper. A lane it is short of
    /// there is where the lane is it comes out of, or goes into.
    pub fn lane_offset(&self, lane: usize, end: usize) -> f64 {
        let against = count(self.backward);
        let mut lane = lane;
        if lane < self.lanes.len() && !self.has_lane(lane, end) {
            // the outermost lane its direction has there; without one, the line the directions meet at
            if self.lanes_at(end, lane >= against) < 1 {
                return self.divide(end);
            }
            lane = if lane < against {
                count(self.missing[end][1])
            } else {
                against + count(self.lanes_at(end, true) - 1)
            };
        }
        let offset = 0.5 * self.width(end) - self.lanes_before(lane, end);
        self.lanes
            .get(lane)
            .map_or(offset, |lane| offset - 0.5 * f64::from(lane.width))
    }

    /// The same with the taper and what is between the directions, at the start and at the end.
    fn lane_offsets(&self, lane: usize) -> [f64; 2] {
        let side = if self.is_along(lane) { -0.5 } else { 0.5 };
        [0, 1].map(|end| {
            self.lane_offset(lane, end) * f64::from(self.taper[end]) + side * self.median_width(end as f64)
        })
    }

    /// From the axis to the middle of a lane at a part of the length of the axis, metres.
    pub fn lane_position(&self, lane: usize, fraction: f64) -> f64 {
        let [begin, end] = self.lane_offsets(lane);
        mix(begin, end, taper(fraction))
    }

    /// The width of the lanes at a part of the length of the axis, with the taper, metres.
    pub fn breadth(&self, fraction: f64) -> f64 {
        let [begin, end] = [0, 1].map(|end| self.width(end) * f64::from(self.taper[end]));
        mix(begin, end, taper(fraction))
    }

    /// Whether the two directions are kept apart anywhere along it.
    pub fn is_divided(&self) -> bool {
        self.forward > 0 && self.backward > 0 && self.median.width.iter().any(|width| *width > 0.0)
    }

    /// How far apart the two directions are at a part of the axis, metres.
    pub fn median_width(&self, fraction: f64) -> f64 {
        if !self.is_divided() {
            return 0.0;
        }
        let [begin, end] = self.median.width.map(f64::from);
        mix(begin, end, taper(fraction))
    }

    /// From the axis to the line the two directions meet at, at an end of the axis, on a road which doesn't keep them apart.
    fn divide(&self, end: usize) -> f64 {
        0.5 * self.width(end) - self.lanes_before(count(self.backward), end)
    }

    /// The same at a part of the length of the axis, with the taper, metres.
    pub fn middle(&self, fraction: f64) -> f64 {
        let [begin, end] = [0, 1].map(|end| self.divide(end) * f64::from(self.taper[end]));
        mix(begin, end, taper(fraction))
    }

    /// The width of the whole roadway at a part of the axis: the lanes and what is between the directions, metres.
    pub fn span(&self, fraction: f64) -> f64 {
        self.breadth(fraction) + self.median_width(fraction)
    }

    /// The path of the middle of a lane, laid the way its traffic goes. `raised`: paths with a roll are raised as they are laid
    /// ([`crate::Settings::raise_cant`]), which this one makes up for.
    pub fn lane_path(&self, lane: usize, raised: bool) -> Stretch {
        let line = Axis::new(&self.axis).beside(&self.axis, 0.0, 1.0, self.lane_offsets(lane));
        lane_shape(line, !self.is_along(lane), raised)
    }

    /// The path from the middle of a lane to the middle of another over a part of the axis, between two of its parameters, laid the
    /// way the traffic goes.
    pub fn way_path(&self, lane: usize, to_lane: usize, range: [f64; 2], raised: bool) -> Stretch {
        let axis = Axis::new(&self.axis);
        // who goes against the axis comes to the part by its far end
        let lanes = if self.is_along(lane) {
            [lane, to_lane]
        } else {
            [to_lane, lane]
        };
        let offsets = [0, 1].map(|end| self.lane_position(lanes[end], axis.fraction(range[end])));
        lane_shape(
            axis.beside(&self.axis, range[0], range[1], offsets),
            !self.is_along(lane),
            raised,
        )
    }

    /// The part of the axis, by its parameter, over which a piece which gains or loses lanes leads those of one end to those of the
    /// other. Before and after it there is a short path of each lane of that end.
    pub fn change_range(&self) -> [f64; 2] {
        let axis = Axis::new(&self.axis);
        let lead = LANE_LEAD.min(0.2 * axis.length());
        [axis.parameter(lead), axis.parameter(axis.length() - lead)]
    }

    /// The length of the axis, metres.
    pub fn length(&self) -> f64 {
        Axis::new(&self.axis).length()
    }
}

/// `glm::mix`.
fn mix(a: f64, b: f64, t: f64) -> f64 {
    lerp(a, b, t)
}

/// A line laid along the axis made the path of a lane.
pub(super) fn lane_shape(mut path: Stretch, against: bool, raised: bool) -> Stretch {
    if against {
        path = Stretch {
            start: path.end,
            control1: path.control2,
            control2: path.control1,
            end: path.start,
            roll: [-path.roll[1], -path.roll[0]],
            ..path
        };
    }
    if raised {
        // the surface of the road stays where it is
        path.start = raise(path.start, path.roll[0], -ROLL_RAISE);
        path.end = raise(path.end, path.roll[1], -ROLL_RAISE);
    }
    path
}

fn raise(point: DVec3, roll: f32, by: f64) -> DVec3 {
    point + DVec3::Y * (rsz_core::math::sin(f64::from(roll).to_radians()).abs() * by)
}

/// The point of a rolled path as it is once it is laid.
pub(super) fn as_laid(point: DVec3, roll: f32) -> DVec3 {
    raise(point, roll, ROLL_RAISE)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn straight(length: f64) -> RoadDefinition {
        let mut road = RoadDefinition {
            axis: Stretch {
                end: DVec3::new(0.0, 0.0, length),
                ..Stretch::default()
            },
            ..RoadDefinition::default()
        };
        road.normalize();
        road
    }

    #[test]
    fn the_lanes_of_a_plain_road() {
        let road = straight(100.0);
        assert_eq!((road.lane_name(0), road.lane_name(1)), ("b1".into(), "f1".into()));
        assert_eq!(
            ["b1", "f1", "f2", "f0", "x1", "f", "f001", "ł1"].map(|name| road.lane_named(name)),
            [Some(0), Some(1), None, None, None, None, None, None]
        );
        // the traffic keeps to the right: who goes along +z is at -x
        let along = road.lane_path(1, true);
        assert_eq!(
            (along.start, along.end),
            (DVec3::new(-1.75, 0.0, 0.0), DVec3::new(-1.75, 0.0, 100.0))
        );
        let against = road.lane_path(0, true);
        assert_eq!(
            (against.start, against.end),
            (DVec3::new(1.75, 0.0, 100.0), DVec3::new(1.75, 0.0, 0.0))
        );
        assert_eq!(road.changes, [LaneChange::BOTH]);
        assert_eq!(road.span(0.5), 7.0);
    }

    #[test]
    fn a_road_which_gains_lanes_and_is_divided() {
        let mut road = straight(100.0);
        road.set_lanes([1, 1], [3, 1]);
        assert!(road.is_changing());
        assert_eq!((road.lanes.len(), road.missing), (4, [[2, 0], [0, 0]]));
        assert_eq!((road.lanes_at(0, true), road.lanes_at(1, true)), (1, 3));
        assert_eq!(
            [1, 2, 3].map(|lane| (road.has_lane(lane, 0), road.has_lane(lane, 1))),
            [(true, true), (false, true), (false, true)]
        );
        // the lanes gained come out of the outermost lane there is
        assert_eq!([1, 2, 3].map(|lane| road.lane_offset(lane, 0)), [-1.75; 3]);
        assert_eq!(
            [0, 1, 2, 3].map(|lane| road.lane_offset(lane, 1)),
            [5.25, 1.75, -1.75, -5.25]
        );
        assert_eq!(
            (road.breadth(0.0), road.breadth(0.5), road.breadth(1.0)),
            (7.0, 10.5, 14.0)
        );
        assert_eq!((road.middle(0.0), road.middle(1.0)), (0.0, 3.5));
        // overtaking only within a direction
        assert_eq!(
            road.changes,
            [LaneChange::NONE, LaneChange::BOTH, LaneChange::BOTH]
        );
        road.median.width = [0.0, 4.0];
        assert!(road.is_divided());
        assert_eq!(
            (road.lane_position(0, 1.0), road.lane_position(1, 1.0)),
            (7.25, -0.25)
        );
        assert_eq!(road.span(1.0), 18.0);
        let range = road.change_range();
        assert!((range[0] - 0.02).abs() < 1e-9 && (range[1] - 0.98).abs() < 1e-9);
        let way = road.way_path(1, 3, range, true);
        assert!((way.start.z - 2.0).abs() < 1e-9 && (way.end.z - 98.0).abs() < 1e-9);
        assert!((way.end.x - road.lane_position(3, 0.98)).abs() < 1e-9);
    }

    #[test]
    fn a_direction_which_ends() {
        let mut road = straight(50.0);
        road.set_lanes([1, 1], [1, 0]);
        assert_eq!((road.lanes.len(), road.missing), (2, [[0, 0], [0, 1]]));
        // to the line the directions meet at
        assert_eq!(road.lane_offset(0, 1), 1.75);
        // no lane at all at the end: one stays
        road.set_lanes([2, 0], [0, 0]);
        assert_eq!((road.lanes_at(0, true), road.lanes_at(1, true)), (2, 1));
    }

    #[test]
    fn a_rolled_lane_is_lowered_by_what_it_is_raised_later() {
        let mut road = straight(100.0);
        road.axis.roll = [4.0, 4.0];
        let (raised, flat) = (road.lane_path(1, true), road.lane_path(1, false));
        assert!(raised.start.y < flat.start.y);
        assert!((as_laid(raised.start, raised.roll[0]) - flat.start).length() < 1e-12);
        assert_eq!(road.lane_path(0, false).roll, [-4.0, -4.0]);
    }

    #[test]
    fn hostile_values_are_held_within_their_limits() {
        let mut road = RoadDefinition {
            forward: i32::MAX,
            backward: i32::MIN,
            missing: [[i32::MAX; 2], [i32::MIN; 2]],
            lane_width: -5.0,
            taper: [1e30, -1.0],
            ..RoadDefinition::default()
        };
        road.normalize();
        assert_eq!((road.forward, road.backward, road.lanes.len()), (8, 0, 8));
        assert_eq!(road.missing[0], [7, 0]);
        assert_eq!((road.lanes[0].width, road.taper), (1.0, [4.0, 0.25]));
    }

    #[test]
    fn the_types_of_surfaces_by_their_names() {
        for surface in [SurfaceType::Paved, SurfaceType::Dirt] {
            assert_eq!(SurfaceType::named(surface.name()), Some(surface));
        }
        assert_eq!(
            (SurfaceType::named("gravel"), SurfaceType::named("")),
            (None, None)
        );
        assert_eq!(SurfaceType::Dirt.default_material(), "droga_polna");
    }
}
