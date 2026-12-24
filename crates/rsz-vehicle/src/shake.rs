// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/visual.cpp (update_shake), world/Spring.cpp, vehicle/DynObj.h
//! The shaking of whoever rides in a vehicle: the engine, the bogies which sway, the curves, the jolts and the uneven track move
//! the head on a spring.
//!
//! It is only for the camera and takes no part in the physics: it draws its chances from dice of its own.

use rsz_core::glam::{DVec3, Vec3};
use rsz_core::{Rng, math};
use rsz_physics::VehicleState;
use rsz_vehicle_def::fiz::EngineKind;
use rsz_vehicle_def::mmd::Shaking;
use serde::{Deserialize, Serialize};

use crate::num::{circular, lerp};

/// The length of the spring at rest \[m\].
const REST: f64 = 0.01;
/// The amount of the swaying of the bogies it is heard from.
const HEARD: f64 = 0.025;

/// How strong the player wants the shaking, 1 as it is.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Strength {
    /// Sideways.
    pub side: f64,
    /// Up and down.
    pub up: f64,
    /// Along the vehicle.
    pub along: f64,
}

impl Default for Strength {
    fn default() -> Self {
        Self {
            side: 1.0,
            up: 1.0,
            along: 1.0,
        }
    }
}

/// What the ride is like in a step.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ride {
    /// The bend of the uneven track under the vehicle, the mean of its axles \[1/m\].
    pub bend: DVec3,
    /// To the left of the vehicle.
    pub left: DVec3,
    /// What the uneven track stands in for: the sway of the curves, and the random jolts
    /// ([`rsz_track::Amounts::replaced_shakes`]).
    pub replaced: (bool, bool),
    /// Somebody rides in the vehicle: only then the engine and the bogies shake.
    pub inside: bool,
    /// How strong the player wants it.
    pub strength: Strength,
}

/// How the head is moved.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Motion {
    /// \[m/s\]
    pub velocity: DVec3,
    /// Off its place \[m\].
    pub offset: DVec3,
}

impl Motion {
    /// The roll and the pitch of the head \[rad\].
    pub fn angles(&self, config: &Shaking) -> [f64; 2] {
        let [roll, _, pitch] = config.angle_scale.map(f64::from);
        [
            math::atan2(self.velocity.x * roll, 1.0),
            math::atan2(self.velocity.z * pitch, 1.0),
        ]
    }
}

/// The shaking in a vehicle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Shake {
    /// Now.
    pub now: Motion,
    /// Before the last step.
    before: Motion,
    /// The place in the round of the swaying of the bogies \[deg\].
    hunting_angle: f32,
    /// The bogies sway, enough to be heard.
    pub hunting: bool,
}

/// The force of the spring between two places.
fn spring(config: &Shaking, one: DVec3, other: DVec3) -> DVec3 {
    let apart = one - other;
    let distance = apart.length();
    if distance > REST {
        let pull = (distance - REST) * config.stiffness;
        let damping = apart.dot(apart) * config.damping / distance;
        // in single precision, as in the original
        let force: Vec3 = (apart / distance * -(pull + damping)).as_vec3();
        force.as_dvec3()
    } else {
        DVec3::ZERO
    }
}

impl Shake {
    /// The head between the last two steps: 0 before the last one, 1 after it. The steps are fixed and the pictures aren't.
    pub fn between(&self, share: f64) -> Motion {
        if share >= 1.0 {
            return self.now;
        }
        let share = share.max(0.0);
        let between = |before: DVec3, now: DVec3| before + (now - before) * share;
        Motion {
            velocity: between(self.before.velocity, self.now.velocity),
            offset: between(self.before.offset, self.now.offset),
        }
    }

    /// The head comes to rest: with the picture too slow to show the shaking.
    pub fn calm(&mut self, dt: f64) {
        self.before = self.now;
        self.now.offset -= self.now.offset * dt.min(1.0);
    }

    /// A step \[s\].
    pub fn step(
        &mut self,
        config: &Shaking,
        engine: EngineKind,
        state: &VehicleState,
        ride: &Ride,
        dice: &mut Rng,
        dt: f64,
    ) {
        self.before = self.now;
        let speed = state.body.speed;
        let mut push = self.sway(config, state, dt);
        if matches!(engine, EngineKind::DieselElectric | EngineKind::DieselEngine) {
            push += engine_shake(config, state, dt);
        }
        let mut push = DVec3::new(if ride.inside { push } else { 0.0 }, 0.0, 0.0);
        let (sway, jolts) = ride.replaced;
        let strength = ride.strength;
        let speed = speed.min(150.0);
        if speed > 0.5 {
            let body = &state.body;
            push += DVec3::new(
                if sway {
                    0.0
                } else {
                    -body.lateral * dt * 5.0 * strength.side
                },
                -body.vertical * dt * strength.up,
                -body.smooth_acceleration * dt * 1.5 * strength.along,
            );
            let uneven = ride.bend * (body.velocity * body.velocity);
            push += DVec3::new(
                -uneven.dot(ride.left) * dt * 5.0 * strength.side,
                -uneven.y * dt * strength.up,
                0.0,
            );
        }
        let scale = Vec3::from_array(config.jolt_scale).as_dvec3();
        let mut shake = 1.25 * spring(config, push, self.now.offset);
        if !jolts && dice.range(0.0, speed) > 25.0 {
            let mut jolt = || (dice.range(0.0, speed * 2.0) - speed) / (speed * 2.0 * 4.0);
            let jolt = DVec3::new(jolt() * scale.x, jolt() * scale.y, jolt() * scale.z) * 1.25;
            shake += spring(config, jolt, self.now.offset);
        }
        shake *= 0.85;
        let velocity = self.now.velocity;
        self.now.velocity -= (shake + velocity * 100.0) * (scale.x + scale.y + scale.z) / 200.0;
        self.now.offset += self.now.velocity * dt;
        if self.now.offset.y.abs() > config.jolt_limit.abs() {
            self.now.velocity.y = -self.now.velocity.y;
        }
    }

    /// The push to the side of the bogies which sway at speed.
    fn sway(&mut self, config: &Shaking, state: &VehicleState, dt: f64) -> f64 {
        let hunting = &config.hunting;
        let speed = state.body.speed;
        if hunting.begin <= 0.0 || !state.body.wheels.hunting {
            self.hunting = false;
            return 0.0;
        }
        let turned = f64::from(self.hunting_angle) + 4.0 * f64::from(hunting.frequency) * dt * speed;
        self.hunting_angle = circular(turned, 360.0) as f32;
        let amount = sway_amount(config, state);
        self.hunting = amount > HEARD;
        math::sin(f64::from(self.hunting_angle).to_radians()) * dt * f64::from(hunting.scale) * amount
    }
}

/// How much the bogies sway at this speed, 0 to 1 (`huntingamount`).
fn sway_amount(config: &Shaking, state: &VehicleState) -> f64 {
    let hunting = &config.hunting;
    if hunting.begin <= 0.0 || !state.body.wheels.hunting {
        return 0.0;
    }
    let (begin, end) = (f64::from(hunting.begin), f64::from(hunting.end));
    let amount = (state.body.speed - begin) / (end - begin);
    // a definition with both the same divides by nothing
    if amount.is_nan() {
        0.0
    } else {
        amount.clamp(0.0, 1.0)
    }
}

/// How much the bogies of a vehicle are heard to sway, 0 to 1; 0 where it is too little (`IsHunting`). It goes by the vehicle alone,
/// whether somebody looks from it or not.
pub fn heard_sway(config: &Shaking, state: &VehicleState) -> f64 {
    let amount = sway_amount(config, state);
    if amount > HEARD { amount } else { 0.0 }
}

/// The push to the side of a diesel engine as it runs up.
fn engine_shake(config: &Shaking, state: &VehicleState, dt: f64) -> f64 {
    let engine = &config.engine;
    let revolutions = state.traction.revolutions;
    if revolutions.abs() <= 0.0 {
        return 0.0;
    }
    let share =
        |offset: f32, factor: f32| ((revolutions - f64::from(offset)) * f64::from(factor)).clamp(0.0, 1.0);
    math::sin(state.traction.crank_angle * 4.0)
        * dt
        * f64::from(engine.scale)
        * share(engine.begin, engine.begin_factor)
        * lerp(1.0, 0.0, share(engine.end, engine.end_factor))
}

#[cfg(test)]
mod tests {
    use rsz_physics::rig::Rig;

    use super::*;

    fn state() -> VehicleState {
        let mut rig = Rig::new();
        let id = rig.wagon("wagon");
        rig.state(id).clone()
    }

    fn run(shake: &mut Shake, config: &Shaking, state: &VehicleState, ride: &Ride, steps: usize) -> f64 {
        let mut dice = Rng::named(1, "head");
        let mut most = 0.0_f64;
        for _ in 0..steps {
            shake.step(config, EngineKind::DieselEngine, state, ride, &mut dice, 0.01);
            most = most.max(shake.now.offset.length());
        }
        most
    }

    #[test]
    fn a_standing_vehicle_is_still() {
        let mut shake = Shake::default();
        assert_eq!(
            run(&mut shake, &Shaking::default(), &state(), &Ride::default(), 100),
            0.0
        );
        assert_eq!(shake, Shake::default());
    }

    #[test]
    fn the_spring_does_nothing_near_its_rest_and_pulls_back_past_it() {
        let config = Shaking {
            stiffness: 2.0,
            damping: 0.5,
            ..Shaking::default()
        };
        assert_eq!(spring(&config, DVec3::X * 0.01, DVec3::ZERO), DVec3::ZERO);
        // -(0.09 * 2 + 0.01 * 0.5 / 0.1)
        let force = spring(&config, DVec3::ZERO, DVec3::X * 0.1);
        assert!((force.x - 0.23).abs() < 1e-7 && force.y == 0.0, "{force}");
    }

    #[test]
    fn the_engine_shakes_whoever_is_inside_as_it_runs_up() {
        let mut state = state();
        state.traction.crank_angle = 0.4;
        let config = Shaking::default();
        let push = |revolutions: f64, state: &mut VehicleState| {
            state.traction.revolutions = revolutions;
            engine_shake(&config, state, 0.01)
        };
        assert_eq!(push(1.5, &mut state), 0.0);
        let full = math::sin(1.6) * 0.01 * 2.0;
        assert!((push(8.0, &mut state) - full).abs() < 1e-9);
        assert!((push(11.0, &mut state) - full * 0.5).abs() < 1e-9);
        assert_eq!(push(20.0, &mut state), 0.0);
        state.traction.revolutions = 8.0;
        let config = Shaking {
            stiffness: 50.0,
            ..Shaking::default()
        };
        let mut outside = Shake::default();
        assert_eq!(run(&mut outside, &config, &state, &Ride::default(), 50), 0.0);
        let mut inside = Shake::default();
        assert!(
            run(
                &mut inside,
                &config,
                &state,
                &Ride {
                    inside: true,
                    ..Ride::default()
                },
                50
            ) > 0.0
        );
        assert!(inside.now.offset.x != 0.0 && inside.now.offset.y == 0.0);
    }

    #[test]
    fn the_sway_of_the_bogies_is_heard_from_its_speed_on() {
        let mut state = state();
        let mut config = Shaking::default();
        (config.hunting.begin, config.hunting.end) = (100.0, 140.0);
        let heard = |state: &VehicleState, config: &Shaking| heard_sway(config, state);
        state.body.speed = 120.0;
        state.body.wheels.hunting = false;
        assert_eq!(heard(&state, &config), 0.0, "the wheels run quietly");
        state.body.wheels.hunting = true;
        assert!((heard(&state, &config) - 0.5).abs() < 1e-9);
        state.body.speed = 100.5;
        assert_eq!(heard(&state, &config), 0.0, "too little");
        state.body.speed = 200.0;
        assert_eq!(heard(&state, &config), 1.0);
        config.hunting.begin = 0.0;
        assert_eq!(heard(&state, &config), 0.0, "its definition has none");
        (config.hunting.begin, config.hunting.end) = (200.0, 200.0);
        assert_eq!(heard(&state, &config), 0.0, "nor is it a number");
    }

    #[test]
    fn curves_and_jolts_move_the_head_unless_the_track_does() {
        let mut state = state();
        state.body.velocity = 25.0;
        state.body.speed = 90.0;
        state.body.lateral = 0.6;
        let config = Shaking {
            stiffness: 50.0,
            ..Shaking::default()
        };
        let mut ride = Ride {
            left: DVec3::X,
            ..Ride::default()
        };
        assert!(run(&mut Shake::default(), &config, &state, &ride, 300) > 0.0);
        ride.replaced = (true, true);
        assert_eq!(run(&mut Shake::default(), &config, &state, &ride, 300), 0.0);
        ride.bend = DVec3::new(0.0, 0.01, 0.0);
        let mut shake = Shake::default();
        assert!(run(&mut shake, &config, &state, &ride, 300) > 0.0);
        assert!(shake.now.offset.y != 0.0 && shake.now.offset.x == 0.0);
    }

    #[test]
    fn bogies_which_sway_are_heard_only_at_speed() {
        let mut state = state();
        let mut config = Shaking::default();
        (config.hunting.begin, config.hunting.end) = (60.0, 100.0);
        let mut shake = Shake::default();
        for (speed, on, expected) in [(50.0, true, false), (62.0, true, true), (90.0, false, false)] {
            state.body.speed = speed;
            state.body.wheels.hunting = on;
            shake.sway(&config, &state, 0.01);
            assert_eq!(shake.hunting, expected, "{speed}");
        }
        // 2 degrees at 50 km/h, 2.48 at 62
        assert!((shake.hunting_angle - 4.48).abs() < 1e-5);
    }

    #[test]
    fn a_picture_between_two_steps_has_its_own_place() {
        let mut shake = Shake::default();
        shake.now.offset = DVec3::X;
        assert_eq!(shake.between(0.25).offset, DVec3::X * 0.25);
        assert_eq!(
            (shake.between(2.0), shake.between(-1.0)),
            (shake.now, Motion::default())
        );
        shake.calm(0.5);
        assert_eq!(
            (shake.now.offset, shake.before.offset),
            (DVec3::X * 0.5, DVec3::X)
        );
        let motion = Motion {
            velocity: DVec3::new(20.0, 0.0, -10.0),
            offset: DVec3::ZERO,
        };
        let [roll, pitch] = motion.angles(&Shaking::default());
        assert!((roll - 1.0_f64.atan()).abs() < 1e-6 && (pitch + 1.0_f64.atan()).abs() < 1e-6);
    }
}
