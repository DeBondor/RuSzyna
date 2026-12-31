// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/AnimModel.cpp (TAnimContainer)
//! The submodels which events turn and shift: gates, arms of signals, turntables.
//!
//! They are followed here and not where they are drawn, because an event waits for the end of the movement, and that has
//! to come at the same step for everybody. The original only follows those with such an event all the time, and the
//! others while they are drawn; how a part stands never depends on that here.

use rsz_core::InstanceId;
use rsz_core::glam::{DVec3, Vec3};
use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

use crate::events::Events;
use crate::ids::PartId;
use crate::world::World;

/// A shift ends when so little of it is left, metres.
const CLOSE: f64 = 0.01;
const FULL_TURN: f32 = 360.0;

/// How a submodel stands, and where it goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Motion {
    /// Degrees.
    pub angles: Vec3,
    wanted_angles: Vec3,
    /// Degrees per second; 0: it doesn't turn. A negative speed keeps angles beyond a full turn as they are.
    turn_speed: f64,
    /// Metres.
    pub shift: DVec3,
    wanted_shift: DVec3,
    /// Metres per second; 0: it isn't shifted.
    shift_speed: f64,
}

/// A submodel moved by events.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MovedPart<'a> {
    /// The model.
    pub model: InstanceId,
    /// The name of the submodel.
    pub submodel: &'a Name,
    /// How it is turned about the axes of the event, degrees.
    pub angles: Vec3,
    /// How it is shifted, metres.
    pub shift: DVec3,
    /// It is on the move.
    pub moving: bool,
}

impl<'a> MovedPart<'a> {
    pub(crate) fn of(model: InstanceId, submodel: &'a Name, motion: &Motion) -> Self {
        Self {
            model,
            submodel,
            angles: motion.angles,
            shift: motion.shift,
            moving: motion.turn_speed != 0.0 || motion.shift_speed != 0.0,
        }
    }
}

fn or_zero(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

impl Motion {
    pub fn is_finite(&self) -> bool {
        self.angles.is_finite()
            && self.wanted_angles.is_finite()
            && self.turn_speed.is_finite()
            && self.shift.is_finite()
            && self.wanted_shift.is_finite()
            && self.shift_speed.is_finite()
    }

    /// Begins a turn: three angles in degrees, and the speed.
    pub fn turn_to(&mut self, [x, y, z, speed]: [f64; 4]) {
        let wanted = Vec3::new(x as f32, y as f32, z as f32);
        self.wanted_angles = if wanted.is_finite() { wanted } else { Vec3::ZERO };
        self.turn_speed = or_zero(speed);
    }

    /// Begins a shift: three distances in metres, and the speed.
    pub fn shift_to(&mut self, [x, y, z, speed]: [f64; 4]) {
        self.wanted_shift = DVec3::new(or_zero(x), or_zero(y), or_zero(z));
        self.shift_speed = or_zero(speed);
    }

    /// Moves it on: whether its shift ends, and whether its turn does.
    pub fn go_on(&mut self, dt: f64) -> [bool; 2] {
        [self.shift(dt), self.turn(dt)]
    }

    /// Returns true when the shift ends.
    fn shift(&mut self, dt: f64) -> bool {
        if self.shift_speed == 0.0 {
            return false;
        }
        let left = self.wanted_shift - self.shift;
        let squared = left.length_squared();
        if squared >= CLOSE * CLOSE {
            let step = left * (1.0 / squared.sqrt()) * (self.shift_speed * dt);
            // the end is told in the next step
            self.shift = match step.length_squared() < squared {
                true => self.shift + step,
                false => self.wanted_shift,
            };
            return false;
        }
        self.shift = self.wanted_shift;
        self.shift_speed = 0.0;
        true
    }

    /// Returns true when the turn ends.
    fn turn(&mut self, dt: f64) -> bool {
        if self.turn_speed == 0.0 {
            return false;
        }
        let left = (self.wanted_angles - self.angles).to_array();
        let (mut angles, mut moving) = (self.angles.to_array(), false);
        for ((angle, wanted), left) in angles.iter_mut().zip(self.wanted_angles.to_array()).zip(left) {
            let step = self.turn_speed.abs() * f64::from(left).signum() * dt;
            if left == 0.0 || step.abs() >= f64::from(left).abs() {
                *angle = wanted;
            } else {
                *angle = (f64::from(*angle) + step) as f32;
                moving = true;
            }
            // so an angle beyond a full turn is never reached, and the part turns for ever. Sceneries use it
            if self.turn_speed > 0.0 {
                *angle %= FULL_TURN;
            }
        }
        self.angles = Vec3::from_array(angles);
        if !moving {
            self.turn_speed = 0.0;
        }
        !moving
    }
}

impl Events {
    fn part_motion(&mut self, part: PartId) -> &mut Motion {
        let motions = &mut self.state.motions;
        let index = match motions.iter().position(|(id, _)| *id == part) {
            Some(index) => index,
            None => {
                motions.push((part, Motion::default()));
                motions.len() - 1
            }
        };
        &mut motions[index].1
    }

    pub(crate) fn turn_part(&mut self, part: PartId, values: [f64; 4]) {
        self.part_motion(part).turn_to(values);
    }

    pub(crate) fn shift_part(&mut self, part: PartId, values: [f64; 4]) {
        self.part_motion(part).shift_to(values);
    }

    /// Moves the parts on, and sets off the events which wait for the end of a movement.
    pub(crate) fn move_parts(&mut self, world: &mut dyn World) {
        let dt = self.state.moment.dt;
        let mut ended = Vec::new();
        for (part, motion) in &mut self.state.motions {
            let ends = motion.go_on(dt);
            if let Some(done) = self.program.parts[part.index()].done {
                ended.extend(ends.into_iter().filter(|ends| *ends).map(|_| done));
            }
        }
        for event in ended {
            self.launch(world, event, None);
        }
    }

    /// The submodels which events have moved so far, and how they stand.
    pub fn moved_parts(&self) -> impl Iterator<Item = MovedPart<'_>> {
        self.state.motions.iter().map(|(id, motion)| {
            let part = &self.program.parts[id.index()];
            MovedPart::of(part.model, &part.submodel, motion)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Yard, start, step, step_to};

    const GATE: &str = "node -1 0 gate model 0 0 0 0 gate.t3d none endmodel
        node -1 0 log memcell 0 0 0 - 0 0 none endmemcell
        event down animation 0 gate rotate arm 0 0 -80 10 endevent
        event on animation 0 gate rotate arm 0 400 0 100 endevent
        event far animation 0 gate rotate arm 0 400 0 -100 endevent
        event out animation 0 gate translate arm 0 3 4 2.5 endevent
        event gate.arm:done updatevalues 0 log done * * endevent";

    #[test]
    fn a_turn_ends_with_its_event() {
        let (mut events, mut world) = (start(GATE), Yard::default());
        events.launch_named(&mut world, "down", None);
        step_to(&mut events, &mut world, 4.0);
        let part = events.moved_parts().next().expect("the arm moves");
        assert!(part.moving && (-39.1..-38.9).contains(&part.angles.z), "{part:?}");
        assert!(world.texts_of("log").is_empty());
        step_to(&mut events, &mut world, 9.0);
        let part = events.moved_parts().next().expect("the arm has moved");
        assert_eq!((part.moving, part.angles), (false, Vec3::new(0.0, 0.0, -80.0)));
        assert_eq!(&**part.submodel, "arm");
        assert_eq!(world.texts_of("log"), ["done"]);
    }

    #[test]
    fn beyond_a_full_turn_a_part_turns_for_ever_unless_the_speed_is_negative() {
        let (mut events, mut world) = (start(GATE), Yard::default());
        events.launch_named(&mut world, "on", None);
        step_to(&mut events, &mut world, 60.0);
        let turning = |events: &Events| {
            events
                .moved_parts()
                .next()
                .map(|part| (part.moving, part.angles.y))
        };
        assert!(matches!(turning(&events), Some((true, angle)) if (0.0..360.0).contains(&angle)));
        events.launch_named(&mut world, "far", None);
        step_to(&mut events, &mut world, 70.0);
        assert_eq!(turning(&events), Some((false, 400.0)));
    }

    #[test]
    fn a_shift_goes_straight_and_tells_its_end_a_step_later() {
        let (mut events, mut world) = (start(GATE), Yard::default());
        events.launch_named(&mut world, "out", None);
        step(&mut events, &mut world, 0.5);
        step(&mut events, &mut world, 1.0);
        let shift = |events: &Events| events.moved_parts().next().expect("the arm moves").shift;
        assert!((shift(&events) - DVec3::new(0.0, 0.75, 1.0)).length() < 1e-12);
        step(&mut events, &mut world, 2.0);
        assert!((shift(&events) - DVec3::new(0.0, 2.25, 3.0)).length() < 1e-12);
        step(&mut events, &mut world, 4.5);
        assert_eq!(shift(&events), DVec3::new(0.0, 3.0, 4.0));
        assert!(
            events
                .queued_time(events.program().event("gate.arm:done").expect("it is there"))
                .is_none()
        );
        step(&mut events, &mut world, 5.0);
        step(&mut events, &mut world, 5.5);
        assert_eq!(world.texts_of("log"), ["done"]);
    }
}
