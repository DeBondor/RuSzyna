// SPDX-License-Identifier: MPL-2.0
//! Why a control doesn't do what it is for, from the real state of the vehicle.

use rsz_core::End;
use rsz_physics::Fleet;
use rsz_physics::controllers::{connectors, positions};
use rsz_physics::diesel::state::DieselState;
use rsz_physics::electrics::main_switch::is_main_circuit_initialised;
use rsz_physics::electrics::sources::{collector_min_voltage, genset_selected};
use rsz_physics::electrics::trainset_high_voltage;
use rsz_physics::types::{Damage, Side};
use rsz_vehicle_def::cab::Control;
use rsz_vehicle_def::fiz::{Couplings, DoorControl, EimController, EngineKind, Start};

use super::steps::Obstacle;
use crate::cab::Cab;
use crate::commands::{cuts_off, is_hold_coil_lever, is_radio_powered};
use crate::units;
use crate::work::Work;

/// The pressure of a brake cylinder \[bar\] under which it doesn't hold a train.
pub(super) const RELEASED: f64 = 0.4;
/// The air of the main pipe \[bar\] a train can be driven with, as the driver of the program has it.
pub(super) const ENOUGH_AIR: f64 = 4.5;
/// The highest current \[A\] the driver should see before he gives more power, against that of the relay.
const NEARLY_TRIPPED: f64 = 0.75;

impl Cab {
    /// Why a control doesn't respond, the first reason first. Empty if nothing stands in its way.
    pub fn obstacles(&mut self, control: Control, fleet: &mut Fleet) -> Vec<Obstacle> {
        let Some(mut work) = Work::begin(self, fleet) else {
            return vec![Obstacle::NotInThisCab];
        };
        work.survey();
        work.obstacles_of(control)
    }
}

/// Adds an obstacle if it is there.
fn note(found: &mut Vec<Obstacle>, obstacle: Obstacle, is_there: bool) {
    if is_there && !found.contains(&obstacle) {
        found.push(obstacle);
    }
}

impl Work<'_> {
    /// The high voltage of the vehicle or of the train \[V\].
    pub(super) fn wire_voltage(&mut self) -> f64 {
        let id = self.cab.units.controlled;
        let of_train = self
            .fleet
            .with_turn(id, |turn| trainset_high_voltage(turn))
            .unwrap_or(0.0);
        let own = self.controlled().electrics.pantograph_circuit.supply_voltage;
        let collected = self.collecting().electrics.pantograph_circuit.supply_voltage;
        own.max(collected).max(of_train)
    }

    /// The least high voltage the vehicle works with \[V\]. None for one which needs none.
    pub(super) fn least_voltage(&self) -> Option<f64> {
        let needs = matches!(
            self.controlled_kind().engine(),
            EngineKind::ElectricSeriesMotor | EngineKind::ElectricInductionMotor
        ) && !genset_selected(self.controlled());
        let units = &self.cab.units;
        // by the supply system it is set to, if it has several
        let source = [units.controlled, units.pantographs]
            .map(|unit| self.vehicle(unit))
            .into_iter()
            .find(|unit| unit.definition().fiz.power.engine.collector().is_some())?;
        needs.then(|| collector_min_voltage(source.definition(), &source.state))
    }

    pub(super) fn has_wire_voltage(&mut self) -> bool {
        match self.least_voltage() {
            Some(least) => self.wire_voltage() > least,
            None => true,
        }
    }

    pub(super) fn is_diesel(&self) -> bool {
        matches!(
            self.controlled_kind().engine(),
            EngineKind::DieselEngine | EngineKind::DieselElectric
        )
    }

    /// Something of the engine is under the temperature it may be started at (`PrepareHeating`).
    pub(super) fn is_engine_cold(&self) -> bool {
        let limits = &self.controlled_kind().fiz.diesel.heat;
        let DieselState {
            heat, water_heater, ..
        } = &self.controlled().diesel;
        // the heater goes on a little over the least one
        let margin = if water_heater.active { 5.0 } else { 0.0 };
        let is_low = |least: f32, now: f32| least > 0.0 && now < least + margin;
        is_low(limits.water.min, heat.gauge)
            || is_low(limits.auxiliary_water.min, heat.auxiliary_gauge)
            || is_low(limits.oil.min, heat.oil_temperature)
    }

    /// Why the line breaker can't be closed, or the engine started (`MainSwitchCheck`).
    pub(super) fn breaker_obstacles(&mut self) -> Vec<Obstacle> {
        use Obstacle as O;
        let mut found = Vec::new();
        let has_wire = self.has_wire_voltage();
        let is_diesel = self.is_diesel();
        let is_cold = is_diesel && self.is_engine_cold();
        let (kind, state) = (self.controlled_kind(), self.controlled());
        let starts = &kind.fiz.control.starts;
        let main = &state.traction.main;
        let low = state.electrics.low_voltage.is_available();
        note(&mut found, O::NoBattery, !low);
        note(&mut found, O::Derailed, state.body.damage.has(Damage::DERAILED));
        note(
            &mut found,
            O::NoHighVoltage,
            !is_diesel && !has_wire && !starts.pantographs_require_line_breaker,
        );
        let second = state.controllers.second != 0 && kind.engine() != EngineKind::ElectricInductionMotor;
        note(&mut found, O::ControllersNotAtZero, second);
        note(
            &mut found,
            O::MainCircuitNotReady,
            !is_main_circuit_initialised(&main.line_breaker),
        );
        let converter = state.electrics.converter.overloaded && !starts.converter_overload_with_line_breaker;
        note(&mut found, O::ConverterRelay, converter);
        note(&mut found, O::GroundRelay, !main.relays.ground_holds);
        let undervoltage = !main.relays.undervoltage_holds && !starts.pantographs_require_line_breaker;
        note(
            &mut found,
            O::WrongVoltage,
            has_wire && (undervoltage || !main.relays.overvoltage_holds),
        );
        let camshaft = kind.fiz.control.camshaft && !positions::is_actual_no_power(kind, state);
        note(&mut found, O::CamshaftNotAtZero, camshaft);
        let lever = is_hold_coil_lever(&self.cab.panel) && cuts_off(self.target(Control::MainOffButton));
        note(&mut found, O::HoldCoilOff, lever);
        if is_diesel {
            note(&mut found, O::EngineCold, is_cold);
            note(
                &mut found,
                O::NoFuel,
                !state.diesel.fuel_pump.active && starts.fuel_pump != Start::Automatic,
            );
            let least = kind.fiz.diesel.min_oil_pressure;
            let dry = starts.oil_pump != Start::Automatic && state.diesel.oil_pump.pressure < least;
            note(&mut found, O::NoOil, dry);
        }
        found
    }

    /// Why the train doesn't go with the controller up.
    pub(super) fn traction_obstacles(&mut self) -> Vec<Obstacle> {
        use Obstacle as O;
        let mut found = Vec::new();
        let is_diesel = self.is_diesel();
        let brakes_in_train = self.braked_vehicles();
        let (kind, state) = (self.controlled_kind(), self.controlled());
        let main = &state.traction.main;
        let driver = self.occupied();
        let brakes = &driver.air.brakes;
        note(
            &mut found,
            O::NoBattery,
            !driver.electrics.low_voltage.is_available(),
        );
        note(&mut found, O::Derailed, state.body.damage.has(Damage::DERAILED));
        note(
            &mut found,
            O::MotorsDamaged,
            state.body.damage.has(Damage::ENGINE),
        );
        let closed = main.line_breaker.closed;
        note(
            &mut found,
            if is_diesel {
                O::EngineStopped
            } else {
                O::LineBreakerOpen
            },
            !closed,
        );
        note(&mut found, O::NoDirection, state.controllers.direction == 0);
        note(&mut found, O::MotorRelay, state.traction.fuse_blown);
        note(&mut found, O::GroundRelay, !main.relays.ground_holds);
        note(&mut found, O::AlarmChain, brakes.alarm_chain);
        note(
            &mut found,
            O::VigilanceBrakes,
            driver.security.protection.security.is_braking(),
        );
        note(
            &mut found,
            O::RadioStop,
            driver.security.protection.radio_stop_state().is_braking(),
        );
        note(&mut found, O::BrakePipeLocked, brakes.pipe_lock.locked);
        note(&mut found, O::PressureSwitch, main.relays.pressure_switch);
        note(&mut found, O::ContactorsOff, main.contactors.forced_open);
        note(
            &mut found,
            O::WaitsForConverter,
            connectors::held_by_local_converter_switch(kind, state),
        );
        let doors = [Side::Left, Side::Right].map(|side| state.doors.sides[side].open_permit);
        let needs_shut = self.controlled_kind().fiz.control.eim_controller != EimController::Direct
            || self.controlled_kind().engine() == EngineKind::ElectricInductionMotor;
        note(&mut found, O::DoorsPermitted, needs_shut && doors.contains(&true));
        note(&mut found, O::ParkingBrake, brakes.spring.active);
        note(&mut found, O::HandBrake, brakes.levers.hand_brake > 0);
        note(&mut found, O::BrakesOn, brakes.cylinder_pressure > RELEASED);
        self.keep_to_steam(&mut found);
        let is_all = found.is_empty();
        note(&mut found, O::OtherVehicleBrakes, is_all && brakes_in_train > 0);
        found
    }

    /// How many other vehicles of the train are braked.
    pub(super) fn braked_vehicles(&self) -> usize {
        let train = units::train(self.fleet, self.cab.vehicle, End::Front, Couplings::COUPLER);
        let others = train
            .iter()
            .filter(|member| member.vehicle != self.cab.units.occupied);
        others
            .filter_map(|member| self.fleet.vehicle(member.vehicle))
            .filter(|vehicle| {
                let brakes = &vehicle.state.air.brakes;
                brakes.cylinder_pressure > RELEASED || brakes.spring.active || brakes.levers.hand_brake > 0
            })
            .count()
    }

    /// The motors take nearly as much current as their relay lets them.
    pub(super) fn is_current_high(&self) -> bool {
        let traction = &self.controlled().traction;
        let limit = f64::from(traction.max_current);
        limit > 0.0 && traction.motor_current.abs() > NEARLY_TRIPPED * limit
    }

    fn obstacles_of(&mut self, control: Control) -> Vec<Obstacle> {
        use {Control as C, Obstacle as O};
        let mut found = Vec::new();
        note(&mut found, O::NotInThisCab, !self.is_present(control));
        let low = self.has_low_voltage();
        match control {
            C::MainSwitch | C::MainOnButton | C::IgnitionKey => {
                if !self.controlled().traction.main.line_breaker.closed {
                    found.extend(self.breaker_obstacles());
                }
            }
            C::MainCtrl | C::JointCtrl | C::ScndCtrl | C::ShuntModePower => {
                note(&mut found, O::InEngineRoom, self.is_engine_room());
                found.extend(self.traction_obstacles());
            }
            C::DirKey | C::DirForwardButton | C::DirNeutralButton | C::DirBackwardButton => {
                note(&mut found, O::InEngineRoom, self.is_engine_room());
                note(&mut found, O::CabInactive, self.occupied().cab.active == 0);
                let allowed = rsz_physics::cab::driving::direction_change_allowed(
                    self.controlled_kind(),
                    self.controlled(),
                );
                note(&mut found, O::ControllersNotAtZero, !allowed);
            }
            C::CabActivationSwitch | C::BatterySwitch | C::BatteryOnSwitch => {
                note(&mut found, O::HauledDead, self.occupied().cab.pullee_mode);
                note(
                    &mut found,
                    O::NoBattery,
                    control == C::CabActivationSwitch && !low,
                );
                let automatic = self.occupied_kind().fiz.control.starts.battery == Start::Automatic;
                note(
                    &mut found,
                    O::Automatic,
                    control != C::CabActivationSwitch && automatic,
                );
            }
            C::ConverterSwitch | C::ConverterLocalSwitch => {
                let state = self.controlled();
                note(
                    &mut found,
                    O::ConverterRelay,
                    state.electrics.converter.overloaded,
                );
                let is_open = !state.traction.main.line_breaker.closed;
                note(
                    &mut found,
                    if self.is_diesel() {
                        O::EngineStopped
                    } else {
                        O::LineBreakerOpen
                    },
                    is_open,
                );
                let start = self.occupied_kind().fiz.control.starts.converter;
                note(&mut found, O::Automatic, start != Start::Manual);
                note(
                    &mut found,
                    O::NoPantographAir,
                    self.collecting().electrics.pantograph_air.pressure_lock,
                );
            }
            C::CompressorSwitch | C::CompressorLocalSwitch | C::CompressorListSwitch => {
                note(
                    &mut found,
                    O::ConverterRelay,
                    self.cab.consist.converter_overloaded,
                );
                let state = self.controlled();
                let runs =
                    state.electrics.converter.running || self.occupied().electrics.low_voltage.power_110v;
                if self.is_diesel() {
                    note(
                        &mut found,
                        O::EngineStopped,
                        !state.traction.main.line_breaker.closed,
                    );
                } else {
                    note(&mut found, O::ConverterOff, !runs);
                }
            }
            C::FuseButton | C::RelayResetButton(_) => {
                note(&mut found, O::NoBattery, !low);
                note(&mut found, O::ControllersNotAtZero, !self.is_without_power());
                note(
                    &mut found,
                    O::NoDirection,
                    self.controlled().controllers.direction == 0,
                );
            }
            C::ConverterFuseButton => {
                note(&mut found, O::NoBattery, !low);
                let start = self.controlled_kind().fiz.control.starts.converter_overload_relay;
                note(&mut found, O::Automatic, start != Start::Manual);
            }
            C::PantFrontSwitch
            | C::PantRearSwitch
            | C::PantSelectedSwitch
            | C::PantSelectSwitch
            | C::PantValvesSwitch
            | C::PantValvesUpdateButton => self.pantograph_obstacles(control, &mut found),
            C::PantCompressorSwitch => note(&mut found, O::NoBattery, !low),
            C::TractionModeSwitch => {
                let is_closed = self.controlled().traction.main.line_breaker.closed;
                note(&mut found, O::LineBreakerClosed, is_closed);
            }
            C::FuelPumpSwitch | C::OilPumpSwitch | C::OilFuelPumpSwitch | C::WaterPumpSwitch => {
                note(&mut found, O::NoBattery, !low);
                let starts = &self.controlled_kind().fiz.control.starts;
                let is_automatic = match control {
                    C::FuelPumpSwitch => starts.fuel_pump == Start::Automatic,
                    C::OilPumpSwitch => starts.oil_pump == Start::Automatic,
                    C::WaterPumpSwitch => starts.water_pump == Start::Battery,
                    _ => false,
                };
                note(&mut found, O::Automatic, is_automatic);
            }
            C::DoorLeftSwitch
            | C::DoorRightSwitch
            | C::DoorLeftOnSwitch
            | C::DoorRightOnSwitch
            | C::DoorAllOnSwitch
            | C::DoorLeftOffSwitch
            | C::DoorRightOffSwitch
            | C::DoorAllOffSwitch => {
                note(&mut found, O::NoBattery, !low);
                note(&mut found, O::DoorsLocked, self.occupied().doors.locked);
                let doors = &self.occupied_kind().fiz.doors;
                let closes = matches!(
                    control,
                    C::DoorLeftOffSwitch | C::DoorRightOffSwitch | C::DoorAllOffSwitch
                );
                let by = if closes {
                    doors.close_control
                } else {
                    doors.open_control
                };
                let is_remote = matches!(by, DoorControl::Driver | DoorControl::Mixed);
                note(&mut found, O::DoorsNotRemote, !is_remote);
            }
            C::UpperLightSwitch
            | C::LeftLightSwitch
            | C::RightLightSwitch
            | C::LeftEndSwitch
            | C::RightEndSwitch
            | C::RearUpperLightSwitch
            | C::RearLeftLightSwitch
            | C::RearRightLightSwitch
            | C::RearLeftEndSwitch
            | C::RearRightEndSwitch => {
                note(&mut found, O::NoBattery, !low);
                let has_selector = self.occupied_kind().fiz.lights.preset_positions > 0;
                note(&mut found, O::LightsBySelector, has_selector);
            }
            C::LightsSwitch
            | C::InstrumentLightSwitch
            | C::DashboardLightSwitch
            | C::TimetableLightSwitch
            | C::CabLightSwitch
            | C::CompartmentLightsSwitch
            | C::CompartmentLightsOnSwitch
            | C::RadioSwitch
            | C::RadioOnSwitch
            | C::WipersSwitch
            | C::DepartureSignalButton
            | C::EpBrakeButton => note(&mut found, O::NoBattery, !low),
            C::RadioChannelPrevSwitch
            | C::RadioChannelNextSwitch
            | C::RadioVolumePrevSwitch
            | C::RadioVolumeNextSwitch
            | C::RadioStopSwitch
            | C::RadioTestSwitch
            | C::RadioCall1Switch
            | C::RadioCall3Switch => {
                note(&mut found, O::NoBattery, !low);
                note(&mut found, O::RadioOff, !is_radio_powered(self));
            }
            C::HornButton | C::HornLowButton | C::HornHighButton | C::WhistleButton => {
                let asked = rsz_physics::types::Horns::LOW.with(rsz_physics::types::Horns::HIGH);
                let kind = self.occupied_kind();
                let heard = rsz_physics::cab::driving::horns_supplied(kind, self.occupied(), asked);
                let is_electric = kind.fiz.control.horn == rsz_vehicle_def::fiz::HornSupply::Electric;
                let reason = if is_electric { O::NoBattery } else { O::NoAir };
                note(&mut found, reason, heard != asked);
            }
            C::BrakeCtrl => {
                let state = self.occupied();
                note(&mut found, O::InEngineRoom, self.is_engine_room());
                note(&mut found, O::AlarmChain, state.air.brakes.alarm_chain);
                note(
                    &mut found,
                    O::VigilanceBrakes,
                    state.security.protection.security.is_braking(),
                );
                note(
                    &mut found,
                    O::RadioStop,
                    state.security.protection.radio_stop_state().is_braking(),
                );
                note(&mut found, O::BrakePipeLocked, state.air.brakes.pipe_lock.locked);
                note(&mut found, O::NoAir, state.air.main_pipe.pressure < ENOUGH_AIR);
            }
            C::LocalBrake => {
                note(
                    &mut found,
                    O::NoAir,
                    self.occupied().air.main_pipe.pressure < ENOUGH_AIR,
                );
            }
            _ => {}
        }
        found
    }

    fn pantograph_obstacles(&mut self, control: Control, found: &mut Vec<Obstacle>) {
        use Obstacle as O;
        note(found, O::NoBattery, !self.has_low_voltage());
        let is_single = matches!(control, Control::PantFrontSwitch | Control::PantRearSwitch);
        note(
            found,
            O::PantographsBySelector,
            is_single && self.has(Control::PantSelectSwitch),
        );
        note(found, O::NoPantographAir, !self.has_pantograph_air());
        let starts = &self.controlled_kind().fiz.control.starts;
        let waits =
            starts.pantographs_require_line_breaker && !self.controlled().traction.main.line_breaker.closed;
        note(found, O::LineBreakerOpen, waits);
        let is_up = self
            .collecting()
            .electrics
            .pantographs
            .0
            .iter()
            .any(|pantograph| pantograph.active);
        let is_dead = is_up && self.has_pantograph_air() && !self.has_wire_voltage();
        note(found, O::DeadWire, is_dead);
    }

    /// The air the pantographs rise with, and a little more (`sufficientpantographpressure`).
    pub(super) fn has_pantograph_air(&self) -> bool {
        self.collecting().electrics.pantograph_air.pressure >= self.least_pantograph_air()
    }

    pub(super) fn least_pantograph_air(&self) -> f64 {
        if self.is_unit() { 2.6 } else { 3.6 }
    }
}
