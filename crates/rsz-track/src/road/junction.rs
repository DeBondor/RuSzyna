// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Road.h, world/Road.cpp
//! A junction of roads as a scenery describes it: where each road ends (an arm), its lanes there, and who gives way.
//!
//! ```text
//! node <max> <min> <name> junction <centre> arm <position> <direction x z> <lanes in> <lanes out> <lane width> ...
//!     [<property> <values>]... endjunction
//! ```
//!
//! `priority <arm> none|main|yield|stop`, `turns <arm> <lane in> <letters of l, s, r>`, `armmedian <arm> <width>`, `stopline <arm>`,
//! `crosswalk <arm> <length>`, `cornerbank <arm> <bank>`, `velocity`, `friction`, `environment`, and the look as of a road. Arms are
//! counted from 1, lanes from the middle of the road.

use std::f64::consts::FRAC_PI_2;

use rsz_core::glam::{DVec2, DVec3};
use rsz_core::math;
use rsz_scenery::{Stretch, Surroundings};

use super::axis::plan;
use super::definition::{Bank, MOST_LANES, Markings, MedianKind, RoadDefinition, Side, or_none};
use super::read;
use crate::num::clamp;
use crate::words::{Words, shown};

/// The most roads which meet in one: a lane has three ways out at most.
const MOST_ARMS: usize = 4;
/// The pieces a rounded corner is made of.
const CORNER_STEPS: i32 = 6;

/// What the vehicles coming by a road are to do about those coming by the others.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RightOfWay {
    /// The rule of the right hand.
    #[default]
    None,
    /// The others give way.
    Main,
    /// They give way.
    Yield,
    /// They stop, then give way.
    Stop,
}

/// The ways a lane leading into a junction can be left by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub struct Turns {
    pub left: bool,
    pub straight: bool,
    pub right: bool,
}

impl Turns {
    /// Whether nothing is said: the junction works it out itself.
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

/// Where a road ends at a junction.
#[derive(Clone, Debug, PartialEq)]
pub struct Arm {
    /// The middle of the end of the road.
    pub position: DVec3,
    /// The way out of the junction, seen from above (`x`, `z`); a unit vector.
    pub direction: DVec2,
    /// The lanes leading into the junction.
    pub incoming: i32,
    /// Those leading out of it.
    pub outgoing: i32,
    /// The width of a lane, metres.
    pub width: f32,
    /// A line is painted across the lanes leading in.
    pub stop_line: bool,
    /// How far apart the two directions of the road are there, metres.
    pub median: f32,
    /// The length of the pedestrian crossing painted there, metres. 0: none.
    pub crosswalk: f32,
    /// The slope to the ground from the corner which starts at the left edge of this road, for who looks out of the junction, to the
    /// next road.
    pub bank: Option<Bank>,
    /// Who gives way.
    pub priority: RightOfWay,
    /// The ways each lane leading in can be left by, from the middle of the road.
    pub turns: Vec<Turns>,
}

impl Default for Arm {
    fn default() -> Self {
        Self {
            position: DVec3::ZERO,
            direction: DVec2::Y,
            incoming: 1,
            outgoing: 1,
            width: 3.5,
            stop_line: false,
            median: 0.0,
            crosswalk: 0.0,
            bank: None,
            priority: RightOfWay::None,
            turns: Vec::new(),
        }
    }
}

/// A junction of roads.
#[derive(Clone, Debug, PartialEq)]
pub struct JunctionDefinition {
    /// Its middle.
    pub centre: DVec3,
    /// The roads.
    pub arms: Vec<Arm>,
    /// The material of the surface.
    pub surface: String,
    /// Metres one length of the texture covers.
    pub texture_length: f32,
    /// As of a road.
    pub texture_angle: Option<f32>,
    /// The paint.
    pub markings: Markings,
    /// What the corners between the roads are lined with.
    pub side: Side,
    /// A kerb runs around the corners.
    pub kerbs: bool,
    /// Metres.
    pub kerb_width: f32,
    /// What the kerbs are made of.
    pub kerb_material: String,
    /// Metres.
    pub kerb_height: f32,
    /// The width and the drop of the bank which closes a shoulder, metres.
    pub slope: [f32; 2],
    /// What a bank of a corner is covered with, other than one of a shoulder.
    pub bank_material: String,
    /// Of a junction of two roads: what is between the directions.
    pub median: MedianKind,
    /// What an island is covered with.
    pub median_material: String,
    /// The speed limit on the way through, km/h. Not above 0: none.
    pub velocity: f32,
    /// The friction of the ways through.
    pub friction: f32,
    /// The distance between the sounds of the wheels, metres.
    pub sound_distance: f32,
    /// The state of the ways through, as the tracks have it.
    pub quality: i32,
    /// What it lies in.
    pub surroundings: Surroundings,
}

impl Default for JunctionDefinition {
    fn default() -> Self {
        let road = RoadDefinition::default();
        Self {
            centre: DVec3::ZERO,
            arms: Vec::new(),
            surface: road.surface,
            texture_length: road.texture_length,
            texture_angle: None,
            markings: road.markings,
            side: Side::default(),
            kerbs: false,
            kerb_width: road.kerb_width,
            kerb_material: road.kerb_material,
            kerb_height: road.kerb_height,
            slope: road.slope,
            bank_material: road.bank_material,
            median: MedianKind::Painted,
            median_material: "none".into(),
            velocity: 30.0,
            friction: road.friction,
            sound_distance: road.sound_distance,
            quality: road.quality,
            surroundings: road.surroundings,
        }
    }
}

/// A direction on the plan as a level vector.
pub(super) fn flat(direction: DVec2) -> DVec3 {
    DVec3::new(direction.x, 0.0, direction.y)
}

/// The direction to the left of one on the plan.
pub(super) fn left_of(direction: DVec2) -> DVec2 {
    DVec2::new(direction.y, -direction.x)
}

/// The angle of the turn from one direction to another, radians, positive to the left.
pub(super) fn turn_angle(from: DVec2, to: DVec2) -> f64 {
    math::atan2(to.dot(left_of(from)), to.dot(from))
}

impl JunctionDefinition {
    /// Reads what an entry has between `junction` and `endjunction`, in the world moved by `offset`. The second value says what
    /// couldn't be read; the rest is read anyway.
    pub fn read(words: &[String], offset: DVec3) -> (Self, Vec<String>) {
        let mut words = Words::new(words);
        let junction = Self::read_words(&mut words, offset);
        (junction, words.finish())
    }

    pub(crate) fn read_words(words: &mut Words<'_>, offset: DVec3) -> Self {
        let mut junction = Self {
            centre: words.point("the centre") + offset,
            ..Self::default()
        };
        // what is said of the arms may come before them
        let mut later: Vec<(i32, Property)> = Vec::new();
        while let Some(property) = words.next() {
            junction.take(&property, words, offset, &mut later);
        }
        for (number, property) in later {
            let arm = usize::try_from(number)
                .ok()
                .and_then(|number| number.checked_sub(1));
            match arm.and_then(|arm| junction.arms.get_mut(arm)) {
                Some(arm) => property.set(arm, words),
                None => words.problem(format!("there is no arm {number}")),
            }
        }
        let arms = junction.arms.len();
        if !(2..=MOST_ARMS).contains(&arms) {
            words.problem(format!("there are {arms} arms, expected 2 to 4"));
            junction.arms.truncate(MOST_ARMS);
        }
        junction.normalize();
        junction
    }

    fn take(
        &mut self,
        property: &str,
        words: &mut Words<'_>,
        offset: DVec3,
        later: &mut Vec<(i32, Property)>,
    ) {
        /// A broken entry can't take the memory.
        const MOST_READ: usize = 1000;
        if let Some(kind) = Property::named(property) {
            let number = words.whole("the number of an arm");
            let property = kind(words);
            if later.len() < MOST_READ {
                later.push((number, property));
            }
            return;
        }
        match property {
            "arm" => {
                let arm = Arm {
                    position: words.point("the place of an arm") + offset,
                    direction: DVec2::from([(); 2].map(|()| words.number("the direction of an arm"))),
                    incoming: words.whole("the lanes leading in"),
                    outgoing: words.whole("the lanes leading out"),
                    width: words.float("the width of a lane"),
                    ..Arm::default()
                };
                if self.arms.len() < MOST_READ {
                    self.arms.push(arm);
                }
            }
            "surface" => self.surface = words.file("the material of the surface"),
            "texlength" => self.texture_length = words.float("the length of the texture"),
            "texangle" => self.texture_angle = Some(words.float("the angle of the texture")),
            "markings" => self.markings = read::markings(words),
            "side" => self.side = read::side(words),
            "kerb" => self.kerb_height = words.float("the height of the kerb"),
            "slope" => self.slope = words.pair("the slope"),
            "kerbs" => {
                self.kerbs = true;
                self.kerb_width = words.float("the width of the kerbs");
                self.kerb_material = words.file("the material of the kerbs");
            }
            "bankmaterial" => self.bank_material = words.file("the material of the banks"),
            "median" => {
                self.median = read::median(words);
                self.median_material = words.file("the material of the median");
            }
            "velocity" => self.velocity = words.float("the speed limit"),
            "friction" => self.friction = words.float("the friction"),
            "environment" => self.surroundings = read::surroundings(words),
            _ => words.problem(format!("unknown property \"{}\"", shown(property))),
        }
    }

    /// Brings it to a usable form.
    pub fn normalize(&mut self) {
        for arm in &mut self.arms {
            arm.incoming = clamp(arm.incoming, 0, MOST_LANES);
            arm.outgoing = clamp(arm.outgoing, 0, MOST_LANES);
            arm.width = arm.width.max(1.0);
            let divided = arm.incoming > 0 && arm.outgoing > 0;
            arm.median = if divided {
                clamp(arm.median, 0.0, 100.0)
            } else {
                0.0
            };
            arm.crosswalk = clamp(arm.crosswalk, 0.0, 20.0);
            arm.bank.iter_mut().for_each(Bank::normalize);
            let length = arm.direction.length();
            arm.direction = if length > 1e-6 && length.is_finite() {
                arm.direction / length
            } else {
                DVec2::Y
            };
            arm.turns.truncate(arm.incoming as usize);
        }
        self.side.width = self.side.width.max(0.0);
        self.kerb_height = self.kerb_height.max(0.0);
        self.kerb_width = clamp(self.kerb_width, 0.05, 2.0);
        for material in [
            &mut self.kerb_material,
            &mut self.bank_material,
            &mut self.median_material,
            &mut self.surface,
        ] {
            or_none(material);
        }
        self.slope = self.slope.map(|slope| slope.max(0.0));
        if self.texture_length < 0.01 {
            self.texture_length = 4.0;
        }
    }

    /// The width of the road at an arm, metres.
    pub fn arm_width(&self, arm: usize) -> f64 {
        self.arms.get(arm).map_or(0.0, |arm| {
            f64::from(arm.incoming + arm.outgoing) * f64::from(arm.width) + f64::from(arm.median)
        })
    }

    /// Where a lane of an arm meets the junction; the lanes in and those out are counted from the middle of the road, from 1.
    pub fn lane_point(&self, arm: usize, incoming: bool, lane: i32) -> DVec3 {
        let half = 0.5 * self.arm_width(arm);
        let Some(arm) = self.arms.get(arm) else {
            return DVec3::ZERO;
        };
        // for who looks out of the junction those coming in are on the left side of the road
        let width = f64::from(arm.width);
        let divide = half - f64::from(arm.incoming) * width;
        let aside = (f64::from(lane) - 0.5) * width;
        let offset = if incoming {
            divide + aside
        } else {
            divide - f64::from(arm.median) - aside
        };
        arm.position + flat(left_of(arm.direction)) * offset
    }

    /// The edge of the surface: for each arm, in the order they are met going around from +z to +x, the points of the end of the road
    /// (from its right to its left, for who looks out) and those of the rounded corner after it.
    pub fn outline(&self) -> Vec<DVec3> {
        let heading = |arm: usize| math::atan2(self.arms[arm].direction.x, self.arms[arm].direction.y);
        let mut order: Vec<usize> = (0..self.arms.len()).collect();
        order.sort_by(|a, b| heading(*a).total_cmp(&heading(*b)));
        let edges = |arm: usize| {
            let half = flat(left_of(self.arms[arm].direction)) * (0.5 * self.arm_width(arm));
            (self.arms[arm].position - half, self.arms[arm].position + half)
        };
        let mut points = Vec::new();
        for (index, arm) in order.iter().enumerate() {
            let next = order[(index + 1) % order.len()];
            let ((right, left), (corner, _)) = (edges(*arm), edges(next));
            points.extend([right, left]);
            // bent towards the point where the edges of both roads would meet, if there is a sensible one
            let (own, other) = (self.arms[*arm].direction, self.arms[next].direction);
            let mut control = 0.5 * (left + corner);
            let cross = own.perp_dot(other);
            if cross.abs() > 0.05 {
                let apart = plan(corner) - plan(left);
                let (t, s) = (-apart.perp_dot(other) / cross, -apart.perp_dot(own) / cross);
                if t > 0.0 && s > 0.0 && t < 100.0 && s < 100.0 {
                    let height = control.y;
                    control = left - flat(own) * t;
                    control.y = height;
                }
            }
            points.extend((1..CORNER_STEPS).map(|step| {
                let t = f64::from(step) / f64::from(CORNER_STEPS);
                let u = 1.0 - t;
                u * u * left + 2.0 * u * t * control + t * t * corner
            }));
        }
        points
    }

    /// A junction of two roads is a stretch where a road changes its lanes, which a road does by itself: this one. None: there are more
    /// roads.
    pub fn as_road(&self) -> Option<RoadDefinition> {
        let [from, to] = &self.arms[..] else { return None };
        let span = from.position.distance(to.position);
        if span.is_nan() || span < 0.1 {
            return None;
        }
        let mut road = RoadDefinition {
            // from the first road to the second, leaving the one and joining the other the way they go
            axis: Stretch {
                start: from.position,
                control1: -flat(from.direction) * (0.39 * span),
                control2: -flat(to.direction) * (0.39 * span),
                end: to.position,
                ..Stretch::default()
            },
            lane_width: from.width,
            velocity: self.velocity,
            ..RoadDefinition::default()
        };
        // at the first road the lanes leading in go the way the axis does, at the second one those leading out
        road.set_lanes([from.incoming, from.outgoing], [to.outgoing, to.incoming]);
        road.taper = [
            1.0,
            if from.width > 0.0 {
                to.width / from.width
            } else {
                1.0
            },
        ];
        road.median.kind = self.median;
        road.median.material.clone_from(&self.median_material);
        road.median.width = [from.median, to.median];
        road.surface.clone_from(&self.surface);
        road.texture_length = self.texture_length;
        road.texture_angle = self.texture_angle;
        road.markings = self.markings;
        road.sides = [self.side.clone(), self.side.clone()];
        road.kerbs = [self.kerbs; 2];
        road.kerb_width = self.kerb_width;
        road.kerb_material.clone_from(&self.kerb_material);
        road.kerb_height = self.kerb_height;
        road.slope = self.slope;
        // the bank of the corner which starts at the first road runs along the right edge, the other one along the left edge, the
        // other way
        let turned = to.bank.map(|bank| Bank {
            width: [bank.width[1], bank.width[0]],
            drop: [bank.drop[1], bank.drop[0]],
        });
        road.banks = [turned, from.bank];
        road.bank_material.clone_from(&self.bank_material);
        road.friction = self.friction;
        road.sound_distance = self.sound_distance;
        road.quality = self.quality;
        road.surroundings = self.surroundings;
        road.normalize();
        Some(road)
    }
}

/// What is said of an arm by its number.
enum Property {
    StopLine,
    Median(f32),
    Crosswalk(f32),
    Bank(Bank),
    Priority(String),
    Turns(i32, String),
}

impl Property {
    /// How a property is read after the number of its arm.
    fn named(name: &str) -> Option<fn(&mut Words<'_>) -> Self> {
        Some(match name {
            "stopline" => |_| Self::StopLine,
            "armmedian" => |words| Self::Median(words.float("the width of the median")),
            "crosswalk" => |words| Self::Crosswalk(words.float("the length of a crosswalk")),
            "cornerbank" => |words| Self::Bank(read::bank(words)),
            "priority" => |words| Self::Priority(words.word("the right of way")),
            "turns" => |words| {
                Self::Turns(
                    words.whole("the number of a lane"),
                    words.word("the ways out of a lane"),
                )
            },
            _ => return None,
        })
    }

    fn set(self, arm: &mut Arm, words: &mut Words<'_>) {
        match self {
            Self::StopLine => arm.stop_line = true,
            Self::Median(width) => arm.median = width,
            Self::Crosswalk(length) => arm.crosswalk = length,
            Self::Bank(bank) => arm.bank = Some(bank),
            Self::Priority(name) => {
                arm.priority = match name.as_str() {
                    "main" => RightOfWay::Main,
                    "yield" => RightOfWay::Yield,
                    "stop" => RightOfWay::Stop,
                    "none" => RightOfWay::None,
                    _ => {
                        words.problem(format!(
                            "expected none, main, yield or stop for the right of way, found \"{}\"",
                            shown(&name)
                        ));
                        RightOfWay::None
                    }
                }
            }
            Self::Turns(lane, ways) => {
                if !(1..=arm.incoming.min(MOST_LANES)).contains(&lane) {
                    words.problem(format!("there is no lane {lane} leading in"));
                    return;
                }
                let lane = lane as usize;
                if arm.turns.len() < lane {
                    arm.turns.resize(lane, Turns::default());
                }
                arm.turns[lane - 1] = Turns {
                    left: ways.contains('l'),
                    straight: ways.contains('s'),
                    right: ways.contains('r'),
                };
            }
        }
    }
}

/// Which way an exit of a junction leads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[allow(missing_docs)]
pub enum WayKind {
    Left,
    Straight,
    Right,
}

/// What each of the exits is, by the angle of the turn to it, from the leftmost to the rightmost.
pub(super) fn kinds_of(turns: &[f64]) -> Vec<WayKind> {
    use WayKind::{Left, Right, Straight};
    /// 50 degrees.
    const SIDEWAYS: f64 = FRAC_PI_2 * 5.0 / 9.0;
    let mut kinds: Vec<_> = (turns.iter())
        .map(|turn| match turn {
            turn if *turn > SIDEWAYS => Left,
            turn if *turn < -SIDEWAYS => Right,
            _ => Straight,
        })
        .collect();
    match &mut kinds[..] {
        [first, _, last] => (*first, *last) = (Left, Right),
        // two of the same kind are told apart by which is more to the left
        [first, second] if first == second => match first {
            Right => *first = Straight,
            Left => *second = Straight,
            Straight => (*first, *second) = (Left, Right),
        },
        _ => {}
    }
    if kinds.len() == 3 {
        // the original has the one between them straight ahead, whatever its angle
        kinds[1] = Straight;
    }
    kinds
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn read(text: &str) -> (JunctionDefinition, usize) {
        let words: Vec<String> = text.split_whitespace().map(str::to_owned).collect();
        let (junction, problems) = JunctionDefinition::read(&words, DVec3::ZERO);
        (junction, problems.len())
    }

    /// Roads to the north (+z), the east, the south.
    const ARMS: &str = "arm 0 0 10 0 2 1 1 3.5 arm 10 0 0 1 0 2 1 3 arm 0 0 -10 0 -1 1 1 3.5";

    #[test]
    fn a_junction_is_read() {
        let (junction, problems) = read(&format!(
            "0 0 0 priority 1 main priority 2 stop stopline 2 turns 2 2 sr {ARMS} armmedian 2 1.5 crosswalk 3 4 cornerbank 1 1 0.5 2 1 \
             velocity 40 side sidewalk 2 slabs kerbs 0.2 stone kerb 0.1 median island grass environment bridge"
        ));
        assert_eq!(problems, 0);
        let [north, east, south] = &junction.arms[..] else {
            panic!()
        };
        assert_eq!((north.direction, north.priority), (DVec2::Y, RightOfWay::Main));
        assert_eq!(
            (east.priority, east.stop_line, east.median),
            (RightOfWay::Stop, true, 1.5)
        );
        assert_eq!(east.turns[0], Turns::default());
        assert_eq!(
            (east.turns[1].left, east.turns[1].straight, east.turns[1].right),
            (false, true, true)
        );
        assert_eq!((south.crosswalk, north.bank.unwrap().width), (4.0, [1.0, 2.0]));
        assert_eq!((junction.velocity, junction.kerbs), (40.0, true));
        assert_eq!(junction.arm_width(1), 10.5);
        // out of the junction to the east is +x: to its left is -z. The lanes in are there
        assert_eq!(junction.lane_point(1, true, 1), DVec3::new(10.0, 0.0, -0.75));
        assert_eq!(junction.lane_point(1, true, 2), DVec3::new(10.0, 0.0, -3.75));
        assert_eq!(junction.lane_point(1, false, 1), DVec3::new(10.0, 0.0, 3.75));
        let outline = junction.outline();
        assert_eq!(outline.len(), 3 * 7);
        // the north road, from its right (-x) to its left, then the corner to the east
        assert_eq!(
            outline[..2],
            [DVec3::new(-3.5, 0.0, 10.0), DVec3::new(3.5, 0.0, 10.0)]
        );
        assert!(outline[2..7].iter().all(|point| point.x > 3.5 && point.z < 10.0));
    }

    #[test]
    fn what_can_not_be_read_is_told() {
        for (text, count) in [
            ("priority 9 main", 1),
            ("priority 1 first", 1),
            ("turns 1 2 l", 1),
            ("stopline 0", 1),
            ("arm 0 0 0 0 0 1 1 3 arm 0 0 0 0 0 1 1 3", 1),
            ("lights 3", 2),
        ] {
            assert_eq!(read(&format!("0 0 0 {ARMS} {text}")).1, count, "{text}");
        }
        assert_eq!(read("0 0 0").1, 1);
    }

    #[test]
    fn a_junction_of_two_roads_is_a_road() {
        let (junction, _) =
            read("0 0 0 arm 0 0 0 0 -1 2 1 3 arm 0 0 20 0 1 1 1 3.6 velocity 50 cornerbank 2 1 2 3 4");
        let road = junction.as_road().unwrap();
        assert_eq!((road.lanes_at(0, true), road.lanes_at(0, false)), (2, 1));
        assert_eq!((road.lanes_at(1, true), road.lanes_at(1, false)), (1, 1));
        assert!(road.taper[0] == 1.0 && (road.taper[1] - 1.2).abs() < 1e-6);
        assert!((road.length() - 20.0).abs() < 1e-9);
        assert_eq!(road.banks[0].unwrap().width, [3.0, 1.0]);
        assert_eq!(read(&format!("0 0 0 {ARMS}")).0.as_road(), None);
    }

    #[test]
    fn the_kinds_of_the_exits() {
        use WayKind::{Left, Right, Straight};
        assert_eq!(kinds_of(&[1.5, 0.1, -1.5]), [Left, Straight, Right]);
        assert_eq!(kinds_of(&[1.5, 0.0]), [Left, Straight]);
        assert_eq!(kinds_of(&[1.5, 1.0]), [Left, Straight]);
        assert_eq!(kinds_of(&[-1.0, -1.5]), [Straight, Right]);
        assert_eq!(kinds_of(&[0.2, -0.2]), [Left, Right]);
        assert_eq!(kinds_of(&[1.5]), [Left]);
        assert_eq!(turn_angle(DVec2::Y, DVec2::X), FRAC_PI_2);
    }

    proptest! {
        #[test]
        fn garbage_makes_no_panic(words in prop::collection::vec(
            "(arm|priority|turns|armmedian|cornerbank|stopline|main|lsr|-?[0-9]{1,3}|1e300|nan|[a-z]{0,4})", 0..80,
        )) {
            let (junction, _) = JunctionDefinition::read(&words, DVec3::ZERO);
            prop_assert!(junction.arms.len() <= 4);
            let _ = junction.outline();
            let _ = junction.as_road();
        }
    }
}
