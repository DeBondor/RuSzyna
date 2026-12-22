// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/bufferstop.cpp
//! The step of a vehicle against a stop.

use super::{Definition, IMMOVABLE, RIDE_UP_LIFT, StopKind, StopOutcome, StopState};
use crate::collision::{
    CRUSH_MARK, EndState, Hit, HitInput, OVERRIDE_HEIGHT, OverrideInput, VehicleKind, hit, override_of,
};
use crate::coupler::{SpringCurve, TRANSITION_FACTOR, series};
use crate::num::{clamp, in_series, max, min};
use rsz_core::GRAVITY;
use serde::{Deserialize, Serialize};

/// The step is integrated in slices of this length at most, as [`hit`] does, s.
const SLICE: f64 = 0.0005;
/// And in no more than so many of them.
const SLICES_MAX: f64 = 200.0;

/// One end of one vehicle against the stop, in one step.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ContactInput {
    /// The velocity of the vehicle towards the stop, m/s.
    pub closing: f64,
    /// Its buffer face past the original face of the stop; not more than 0: apart, m.
    pub penetration: f64,
    /// Of the vehicle; the train behind it acts on it through the couplers, kg.
    pub mass: f64,
    /// Its crush curve and the crush it has.
    pub vehicle_end: EndState,
    /// The buffers of the end.
    pub buffers: SpringCurve,
    /// [`crate::collision::buffer_capacity`] of the end; 0 for a central coupler, J.
    pub vehicle_capacity: f64,
    /// [`crate::collision::buffer_height`] of the end, m.
    pub vehicle_height: f64,
    /// Of the end.
    pub anticlimber: bool,
    /// The crush zone of the end (its densify) for the override, m.
    pub zone: f64,
    /// Of the steel of the end, N/m.
    pub stiffness: f64,
    /// s.
    pub dt: f64,
    /// The energy the crush of the frame may take at most; the buffers of EN 15551 of the end take in their capacity of the
    /// hit first either way, J.
    pub budget: f64,
}

impl Default for ContactInput {
    fn default() -> Self {
        Self {
            closing: 0.0,
            penetration: 0.0,
            mass: 0.0,
            vehicle_end: EndState {
                curve: VehicleKind::Wagon.default_crush(),
                crush: 0.0,
            },
            buffers: SpringCurve::default(),
            vehicle_capacity: 0.0,
            vehicle_height: 1.04,
            anticlimber: false,
            zone: 0.0,
            stiffness: 1.0e8,
            dt: 0.01,
            budget: f64::INFINITY,
        }
    }
}

/// What came of the step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ContactResult {
    /// The vehicle met the stop in the step.
    pub touched: bool,
    /// Pushing the vehicle back, N s.
    pub impulse: f64,
    /// Its velocity towards the stop after the step, m/s.
    pub velocity: f64,
    /// How far it moved towards the stop over the step, m.
    pub travel: f64,
    /// Peak force, N.
    pub force: f64,
    /// How long it pressed on the stop over the step, s.
    pub duration: f64,
    /// Added to the end of the vehicle, m.
    pub vehicle_crush: f64,
    /// Taken by the crush of the frames, J.
    pub work: f64,
    /// The vehicle rode up onto the stop.
    pub climbed: bool,
    /// The velocity it keeps after riding up or through the stop, m/s.
    pub residual: f64,
    pub outcome: StopOutcome,
}

/// The two stiffnesses in series, either of which may be infinite.
fn series_stiffness(first: f64, second: f64) -> f64 {
    if !second.is_finite() {
        first
    } else if !first.is_finite() {
        second
    } else {
        in_series(first, second)
    }
}

/// The hit on the frame of the stop past its other stages, the buffers of the pair solid: [`hit`] of the end of the vehicle
/// against the frame, the stop immovable. `None` when nothing crushes.
pub fn frame_hit(
    stop: &Definition,
    state: &StopState,
    input: &ContactInput,
    velocity: f64,
    springs: f64,
    dt: f64,
    budget: f64,
) -> Option<Hit> {
    hit(
        &input.vehicle_end,
        &EndState {
            curve: stop.frame,
            crush: state.crush,
        },
        &HitInput {
            velocity,
            mass1: input.mass,
            mass2: IMMOVABLE,
            restitution: stop.restitution,
            stiffness: series_stiffness(input.stiffness, stop.stiffness),
            springs,
            dt,
            start_velocity: Some(velocity),
            budget,
        },
    )
}

/// The vehicle of the mass \[kg\] rode up onto the stop at the closing velocity \[m/s\]: the energy it brings, against what
/// the frame still takes before it's wrecked and the lift of its end over the stop (the 800 mm of Enfield). Less: it comes to
/// rest on the stop; more: the stop is demolished, and the vehicle goes on with what's left.
pub fn after_override(stop: &Definition, state: &mut StopState, mass: f64, closing: f64) -> ContactResult {
    let mut result = ContactResult {
        climbed: true,
        touched: true,
        ..ContactResult::default()
    };
    state.climbed = true;
    let velocity = max(closing, 0.0);
    let brings = 0.5 * mass * velocity * velocity;
    let frame = stop.frame.energy(state.crush, stop.demolish);
    let holds = frame + 0.5 * mass * GRAVITY * RIDE_UP_LIFT;
    if brings <= holds {
        // it comes to rest on the stop, which stands, damaged
        result.residual = 0.0;
        result.outcome = StopOutcome::RodeUp;
    } else {
        // it wrecks the stop and goes on with the rest
        result.residual = max(0.0, velocity * velocity - 2.0 * holds / max(mass, 1.0)).sqrt();
        result.work = frame;
        state.crush = max(state.crush, stop.demolish);
        state.demolished = true;
        result.outcome = StopOutcome::Demolished;
    }
    result.velocity = result.residual;
    result.impulse = mass * (velocity - result.residual);
    result
}

/// A slice of the step with the vehicle pressing on the stop: the forces it meets there, and what gave in it.
struct PressedSlice {
    deflection: f64,
    loading: bool,
    force: f64,
    stage: f64,
    stop_force: f64,
    end_force: f64,
    frame_force: f64,
    yields_at: f64,
    mass: f64,
    crushed: bool,
    yielded: bool,
}

/// The step of [`contact`] under way, integrated slice by slice.
struct ContactRun<'a> {
    stop: &'a Definition,
    now: &'a mut StopState,
    input: &'a ContactInput,
    result: ContactResult,
    stop_buffers: SpringCurve,
    /// Of the buffers of both, m.
    travel: f64,
    transition: f64,
    unloading: f64,
    /// Of a slice, s.
    length: f64,
    /// The anticlimber of the end holds the beam of the stop.
    engaged: bool,
    velocity: f64,
    penetration: f64,
    vehicle_crush: f64,
    time: f64,
    ending: StopOutcome,
}

impl ContactRun<'_> {
    fn climbs(&self) -> bool {
        override_of(&OverrideInput {
            crush1: self.vehicle_crush,
            crush2: self.now.crush,
            mass1: self.input.mass,
            mass2: IMMOVABLE,
            height1: self.input.vehicle_height,
            height2: self.stop.height,
            anticlimber1: self.engaged,
            zone1: self.input.zone,
            zone2: self.stop.demolish,
            ..OverrideInput::default()
        })
        .first
    }

    /// Past the crush the end rides up the stop, or the stop is wrecked: whether either ended the hit.
    fn ended_by_crush(&mut self) -> bool {
        if self.climbs() {
            let climbed = after_override(self.stop, self.now, self.input.mass, self.velocity);
            self.result.climbed = true;
            self.result.work += climbed.work;
            self.velocity = climbed.velocity;
            self.ending = climbed.outcome;
            return true;
        }
        if self.now.crush >= self.stop.demolish {
            self.now.demolished = true;
            self.ending = StopOutcome::Demolished;
            return true;
        }
        false
    }

    /// The stage before the frame gives: the absorber goes in, or the stop slides.
    fn stage_gives(&mut self, pressed: &mut PressedSlice, excess: f64) {
        if self.stop.kind == StopKind::Hydraulic {
            self.now.absorber = min(self.now.absorber + excess, self.stop.absorber_stroke);
            return;
        }
        if !self.now.sliding {
            // the body of the stop takes its share of the momentum as it starts off
            self.velocity *= self.input.mass / (self.input.mass + self.stop.body_mass);
            self.now.sliding = true;
        }
        self.now.slid = min(self.now.slid + excess, self.stop.runout);
        pressed.mass += self.stop.body_mass;
        if self.now.slid >= self.stop.runout - 1e-9 {
            // slid off the end of its run-out: it goes on with the vehicle, holding nothing
            self.now.overrun = true;
            self.ending = StopOutcome::Overrun;
        }
    }

    /// The frame of the stop or the end of the vehicle crushes, the weaker one, both alike when they're alike.
    fn frames_crush(&mut self, pressed: &mut PressedSlice, excess: f64) {
        if (pressed.stop_force - pressed.end_force).abs() <= 1e-9 * pressed.yields_at {
            self.now.crush += 0.5 * excess;
            self.vehicle_crush += 0.5 * excess;
        } else if pressed.stop_force < pressed.end_force {
            self.now.crush += excess;
        } else {
            self.vehicle_crush += excess;
        }
        self.result.work += pressed.yields_at * excess;
        pressed.crushed = true;
    }

    /// The weaker stage gives at its force, the buffers stay pressed as far as that force has them.
    fn give_way(&mut self, pressed: &mut PressedSlice) {
        pressed.yielded = true;
        let held = min(
            self.input.buffers.deflection(pressed.yields_at)
                + self.stop_buffers.deflection(pressed.yields_at),
            self.travel,
        );
        let excess = max(pressed.deflection - held, 0.0);
        if pressed.stage <= pressed.frame_force {
            self.stage_gives(pressed, excess);
        } else {
            self.frames_crush(pressed, excess);
        }
        pressed.force = pressed.yields_at;
        self.now.elastic.force = pressed.yields_at;
        self.now.elastic.deflection = held;
    }

    /// The buffers solid, the hit goes onto the steel and the frames: the crush takes only what the hit brings past what the
    /// buffers of EN 15551 of the end take in. Whether the frames crushed, which ends the step.
    fn hit_frames(&mut self, pressed: &PressedSlice) -> bool {
        let budget = min(
            self.input.budget,
            0.5 * self.input.mass * self.velocity * self.velocity
                - max(0.0, self.input.vehicle_capacity - self.now.absorbed),
        );
        let mut crushed_end = *self.input;
        crushed_end.vehicle_end.crush = self.vehicle_crush;
        let rest = self.input.dt - self.time;
        let Some(hit) = frame_hit(
            self.stop,
            self.now,
            &crushed_end,
            self.velocity,
            pressed.force,
            rest,
            budget,
        ) else {
            // the steel takes it, the vehicle bounces off
            self.velocity *= -self.stop.restitution;
            return false;
        };
        self.vehicle_crush += hit.crush1;
        self.now.crush += hit.crush2;
        self.result.work += hit.work;
        self.result.force = max(self.result.force, hit.force);
        self.result.travel += hit.crush1 + hit.crush2;
        self.result.duration = min(self.input.dt, self.result.duration + hit.duration);
        self.velocity = hit.velocity;
        self.ended_by_crush();
        true
    }

    /// What the buffers took in over the slice, unless a stage gave in it.
    fn absorb(&mut self, pressed: &PressedSlice, step: f64) {
        if pressed.yielded {
            return;
        }
        if pressed.loading && self.velocity > 0.0 {
            self.now.absorbed += pressed.force * self.velocity * step;
        } else {
            self.now.absorbed = min(self.now.absorbed, 0.5 * pressed.force * pressed.deflection);
        }
    }

    /// The vehicle moves on for the slice.
    fn advance_by(&mut self, step: f64) {
        self.penetration += self.velocity * step;
        self.result.travel += self.velocity * step;
        self.time += step;
    }

    /// A slice of the step; whether the step goes on past it.
    fn advance(&mut self) -> bool {
        let step = min(self.length, self.input.dt - self.time);
        let mut deflection =
            self.penetration - (self.now.absorber + self.now.slid + self.now.crush + self.vehicle_crush);
        if deflection <= 0.0 && self.now.absorber > 0.0 {
            // the absorber springs back after the vehicle, pressing on nothing
            self.now.absorber = max(0.0, self.now.absorber + deflection);
            deflection = 0.0;
        }
        if deflection <= 0.0 {
            // apart: the buffers unloaded, the body of a sliding stop at rest
            self.now.elastic.reset();
            self.now.absorbed = 0.0;
            self.now.sliding = false;
            self.advance_by(step);
            return true;
        }
        self.result.touched = true;
        self.result.duration += step;
        let split = series(&self.input.buffers, &self.stop_buffers, deflection);
        let force = self.now.elastic.update(
            deflection,
            split.force,
            self.unloading * split.force,
            self.transition,
        );
        let stage = self.stop.stage_force(self.now);
        let stop_force = self.stop.frame.force(self.now.crush);
        let end_force = self.input.vehicle_end.curve.force(self.vehicle_crush);
        let frame_force = min(stop_force, end_force);
        let mut pressed = PressedSlice {
            deflection,
            loading: self.velocity > 0.0,
            force,
            stage,
            stop_force,
            end_force,
            frame_force,
            yields_at: min(stage, frame_force),
            mass: self.input.mass,
            crushed: false,
            yielded: false,
        };
        if pressed.loading && pressed.force > pressed.yields_at {
            self.give_way(&mut pressed);
        } else if pressed.loading && deflection >= self.travel - 1e-9 && self.hit_frames(&pressed) {
            return false;
        }
        self.result.force = max(self.result.force, pressed.force);
        self.absorb(&pressed, step);
        self.velocity -= pressed.force * step / pressed.mass;
        self.advance_by(step);
        if pressed.crushed && self.ended_by_crush() {
            return false;
        }
        !self.now.overrun
    }
}

/// The step of the vehicle against the stop: the stages in series, integrated over the step in short slices as [`hit`] is, so
/// the result doesn't depend on the step. The state of the stop changes with it.
pub fn contact(stop: &Definition, state: &mut StopState, input: &ContactInput) -> ContactResult {
    if stop.kind == StopKind::None || state.is_spent() || input.mass <= 0.0 || input.dt <= 0.0 {
        return ContactResult {
            velocity: input.closing,
            travel: input.closing * max(input.dt, 0.0),
            ..ContactResult::default()
        };
    }
    let stop_buffers = stop.buffers();
    let travel = max(input.buffers.travel, 0.0) + stop_buffers.travel;
    let vehicle_top = if input.buffers.travel > 0.0 {
        input.buffers.end_force()
    } else {
        0.0
    };
    let top = max(vehicle_top, stop_buffers.end_force());
    let slices = clamp((input.dt / SLICE).ceil(), 1.0, SLICES_MAX);
    let mut run = ContactRun {
        stop,
        input,
        result: ContactResult::default(),
        stop_buffers,
        travel,
        transition: TRANSITION_FACTOR * max(top, 1.0) / max(travel, 1e-3),
        // springing back the buffers give the square of the restitution of the force they took loading; with the transition
        // between the curves a vehicle bounces off them at about 0.64 of its speed, 41 % of the energy back (EN 15551 has the
        // buffers take in at least half of it)
        unloading: stop.restitution * stop.restitution,
        length: input.dt / slices,
        // the stop never interlocks with an anticlimber, nor does the anticlimber of the end hold a beam off its own height by
        // more than the vertical offset of the design collision of EN 15227 (the Class 710 of Enfield, built to it, rode up the
        // stop)
        engaged: input.anticlimber && (input.vehicle_height - stop.height).abs() < OVERRIDE_HEIGHT - 1e-9,
        velocity: input.closing,
        penetration: input.penetration,
        vehicle_crush: input.vehicle_end.crush,
        time: 0.0,
        ending: StopOutcome::None,
        now: state,
    };
    let mut going = true;
    while going && input.dt - run.time > 1e-12 {
        going = run.advance();
    }
    let (velocity, vehicle_crush, ending) = (run.velocity, run.vehicle_crush, run.ending);
    let mut result = run.result;
    result.velocity = velocity;
    result.residual = if state.is_spent() || result.climbed {
        max(velocity, 0.0)
    } else {
        0.0
    };
    result.impulse = input.mass * (input.closing - velocity);
    result.vehicle_crush = vehicle_crush - input.vehicle_end.crush;
    state.peak_force = max(state.peak_force, result.force);
    if ending != StopOutcome::None {
        result.outcome = ending;
    } else if result.touched {
        result.outcome = if state.crush >= CRUSH_MARK {
            StopOutcome::Damaged
        } else {
            StopOutcome::Held
        };
    }
    result
}
