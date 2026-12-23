// SPDX-License-Identifier: MPL-2.0
//! What the host decides about the animals at the line, in small whole numbers. The host works with the same rounded numbers it
//! sends, so everybody reckons the same bits out of them.

use rsz_core::glam::DVec3;
use rsz_core::math;
use serde::{Deserialize, Serialize};

use crate::input::Bed;
use crate::motion::{lerp, level};
use crate::stance::LOOKS;

/// Boars in a herd.
pub const BOARS: usize = 5;
/// Samples of the ground under the way of a deer after the one it stands on.
pub(crate) const GROUND: usize = 16;
/// The most samples of the ground under the way of a boar off the track.
pub(crate) const VEER_GROUND: usize = 16;
/// Metres between the points of the way of a herd along the track.
pub(crate) const ROUTE_STEP: f64 = 10.0;
/// The most points of it after the first.
pub(crate) const ROUTE: usize = 31;

/// A moment of the clock of the session, in whole milliseconds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Moment(pub i64);

impl Moment {
    pub(crate) fn at(seconds: f64) -> Self {
        Self((seconds * 1000.0).round() as i64)
    }

    pub(crate) fn seconds(self) -> f64 {
        self.0 as f64 / 1000.0
    }
}

/// A place in the world, in whole millimetres.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Spot(pub [i64; 3]);

impl Spot {
    pub(crate) fn at(point: DVec3) -> Self {
        Self(point.to_array().map(|value| (value * 1000.0).round() as i64))
    }

    pub(crate) fn point(self) -> DVec3 {
        DVec3::from_array(self.0.map(|value| value as f64 / 1000.0))
    }
}

/// A level heading, in 1/65536 of a turn.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Heading(pub u16);

impl Heading {
    pub(crate) fn along(heading: DVec3) -> Self {
        let turns = math::atan2(heading.x, heading.z) / std::f64::consts::TAU;
        Self(((turns * 65536.0).round() as i64).rem_euclid(65536) as u16)
    }

    pub(crate) fn vector(self) -> DVec3 {
        let angle = f64::from(self.0) / 65536.0 * std::f64::consts::TAU;
        DVec3::new(math::sin(angle), 0.0, math::cos(angle))
    }
}

/// Whole centimetres, up to about 327 m.
pub(crate) fn centimetres(metres: f64) -> i16 {
    (metres * 100.0).round() as i16
}

pub(crate) fn metres(centimetres: i16) -> f64 {
    f64::from(centimetres) / 100.0
}

/// When an animal takes fright and how.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Alarm {
    /// When it raises its head.
    pub time: Moment,
    /// The variant of the clip it does so with.
    pub startle: u8,
    /// Which of [`LOOKS`] turns its head to the train.
    pub look: u8,
}

impl Alarm {
    fn is_sound(&self) -> bool {
        self.startle < 16 && usize::from(self.look) < LOOKS.len()
    }
}

/// A deer on the track.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeerState {
    /// Where it grazes.
    pub start: Spot,
    /// Where it looks, and runs.
    pub heading: Heading,
    /// When it was put there, `grazed` milliseconds into its grazing.
    pub born: Moment,
    pub grazed: u16,
    /// The ground at equal steps along its way, over that at `start`, centimetres.
    pub ground: [i16; GROUND],
    /// Its fright, once it has come.
    pub alarm: Option<Alarm>,
}

/// The way of a boar off the track.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VeerState {
    /// When it turns off.
    pub time: Moment,
    /// Whether it turns to its left.
    pub left: bool,
    /// The ground at samples along its way, over that where it turns off, centimetres.
    pub ground: Vec<i16>,
}

/// A boar of a herd.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BoarState {
    /// Where it roots: along the track from the place of the herd and to the left of its middle, centimetres.
    pub along: i16,
    pub aside: i16,
    /// Where it looks while it roots.
    pub heading: Heading,
    /// How far into its rooting it was when the herd was put there, milliseconds.
    pub rooted: u16,
    pub alarm: Option<Alarm>,
    pub veer: Option<VeerState>,
    /// It isn't there any more.
    pub gone: bool,
}

/// The way along the track, as steps from point to point.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Route {
    /// Where the herd is, in the middle of the track on the sleepers.
    pub start: Spot,
    /// From each point to the next, 10 m on, millimetres.
    pub steps: Vec<[i16; 3]>,
}

impl Route {
    pub(crate) fn of(points: impl IntoIterator<Item = DVec3>) -> Option<Self> {
        let mut points = points.into_iter().map(Spot::at);
        let start = points.next()?;
        let mut last = start.0;
        let mut steps = Vec::with_capacity(ROUTE);
        for point in points.take(ROUTE) {
            let mut step = [0; 3];
            for (axis, step) in step.iter_mut().enumerate() {
                *step = i16::try_from(point.0[axis] - last[axis]).ok()?;
            }
            steps.push(step);
            last = point.0;
        }
        (!steps.is_empty()).then_some(Self { start, steps })
    }
}

/// A herd of boars on the track.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HerdState {
    pub route: Route,
    /// The bed of the track there: how far it is flat and how wide and deep its slope is, centimetres.
    pub bed: [u16; 3],
    /// When it was put there.
    pub born: Moment,
    pub boars: [BoarState; BOARS],
}

/// The animals of one place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Animals {
    Deer(DeerState),
    Boars(Box<HerdState>),
}

impl Animals {
    /// Whether its numbers can be worked with; those out of the network may be anything.
    pub(crate) fn is_sound(&self) -> bool {
        match self {
            Self::Deer(deer) => {
                is_near(deer.start)
                    && is_near_time(deer.born)
                    && deer.alarm.is_none_or(|alarm| alarm_is_sound(&alarm))
            }
            Self::Boars(herd) => {
                let route = &herd.route;
                is_near(route.start)
                    && is_near_time(herd.born)
                    && (1..=ROUTE).contains(&route.steps.len())
                    && herd.boars.iter().all(|boar| {
                        boar.alarm.is_none_or(|alarm| alarm_is_sound(&alarm))
                            && boar.veer.as_ref().is_none_or(|veer| veer_is_sound(veer, boar))
                    })
            }
        }
    }
}

/// Within the numbers a double keeps to the millimetre.
fn is_near(spot: Spot) -> bool {
    spot.0.iter().all(|value| value.unsigned_abs() < 1 << 40)
}

fn is_near_time(moment: Moment) -> bool {
    moment.0.unsigned_abs() < 1 << 44
}

pub(crate) fn alarm_is_sound(alarm: &Alarm) -> bool {
    alarm.is_sound() && is_near_time(alarm.time)
}

pub(crate) fn veer_is_sound(veer: &VeerState, boar: &BoarState) -> bool {
    is_near_time(veer.time)
        && !veer.ground.is_empty()
        && veer.ground.len() <= VEER_GROUND
        && boar.alarm.is_some_and(|alarm| alarm.time < veer.time)
}

/// Something the host decided. All of them in their order make the same animals everywhere.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    /// Animals were put on the line under a new number.
    Put { id: u32, animals: Animals },
    /// A deer took fright.
    DeerAlarm { id: u32, alarm: Alarm },
    /// A herd took fright, each of it by itself.
    HerdAlarm { id: u32, alarms: [Alarm; BOARS] },
    /// A boar turns off the track.
    Veer { id: u32, boar: u8, veer: VeerState },
    /// A boar isn't there any more.
    BoarGone { id: u32, boar: u8 },
    /// None of them are there any more.
    Gone { id: u32 },
}

/// All the animals at the line, for who joins later or for a saved game.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Snapshot(pub Vec<(u32, Animals)>);

/// The way along the track in full numbers: a smooth curve through the points of a [`Route`].
#[derive(Clone, Debug)]
pub(crate) struct Curve {
    points: [DVec3; ROUTE + 1],
    count: usize,
}

impl Curve {
    pub(crate) fn new(route: &Route) -> Self {
        let mut curve = Self {
            points: [DVec3::ZERO; ROUTE + 1],
            count: 1,
        };
        let mut last = route.start.0;
        curve.points[0] = route.start.point();
        for step in route.steps.iter().take(ROUTE) {
            for axis in 0..3 {
                last[axis] += i64::from(step[axis]);
            }
            curve.points[curve.count] = Spot(last).point();
            curve.count += 1;
        }
        curve
    }

    /// Metres to its end.
    pub(crate) fn length(&self) -> f64 {
        (self.count - 1) as f64 * ROUTE_STEP
    }

    /// The place `distance` metres along it and the level way there. Before its start is its start.
    pub(crate) fn place(&self, distance: f64) -> Option<(DVec3, DVec3)> {
        if distance > self.length() {
            return None;
        }
        let at = distance.max(0.0) / ROUTE_STEP;
        let index = (at as usize).min(self.count.checked_sub(2)?);
        let t = at - index as f64;
        let (p1, p2) = (self.points[index], self.points[index + 1]);
        // a curve through the points; beyond its ends it goes on straight
        let p0 = if index > 0 {
            self.points[index - 1]
        } else {
            p1 * 2.0 - p2
        };
        let p3 = if index + 2 < self.count {
            self.points[index + 2]
        } else {
            p2 * 2.0 - p1
        };
        let (m1, m2) = ((p2 - p0) * 0.5, (p3 - p1) * 0.5);
        let (t2, t3) = (t * t, t * t * t);
        let point = p1 * (2.0 * t3 - 3.0 * t2 + 1.0)
            + m1 * (t3 - 2.0 * t2 + t)
            + p2 * (3.0 * t2 - 2.0 * t3)
            + m2 * (t3 - t2);
        let way = p1 * (6.0 * t2 - 6.0 * t)
            + m1 * (3.0 * t2 - 4.0 * t + 1.0)
            + p2 * (6.0 * t - 6.0 * t2)
            + m2 * (3.0 * t2 - 2.0 * t);
        Some((point, level(way)))
    }
}

/// The height at `share` (0 .. 1) of a line of samples at equal steps, the first one 0 and then `ground`, metres.
pub(crate) fn height_along(ground: &[i16; GROUND], share: f64) -> f64 {
    let step = share.clamp(0.0, 1.0) * GROUND as f64;
    let sample = (step as usize).min(GROUND - 1);
    let from = if sample == 0 {
        0.0
    } else {
        metres(ground[sample - 1])
    };
    lerp(from, metres(ground[sample]), step - sample as f64)
}

pub(crate) fn bed_numbers(bed: Bed) -> [u16; 3] {
    [bed.flat, bed.slope, bed.height].map(|value| (value.abs() * 100.0).round() as u16)
}

pub(crate) fn bed_of(numbers: [u16; 3]) -> Bed {
    let [flat, slope, height] = numbers.map(|value| f32::from(value) / 100.0);
    Bed { flat, slope, height }
}
