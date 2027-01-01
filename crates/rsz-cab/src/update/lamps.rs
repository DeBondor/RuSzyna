// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/update.cpp (updateBasicLamps, updateCircuitLamps, updateTrainLamps, turnOffLamps, updateSecondUnitLamps, updateHeatingAndInstrumentLights), vehicle/genset.cpp
//! Which lamps of the cab are lit.

use rsz_brakes::{BrakeDelays, BrakeStatus};
use rsz_core::{End, VehicleId};
use rsz_physics::cab::driving::is_cab_master;
use rsz_physics::controllers::connectors;
use rsz_physics::doors::door_closure_lamp_lit;
use rsz_physics::electrics::main_switch::is_main_circuit_initialised;
use rsz_physics::electrics::sources::genset_selected;
use rsz_physics::traction::circuits::{CircuitState, CircuitView};
use rsz_physics::traction::gauges::{fuse_flag_check, resistors_flag_check};
use rsz_physics::types::{LampSet, Side};
use rsz_vehicle_def::cab::{Control, Lamp};
use rsz_vehicle_def::fiz::{Couplings, TrainKind};

use super::Surroundings;
use crate::cab::BreakerControl;
use crate::commands::is_radio_powered;
use crate::units::cab_end;
use crate::work::Work;

/// How long the lamp of the vigilance device is lit and dark \[s\], from -[`BLINK`] to [`BLINK`] (`fCzuwakBlink`).
const BLINK: f64 = 0.15;
/// The current \[A\] over which a slip counts.
const SLIP_CURRENT: f64 = 10.0;
/// The pressure of the cylinders \[bar\] the lamp of the braking of a unit goes on at, and the one it goes off at.
const BRAKED: (f64, f64) = (1.45, 0.75);

/// The lamps which are dark without the low voltage. Those left out go by their own circuits.
const FED: &[Lamp] = &[
    Lamp::SecurityAware,
    Lamp::SecurityCabSignal,
    Lamp::SecurityAwareCabSignal,
    Lamp::MainBreaker,
    Lamp::MainBreakerOff,
    Lamp::MainBreakerReady,
    Lamp::MainBreakerBlinking,
    Lamp::HighCurrent,
    Lamp::Resistors,
    Lamp::Contactors,
    Lamp::DiffRelay,
    Lamp::MotorOvld,
    Lamp::TrainControl,
    Lamp::BrakeDelayR,
    Lamp::VentOvld,
    Lamp::Scnd,
    Lamp::ScndStep(0),
    Lamp::ScndStep(1),
    Lamp::ScndStep(2),
    Lamp::ScndStep(3),
    Lamp::Gear(0),
    Lamp::Gear(1),
    Lamp::HydroLockup,
    Lamp::VoltBrake,
    Lamp::Converter,
    Lamp::ConverterOff,
    Lamp::ConverterAOff,
    Lamp::ConvOvld,
    Lamp::Compressor,
    Lamp::CompressorOff,
    Lamp::FuelPumpOff,
    Lamp::OilPump,
    Lamp::Genset,
    Lamp::GensetStart,
    Lamp::GensetFuel,
    Lamp::TractionGenset,
    Lamp::TractionCatenary,
    Lamp::NoResistors,
    Lamp::BrakingEzt,
    Lamp::Braking,
    Lamp::BrakingOff,
    Lamp::BrakeProfileG,
    Lamp::BrakeProfileP,
    Lamp::BrakeProfileR,
    Lamp::SpringBrakeActive,
    Lamp::SpringBrakeInactive,
    Lamp::OilOverheat,
    Lamp::LoadOff,
    Lamp::WaterOverheat,
    Lamp::WaterAuxOverheat,
    Lamp::EngineOverheat,
    Lamp::MaxFt,
    Lamp::MaxFtt,
    Lamp::Radio,
    Lamp::RadioMessage,
    Lamp::RadioStop,
    Lamp::ManualBrake,
    Lamp::DoorLeft,
    Lamp::DoorRight,
    Lamp::DoorBlocked,
    Lamp::DoorBlockedOff,
    Lamp::DepartureSignal,
    Lamp::Forward,
    Lamp::Backward,
    Lamp::Neutral,
    Lamp::DynamicBrake,
    Lamp::UpperLight,
    Lamp::LeftLight,
    Lamp::RightLight,
    Lamp::LeftEnd,
    Lamp::RightEnd,
    Lamp::RearUpperLight,
    Lamp::RearLeftLight,
    Lamp::RearRightLight,
    Lamp::RearLeftEnd,
    Lamp::RearRightEnd,
    Lamp::Malfunction,
    Lamp::MotorBlowers,
    Lamp::CoolingFans,
    Lamp::LouvresClosed,
    Lamp::Tempomat,
    Lamp::DistanceCounter,
];

/// Those of the second unit, which are dark without one.
const OF_SECOND_UNIT: &[Lamp] = &[
    Lamp::MainBreakerB,
    Lamp::MainBreakerBOff,
    Lamp::ResistorsB,
    Lamp::ContactorsB,
    Lamp::CompressorB,
    Lamp::CompressorBOff,
    Lamp::NoResistorsB,
    Lamp::BrakingEzt2,
    Lamp::ConvOvldB,
    Lamp::ConverterB,
    Lamp::ConverterBOff,
    Lamp::HVoltageB,
    Lamp::MalfunctionB,
    Lamp::GensetB,
];

impl Work<'_> {
    pub(super) fn update_lamps(&mut self, around: &Surroundings, dt: f64) {
        self.light_basic();
        let powered = self.has_low_voltage();
        if powered {
            self.light_circuits(around, dt);
            self.light_controllers();
            self.light_brakes();
            self.light_train(around);
            self.light_engine(around);
        } else {
            for lamp in FED {
                self.light(*lamp, false);
            }
            for number in 0..10 {
                self.light(Lamp::Universal(number), false);
            }
        }
        self.light_second_unit(powered);
        self.light_instruments();
        self.light_followers(around, powered);
    }

    /// The wheels slip under power: they turn quicker than the vehicle goes, by a hundredth of its highest speed at least. A
    /// locomotive which slides braking doesn't count.
    fn is_slipping(&self) -> bool {
        let speed = self.occupied().body.speed - f64::from(self.cab.tachometer.speed);
        speed / self.controlled_kind().fiz.body.max_speed < -0.01
    }

    fn light_basic(&mut self) {
        let controlled = self.controlled();
        let slips = controlled.body.wheels.slipping;
        let compressors =
            controlled.air.supply.compressor.running || self.occupied().air.supply.compressor.running;
        let ep_fuse = controlled.air.brakes.ep_fuse;
        let is_active = controlled.cab.active != 0;
        let battery = controlled.electrics.low_voltage.battery_on;
        let has_current = controlled.traction.motor_current.abs() > SLIP_CURRENT;
        if !slips {
            self.light(Lamp::Slippery, false);
        } else if self.is_slipping() && has_current {
            self.light(Lamp::Slippery, true);
        }
        self.light(Lamp::CompressorAny, compressors);
        self.light(Lamp::EdEnabled, ep_fuse);
        self.light(Lamp::CabActivated, is_active);
        self.light(Lamp::AklVents, battery && is_active);
    }

    fn light_circuits(&mut self, around: &Surroundings, dt: f64) {
        let security = &self.occupied().security.protection.security;
        let (vigilance, cab_signal) = (security.is_vigilance_blinking(), security.is_cab_signal_lit());
        let blink = &mut self.cab.helpers.blink_time;
        *blink = match vigilance {
            true if *blink > BLINK => -BLINK,
            true => *blink + dt,
            false => 0.0,
        };
        let is_blinking = vigilance && *blink > 0.0;
        self.light(Lamp::SecurityAware, is_blinking);
        self.light(Lamp::SecurityCabSignal, cab_signal);
        self.light(Lamp::SecurityAwareCabSignal, cab_signal || is_blinking);

        let breaker = &self.controlled().traction.main.line_breaker;
        let (closed, countdown) = (breaker.closed, breaker.init_countdown);
        let is_ready = is_main_circuit_initialised(breaker);
        let closing = self.cab.breaker == BreakerControl::Closing;
        self.light(Lamp::MainBreaker, closing || closed);
        self.light(Lamp::MainBreakerOff, !closing && !closed);
        self.light(Lamp::MainBreakerReady, is_ready && !closing && !closed);
        let blinks = countdown < 0.0 && around.part_of_second > 0.5;
        self.light(Lamp::MainBreakerBlinking, closing || closed || blinks);

        let has_110v = self.occupied().electrics.low_voltage.power_110v;
        let runs = self.controlled().electrics.converter.running;
        let overloaded = self.cab.consist.converter_overloaded;
        self.light(Lamp::Converter, has_110v);
        self.light(Lamp::ConverterOff, !has_110v);
        self.light(Lamp::ConverterAOff, !runs);
        self.light(Lamp::ConvOvld, overloaded);

        let id = self.cab.units.controlled;
        let flags = |work: &mut Self| {
            work.fleet
                .with_turn(id, |turn| (resistors_flag_check(turn), fuse_flag_check(turn)))
                .unwrap_or_default()
        };
        let (resistors, fuse) = flags(self);
        let (kind, state) = (self.controlled_kind(), self.controlled());
        let contactors = state.traction.main.contactors.closed;
        let has_lamps = connectors::main_circuit_lamps_enabled(kind, state);
        let ready = connectors::line_contactors_lamp_lit(kind, state);
        let ground = !state.traction.main.relays.ground_holds;
        let is_at_zero = state.controllers.main_actual == 0;
        let fans = state.traction.resistor_fan_revolutions;
        let is_high = state.traction.max_current >= kind.fiz.series.max_current_high;
        // the end behind the cab
        let behind = if state.cab.occupied == 1 {
            End::Rear
        } else {
            End::Front
        };
        let is_joined = state.couplers[behind].couplings.has(Couplings::CONTROL);
        let compressor = state.air.supply.compressor.running;
        self.light(Lamp::Resistors, contactors && resistors);
        self.light(Lamp::NoResistors, resistors || is_at_zero);
        self.light(Lamp::Contactors, ready);
        self.light(Lamp::DiffRelay, ground && has_lamps);
        self.light(Lamp::MotorOvld, fuse && has_lamps);
        self.light(Lamp::TrainControl, is_joined);
        self.light(Lamp::VentOvld, fans < 5.0 && resistors);
        self.light(Lamp::HighCurrent, is_high);
        self.light(Lamp::Compressor, compressor);
        self.light(Lamp::CompressorOff, !compressor);

        let holds = self
            .occupied()
            .air
            .brakes
            .distributor
            .base()
            .status
            .contains(BrakeStatus::HOLD);
        self.light(Lamp::BrakeDelayR, holds);
    }

    /// The field shunted, the gears.
    fn light_controllers(&mut self) {
        let (kind, state) = (self.controlled_kind(), self.controlled());
        let controllers = &state.controllers;
        let row = usize::try_from(controllers.main).ok();
        let row = row.and_then(|main| kind.fiz.series.resistors.get(main));
        // 255 means none
        let of_row = row.map_or(0, |row| {
            if row.shunt_stage == 255 {
                0
            } else {
                row.shunt_stage
            }
        });
        let (second, actual, waits) = (
            controllers.second,
            controllers.second_actual,
            controllers.waits_on_first,
        );
        let clutch = state.diesel.engine.clutch > 0.0;
        let lockup = state.diesel.converter.locked_up;
        self.light(Lamp::Scnd, (!waits && actual > 0) || of_row > 0);
        for step in 0..4 {
            let over = i32::from(step);
            let lit = (!waits && second > over) || actual > over || of_row > over;
            self.light(Lamp::ScndStep(step), lit);
        }
        self.light(Lamp::Gear(0), actual == 1 && clutch);
        self.light(Lamp::Gear(1), actual == 2 && clutch);
        self.light(Lamp::HydroLockup, lockup);
    }

    /// A lamp of the braking of a unit goes on and off with a gap in between.
    fn light_braking(&mut self, lamp: Lamp, pressure: f64) {
        if !self.controlled().cab.brake_signalling {
            self.light(lamp, false);
        } else if pressure >= BRAKED.0 {
            self.light(lamp, true);
        } else if pressure < BRAKED.1 {
            self.light(lamp, false);
        }
    }

    fn light_brakes(&mut self) {
        let pressure = self.occupied().air.brakes.cylinder_pressure;
        self.light_braking(Lamp::BrakingEzt, pressure);
        let controlled = self.controlled();
        let dynamic = controlled.air.brakes.electrodynamic.on;
        let own = controlled.air.brakes.cylinder_pressure;
        let signals = controlled.cab.brake_signalling;
        match self.controlled_kind().train_kind() {
            TrainKind::Emu => self.light(Lamp::Braking, own >= 0.2 && signals),
            TrainKind::Et41 => {
                // the other half has let its brake go
                if let Some(second) = self.cab.units.second {
                    let pressure = self.vehicle(second).state.air.brakes.cylinder_pressure;
                    self.light(Lamp::Braking, pressure < 0.4);
                }
            }
            _ => {
                self.light(Lamp::Braking, pressure >= 0.1 || dynamic);
                self.light(Lamp::BrakingOff, pressure < 0.1 && !dynamic);
            }
        }
        self.light(Lamp::DynamicBrake, dynamic);
        let brakes = &self.occupied().air.brakes;
        let (delay, spring) = (brakes.delay_setting, brakes.spring.active);
        let hand = brakes.levers.hand_brake > 0;
        let ep_fuse = brakes.ep_fuse;
        let is_set = self.controlled().controllers.direction != 0;
        self.light(Lamp::BrakeProfileG, delay.contains(BrakeDelays::G));
        self.light(Lamp::BrakeProfileP, delay.contains(BrakeDelays::P));
        self.light(Lamp::BrakeProfileR, delay.contains(BrakeDelays::R));
        self.light(Lamp::SpringBrakeActive, spring);
        self.light(Lamp::SpringBrakeInactive, !spring);
        self.light(Lamp::ManualBrake, hand);
        self.light(Lamp::VoltBrake, is_set && ep_fuse);
    }

    fn light_train(&mut self, around: &Surroundings) {
        let current = self.controlled().traction.motor_current.abs();
        self.light(Lamp::MaxFt, current >= 350.0);
        self.light(Lamp::MaxFtt, current >= 450.0);

        let cab = &self.occupied().cab;
        let radio = cab.radio && cab.radio_fuse;
        let calls = self.is_radio_stop_on();
        let speaks = (around.is_radio_speaking || calls) && is_radio_powered(self);
        self.light(Lamp::Radio, radio);
        self.light(Lamp::RadioMessage, speaks);
        self.light(Lamp::RadioStop, radio && calls);

        let consist = self.cab.consist;
        self.light(Lamp::DoorLeft, consist.doors_open[self.left()]);
        self.light(Lamp::DoorRight, consist.doors_open[self.right()]);
        let state = self.occupied();
        let closed =
            door_closure_lamp_lit(self.occupied_kind(), state, consist.door_closure, around.blinks());
        let lock = state.doors.lock_enabled;
        let departure = self.controlled().cab.departure_signal;
        self.light(Lamp::DoorBlocked, closed);
        self.light(Lamp::DoorBlockedOff, !lock);
        self.light(Lamp::DepartureSignal, departure);

        let control = &self.occupied_kind().fiz.control;
        let hides =
            control.hide_direction_when_moving && self.occupied().body.speed > control.hide_direction_speed;
        let direction = self.controlled().controllers.direction;
        self.light(Lamp::Forward, !hides && direction > 0);
        self.light(Lamp::Backward, !hides && direction < 0);
        self.light(Lamp::Neutral, !hides && direction == 0);

        // by the ends of the vehicle, for one cab may have the lamps of both
        let lit = self.occupied().electrics.lights.lit;
        for (lamp, end, of) in [
            (Lamp::UpperLight, End::Front, LampSet::HEADLIGHT_UPPER),
            (Lamp::LeftLight, End::Front, LampSet::HEADLIGHT_LEFT),
            (Lamp::RightLight, End::Front, LampSet::HEADLIGHT_RIGHT),
            (Lamp::LeftEnd, End::Front, LampSet::RED_LEFT),
            (Lamp::RightEnd, End::Front, LampSet::RED_RIGHT),
            (Lamp::RearUpperLight, End::Rear, LampSet::HEADLIGHT_UPPER),
            (Lamp::RearLeftLight, End::Rear, LampSet::HEADLIGHT_LEFT),
            (Lamp::RearRightLight, End::Rear, LampSet::HEADLIGHT_RIGHT),
            (Lamp::RearLeftEnd, End::Rear, LampSet::RED_LEFT),
            (Lamp::RearRightEnd, End::Rear, LampSet::RED_RIGHT),
        ] {
            self.light(lamp, lit[end].has(of));
        }
        let speed_control = self.occupied().controllers.speed_control.active;
        self.light(Lamp::Tempomat, speed_control);
        self.light(Lamp::DistanceCounter, self.cab.distance_counter >= 0.0);
        for number in 0..10 {
            let is_on = self
                .gauge(Control::Universal(number))
                .is_some_and(|gauge| gauge.value() > 0.5);
            self.light(Lamp::Universal(number), is_on);
        }
    }

    fn light_engine(&mut self, around: &Surroundings) {
        let (kind, state) = (self.controlled_kind(), self.controlled());
        let diesel = &state.diesel;
        let heat = &diesel.heat;
        let genset = GensetLamps::of(self, self.cab.units.controlled);
        let slips = match &state.traction.circuit {
            Some(CircuitState::Selective(circuit)) => circuit.motors.slipping,
            _ => false,
        };
        let is_own = CircuitView::in_charge(kind, state).is_some();
        let blowers = state.traction.blowers.0.iter().all(|blower| blower.active);
        let lamps = [
            (Lamp::FuelPumpOff, !diesel.fuel_pump.active),
            // the pump which oils the engine before it starts
            (Lamp::OilPump, diesel.oil_pump.active),
            (Lamp::Genset, genset.runs),
            (Lamp::GensetStart, genset.starts),
            (Lamp::GensetFuel, genset.is_low),
            (Lamp::TractionGenset, genset.is_selected),
            (Lamp::TractionCatenary, genset.is_fitted && !genset.is_selected),
            (Lamp::Malfunction, heat.fault || genset.has_failed),
            (Lamp::OilOverheat, heat.oil.hot),
            // steady with the load taken off by the temperatures, blinking with the slip relays of an ST44 picked up
            (
                Lamp::LoadOff,
                diesel.guard.load_shed || (is_own && slips && around.blinks()),
            ),
            (Lamp::WaterOverheat, heat.water.hot),
            (Lamp::WaterAuxOverheat, heat.auxiliary_water.hot),
            (Lamp::EngineOverheat, heat.engine_is_hot),
            (Lamp::MotorBlowers, blowers),
            (Lamp::CoolingFans, state.traction.resistor_fan_revolutions > 1.0),
            (Lamp::LouvresClosed, connectors::louvres_closed(kind, state)),
        ];
        for (lamp, lit) in lamps {
            self.light(lamp, lit);
        }
    }

    fn light_second_unit(&mut self, powered: bool) {
        let end = match self.occupied().cab.occupied {
            0 => None,
            cab => Some(cab_end(cab).other()),
        };
        let next = end
            .filter(|end| self.controlled().couplers[*end].couplings.has(Couplings::CONTROL))
            .and_then(|end| self.occupied().couplers[end].coupled)
            .map(|next| next.vehicle)
            .filter(|next| powered && self.fleet.vehicle(*next).is_some());
        let Some(id) = next else {
            for lamp in OF_SECOND_UNIT {
                self.light(*lamp, false);
            }
            return;
        };
        let flags = self
            .fleet
            .with_turn(id, |turn| (resistors_flag_check(turn), fuse_flag_check(turn)));
        let (resistors, fuse) = flags.unwrap_or_default();
        let vehicle = self.vehicle(id);
        let (kind, state) = (vehicle.definition(), &vehicle.state);
        let breaker = state.traction.main.line_breaker.closed;
        let compressor = state.air.supply.compressor.running;
        let converter = state.electrics.converter.running;
        let relays = &state.traction.main.relays;
        let genset = GensetLamps::of(self, id);
        let lamps = [
            (Lamp::MainBreakerB, breaker),
            (Lamp::MainBreakerBOff, !breaker),
            (Lamp::ResistorsB, resistors),
            (
                Lamp::NoResistorsB,
                resistors || state.controllers.main_actual == 0,
            ),
            (
                Lamp::ContactorsB,
                connectors::line_contactors_lamp_lit(kind, state),
            ),
            (Lamp::CompressorB, compressor),
            (Lamp::CompressorBOff, !compressor),
            (Lamp::ConvOvldB, state.electrics.converter.overloaded),
            (Lamp::ConverterB, converter),
            (Lamp::ConverterBOff, !converter),
            (
                Lamp::HVoltageB,
                relays.undervoltage_holds && relays.overvoltage_holds,
            ),
            (Lamp::MalfunctionB, state.diesel.heat.fault || genset.has_failed),
            (Lamp::GensetB, genset.runs),
        ];
        let pressure = state.air.brakes.cylinder_pressure;
        let slips = state.body.wheels.slipping && state.traction.motor_current.abs() > SLIP_CURRENT;
        for (lamp, lit) in lamps {
            self.light(lamp, lit);
        }
        self.light_braking(Lamp::BrakingEzt2, pressure);
        // a slip and a tripped relay of any unit light the lamps of the first one
        if slips && self.is_slipping() {
            self.light(Lamp::Slippery, true);
        }
        if breaker && fuse {
            self.light(Lamp::MotorOvld, true);
        }
    }

    /// The light of the instruments has its power from the circuit its key names.
    fn light_instruments(&mut self) {
        let controlled = self.controlled();
        let heats = controlled.electrics.heating.on && !controlled.electrics.converter.overloaded;
        self.light(Lamp::TrainHeating, heats);
        let key = self
            .cab
            .panel
            .place_of_lamp(Lamp::InstrumentLight)
            .and_then(|at| self.cab.panel.definition_of_lamp(at))
            .and_then(|at| self.cab.definition()?.lamps.get(at))
            .map_or(Lamp::InstrumentLight, |lamp| lamp.lamp);
        let low = &self.occupied().electrics.low_voltage;
        let has_power = match key {
            Lamp::InstrumentLightM => self.controlled().traction.main.line_breaker.closed,
            Lamp::InstrumentLightC => low.power_110v,
            _ => low.is_available(),
        };
        let lit = &self.occupied().electrics.lights.lit;
        self.cab.instrument_light = match key {
            // with the activation of the cab (MaSzyna #1368)
            Lamp::InstrumentLightA => is_cab_master(self.occupied()),
            Lamp::InstrumentLightL => End::BOTH.iter().any(|end| lit[*end] != LampSet::NONE),
            _ => self.cab.instrument_light,
        };
        let [instruments, desk, timetable] = [
            self.cab.instrument_light,
            self.cab.dashboard_light,
            self.cab.timetable_light,
        ];
        self.light(Lamp::InstrumentLight, instruments && has_power);
        self.light(Lamp::DashboardLight, desk && has_power);
        self.light(Lamp::TimetableLight, timetable && has_power);
    }

    /// The lamps which only follow a state, of which there can be several.
    fn light_followers(&mut self, around: &Surroundings, powered: bool) {
        let state = self.occupied();
        let lamps = [
            (Lamp::Doors, self.is_any_door_open()),
            (Lamp::DoorPermitLeft, self.is_permit_lit(self.left(), around)),
            (Lamp::DoorPermitRight, self.is_permit_lit(self.right(), around)),
            (
                Lamp::DoorPermitAny,
                Side::BOTH.iter().any(|side| self.cab.consist.door_permits[*side]),
            ),
            (Lamp::DoorStep, state.doors.step_enabled),
            (Lamp::MainPipeLock, state.air.brakes.pipe_lock.locked),
            (Lamp::Battery, state.electrics.low_voltage.power_24v),
            (Lamp::CabLight, self.cab.lights[self.cab.place.index()].is_on),
            (
                Lamp::CompartmentLights,
                state.electrics.lights.compartments.active,
            ),
        ];
        for (lamp, lit) in lamps {
            self.light(lamp, powered && lit);
        }
    }
}

/// What the cab shows of the generator set of a dual-mode vehicle; nothing of a vehicle without one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct GensetLamps {
    is_fitted: bool,
    runs: bool,
    starts: bool,
    is_low: bool,
    has_failed: bool,
    is_selected: bool,
}

impl GensetLamps {
    fn of(work: &Work, id: VehicleId) -> Self {
        let vehicle = work.vehicle(id);
        let Some(definition) = &vehicle.definition().fiz.power.genset else {
            return Self::default();
        };
        let genset = &vehicle.state.electrics.genset;
        Self {
            is_fitted: true,
            runs: genset.active,
            starts: genset.cranking,
            is_low: genset.fuel_reserve(definition),
            has_failed: genset.fault != rsz_physics::electrics::state::GensetFault::None,
            is_selected: genset_selected(&vehicle.state),
        }
    }
}
