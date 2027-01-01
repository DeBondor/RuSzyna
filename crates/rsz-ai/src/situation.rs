// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/situation.cpp, vehicle/Driver.h (MarkOverhead)
//! What a driver sees to all the time: his clocks, the wheels which slip, the pantographs, the horn, the vigilance device, the
//! radio, the lights; how far his train needs to stop, and how near he draws up.

use rsz_core::End;
use rsz_physics::commands::relay::command_left_for_driver;
use rsz_physics::controllers::positions;
use rsz_physics::electrics::sources::{collector_max_voltage, collector_min_voltage};
use rsz_physics::traction::drive;
use rsz_physics::types::LampSet;
use rsz_physics::{Vehicle, VehicleCommand as C};
use rsz_vehicle::lights::RED_LAMPS;
use rsz_vehicle_def::fiz::{BrakeSystem, Couplings, EimController, EngineKind, Start, TrainKind};

use crate::driver::Driver;
use crate::hints::Hint;
use crate::hints::cues::WRONG_TRACK;
use crate::math::lerp;
use crate::orders::Orders;
use crate::scene::{Body, Scene};
use crate::state::{MOVEMENT, NO_MOVEMENT, PREPARE_TIME, SANDED_START_SPEED, StopReason};

/// A stop longer than this is one to rest at \[s\]: both pantographs go up.
const LONG_STOP: f64 = 45.0;
/// Between the stop by radio and the radio switched off, and between that and switching it on again \[s\].
const RADIO_PAUSE: f64 = 5.0;

impl Driver {
    /// His clocks go on (`update_timers`).
    pub(crate) fn update_timers(&mut self, scene: &Scene<'_, '_>, dt: f64) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let timers = &mut self.timers;
        timers.elapsed += dt;
        timers.waiting += dt;
        timers.brake -= dt;
        timers.brake_held += dt;
        timers.stop += dt;
        timers.action += dt;
        timers.reaction += dt;
        timers.warning -= dt;
        let brakes = &own.state.air.brakes;
        if brakes.levers.handle_smooth != brakes.handle.position(rsz_brakes::HandlePosition::FillingStroke) {
            // the pause begins only as the filling ends
            self.braking.filling_pause += dt;
        }
        let drives = Orders::SHUNTING.with(Orders::OBEY_TRAIN).with(Orders::BANK);
        timers.idle = if own.speed() < NO_MOVEMENT && self.assignment.list.current().any(drives) {
            timers.idle + dt
        } else {
            0.0
        };
    }

    /// Wheels which slip: sand, less power, less brake (`control_wheelslip`).
    pub(crate) fn control_wheelslip(&mut self, scene: &mut Scene<'_, '_>) {
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return;
        };
        let speed = own.speed().abs();
        let body = &motors.state.body;
        let slips = body.wheels.slipping;
        let powered = !positions::is_no_power(motors.definition, motors.state);
        let (has_sand, sands) = (body.sand.amount > 0.0, body.sand.dosing);
        let most_current = f64::from(motors.definition.fiz.series.max_current_high);
        let strained = motors.state.traction.motor_current.abs() > 0.75 * most_current;
        // a start which slipped once keeps the sand on until the train is under way. With the sand off as soon as the wheels grip,
        // the next notch slips again, and a heavy train may never get going
        if slips && speed < SANDED_START_SPEED && powered && has_sand {
            self.power.sanded_start = true;
        } else if speed >= SANDED_START_SPEED || (speed < NO_MOVEMENT && self.speeds.desired == 0.0) {
            self.power.sanded_start = false;
        }
        if slips {
            self.cue(scene, Hint::SandOn, 0.0);
            if !self.power.sanded_start {
                self.cue(scene, Hint::PowerLess, 0.0);
                self.cue(scene, Hint::AntiSlip, 0.0);
            } else if self
                .power
                .slip_step_time
                .is_none_or(|time| self.timers.elapsed - time >= 1.0)
            {
                // a step at a time, and no brake: a heavy train which has just begun to move would stand again
                self.cue(scene, Hint::PowerLess, 0.0);
                self.power.slip_step_time = Some(self.timers.elapsed);
            }
            self.cue(scene, Hint::BrakeLess, 0.0);
            self.character.fails += 1;
        } else if strained || (self.power.sanded_start && powered) {
            self.cue(scene, Hint::SandOn, 0.0);
        } else if sands {
            self.cue(scene, Hint::SandOff, 0.0);
        }
    }

    /// Whether the tracks under the vehicles with pantographs are to be driven without current, or with the pantographs down
    /// (`MarkOverhead`, which the original keeps by the tracks a vehicle comes onto).
    fn look_at_wires(&mut self, scene: &Scene<'_, '_>) {
        let network = scene.around.network;
        let modes = scene
            .from_head(self.train.ends[End::Front])
            .into_iter()
            .filter_map(|id| {
                let has_pantographs = is_collector(&scene.body(id)?);
                let track = network.track(scene.vehicle(id)?.track()?)?;
                has_pantographs.then_some(track.overhead)
            });
        let (mut without_current, mut without_pantographs) = (false, false);
        for mode in modes {
            without_current |= mode >= 0.0;
            without_pantographs |= mode > 0.0;
        }
        self.power.overhead.track_without_current = without_current;
        self.power.overhead.track_without_pantographs = without_pantographs;
    }

    /// The pantographs (`control_pantographs`).
    pub(crate) fn control_pantographs(&mut self, scene: &mut Scene<'_, '_>) {
        self.look_at_wires(scene);
        if !self.takes_from_wire(scene) {
            return;
        }
        self.look_at_genset(scene);
        let (voltage, least) = self.traction_voltage(scene);
        let (Some(own), Some(motors), Some(roof)) = (
            scene.body(self.vehicle),
            scene.body(self.controlling),
            scene.body(self.pantographs),
        ) else {
            return;
        };
        let auto_valve = roof.definition.fiz.control.starts.pantograph_auto_valve;
        let main_pipe = own.state.air.main_pipe.pressure;
        let speed = own.speed();
        // the voltage averaged: after it fell under the least one he waits a while by chance before he takes power again
        self.power.voltage = 0.5 * (self.power.voltage + voltage);
        let hints = &own.definition.fiz.control.ai;
        // what the vehicle suggests for shunting, 0 for nothing
        let shunting = self.assignment.list.current().any(Orders::SHUNTING);
        let shunt_setup = if shunting { hints.shunting_pantographs } else { 0 };
        let kind = motors.definition.train_kind();
        let alone = scene.next(self.vehicle, Couplings::CONTROL).is_none();
        let usual_layout = alone || matches!(kind, TrainKind::Emu | TrainKind::Et41);
        let may_idle_up = hints.pantographs_up_if_idle;
        if !auto_valve && main_pipe > 4.3 {
            // enough in the main reservoir for the pantographs too
            self.cue(scene, Hint::PantographAirFromMain, 0.0);
        }
        if self.power.voltage < least && self.timers.action >= PREPARE_TIME {
            self.timers.action = -2.0 - self.dice.range(0.0, 10.0);
        }
        if self.power.genset.has_taken() {
            // on the set the pantographs are of no use, but to try the wire over a stop
            self.control_pantographs_on_genset(scene);
            return;
        }
        if speed > NO_MOVEMENT {
            self.control_pantographs_moving(scene, shunt_setup, usual_layout);
        } else if shunt_setup != 0 {
            let overhead = self.power.overhead;
            if overhead.mode <= 0.0 && !overhead.track_without_pantographs {
                self.set_up_pantographs(scene, shunt_setup);
            }
        } else if may_idle_up {
            self.control_pantographs_idle(scene, usual_layout);
        }
    }

    /// Of a vehicle which moves (`controlPantographsMoving`, `controlPantographsRaised`).
    fn control_pantographs_moving(
        &mut self,
        scene: &mut Scene<'_, '_>,
        shunt_setup: i32,
        usual_layout: bool,
    ) {
        if self.runs_without_current() && !self.runs_on_genset(scene) {
            self.cue(scene, Hint::ControllerToZero, 0.0);
        }
        if self.runs_with_pantographs_down() {
            for (end, down) in [
                (End::Front, Hint::FrontPantographDown),
                (End::Rear, Hint::RearPantographDown),
            ] {
                if scene
                    .body(self.pantographs)
                    .is_some_and(|body| body.state.electrics.pantographs[end].active)
                {
                    self.cue(scene, down, 0.0);
                }
            }
            return;
        }
        if self.timers.action <= 0.0 {
            return;
        }
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let (setup, speed) = (own.definition.fiz.control.ai.pantographs, own.speed());
        if shunt_setup != 0 {
            self.set_up_pantographs(scene, shunt_setup);
        } else if setup == 0 {
            self.run_on_rear_pantograph(scene, usual_layout, speed);
        } else if speed > 5.0 {
            self.cue(
                scene,
                if setup & 1 != 0 {
                    Hint::FrontPantographUp
                } else {
                    Hint::FrontPantographDown
                },
                0.0,
            );
            self.cue(
                scene,
                if setup & 2 != 0 {
                    Hint::RearPantographUp
                } else {
                    Hint::RearPantographDown
                },
                0.0,
            );
        }
    }

    /// The pantograph behind goes up, and the one ahead down as soon as the vehicle runs and the other has its voltage
    /// (`raisePantographBehind`, `lowerPantographAhead`).
    fn run_on_rear_pantograph(&mut self, scene: &mut Scene<'_, '_>, usual_layout: bool, speed: f64) {
        let look = |scene: &Scene<'_, '_>, id| {
            let body = scene.body(id)?;
            let circuit = &body.state.electrics.pantograph_circuit;
            let count = body.definition.collector().map_or(0, |collector| collector.count);
            Some((circuit.voltage, circuit.supply_voltage, count))
        };
        let forwards = self.assignment.direction >= 0 && usual_layout;
        let (behind, up, down) = if forwards {
            (End::Rear, Hint::RearPantographUp, Hint::FrontPantographDown)
        } else {
            (End::Front, Hint::FrontPantographUp, Hint::RearPantographDown)
        };
        let Some((voltage, supply, count)) = look(scene, self.pantographs) else {
            return;
        };
        // one with a single working pantograph has nothing else to raise
        if voltage[behind] == 0.0 && (supply == 0.0 || count > 1) {
            self.cue(scene, up, 0.0);
        }
        if speed > 5.0 && count > 1 && voltage[End::Front] != 0.0 && voltage[End::Rear] != 0.0 {
            self.cue(scene, down, 0.0);
        }
    }

    /// Standing for long he raises the other one too (`controlPantographsIdle`).
    fn control_pantographs_idle(&mut self, scene: &mut Scene<'_, '_>, usual_layout: bool) {
        let Some(roof) = scene.body(self.pantographs) else {
            return;
        };
        let count = roof.definition.collector().map_or(0, |collector| collector.count);
        if self.timers.idle <= LONG_STOP || self.timers.stop.abs() <= 15.0 || count <= 1 {
            return;
        }
        let voltage = roof.state.electrics.pantograph_circuit.voltage;
        // forgotten as soon as the train goes at 5 km/h
        if self.assignment.direction >= 0 && usual_layout {
            if voltage[End::Front] == 0.0 {
                self.cue(scene, Hint::FrontPantographUp, 5.0);
            }
        } else if voltage[End::Rear] == 0.0 {
            self.cue(scene, Hint::RearPantographUp, 5.0);
        }
    }

    /// Raises the pantographs of a setup, 1 the front one, 2 the rear one, and lowers the others once one of these has its
    /// voltage (`control_pantographs_setup`).
    fn set_up_pantographs(&mut self, scene: &mut Scene<'_, '_>, setup: i32) {
        let wanted = [(End::Front, setup & 1 != 0), (End::Rear, setup & 2 != 0)];
        for (end, up) in wanted {
            if up {
                self.cue(
                    scene,
                    if end == End::Front {
                        Hint::FrontPantographUp
                    } else {
                        Hint::RearPantographUp
                    },
                    0.0,
                );
            }
        }
        let live = scene.body(self.pantographs).is_some_and(|roof| {
            let voltage = roof.state.electrics.pantograph_circuit.voltage;
            wanted.into_iter().any(|(end, up)| up && voltage[end] != 0.0)
        });
        for (end, up) in wanted {
            if live && !up {
                self.cue(
                    scene,
                    if end == End::Front {
                        Hint::FrontPantographDown
                    } else {
                        Hint::RearPantographDown
                    },
                    0.0,
                );
            }
        }
    }

    /// The horn he sounds before the train sets off (`iHornWarning`): the high one if there is one, none on a road.
    fn departure_horn(&self, scene: &Scene<'_, '_>) -> f32 {
        let Some(vehicle) = scene.vehicle(self.vehicle) else {
            return 0.0;
        };
        let has_high = vehicle
            .stock
            .mmd
            .sounds
            .get(rsz_vehicle_def::mmd::SoundSlot::Horn2)
            .is_some();
        match (vehicle.is_rail(), has_high) {
            (false, _) => 0.0,
            (true, false) => 1.0,
            (true, true) => 2.0,
        }
    }

    /// The horn (`control_horns`).
    pub(crate) fn control_horns(&mut self, scene: &mut Scene<'_, '_>) {
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return;
        };
        let silent = own.state.cab.horns.is_none();
        let moves = own.speed() > MOVEMENT;
        let powered = positions::power_position(motors.definition, motors.state) > 0;
        if self.timers.warning > 0.0 {
            if silent {
                self.cue(scene, Hint::HornOn, 1.0);
            }
        } else if !silent {
            self.cue(scene, Hint::HornOff, 0.0);
        }
        if moves {
            self.flags.start_horn_done = false;
            self.flags.start_horn = true;
        }
        if self.flags.start_horn_now && self.train.ready && self.power.engine_active && powered {
            self.timers.warning = 0.3;
            let horn = self.departure_horn(scene);
            self.cue(scene, Hint::HornOn, horn);
            self.flags.start_horn_done = true;
            self.flags.start_horn_now = false;
        }
    }

    /// The vigilance device, the cab signal and the radio-stop (`control_security_system`).
    pub(crate) fn control_security_system(&mut self, scene: &mut Scene<'_, '_>, dt: f64) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        // a passive device is held pressed the whole drive; a person holds it himself. In REF there was none (pull request 1157)
        let security = &own.state.security.protection.security;
        if !self.person && own.definition.fiz.control.security.passive && security.config().vigilance {
            scene.command(self.vehicle, C::SecurityAcknowledgePress);
        }
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let security = &own.state.security.protection.security;
        let separate = security.config().separate_acknowledge;
        let asked = [
            (
                security.is_cab_signal_lit() && separate,
                Hint::AcknowledgeCabSignal,
            ),
            (security.is_blinking(), Hint::AcknowledgeAlerter),
        ];
        let braking = security.is_braking();
        let neutral = own.state.controllers.direction == 0;
        for (asks, answer) in asked {
            if !asks {
                continue;
            }
            if neutral && !self.is_emu(scene) {
                self.cue(scene, Hint::DirectionForward, 0.0);
            }
            self.cue(scene, answer, 0.0);
            if self.braking.handle == 0.0 && self.speeds.acceleration > 0.0 && braking {
                self.cue(scene, Hint::TrainBrakeRelease, 0.0);
            }
        }
        self.control_radio(scene, dt);
    }

    /// A while after the train was stopped by radio he switches the radio off, which lets the brakes go, and then on again
    /// (`controlRadioStop`, `controlRadioRestore`).
    fn control_radio(&mut self, scene: &mut Scene<'_, '_>, dt: f64) {
        let look = |scene: &Scene<'_, '_>, id| {
            let own = scene.body(id)?;
            let stopped = own.state.security.protection.radio_stop_state().is_braking();
            Some((
                stopped,
                own.speed(),
                own.state.cab.radio,
                own.state.cab.radio_fuse,
            ))
        };
        let Some((stopped, speed, radio, _)) = look(scene, self.vehicle) else {
            return;
        };
        if stopped && speed < 0.01 && radio {
            if self.timers.radio > RADIO_PAUSE {
                self.cue(scene, Hint::RadioOff, 0.0);
            } else {
                self.timers.radio += dt;
            }
        }
        let Some((stopped, _, radio, fuse)) = look(scene, self.vehicle) else {
            return;
        };
        if self.power.engine_active && !(radio && fuse) && !stopped {
            self.timers.radio = self.timers.radio.min(RADIO_PAUSE);
            if self.timers.radio >= 0.0 {
                self.timers.radio -= dt;
                return;
            }
            if !fuse {
                self.cue(scene, Hint::RadioFuseOn, 0.0);
            }
            if !radio {
                self.cue(scene, Hint::RadioOn, 0.0);
            }
        }
    }

    /// The controller back to 0, or to series, where the drive doesn't take what it asks for (`control_handles`).
    pub(crate) fn control_handles(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(motors) = scene.body(self.controlling) else {
            return;
        };
        let position = positions::power_position(motors.definition, motors.state);
        let main = &motors.state.traction.main;
        let open = !main.contactors.closed && !motors.state.controllers.waits_on_first;
        match motors.definition.engine() {
            EngineKind::ElectricSeriesMotor => {
                let least = collector_min_voltage(motors.definition, motors.state);
                let most = collector_max_voltage(motors.definition, motors.state);
                if open && position > 1 {
                    self.cue(scene, Hint::ControllerToZero, 0.0);
                }
                // with the line heavily loaded it is spared
                if self.power.voltage <= lerp(least, most, if self.train.heavy_cargo { 0.35 } else { 0.40 }) {
                    self.cue(scene, Hint::ControllerToSeries, 0.0);
                }
            }
            EngineKind::DieselElectric => {
                if open && position > drive::line_contactors_position(motors.definition, motors.state) {
                    self.cue(scene, Hint::ControllerToZero, 0.0);
                }
            }
            _ => return,
        }
        let position = scene.body(self.controlling).map_or(0, |motors| {
            positions::power_position(motors.definition, motors.state)
        });
        if !self.train.ready && position > 1 {
            self.cue(scene, Hint::ControllerToZero, 0.0);
        }
    }

    /// The lamps at both ends of the train (`control_lights`).
    pub(crate) fn control_lights(&mut self, scene: &mut Scene<'_, '_>) {
        let orders = self.assignment.list.current();
        if self.is_train(scene) {
            if orders.any(Orders::OBEY_TRAIN) {
                let lights = self.assignment.lights;
                match lights[End::Front] {
                    None => self.cue(scene, Hint::HeadLampsPc1, 0.0),
                    Some(WRONG_TRACK) => self.cue(scene, Hint::HeadLampsPc2, 0.0),
                    Some(lamps) if !self.person => {
                        scene
                            .around
                            .vehicles
                            .light_ends(self.train.ends[End::Front], Some(lamps), None);
                    }
                    Some(_) => {}
                }
                match lights[End::Rear] {
                    None => self.cue(scene, Hint::TailLampsPc5, 0.0),
                    Some(lamps) if !self.person => {
                        scene
                            .around
                            .vehicles
                            .light_ends(self.train.ends[End::Rear], None, Some(lamps));
                    }
                    Some(_) => {}
                }
            } else if orders.any(Orders::SHUNTING.with(Orders::CONNECT)) {
                self.cue(scene, Hint::ShuntLampsTb1, 0.0);
            }
        } else if self.is_car(scene) {
            self.lights(
                scene,
                LampSet::HEADLIGHT_LEFT.with(LampSet::HEADLIGHT_RIGHT),
                RED_LAMPS,
            );
        }
    }

    /// The lights of the compartments, by how dark it is (`control_compartment_lights`).
    pub(crate) fn control_compartment_lights(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        if own.definition.fiz.control.starts.compartment_lights != Start::Manual {
            return;
        }
        let on = own.state.electrics.lights.compartments.enabled;
        let light = scene.around.brightness * self.train.shade;
        let wanted = light < if on { 0.40 } else { 0.35 };
        if wanted != on {
            self.cue(
                scene,
                if wanted {
                    Hint::TrainLightsOn
                } else {
                    Hint::TrainLightsOff
                },
                0.0,
            );
        }
    }

    /// Takes a command which was given to his vehicle and which that doesn't know or can't do (`UpdateCommand`, `RecognizeCommand`).
    pub(crate) fn take_vehicle_command(&mut self, scene: &mut Scene<'_, '_>) {
        let waits = scene.body(self.vehicle).is_some_and(|own| {
            let pending = &own.state.pending_command;
            pending.command.is_some() || !pending.text.is_empty()
        });
        // one the vehicle knows is still there only because it can't do it: then it is dropped here. One of a load goes on until all
        // of it is in or out; in REF he dropped it as well
        let fleet = scene.around.vehicles.fleet_mut();
        if !waits || fleet.with_turn(self.vehicle, command_left_for_driver) != Some(true) {
            return;
        }
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let pending = &own.state.pending_command;
        let (text, values) = (pending.text.clone(), [pending.value1, pending.value2]);
        let place = pending.location;
        scene.command(self.vehicle, C::ClearPendingCommand);
        self.put_command(scene, &text, values, Some(place), StopReason::Command);
    }

    /// About how far the train goes before it stands (`determine_braking_distance`).
    pub(crate) fn reckon_braking_distance(&mut self, scene: &Scene<'_, '_>) {
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return;
        };
        // at least so fast, lest a train should waver between setting off and braking
        let speed = own.speed().ceil().max(2.0);
        let mut distance = self.character.braking * speed * (40.0 + speed);
        if self.train.mass > 1_000_000.0 {
            distance *= 2.0;
        }
        let threshold = -self.braking.threshold;
        if threshold > 0.05 && own.definition.category_flag() == 1 {
            distance = speed * speed / 25.92 / threshold;
        }
        if own.state.air.brakes.delay_setting == rsz_brakes::BrakeDelays::G {
            // the brake is slow
            distance += 2.0 * speed;
        }
        if own.speed() > 15.0
            && motors.definition.engine() == EngineKind::ElectricInductionMotor
            && self.is_emu(scene)
        {
            distance += 10.0;
        }
        self.braking.distance = distance;
    }

    /// How near he draws up, and how exactly he holds a speed, by what he does (`determine_proximity_ranges`).
    pub(crate) fn reckon_margins(&mut self, scene: &Scene<'_, '_>) {
        let Some((own, motors)) = scene.body(self.vehicle).zip(scene.body(self.controlling)) else {
            return;
        };
        let speed = own.speed();
        let one_lever = motors.definition.fiz.control.eim_controller != EimController::Direct;
        let vehicles = f64::from(self.train.vehicles);
        let slippery = scene.around.is_slippery();
        let is_train = self.is_train(scene);
        let shunt_speed = self.assignment.shunt_speed;
        let desired = self.speeds.desired;
        let late = self.flags.late;
        let margins = &mut self.margins;
        let mut set = |nearest: f64, farthest: f64, over: f64, under: f64| {
            (margins.nearest, margins.farthest, margins.over, margins.under) =
                (nearest, farthest, over, under);
        };
        match self.assignment.list.current() {
            // up to the buffers
            Orders::CONNECT if self.flags.connect => set(-1.0, 0.0, 1.0, 0.5),
            Orders::CONNECT => set(2.0, 5.0, 2.0, 1.0),
            Orders::DISCONNECT => set(1.0, 10.0, 1.0, 0.5),
            Orders::SHUNT => {
                // vehicles whose brakes are weaker at low speeds, and bad weather
                let more =
                    if one_lever { 5.0 } else { 0.0 } + if slippery && vehicles > 1.0 { 5.0 } else { 0.0 };
                let nearest = (5.0 + vehicles).min(25.0) + more;
                let farthest = (10.0 + vehicles).min(50.0) + more;
                set(nearest, farthest, 2.0, (0.1 * shunt_speed).min(3.0));
            }
            Orders::LOOSE_SHUNT => set(-1.0, 0.0, 2.0, 0.5),
            // who helps to push a train stops as a train does. REF left him the margins of the order before, such as those to couple
            // with, and he ran past a signal at stop and into the vehicles ahead (pull request 1178)
            Orders::OBEY_TRAIN | Orders::BANK if is_train => {
                // one which is late makes haste; else the train may be 5 per cent over its speed, and by as much under it
                let (over, under) = if late {
                    (5.0, 1.0)
                } else {
                    (
                        (0.05 * desired).ceil().clamp(2.0, 5.0),
                        (0.05 * desired).round().clamp(1.0, 5.0),
                    )
                };
                let (nearest, farthest) = self.train_margins(scene, self.service.at_stop);
                self.margins = crate::state::Margins {
                    nearest,
                    farthest,
                    over,
                    under,
                };
            }
            Orders::OBEY_TRAIN | Orders::BANK => {
                let more = if slippery { 0.75 } else { 0.0 };
                let nearest = (speed * 0.2).max(3.5) + more;
                let farthest = (speed * 0.375).max(9.5) + more;
                set(nearest, farthest, (speed * 0.1).min(10.0), 2.0);
            }
            _ => set(5.0, 10.0, 2.0, 5.0),
        }
    }

    /// The radio-stop reaches the train (`RadioStop`).
    pub(crate) fn radio_stop(&mut self, scene: &mut Scene<'_, '_>) {
        let Some(own) = scene.body(self.vehicle) else {
            return;
        };
        let hears =
            own.definition.protection.security.radio_stop && own.state.cab.radio && own.state.cab.radio_fuse;
        if !hears {
            return;
        }
        let place = scene.position(self.vehicle);
        self.put_command(
            scene,
            "Emergency_brake",
            [1.0, 1.0],
            Some(place),
            StopReason::RadioStop,
        );
        if self.person {
            scene.tell(self.vehicle, crate::told::Told::RadioStop);
        }
    }

    /// The brake of the train as it is coupled: the electropneumatic one only works where all of it is joined by the control cable
    /// (`consist_brake_system`).
    pub(crate) fn brake_system(&self, scene: &Scene<'_, '_>) -> BrakeSystem {
        let Some(own) = scene.body(self.vehicle) else {
            return BrakeSystem::Individual;
        };
        let system = own.definition.fiz.brakes.system;
        if system != BrakeSystem::ElectroPneumatic {
            return system;
        }
        let fleet = scene.around.vehicles.fleet();
        let joined = |vehicle: &Vehicle| {
            // the original asks for a power over -1 of the neighbour as well, which all have
            End::BOTH.iter().all(|end| {
                let coupler = &vehicle.state.couplers[*end];
                coupler.coupled.is_none() || coupler.couplings.has(Couplings::CONTROL)
            })
        };
        let several = self.train.ends[End::Front] != self.train.ends[End::Rear];
        let train = scene.from_head(self.train.ends[End::Front]);
        if several && !train.iter().filter_map(|id| fleet.vehicle(*id)).all(joined) {
            BrakeSystem::Pneumatic
        } else {
            BrakeSystem::ElectroPneumatic
        }
    }
}

/// Whether the main circuit takes its power from a wire.
fn is_collector(body: &Body<'_>) -> bool {
    body.definition.has_collectors()
}
