// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/consist.cpp (determine_consist_state)
//! How the train stands now: its brakes and their charge, the gradient, the doors, the devices, whether it may go.

use rsz_brakes::{BrakeStatus, HandlePosition};
use rsz_core::{End, VehicleId};
use rsz_physics::VehicleCommand as C;
use rsz_physics::air::state::BrakeState;
use rsz_physics::controllers::connectors;
use rsz_physics::diesel::rows;
use rsz_physics::doors::switches::closure_of;
use rsz_physics::traction::circuits::CircuitView;
use rsz_physics::types::Side;
use rsz_vehicle_def::fiz::{BrakeSystem, CompressorSupply, Couplings, DoorControl, EngineKind, Start};

use crate::brake_charge;
use crate::driver::Driver;
use crate::hints::Hint;
use crate::scene::{Body, Scene};
use crate::state::{BRAKE_TABLE_ROWS, MOVEMENT, NO_ACCELERATION, NO_MOVEMENT, Switched, TrainFacts};
use crate::told::Told;

/// In motion a vehicle whose brakes give more than this isn't released \[N\].
const BRAKED: f64 = 10_000.0;
/// Up to this pressure a brake counts as released once the train moves \[bar\].
const RELEASED: f64 = 0.4;
/// Under this there is nothing in a cylinder \[bar\].
const EMPTY: f64 = 0.1;
/// Uphill a train may go with this still in its cylinders \[bar\].
const RELEASED_UPHILL: f64 = 0.8;
/// Steeper than this it would roll back \[m/s2\].
const STEEP: f64 = -0.05;

/// What a look along the train adds up.
struct Look {
    /// The brakes are off, those which hold the train for a start uphill not counted.
    released: bool,
    /// The most applied brake, of the same \[bar\].
    most_applied: f64,
    momentum: f64,
    /// The lowest pressure of the pipes and the auxiliary reservoirs of the working brakes \[bar\].
    charge: Option<f64>,
}

/// Whether a valve is in lap for nothing: one without a control reservoir (a Westinghouse triple valve) stays there until the pipe
/// is 0.1 bar over its auxiliary reservoir, and with both full that never comes. The ET21 and the EU04 are put on the tracks so,
/// ready to go. The original waits until enough of the air has leaked, about 20 minutes; with nothing in the cylinder he goes.
fn holds_nothing(brakes: &BrakeState, pipe: f64) -> bool {
    let auxiliary = brakes.distributor.base().auxiliary_pressure();
    !brakes.distributor.has_control_reservoir() && brakes.cylinder_pressure < EMPTY && pipe >= auxiliary
}

/// The pressure in the cylinders less what the speed control holds a standing vehicle with.
fn cylinder_pressure(body: &Body<'_>) -> f64 {
    let brakes = &body.definition.fiz.brakes;
    let held = if body.state.controllers.speed_control.parking {
        brakes.max_cylinder_pressure.local * brakes.holding.deceleration
    } else {
        0.0
    };
    (body.state.air.brakes.cylinder_pressure - held).max(0.0)
}

impl Driver {
    /// 1 for what a vehicle says of itself the way the train goes, -1 for the other way round.
    fn sign_in_train(&self, scene: &Scene<'_, '_>, id: VehicleId) -> f64 {
        if scene.way(id) == self.assignment.direction {
            1.0
        } else {
            -1.0
        }
    }

    /// And that of the train by the ends of his vehicle.
    fn sign_of_way(&self) -> f64 {
        if self.assignment.direction >= 0 { 1.0 } else { -1.0 }
    }

    /// All of [`crate::state::TrainFacts`] which changes on the way, and the charge of the brakes (`determine_consist_state`).
    pub(crate) fn determine_consist_state(&mut self, scene: &mut Scene<'_, '_>) {
        self.see_to_cab(scene);
        self.look_at_brake_table(scene);
        let vehicles = scene.from_head(self.train.ends[End::Front]);
        let look = self.look_along(scene, &vehicles);
        self.look_at_devices(scene);

        self.train.gravity *= self.sign_of_way();
        self.train.gravity /= self.train.mass.max(1.0);
        let Some(speed) = scene.body(self.vehicle).map(|own| own.speed()) else {
            return;
        };
        self.train.acceleration = if speed > NO_MOVEMENT {
            let force: f64 = vehicles
                .iter()
                .filter_map(|id| Some((scene.body(*id)?, self.sign_in_train(scene, *id))))
                .map(|(body, sign)| body.state.body.mass.total * body.state.body.acceleration * sign)
                .sum();
            force * self.sign_of_way() / self.train.mass.max(1.0)
        } else {
            // a train which stands has the gradient acting on it
            self.train.gravity
        };
        let steep = self.train.gravity < STEEP;
        if !self.train.ready && steep && self.train.brake_pressure < RELEASED_UPHILL {
            self.train.ready = true;
        }
        self.train.released = look.released || (steep && look.most_applied < RELEASED_UPHILL);
        self.train.velocity = 3.6 * look.momentum / self.train.mass.max(1.0) * self.sign_of_way();
        self.look_at_charge(scene, speed, look.charge);
        self.look_at_departure(speed);
        self.look_at_engines(scene, &vehicles);
    }

    fn see_to_cab(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let (cab, powered) = (&own.state.cab, own.state.electrics.low_voltage.power_24v);
        if cab.active == 0 && powered {
            self.cue(scene, Hint::CabActivate, 0.0);
        } else if !cab.automatic_activation && (cab.active == -cab.occupied || !cab.master || !powered) {
            self.cue(scene, Hint::CabDeactivate, 0.0);
        }
    }

    /// What the brake gives at the speed of now.
    fn look_at_brake_table(&mut self, scene: &Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let rows = BRAKE_TABLE_ROWS as f64;
        let speed = own.speed();
        let row = (rows * (speed / own.definition.fiz.body.max_speed)) as usize;
        let row = row.clamp(1, BRAKE_TABLE_ROWS);
        let figures = own.state.air.brakes.consist_blending.figures().max_deceleration;
        if own.definition.engine() == EngineKind::ElectricInductionMotor && figures > 0.0 {
            // the vehicle blends its brakes, and tells what it can
            self.braking.blended_deceleration = figures;
        }
        let units = self.is_emu(scene) || self.is_dmu(scene);
        let braking = &mut self.braking;
        let table = &mut braking.table;
        table.first[0] = table.first[row];
        table.quarter[0] = table.quarter[row];
        if units {
            let share = (speed * 0.015).clamp(0.5, 1.0);
            braking.threshold =
                braking.nominal_threshold * share - table.first[BRAKE_TABLE_ROWS] * (1.0 - share);
        }
    }

    /// The vehicles one after another: brakes, gradient, couplers, doors, light.
    fn look_along(&mut self, scene: &mut Scene<'_, '_>, vehicles: &[VehicleId]) -> Look {
        let held_for_start = self.braking.uphill.is_active();
        let releasing = self.braking.uphill.is_releasing();
        let mut look = Look {
            released: true,
            most_applied: 0.0,
            momentum: 0.0,
            charge: None,
        };
        let force_air = self.braking.force_air;
        let braked = scene.body(self.vehicle).is_some_and(|own| {
            let (air, brakes) = (&own.state.air, &own.state.air.brakes);
            if own.definition.fiz.brakes.system == BrakeSystem::ElectroPneumatic && !force_air {
                brakes.cylinder_pressure > 2.0
            } else {
                air.brake_pipe.pressure < f64::max(3.9, brakes.levers.table_pressure) + 0.1
            }
        });
        let train = &mut self.train;
        train.ready = true;
        train.brake_pressure = 0.0;
        train.braked = braked;
        train.gravity = 0.0;
        train.coupler_stretched = false;
        train.leaves_open = Default::default();
        train.doors_open = Default::default();
        train.doors_permitted = Default::default();
        train.door_closure = Default::default();
        let mut shade = 0.0;
        for id in vehicles {
            let sign = self.sign_in_train(scene, *id);
            let Some((body, vehicle)) = scene.body(*id).zip(scene.vehicle(*id)) else {
                continue;
            };
            let pressure = cylinder_pressure(&body);
            let brakes = &body.state.air.brakes;
            let speed = body.speed();
            look.momentum += body.state.body.mass.total * body.velocity() * sign;
            look.most_applied = pressure.max(look.most_applied);
            if Self::has_working_train_brake(&body) {
                let level =
                    (body.state.air.brake_pipe.pressure).min(brakes.distributor.base().auxiliary_pressure());
                look.charge = Some(look.charge.map_or(level, |lowest| lowest.min(level)));
            }
            let was_ready = self.train.ready;
            if look.released || was_ready {
                let braking = brakes
                    .distributor
                    .base()
                    .status
                    .intersects(BrakeStatus::HOLD | BrakeStatus::APPLY)
                    && !holds_nothing(brakes, body.state.air.brake_pipe.pressure);
                let holds = if speed < 1.0 {
                    braking || pressure > RELEASED
                } else {
                    // once in motion a distributor still in lap while the pipe fills doesn't count
                    (braking && pressure > RELEASED) || body.state.body.forces.braking > BRAKED
                };
                if holds {
                    look.released = false;
                    // the power goes on against the brake on purpose, standing and while it releases
                    self.train.ready = was_ready && held_for_start && (releasing || speed < 1.0);
                }
            }
            self.train.brake_pressure = if held_for_start && !releasing {
                self.train.brake_pressure.max(0.0)
            } else {
                pressure.max(self.train.brake_pressure)
            };
            // the share of its front which goes up
            let up = vehicle.state.frame.front.y;
            if up != 0.0 {
                self.train.gravity -= body.state.body.mass.weight * up * sign;
            }
            let stretched = |end| body.state.couplers[end].stretch_duration > 0.0;
            self.train.coupler_stretched |= End::BOTH.into_iter().any(stretched);
            shade += if vehicle.state.shade > 0.0 {
                f64::from(vehicle.state.shade)
            } else {
                1.0
            };
            let way = match self.assignment.direction {
                0 => scene.body(self.vehicle).map_or(0, |own| own.state.cab.occupied),
                direction => i32::from(direction),
            };
            look_at_doors(&mut self.train, &body, i32::from(scene.way(*id)) != way);
            let releaser = was_ready
                .then(|| self.releaser_for(scene, &body, pressure))
                .flatten();
            if let Some(on) = releaser {
                scene.command(*id, C::BrakeReleaser { on });
            }
        }
        self.train.shade = shade / f64::from(self.train.vehicles.max(1));
        look
    }

    /// Whether the releaser of a vehicle with too much air in its control reservoir is pulled, as of locomotives hauled dead, or let
    /// go again; nothing where it is left alone.
    fn releaser_for(&self, scene: &Scene<'_, '_>, body: &Body<'_>, pressure: f64) -> Option<bool> {
        let own = scene.body(self.vehicle)?;
        let distributor = &body.state.air.brakes.distributor;
        if crate::brake_setting::is_cut_out(body) {
            return None;
        }
        let pipe = body.state.air.brake_pipe.pressure;
        let control = distributor.control_pressure();
        let assisted = scene.around.settings.trainman;
        let stands = own.speed() < NO_MOVEMENT;
        let helps = !self.person || (assisted && stands && !self.is_emu(scene) && !self.is_dmu(scene));
        let running = own.state.air.brakes.handle.running_pressure();
        let mut decided = None;
        if pressure >= RELEASED
            && helps
            && self.braking.handle == crate::controls::RUNNING
            && pipe - running > -0.1
            && control > pipe + 0.12
        {
            decided = Some(true);
        }
        if pressure < 0.1 && (!self.person || assisted) && control < pipe - 0.1 {
            decided = Some(false);
        }
        decided
    }

    /// The devices of all vehicles he controls.
    fn look_at_devices(&mut self, scene: &Scene<'_, '_>) {
        let controlled = scene
            .around
            .vehicles
            .train(self.vehicle, End::Front, Couplings::CONTROL);
        let train = &mut self.train;
        train.converter_overloaded = false;
        train.motors_overloaded = false;
        train.ground_relay_open = false;
        train.line_breaker_open = false;
        train.compressor = Switched::default();
        train.converter = Switched::default();
        train.local_converter_off = false;
        for body in controlled.iter().filter_map(|(id, _)| scene.body(*id)) {
            let (definition, state) = (body.definition, body.state);
            train.local_converter_off |= connectors::held_by_local_converter_switch(definition, state);
            train.converter_overloaded |= state.electrics.converter.overloaded;
            // the emergency contactor of a diesel-electric holds its engine idling until the controller is back at 0
            let circuit = state.traction.circuit.as_ref();
            let idles = circuit
                .and_then(|circuit| CircuitView::new(definition, circuit))
                .is_some_and(|circuit| circuit.is_idle_forced());
            train.motors_overloaded |= state.traction.fuse_blown || idles;
            train.ground_relay_open |= !state.traction.main.relays.ground_holds;
            let config = &definition.fiz.air.compressor;
            if config.speed > 0.0 {
                let compressor = &state.air.supply.compressor;
                let locally = compressor.allowed_locally;
                // one the engine drives works by itself, whatever the definition says of its start
                let automatic = config.start == Start::Automatic || config.supply == CompressorSupply::Engine;
                train.compressor.present = true;
                train.compressor.on |= (compressor.allowed || automatic) && locally;
                train.compressor.on_by_hand |= compressor.allowed && locally;
            }
            let start = definition.fiz.control.starts.converter;
            let converter = &state.electrics.converter;
            let locally = converter.allowed_locally;
            train.converter.present |= start != Start::Disabled;
            train.converter.on |= (converter.allowed || start == Start::Automatic) && locally;
            train.converter.on_by_hand |= converter.allowed && locally;
            if definition.power() > 0.01 {
                train.line_breaker_open |= !state.traction.main.line_breaker.closed;
            }
        }
    }

    /// Whether the brakes have the air to brake with. A train starts only with them charged: the first time after it was prepared
    /// standing, and after its pipe was near empty. Only the air brake counts.
    fn look_at_charge(&mut self, scene: &mut Scene<'_, '_>, speed: f64, charge: Option<f64>) {
        if speed > MOVEMENT {
            // a shunting engine which couples wagons goes slower: all its starts would be the first otherwise
            self.braking.charge_before_start = false;
            self.braking.charge_hold = false;
            self.braking.has_run = true;
        }
        let level = charge.filter(|_| self.braking.system == BrakeSystem::Pneumatic && speed < NO_MOVEMENT);
        if level.is_some_and(|level| level < brake_charge::EMPTY) {
            self.braking.charge_before_start = true;
        }
        let held_for_start = self.braking.uphill.is_active();
        match level.filter(|_| self.braking.charge_before_start) {
            Some(level) => self.check_charge(scene, level),
            None => {
                self.train.charged = true;
                self.braking.charge = Default::default();
            }
        }
        if !self.person && !self.train.charged && !held_for_start {
            self.train.ready = false;
        }
    }

    fn check_charge(&mut self, scene: &mut Scene<'_, '_>, level: f64) {
        if self.speeds.desired <= 0.0 || self.speeds.acceleration <= NO_ACCELERATION {
            // it is to stand: the next start is looked at anew
            self.braking.charge.going = false;
        }
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return;
        };
        let brakes = &own.state.air.brakes;
        let applied = if self.person {
            brakes.levers.handle_smooth > brakes.handle.position(HandlePosition::Running) + 0.2
        } else {
            self.braking.handle > 0.0
        };
        let pipe = own.state.air.brake_pipe.pressure;
        let working = brakes.handle.running_pressure().min(5.0);
        let reference = brake_charge::reference(pipe, working, applied);
        let reservoir = (motors.state.air.supply.main_reservoir_pressure)
            .max(own.state.air.supply.main_reservoir_pressure);
        // one still being prepared can't charge, nor one whose pipe is locked: it waits, and that is no stall
        let supplied =
            self.power.engine_active && reservoir > reference && pipe >= reference - brake_charge::MARGIN;
        let was_stalled = self.braking.charge.stalled;
        let now = self.timers.elapsed;
        self.train.charged = brake_charge::charged(&mut self.braking.charge, level, reference, now, supplied);
        if self.braking.charge.stalled && !was_stalled {
            scene.tell(self.vehicle, Told::BrakesNotCharged { level, reference });
        }
        if !self.train.charged {
            self.cue(scene, Hint::WaitBrakeCharge, 0.0);
        }
    }

    /// Since when he can't set off for the brakes.
    fn look_at_departure(&mut self, speed: f64) {
        let blocked = !self.person
            && speed < NO_MOVEMENT
            && self.speeds.desired > 0.0
            && (!self.train.ready || self.train.brake_pressure > RELEASED);
        if !blocked {
            self.braking.blocked_since = None;
        } else {
            self.braking.blocked_since.get_or_insert(self.timers.elapsed);
        }
    }

    /// Whether the diesel engines have run up, and everything is still switched on.
    fn look_at_engines(&mut self, scene: &Scene<'_, '_>, vehicles: &[VehicleId]) {
        if self.has_diesel_engine(scene) {
            let runs = |body: Body<'_>| {
                let least = if body.definition.engine() == EngineKind::DieselEngine {
                    body.definition.fiz.diesel.min_revolutions
                } else {
                    rows::generator(body.definition, body.state, 0).rpm / 60.0
                };
                let traction = &body.state.traction;
                body.speed() > MOVEMENT
                    || !traction.main.line_breaker.closed
                    || traction.revolutions > 0.8 * least
            };
            let all = vehicles.iter().filter_map(|id| scene.body(*id)).all(runs);
            self.train.ready = self.train.ready && all;
        }
        let train = &self.train;
        let works = !train.converter_overloaded
            && !train.line_breaker_open
            && (!train.converter.present || train.converter.on)
            && (!train.compressor.present || train.compressor.on)
            // he goes back to switch it on, a person may go without
            && (self.person || !train.local_converter_off);
        self.power.engine_active = self.power.engine_active && works;
    }
}

/// The doors of a vehicle by the sides of the train.
fn look_at_doors(train: &mut TrainFacts, body: &Body<'_>, turned: bool) {
    let config = &body.definition.fiz.doors;
    let doors = &body.state.doors;
    for side in Side::BOTH {
        let door = &doors.sides[if turned { side.other() } else { side }];
        if config.close_control != DoorControl::Automatic {
            train.doors_open[side] |= !door.closed;
            train.leaves_open[side] |= !door.door_closed;
        }
        if config.permit_needed {
            train.doors_permitted[side] |= door.open_permit;
        }
    }
    train.door_closure = train.door_closure.max(closure_of(body.definition, body.state));
}
