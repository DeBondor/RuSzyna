// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/vehicletable.cpp (updateKinematicConsists and the functions it uses), vehicle/dynamic/update.cpp (EndKinematic), vehicle/dynamic/lod.h
//! The trains far from every player, wherever the one who looks at the picture is (`physics.lod`): they go at the speed their driver wants, without the forces, the brakes and the
//! circuits of their vehicles. Their drivers go on as ever, and so do the commands, the doors and the stops.
//!
//! A train goes so once it runs with its brakes released, or has stood for a while, and with nothing near its ends; and by its
//! forces again before it stops, starts, or meets somebody. It is taken on once in [`PERIOD`] steps.

use rayon::prelude::*;
use rsz_core::glam::DVec3;
use rsz_core::{End, VehicleId, math};
use rsz_physics::body::{braking, resistance};
use rsz_physics::types::Damage;
use rsz_physics::{Vehicle, VehicleState, electrics};
use rsz_track::Network;
use rsz_vehicle_def::fiz::Couplings;

use super::VehicleWorld;
use super::crew::Plan;
use super::neighbours::SIDE_BY_SIDE;
use super::trains::coupled;
use super::vehicle::WorldVehicle;

/// How far a free end of such a train keeps from any other vehicle \[m\]. Nearer, the train goes by its forces, which see a
/// collision coming.
const CLEARANCE: f64 = 1000.0;
/// A train goes so from this much beyond the radius, at most the radius again, and stays so down to the radius \[m\].
const HYSTERESIS: f64 = 1000.0;
/// The most its speed changes by \[m/s2\]: about what a train brakes and starts with, and what it slows down by when the limit
/// fell below its speed.
const BRAKING: f64 = 1.2;
const STARTING: f64 = 0.8;
const OVERSPEED_BRAKING: f64 = 0.5;
/// It goes so while it runs, from this speed on \[km/h\]: a train which starts gets its vehicles ready by its forces.
const ENTRY_SPEED: f64 = 10.0;
/// And after it has stood so long with its driver not wanting to go \[s\]: by then its brakes have settled.
const STANDING_TIME: f64 = 60.0;
/// A train slower than this stands \[km/h\].
const STANDING_SPEED: f64 = 0.01;
/// It goes by its forces again this far ahead of where it would brake to a stand with this \[m/s2\], and this much farther \[m\]:
/// so its driver brakes it to the stand by its forces, and its brakes and its drive are as they would be there.
const STOP_BRAKING: f64 = 0.3;
const STOP_MARGIN: f64 = 300.0;
/// For a stop which comes up nearer than this it brakes without its forces: its brakes would take seconds to apply, and it would
/// run past the stop.
const LATE_BRAKING: f64 = 0.6;
const LATE_MARGIN: f64 = 50.0;
/// The time in which its brakes release \[s\], as those of air do.
const BRAKE_RELEASE: f64 = 10.0;
/// The share of the power of its vehicles which speeds it up: of a locomotive, the rest is lost in the drive. The motors of a
/// multiple unit give more than their rated power for a while.
const POWER_SHARE: f64 = 0.9;
const POWER_SHARE_OF_UNIT: f64 = 1.2;
/// In how many steps of the world a train is taken on once.
pub(super) const PERIOD: u32 = 10;
/// The cylinders of a train with its brakes released have no more \[bar\], and those which are settled change no faster
/// \[bar/s\].
const RELEASED: f64 = 0.4;
const SETTLED: f64 = 0.05;
/// So long without a voltage a running train goes on without its forces \[s\].
const LONGEST_DEAD_TIME: f64 = 10.0;

/// How a vehicle goes in a step of the world.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pace {
    /// By its forces.
    Forces,
    /// Without them, and its train is taken on in this step.
    Tick,
    /// Without them, and there is nothing to do for it in this step.
    Idle,
    /// Another machine moves it.
    Shown,
}

/// What was decided for a train. The decisions change nothing, so all are made at once.
#[derive(Clone, Debug)]
struct Decision {
    /// The vehicle of its driver.
    head: VehicleId,
    train: Vec<VehicleId>,
    standing_since: Option<f64>,
    stopping: bool,
    stood: bool,
    /// It goes on without its forces, or starts to.
    eligible: bool,
    /// How it is taken on. None: it goes by its forces, as before.
    motion: Option<Motion>,
}

/// How a train is taken on.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Motion {
    /// For how long \[s\].
    time: f64,
    /// Along the axis of the vehicle of the driver \[m/s\].
    speed: f64,
    /// Along the same \[m/s2\].
    acceleration: f64,
    /// How hard its brakes slow it down \[m/s2\], not above 0.
    braking: f64,
}

/// What speeds a train up or slows it down, for its mass.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Forces {
    /// \[W/kg\]. 0: none of its vehicles gives a power.
    power: f64,
    /// Of the way \[m/s2\].
    resistance: f64,
    /// Of the grade, positive downhill \[m/s2\].
    gravity: f64,
    /// Of the brakes fully applied \[m/s2\].
    braking: f64,
}

/// The distance to brake to a stand in \[m\], from a speed \[km/h\] at a deceleration \[m/s2\], and some more \[m\].
fn braking_distance(speed: f64, deceleration: f64, margin: f64) -> f64 {
    let speed = speed / 3.6;
    speed * speed / (2.0 * deceleration) + margin
}

/// Whether the train brakes for a stop which came up late, `braked` for one before (`KinematicLateStop`).
fn is_late_stop(braked: bool, distance: f64, late: f64, stop: f64) -> bool {
    distance <= late || (braked && distance < stop)
}

/// Whether the brakes of a train by its forces are released: the pressure in the most applied one \[bar\], and whether they are
/// settled (`KinematicBrakesReleased`).
fn are_released(brakes: f64, steady: bool) -> bool {
    steady && brakes <= RELEASED
}

/// Whether a running train has the power to go so: the engine of its driver works, and its raised pantographs haven't been without a
/// voltage for long \[s\] (`KinematicPowered`). One without it goes by its forces (pull request 657): its compressors stand, and the
/// air its brakes take doesn't come back, which its driver has to see. The sections without a voltage a train coasts through are
/// passed without them.
fn is_powered(engine: bool, dead_time: f64) -> bool {
    engine && dead_time < LONGEST_DEAD_TIME
}

/// Whether the driver has to stop soon, nearer than the train would brake to a stand in. For one going without its forces, a stop
/// too near to brake for by them doesn't count.
fn is_stopping(plan: &Plan, speed: f64, active: bool) -> bool {
    plan.next_velocity == 0.0
        && plan.next_distance < braking_distance(speed, STOP_BRAKING, STOP_MARGIN)
        && (!active || plan.next_distance > braking_distance(speed, LATE_BRAKING, LATE_MARGIN))
}

/// The speed and the acceleration of a train after a time (`kinematicMotion`): what its driver wants, within what a train does.
fn motion(plan: &Plan, velocity: f64, facing: i32, forces: &Forces, braking: f64, time: f64) -> Motion {
    let direction = if velocity == 0.0 {
        f64::from(facing)
    } else {
        f64::copysign(1.0, velocity)
    };
    let speed = velocity.abs();
    let limit = plan.velocity.max(0.0) / 3.6;
    // no faster than its power speeds its mass up at this speed against the resistance and the grade, which can slow it down even
    // at full power
    let powered = if forces.power > 0.0 && speed > 0.0 {
        forces.power / speed
    } else {
        STARTING
    };
    let starting = STARTING.min(powered - forces.resistance + forces.gravity);
    let mut braking = braking;
    let mut acceleration = if plan.acceleration < 0.0 {
        // the brakes apply at once, as far as those of the train slow it down against the grade. On a grade they can't hold it on
        // they don't speed it up
        let hold = forces.gravity - forces.resistance - forces.braking;
        braking = plan.acceleration.max(-BRAKING).max(hold).min(0.0);
        braking.min(starting)
    } else {
        // and release in a while
        braking *= math::exp(-time / BRAKE_RELEASE);
        plan.acceleration.min(starting) + braking
    };
    if speed > limit {
        acceleration = acceleration.min(-OVERSPEED_BRAKING);
    }
    if speed == 0.0 {
        // one which stands doesn't start so, it goes by its forces again
        acceleration = acceleration.min(0.0);
    }
    let mut next = (speed + acceleration * time).max(0.0);
    if acceleration > 0.0 {
        next = next.min(speed.max(limit));
    } else if speed > limit {
        // down to the limit, not below it
        next = next.max(limit);
    }
    Motion {
        time,
        speed: next * direction,
        acceleration: (next - speed) / time * direction,
        braking,
    }
}

/// The handles of the driver: of the driver's valve and of the independent brake.
fn handles(state: &VehicleState) -> [f64; 2] {
    let levers = &state.air.brakes.levers;
    [levers.handle_smooth, levers.independent]
}

/// Whether a train which stands after a late stop has its driver's valve braking still: its cylinders, released without the forces,
/// don't say so, and by its forces it would wait for them to apply and to release, or roll on a grade before they do.
fn is_holding(state: &VehicleState) -> bool {
    let brakes = &state.air.brakes;
    let released = brakes.handle.position(rsz_brakes::HandlePosition::Running);
    state.body.speed < STANDING_SPEED && brakes.levers.handle_smooth > released + 0.2
}

/// Whether a vehicle may be in such a train: on the rails, with nobody in it, out of the physical model of the couplers.
fn fits(vehicle: &WorldVehicle, body: &Vehicle) -> bool {
    let state = &body.state;
    vehicle.state.enabled
        && vehicle.track().is_some()
        && vehicle.state.riders == 0
        && vehicle.is_rail()
        && !state.off_track.active
        && !state.body.damage.has(Damage::DERAILED)
        && !state.body.coupler_physics
}

/// What the driver of a train wants, for a train which may go without its forces (`kinematicDriver`).
fn plan_of(vehicle: &WorldVehicle) -> Option<&Plan> {
    let crew = vehicle.state.crew.as_ref()?;
    crew.plan.as_ref().filter(|_| crew.primary && !crew.person)
}

impl VehicleWorld {
    /// How a vehicle goes in this step.
    pub(super) fn pace(&self, vehicle: &WorldVehicle) -> Pace {
        let kinematics = &vehicle.state.kinematics;
        if vehicle.state.waiting {
            Pace::Idle
        } else if vehicle.is_replica() {
            Pace::Shown
        } else if kinematics.ticked == self.ticks && self.ticks > 0 {
            Pace::Tick
        } else if kinematics.active || kinematics.parked {
            Pace::Idle
        } else {
            Pace::Forces
        }
    }

    /// It stands held by its resistance and its brakes, which are settled, and nobody is there: its forces would leave it where it is.
    fn is_held(&self, id: VehicleId) -> bool {
        self.fleet.vehicle(id).is_some_and(|body| {
            let state = &body.state;
            let forces = &state.body.forces;
            state.body.speed < STANDING_SPEED
                && (!state.body.awake || forces.resisting.abs() > forces.driving.abs())
                && state.air.brakes.cylinder_pressure_rate.abs() <= SETTLED
                && !state.attended
                && state.load.exchange.is_none()
        })
    }

    /// Finds the trains without a driver which are parked far from everybody: they stay as they are, the leaks of their pipes among it.
    /// A command for one of them wakes all, and so does a train which comes along the track: it sees them from afar.
    fn find_parked(&mut self, enabled: bool, observers: &[DVec3]) {
        let radius = self.settings.kinematic_radius;
        let ids = self.ids();
        if !enabled {
            for id in ids {
                self.set_parked(id, false);
            }
            return;
        }
        // each is looked at once in a period, whole trains at once
        let phase = (self.ticks % u64::from(PERIOD)) as u32;
        for id in ids.into_iter().filter(|id| id.0 % PERIOD == phase) {
            let Some(vehicle) = self.vehicle(id) else { continue };
            let is_near = |vehicle: &WorldVehicle, reach: f64| {
                let place = vehicle.state.frame.position;
                observers
                    .iter()
                    .any(|observer| place.distance_squared(*observer) <= reach * reach)
            };
            if vehicle.state.kinematics.parked {
                if is_near(vehicle, radius) || vehicle.state.crew.is_some() || vehicle.state.riders > 0 {
                    self.wake_parked(id);
                }
                continue;
            }
            let reach = radius + HYSTERESIS.min(radius);
            if !self.is_held(id) || is_near(vehicle, reach) {
                continue;
            }
            let train = coupled(&self.fleet, id);
            let rests = |id: &VehicleId| {
                self.is_held(*id)
                    && self.vehicle(*id).is_some_and(|vehicle| {
                        vehicle.state.crew.is_none()
                            && !vehicle.is_replica()
                            && !vehicle.state.waiting
                            && !vehicle.state.kinematics.active
                            && self.fleet.vehicle(*id).is_some_and(|body| fits(vehicle, body))
                    })
            };
            if train.iter().all(rests) {
                for id in train {
                    self.set_parked(id, true);
                }
            }
        }
    }

    fn set_parked(&mut self, id: VehicleId, parked: bool) {
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.kinematics.parked = parked;
        }
    }

    /// The train of a vehicle isn't parked any more.
    pub(super) fn wake_parked(&mut self, id: VehicleId) {
        if self
            .vehicle(id)
            .is_none_or(|vehicle| !vehicle.state.kinematics.parked)
        {
            return;
        }
        for id in coupled(&self.fleet, id) {
            self.set_parked(id, false);
        }
    }

    /// Wakes the parked trains these vehicles have found next to them.
    pub(super) fn wake_neighbours(&mut self, ids: &[VehicleId]) {
        let mut met = Vec::new();
        for body in ids.iter().filter_map(|id| self.fleet.vehicle(*id)) {
            let found = body.state.neighbours.0.iter().flatten();
            met.extend(found.map(|neighbour| neighbour.vehicle).filter(|id| {
                self.vehicle(*id)
                    .is_some_and(|vehicle| vehicle.state.kinematics.parked)
            }));
        }
        for id in met {
            self.wake_parked(id);
        }
    }

    /// Decides which trains go without their forces in a frame so long \[s\], and gives those their speed
    /// (`updateKinematicConsists`).
    pub(super) fn update_kinematic_trains(&mut self, time: f64, observers: &[DVec3], network: &Network) {
        // a train is moved by one machine, which knows where all players are: it decides for everybody
        let enabled = self.settings.kinematic_radius > 0.0 && time > 0.0;
        let goes_so = |vehicle: &WorldVehicle| {
            let kinematics = &vehicle.state.kinematics;
            kinematics.active || kinematics.parked
        };
        if !enabled && !self.vehicles().any(goes_so) {
            return;
        }
        self.find_parked(enabled, observers);
        let due: Vec<VehicleId> = self
            .ids()
            .into_iter()
            .filter(|id| self.is_due(*id, enabled, time))
            .collect();
        let world = &*self;
        // a tick sees the others as they were before the step, whatever the number of the threads
        let decide = |id: &VehicleId| world.decide(*id, enabled, observers, network, time);
        let decisions: Vec<Decision> = self.threads.share(|| {
            due.par_iter()
                .with_min_len(SIDE_BY_SIDE)
                .filter_map(decide)
                .collect()
        });
        for decision in &decisions {
            self.apply(decision);
        }
        // a train without its driver, or parted from him, isn't taken on any more
        for id in self.ids() {
            let forgotten = self.vehicle(id).is_some_and(|vehicle| {
                let kinematics = &vehicle.state.kinematics;
                kinematics.active && self.ticks - kinematics.ticked > u64::from(PERIOD)
            });
            if forgotten {
                self.end_kinematic(id);
            }
        }
    }

    /// Whether the train of a driver is to be decided for in this step (`queueKinematicTick`).
    fn is_due(&mut self, id: VehicleId, enabled: bool, time: f64) -> bool {
        let (ticks, next_phase) = (self.ticks, self.next_phase);
        let Some(vehicle) = self.vehicle_mut(id).filter(|vehicle| !vehicle.is_replica()) else {
            return false;
        };
        let leads = plan_of(vehicle).is_some();
        let state = &mut vehicle.state;
        // a driver who doesn't lead his train so any more has his last tick at once: it goes the time it had yet to go, and by its
        // forces from then on
        let ending = !leads && state.kinematics.active && state.crew.is_some();
        if !leads && !ending {
            return false;
        }
        let kinematics = &mut state.kinematics;
        if kinematics.active {
            kinematics.pending += time;
        }
        let active = kinematics.active;
        let known = kinematics.phase;
        let phase = known.unwrap_or(next_phase);
        kinematics.phase = Some(phase);
        if known.is_none() {
            // the ticks of the trains are spread over the steps
            self.next_phase = (next_phase + 1) % PERIOD;
        }
        if enabled && !ending {
            ticks % u64::from(PERIOD) == u64::from(phase)
        } else {
            active
        }
    }

    /// What speeds the train up or slows it down (`kinematicTrainForces`).
    fn train_forces(&self, train: &[VehicleId]) -> Forces {
        let mut sum = Forces::default();
        let mut mass = 0.0;
        for id in train {
            let (Some(vehicle), Some(body)) = (self.vehicle(*id), self.fleet.vehicle(*id)) else {
                continue;
            };
            let (definition, state) = (body.definition(), &body.state);
            let share = if definition.is_multiple_unit() {
                POWER_SHARE_OF_UNIT
            } else {
                POWER_SHARE
            };
            let velocity = state.body.velocity;
            let way = if velocity == 0.0 {
                0.0
            } else {
                f64::copysign(1.0, velocity)
            };
            let total = state.body.mass.total;
            sum.power += definition.power().max(0.0) * share;
            mass += total;
            sum.resistance += resistance::friction_force(state);
            sum.gravity += total * 9.81 * -vehicle.state.frame.front.y * way;
            sum.braking += braking::force_at_ratio(definition, state, 1.0, state.body.speed);
        }
        if mass <= 0.0 {
            return Forces::default();
        }
        Forces {
            power: sum.power * 1000.0 / mass,
            resistance: sum.resistance / mass,
            gravity: sum.gravity / mass,
            braking: sum.braking / mass,
        }
    }

    /// Whether no other vehicle is so near to the free ends of a train \[m\]. One which stands minds only those which move
    /// (`kinematicClear`).
    fn is_clear(&self, train: &[VehicleId], standing: bool, clearance: f64, network: &Network) -> bool {
        train.iter().filter_map(|id| self.fleet.vehicle(*id)).all(|body| {
            End::BOTH.into_iter().all(|end| {
                if body.state.couplers[end].couplings.has(Couplings::COUPLER) {
                    return true;
                }
                self.find_ahead(body.id(), end, clearance, true, network)
                    .is_none_or(|found| {
                        let stands = |other: &Vehicle| other.state.body.speed < STANDING_SPEED;
                        found.distance > clearance
                            || (standing && self.fleet.vehicle(found.vehicle).is_some_and(stands))
                    })
            })
        })
    }

    /// How long a train has had no voltage at its raised pantographs \[s\]: any vehicle with it supplies the others. 0 for a train
    /// with none raised (`kinematicDeadTime`).
    fn dead_time(&self, train: &[VehicleId]) -> f64 {
        train
            .iter()
            .filter_map(|id| self.dead_time_of(*id))
            .reduce(f64::min)
            .unwrap_or(0.0)
    }

    /// The same of one vehicle, or none where it has no pantograph raised (`KinematicDeadTime`).
    fn dead_time_of(&self, id: VehicleId) -> Option<f64> {
        let (vehicle, body) = (self.vehicle(id)?, self.fleet.vehicle(id)?);
        if vehicle.state.kinematics.active {
            return vehicle.state.kinematics.dead_time;
        }
        // not by the voltage kept over a short gap of the wire, as in the original: with short frames a train just back by its forces
        // would be decided for while it lasts, and go without them for ten seconds again
        let supplied = || {
            let least = electrics::sources::collector_min_voltage(body.definition(), &body.state);
            let circuit = &body.state.electrics.pantograph_circuit;
            circuit.supply_voltage >= least && circuit.no_voltage_time == 0.0
        };
        vehicle
            .is_wire_powered(body)
            .then(|| if supplied() { 0.0 } else { f64::INFINITY })
    }

    /// Tells whether the engine of the driver in a vehicle works: a train whose driver has none runs by its forces. Until he tells
    /// it does.
    pub fn set_engine_running(&mut self, id: VehicleId, running: bool) {
        if let Some(vehicle) = self.vehicle_mut(id) {
            vehicle.state.kinematics.engineless = !running;
        }
    }

    /// What the tick of a train decides: it goes on without its forces, starts or stops to (`decideKinematicConsist`).
    fn decide(
        &self,
        head: VehicleId,
        enabled: bool,
        observers: &[DVec3],
        network: &Network,
        time: f64,
    ) -> Option<Decision> {
        let (vehicle, body) = (self.vehicle(head)?, self.fleet.vehicle(head)?);
        let now = &vehicle.state.kinematics;
        let state = &body.state;
        let speed = state.body.speed;
        let plan = plan_of(vehicle);
        let enabled = enabled && plan.is_some();
        // a train whose driver plans nothing any more goes the time it had yet to go as it went
        let plan = plan.copied().unwrap_or(Plan {
            velocity: f64::INFINITY,
            next_velocity: f64::INFINITY,
            ..Plan::default()
        });
        let train = coupled(&self.fleet, head);
        let bodies = || train.iter().filter_map(|id| self.fleet.vehicle(*id));

        let waits = speed < STANDING_SPEED && plan.velocity <= 0.0;
        let standing_since = (!now.active && waits).then(|| now.standing_since.unwrap_or(self.time));
        let steady = if now.active && now.waiting {
            // the brakes are kept as they were; has the driver touched them since?
            handles(state) == now.handles
        } else {
            bodies().all(|body| body.state.air.brakes.cylinder_pressure_rate.abs() <= SETTLED)
        };
        let late = braking_distance(speed, LATE_BRAKING, LATE_MARGIN);
        let stop = braking_distance(speed, STOP_BRAKING, STOP_MARGIN);
        let stopping = enabled
            && now.active
            && speed > 0.0
            && plan.next_velocity == 0.0
            && is_late_stop(now.stopping, plan.next_distance, late, stop);
        let stood = enabled && now.active && (now.stood || now.stopping) && is_holding(state);
        // braking late, or standing after it: only a vehicle right at its ends hands it back to its forces
        let is_late = stopping || stood;
        let standing = if now.active {
            now.waiting || stood
        } else {
            speed < STANDING_SPEED
        };
        let changed = now.active && train.len() != now.vehicles;
        let by_speed = if now.active && now.waiting {
            steady && waits
        } else if speed > if now.active { 0.0 } else { ENTRY_SPEED } {
            is_powered(!now.engineless, self.dead_time(&train))
                && (now.active || are_released(plan.brakes, steady))
                && !is_stopping(&plan, speed, now.active)
        } else {
            !now.active && steady && standing_since.is_some_and(|since| self.time - since >= STANDING_TIME)
        };
        let radius = self.settings.kinematic_radius;
        let radius = radius + if now.active { 0.0 } else { HYSTERESIS.min(radius) };
        let place = vehicle.state.frame.position;
        let in_reach = |observer: &DVec3| place.distance_squared(*observer) <= radius * radius;
        let is_free = || {
            let fit = |id: &VehicleId| {
                let (Some(vehicle), Some(body)) = (self.vehicle(*id), self.fleet.vehicle(*id)) else {
                    return false;
                };
                // nobody else leads it
                fits(vehicle, body) && (*id == head || plan_of(vehicle).is_none())
            };
            let clearance = if is_late { LATE_MARGIN } else { CLEARANCE };
            !changed && train.iter().all(fit) && self.is_clear(&train, standing, clearance, network)
        };
        let eligible = enabled && (is_late || (by_speed && !observers.iter().any(in_reach))) && is_free();
        let motion = (eligible || now.active).then(|| {
            let (time, braking) = if now.active {
                (now.pending, now.braking)
            } else {
                (time, 0.0)
            };
            if time <= 0.0 {
                return Motion {
                    braking,
                    ..Motion::default()
                };
            }
            let forces = self.train_forces(&train);
            motion(
                &plan,
                state.body.velocity,
                state.controllers.direction_absolute,
                &forces,
                braking,
                time,
            )
        });
        Some(Decision {
            head,
            standing_since,
            stopping,
            stood,
            eligible,
            motion,
            train,
        })
    }

    /// Takes a train on as it was decided (`updateKinematicConsist`).
    fn apply(&mut self, decision: &Decision) {
        let head = decision.head;
        let Some((standing, touched, holds)) = self.fleet.vehicle(head).map(|body| {
            (
                body.state.body.speed < STANDING_SPEED,
                handles(&body.state),
                is_holding(&body.state),
            )
        }) else {
            return;
        };
        let ticks = self.ticks;
        let Some(vehicle) = self.vehicle_mut(head) else {
            return;
        };
        let state = &mut vehicle.state.kinematics;
        state.standing_since = decision.standing_since;
        let Some(motion) = decision.motion else { return };
        if !state.active {
            state.waiting = standing;
            state.handles = touched;
        }
        // handed back to its forces standing after a late stop, with its brakes applied as the valve asks
        let holding = state.active && state.stood && !decision.eligible && holds;
        state.braking = motion.braking;
        state.stopping = decision.eligible && decision.stopping;
        state.stood = decision.eligible && decision.stood;
        state.pending = 0.0;
        state.vehicles = decision.train.len();
        if motion.time > 0.0 {
            self.fleet
                .set_consist_motion(head, motion.speed, motion.acceleration);
        }
        if holding {
            self.fleet.settle_consist_brakes(head);
        }
        for id in &decision.train {
            if !decision.eligible {
                self.end_kinematic(*id);
            }
            let Some(vehicle) = self.vehicle_mut(*id) else {
                continue;
            };
            let state = &mut vehicle.state.kinematics;
            state.active = decision.eligible;
            state.ticked = ticks;
            state.time = motion.time;
        }
    }

    /// A vehicle goes by its forces again (`EndKinematic`).
    fn end_kinematic(&mut self, id: VehicleId) {
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let state = &mut vehicle.state;
        if !std::mem::take(&mut state.kinematics.active) {
            return;
        }
        state.kinematics.resumed = true;
        (state.kinematics.dead_time, state.kinematics.unwatched) = (None, 0.0);
        // the wires it touched as it set off are far behind
        state.contacts.iter_mut().for_each(|contact| contact.wire = None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::near_eps;

    #[test]
    fn a_running_train_goes_so_only_with_its_brakes_released_and_settled() {
        assert!(are_released(0.0, true) && are_released(0.4, true));
        // releasing after a running brake test: the kinematic step would keep it applied
        assert!(!are_released(2.2, true) && !are_released(0.41, true));
        // released, but a cylinder still filling or emptying
        assert!(!are_released(0.1, false));
    }

    #[test]
    fn a_running_train_goes_so_only_with_its_power() {
        assert!(is_powered(true, 0.0));
        // without the engine of its driver
        assert!(!is_powered(false, 0.0));
        // through a section without a voltage, and where the line has none for long
        assert!(is_powered(true, 6.0));
        assert!(!is_powered(true, 10.0) && !is_powered(true, 600.0));
    }

    #[test]
    fn a_late_stop_is_braked_for_while_it_is_near() {
        let late = braking_distance(140.0, LATE_BRAKING, LATE_MARGIN);
        let stop = braking_distance(140.0, STOP_BRAKING, STOP_MARGIN);
        assert!(
            near_eps(late, 1310.0, 1.0) && near_eps(stop, 2821.0, 1.0),
            "{late} {stop}"
        );
        // a stop coming up nearer than it would brake late for
        assert!(is_late_stop(false, 1200.0, late, stop));
        assert!(!is_late_stop(false, 1400.0, late, stop));
        // braking for it since the last tick: on while the stop is nearer than the train would go by its forces for
        assert!(is_late_stop(true, 1400.0, late, stop) && is_late_stop(true, 2800.0, late, stop));
        // the signal ahead cleared, the next stop is a signal 4 km on
        assert!(!is_late_stop(true, 4000.0, late, stop));
    }

    #[test]
    fn a_train_stops_by_its_forces_where_it_can_brake_so() {
        let plan = |next_distance: f64| Plan {
            next_distance,
            ..Plan::default()
        };
        assert!(is_stopping(&plan(2800.0), 140.0, true));
        assert!(!is_stopping(&plan(2900.0), 140.0, true));
        // too near to brake for by them
        assert!(!is_stopping(&plan(1200.0), 140.0, true) && is_stopping(&plan(1200.0), 140.0, false));
        // not a stop
        assert!(!is_stopping(
            &Plan {
                next_velocity: 40.0,
                ..plan(100.0)
            },
            140.0,
            true
        ));
    }

    #[test]
    fn the_speed_goes_to_the_one_wanted_within_what_the_train_does() {
        let plan = Plan {
            velocity: 72.0,
            acceleration: 0.5,
            ..Plan::default()
        };
        let forces = Forces {
            power: 10.0,
            resistance: 0.02,
            ..Forces::default()
        };
        // half of the power per mass it takes at this speed: 10 W/kg at 10 m/s
        let goes = motion(&plan, 10.0, 1, &forces, 0.0, 0.2);
        assert!(near_eps(goes.acceleration, 0.5, 1e-9) && near_eps(goes.speed, 10.1, 1e-9));
        let weak = Forces { power: 1.0, ..forces };
        assert!(near_eps(
            motion(&plan, 10.0, 1, &weak, 0.0, 0.2).acceleration,
            0.1 - 0.02,
            1e-9
        ));
        // backwards the same, and not beyond the speed wanted
        assert!(near_eps(
            motion(&plan, -10.0, 1, &forces, 0.0, 0.2).speed,
            -10.1,
            1e-9
        ));
        assert_eq!(motion(&plan, 19.99, 1, &forces, 0.0, 0.2).speed, 20.0);
        // over the limit it slows down to it
        assert!(near_eps(
            motion(&plan, 21.0, 1, &forces, 0.0, 0.2).speed,
            20.9,
            1e-9
        ));
        assert_eq!(motion(&plan, 20.01, 1, &forces, 0.0, 0.2).speed, 20.0);
        // it doesn't start from a stand
        assert_eq!(motion(&plan, 0.0, 1, &forces, 0.0, 0.2).speed, 0.0);
    }

    #[test]
    fn it_brakes_as_far_as_its_brakes_hold_it() {
        let plan = Plan {
            velocity: 72.0,
            acceleration: -2.0,
            ..Plan::default()
        };
        let forces = Forces {
            braking: 1.5,
            ..Forces::default()
        };
        let braked = motion(&plan, 10.0, 1, &forces, 0.0, 0.2);
        assert!(near_eps(braked.acceleration, -BRAKING, 1e-9) && near_eps(braked.braking, -BRAKING, 1e-9));
        // downhill with weak brakes it does what they can
        let steep = Forces {
            braking: 0.8,
            gravity: 0.3,
            ..Forces::default()
        };
        assert!(near_eps(
            motion(&plan, 10.0, 1, &steep, 0.0, 0.2).acceleration,
            -0.5,
            1e-9
        ));
        // and they release in a while
        let on = Plan {
            acceleration: 0.0,
            ..plan
        };
        let released = motion(&on, 10.0, 1, &forces, -1.0, 10.0);
        assert!(
            near_eps(released.braking, -0.367_879, 1e-5),
            "{}",
            released.braking
        );
        // it doesn't roll back
        assert_eq!(motion(&plan, 0.1, 1, &forces, 0.0, 1.0).speed, 0.0);
    }
}
