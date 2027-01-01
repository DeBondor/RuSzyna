// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/TrackJoints.cpp, world/RailJoints.cpp
//! Where the rails of jointed track are cut and have fishplates, as PR 199 of the original has it: before, each track had its joints
//! counted from its own start, whatever was joined to it.

use rsz_core::TrackId;
use rsz_core::glam::{DVec2, dvec2};

use super::blades::Blade;
use super::knots::mix;
use super::shape::{Fineness, Point, RailShape};
use super::world::{Rail, World, by_rail};
use super::{ChunkId, Level, Look};
use crate::rail_joints::{GAP_STEP, HALF_PLATE, MOST_GAP, gap, places};

/// Half of the room a joint takes of the rail: the widest gap, and what has to be left of the rail beside it, metres.
const MARGIN: f64 = 0.5 * MOST_GAP + 0.002;

/// The room for a fishplate on one side of the web. `x` is out from the gauge face, `y` up from the top of the rail, as in the profile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PlateRoom {
    /// 1 out of the track, -1 towards its middle.
    pub side: f64,
    /// The side of the web.
    pub face: f64,
    /// How far the plate reaches from the web.
    pub depth: f64,
    /// Under the head, at the web (`x`) and at the depth (`y`).
    pub top: DVec2,
    /// Over the foot, likewise.
    pub foot: DVec2,
}

/// The heights of the outline at `x` nearest to the middle of the rail, below and above it.
fn clear_heights(profile: &[Point], x: f64, middle: f64) -> Option<DVec2> {
    let (mut below, mut above) = (None::<f64>, None::<f64>);
    for pair in profile.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a.x == b.x || (a.x - x) * (b.x - x) > 0.0 {
            continue;
        }
        let y = a.y + (b.y - a.y) * (x - a.x) / (b.x - a.x);
        if y < middle {
            below = Some(below.map_or(y, |below| below.max(y)));
        } else {
            above = Some(above.map_or(y, |above| above.min(y)));
        }
    }
    Some(dvec2(below?, above?))
}

fn room_beside(profile: &[Point], side: f64, middle: f64) -> Option<PlateRoom> {
    const CLEARANCE: f64 = 0.001;
    let mut face = None::<f64>;
    for pair in profile.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if a.y == b.y || (a.y - middle) * (b.y - middle) > 0.0 {
            continue;
        }
        let x = a.x + (b.x - a.x) * (middle - a.y) / (b.y - a.y);
        face = Some(face.map_or(x, |face| if side > 0.0 { face.max(x) } else { face.min(x) }));
    }
    let face = face?;
    let web = clear_heights(profile, face + side * 0.004, middle)?;
    // as deep as the head covers it, 26 mm at most
    (5..=13).rev().find_map(|half| {
        let depth = 0.002 * f64::from(half);
        let edge = clear_heights(profile, face + side * depth, middle)?;
        (edge.y - edge.x >= 0.05 && web.y - web.x >= 0.05).then(|| PlateRoom {
            side,
            face,
            depth,
            top: dvec2(web.y - CLEARANCE, edge.y - CLEARANCE),
            foot: dvec2(web.x + CLEARANCE, edge.x + CLEARANCE),
        })
    })
}

impl RailShape {
    /// The room for the fishplates on both sides of the web. None in a grooved rail and the like, which has no joints then.
    pub fn plates(&self) -> Option<[PlateRoom; 2]> {
        let profile = self.outline(Fineness::Fine, false);
        let heights = || profile.iter().map(|point| point.y);
        let (low, high) = (heights().reduce(f64::min)?, heights().reduce(f64::max)?);
        let middle = mix(low, high, 0.5);
        Some([
            room_beside(profile, -1.0, middle)?,
            room_beside(profile, 1.0, middle)?,
        ])
    }
}

/// Whether a blade begins where a fishplate would lie at the start of its switch.
fn is_by_start(blade: &Blade) -> bool {
    !blade.valid || blade.tip < HALF_PLATE
}

impl Rail {
    /// Whether it may have joints.
    fn is_jointed(&self) -> bool {
        if self.switch {
            self.end_joints
        } else {
            self.run.is_some()
        }
    }
}

impl World {
    /// The middles of the joints of a rail from its start to its end. None in a rail which is cut for a crossing.
    pub fn joints(&self, track: usize, path: usize, side: f64, level: Level) -> Vec<f64> {
        let rail = &self.rails[track];
        if level != Level::Near || !rail.is_jointed() || self.shape(track).plates().is_none() {
            return Vec::new();
        }
        if rail.cut && (rail.switch || !by_rail(&self.plan(track).plans, path, side).is_empty()) {
            return Vec::new();
        }
        let length = rail.length(path);
        let (from, mut joints) = if rail.switch {
            self.switch_joints(track, path, side)
        } else {
            self.run_joints(track, side)
        };
        joints.sort_by(f64::total_cmp);
        let mut last = from;
        joints.retain_mut(|at| {
            // whole within the rail
            let place = at.min(length - MARGIN).max(last + MARGIN);
            let fits = *at >= from && place <= length - MARGIN + 1e-9;
            if fits {
                (*at, last) = (place, place + 0.5 * MOST_GAP);
            }
            fits
        });
        joints
    }

    /// Of a plain track: where its rail begins, and the joints.
    fn run_joints(&self, track: usize, side: f64) -> (f64, Vec<f64>) {
        let rail = &self.rails[track];
        let (length, from) = (rail.length(0), self.run_into(track, side));
        let (origin, way) = rail.run.unwrap_or((0.0, 1.0));
        let mut joints = places(origin, way, length, rail.joints);
        let mut shut = [true; 2];
        for (end, shut) in shut.iter_mut().enumerate() {
            let Some((other, link)) = rail.links[0][end] else {
                continue;
            };
            let at = if end == 0 { 0.0 } else { length };
            let (next, by_end) = (&self.rails[other], link.end != 0);
            // one always lies at an end of a switch with a clatter, in place of any too near to it, but none inside of a double slip
            if next.end_joints {
                joints.retain(|joint| (joint - at).abs() >= 2.0 * HALF_PLATE);
                if !(by_end && next.is_slip()) {
                    joints.push(at);
                }
            }
            *shut = next.switch && !by_end && (0..2).any(|path| is_by_start(self.blade(other, path)));
        }
        // none in the blade of a switch running on into the track, at an end with no rail past it, nor over the tip of a blade
        joints.retain(|at| {
            (from <= 0.0 || *at >= from + HALF_PLATE)
                && (!shut[0] || *at >= HALF_PLATE)
                && (!shut[1] || *at <= length - HALF_PLATE)
        });
        (from, joints)
    }

    /// Of a path of a switch: behind the blade, and the next ones short of the joint at the end of the switch.
    fn switch_joints(&self, track: usize, path: usize, side: f64) -> (f64, Vec<f64>) {
        let rail = &self.rails[track];
        let heel = self.blade_length(track, path);
        let is_blade = side == rail.blade_side(path);
        let mut joints = Vec::new();
        if is_blade && heel > 0.0 {
            joints.push(heel);
        }
        let last = rail.length(path) - 2.0 * HALF_PLATE;
        let count = ((last - heel) / rail.joints).ceil().clamp(1.0, 1e4) as usize;
        joints.extend(
            (1..count)
                .map(|i| heel + i as f64 * rail.joints)
                .filter(|at| *at < last),
        );
        (if is_blade { heel } else { 0.0 }, joints)
    }
}

impl Look {
    /// The temperature of the rails in degrees Celsius, by which the gaps at the joints open and close. What is built from now on has it;
    /// [`crate::buckle::rail_temperature`] works it out of the weather.
    pub fn set_rail_temperature(&mut self, temperature: f64) {
        self.options.rail_temperature = temperature;
        self.world.temperature = temperature;
    }

    /// The temperature of the rails it is built with.
    pub fn rail_temperature(&self) -> f64 {
        self.world.temperature
    }

    /// Whether any of its rails may have a joint. Where none has the heat changes nothing.
    pub fn has_rail_joints(&self) -> bool {
        self.world
            .rails
            .iter()
            .any(|rail| rail.visible && rail.is_jointed())
    }

    /// The chunks whose joints are open by another width with the rails at this temperature. None as long as no gap differs by
    /// [`GAP_STEP`]. Only those built at [`Level::Near`] look otherwise then.
    pub fn opened_by(&self, temperature: f64) -> Vec<ChunkId> {
        let rails = &self.world.rails;
        let change = |track: usize| {
            let rail = &rails[track];
            if rail.visible && rail.is_jointed() {
                (gap(rail.joints, temperature) - gap(rail.joints, self.world.temperature)).abs()
            } else {
                0.0
            }
        };
        if !(0..rails.len()).any(|track| change(track) >= GAP_STEP) {
            return Vec::new();
        }
        (self.chunks.iter().enumerate())
            .filter(|(_, plan)| plan.stretches.iter().any(|(track, _)| change(*track) > 0.0))
            .map(|(index, _)| ChunkId(index as u32))
            .collect()
    }

    /// How long the blades of the switches with joints of their own are, for
    /// [`Network::set_blade_lengths`](crate::Network::set_blade_lengths).
    pub fn blade_lengths(&self) -> impl Iterator<Item = (TrackId, [f64; 2])> {
        (self.world.rails.iter().enumerate())
            .filter(|(_, rail)| rail.end_joints)
            .map(|(index, rail)| (rail.id, [0, 1].map(|path| self.world.blade_length(index, path))))
    }
}

#[cfg(test)]
mod tests {
    use super::super::shape::RailMeasures;
    use super::*;

    #[test]
    fn plates_lie_beside_the_web_under_the_head_and_over_the_foot() {
        for measures in [
            RailMeasures::E60,
            RailMeasures::E49,
            RailMeasures::LIGHT,
            RailMeasures::R65,
        ] {
            let shape = RailShape::new(&measures);
            let [inner, outer] = shape.plates().expect("room");
            for room in [inner, outer] {
                assert!(room.depth >= 0.01 && room.depth < 0.0261, "{room:?}");
                assert!(
                    room.top.y - room.foot.y > 0.045 && room.top.y < -0.035,
                    "{room:?}"
                );
                assert!(room.foot.y > -shape.size.height);
            }
            // the web stands between them
            assert!((outer.face - inner.face - measures.web).abs() < 1e-3);
        }
    }

    #[test]
    fn no_plates_without_a_web() {
        // a block: 5 cm wide from top to bottom
        let point = |x: f64, y: f64| Point {
            x,
            y,
            ..Point::default()
        };
        let block = [
            point(0.05, -0.1),
            point(0.05, 0.0),
            point(0.0, 0.0),
            point(0.0, -0.1),
        ];
        assert_eq!(room_beside(&block, 1.0, -0.05), None);
        assert_eq!(room_beside(&block, -1.0, -0.05), None);
        assert_eq!(room_beside(&[], 1.0, 0.0), None);
    }
}
