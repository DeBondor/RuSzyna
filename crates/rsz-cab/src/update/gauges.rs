// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/update.cpp (updateMasterControllers, updateBrakeControllers, updateCabSwitches, updateButtons, updateAuxiliaryButtons, updateSecondUnitGauges, updateEngineGauges, updateClock), vehicle/cab/setup.cpp (initialize_gauge), vehicle/mainctrlact.h
//! What every control and every needle stands at.
//!
//! Some controls are moved by the commands alone, a button for example. The others follow the vehicle, whoever changed it: the
//! needles, and the switches the program or another cab can move too.

use rsz_core::VehicleId;
use rsz_physics::VehicleState;
use rsz_physics::controllers::{rows, speed_control};
use rsz_physics::electrics::battery::nominal_battery_voltage;
use rsz_physics::traction::gauges::show_current;
use rsz_physics::types::{CoolingSwitchKind, INDEPENDENT_BRAKE_STEPS, Side};
use rsz_physics::{VehicleDefinition, cab::driving::is_cab_master};
use rsz_vehicle_def::cab::{CabSound, Control, ControlType};
use rsz_vehicle_def::fiz::{Couplings, EimController, EngineKind, SourceKind, Start, TrainKind};

use super::Surroundings;
use crate::commands::{cooling_switch, has_impulse_converter, is_threshold_high};
use crate::gauge::{GaugeSound, Subject};
use crate::sound::SoundSource;
use crate::units::{self, cab_end};
use crate::work::{Work, on};

/// How a gauge comes to its value.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Reading {
    /// It is moved by the commands.
    Moved,
    /// It shows this.
    Shows(f32),
    /// It shows this, with a sound of the cab if it has none of its own.
    Heard(f32, CabSound),
}

/// The marker of the position of the controller of a diesel follows the controller itself, if its scale is a table: it has no
/// camshaft which would (`main_ctrl_act`). With another scale it stands still, as it always did.
fn actual_position(definition: &VehicleDefinition, state: &VehicleState, has_table: bool) -> f32 {
    let is_direct = matches!(
        definition.engine(),
        EngineKind::DieselEngine | EngineKind::DieselElectric
    ) && definition.fiz.control.eim_controller == EimController::Direct;
    let controllers = &state.controllers;
    let (main, second) = if has_table && is_direct {
        (controllers.main, controllers.second)
    } else {
        (controllers.main_actual, controllers.second_actual)
    };
    let position = if definition.fiz.control.coupled {
        main.saturating_add(second)
    } else {
        main
    };
    position as f32
}

/// The voltage at the motors \[V\], without the drop on the resistors.
fn motor_voltage(definition: &VehicleDefinition, state: &VehicleState) -> f64 {
    let traction = &state.traction;
    let current = traction.motor_current.abs();
    if state.air.brakes.electrodynamic.on {
        return current * 5.0;
    }
    let is_high = traction.max_current == definition.fiz.series.max_current_high;
    let pair = if definition.train_kind() == TrainKind::Et42 && is_high {
        1.0
    } else {
        2.0
    };
    let row = rows::resistors(definition, state.controllers.main_actual);
    if row.motors > 0 && current > 0.0 {
        pair * (traction.engine_voltage.abs() - row.resistance * current) / f64::from(row.motors)
    } else {
        0.0
    }
}

impl Work<'_> {
    pub(super) fn update_gauges(&mut self, around: &Surroundings, dt: f64) {
        let powered = self.has_low_voltage();
        let second = self.second_unit_ahead();
        let drive = self.drive_figures();
        for at in 0..self.cab.panel.gauges().len() {
            let Some(gauge) = self.cab.panel.gauges().get(at) else {
                break;
            };
            let (subject, has_table) = (gauge.shows, gauge.has_table());
            let reading = match subject {
                Subject::Control(control) => self.read(control, around, has_table, second),
                Subject::Drive { row, column } => {
                    let row = drive.get(usize::from(row));
                    let figure = row.and_then(|row| row.get(usize::from(column))).copied();
                    Reading::Shows(figure.unwrap_or(0.0))
                }
                Subject::UnitPressure { vehicle, place } => {
                    Reading::Shows(self.unit_pressure(vehicle, place))
                }
                Subject::ClockMinutes => Reading::Shows(f32::from(around.minute)),
                Subject::ClockHours => {
                    Reading::Shows(f32::from(around.hour) + f32::from(around.minute) / 60.0)
                }
            };
            self.show(at, reading);
            let is_on = powered && self.is_lit_up(subject, around);
            let gauge = self.cab.panel.gauges_mut().get_mut(at);
            if let Some(sound) = gauge.and_then(|gauge| gauge.update(dt as f32, is_on)) {
                self.cab.noise.play(SoundSource::Gauge(at, sound));
            }
        }
    }

    fn show(&mut self, at: usize, reading: Reading) {
        use crate::gauge::Aimed;
        let (value, sound) = match reading {
            Reading::Moved => return,
            Reading::Shows(value) => (value, None),
            Reading::Heard(value, sound) => (value, Some(sound)),
        };
        let Some(gauge) = self.cab.panel.gauges_mut().get_mut(at) else {
            return;
        };
        // a lever the cab hasn't got follows the vehicle in silence
        let sound = sound.filter(|_| gauge.is_present());
        let aimed = gauge.aim(value);
        let is_exclusive = gauge.is_smooth();
        let (source, is_exclusive) = match (aimed, sound) {
            (Aimed::Sounds(own), _) => (
                SoundSource::Gauge(at, own),
                is_exclusive && !matches!(own, GaugeSound::Value(_)),
            ),
            (Aimed::Silent, Some(sound)) => (SoundSource::Cab(sound), is_exclusive),
            _ => return,
        };
        self.cab.noise.cue(crate::sound::SoundCue {
            source,
            is_exclusive,
            gain: 1.0,
        });
    }

    /// The vehicle behind the cab on the control cable, for the gauges of the second unit.
    fn second_unit_ahead(&self) -> Option<VehicleId> {
        let end = match self.occupied().cab.occupied {
            0 => return None,
            cab => cab_end(cab).other(),
        };
        if !self.controlled().couplers[end].couplings.has(Couplings::CONTROL) {
            return None;
        }
        let next = self.occupied().neighbours[end]
            .as_ref()
            .map(|neighbour| neighbour.vehicle)
            .or_else(|| self.occupied().couplers[end].coupled.map(|next| next.vehicle))?;
        let vehicle = self.fleet.vehicle(next)?;
        (vehicle.definition().power() > 0.0).then_some(next)
    }

    fn unit_pressure(&self, vehicle: u8, place: u8) -> f32 {
        let first = cab_end(self.occupied().cab.occupied);
        let train = units::train(self.fleet, self.cab.vehicle, first, Couplings::CONTROL);
        let Some(member) = train.get(usize::from(vehicle)) else {
            return 0.0;
        };
        let air = &self.vehicle(member.vehicle).state.air;
        let pressure = match place {
            0 => air.brakes.cylinder_pressure,
            1 => air.brake_pipe.pressure,
            2 => air.main_pipe.pressure,
            _ => air.brakes.control_reservoir_pressure,
        };
        pressure as f32
    }

    /// The table of the drive the needles of `eimscreen:` read: the train, then up to eight vehicles with motors.
    fn drive_figures(&self) -> Vec<[f32; 10]> {
        let asks = |subject: Subject| matches!(subject, Subject::Drive { .. });
        if !self.cab.panel.gauges().iter().any(|gauge| asks(gauge.shows)) {
            return Vec::new();
        }
        let mut table = vec![[0.0_f32; 10]];
        let split = |value: f64| [value, value.max(0.0), -value.min(0.0)].map(|part| part as f32);
        let first = cab_end(self.occupied().cab.occupied);
        for member in units::train(self.fleet, self.cab.vehicle, first, Couplings::CONTROL) {
            let vehicle = self.vehicle(member.vehicle);
            let traction = &vehicle.state.traction;
            if let Some(drive) = traction
                .induction
                .as_ref()
                .filter(|_| vehicle.definition().fiz.induction.traction.max_power > 1.0)
            {
                let force = split(drive.state.max_force);
                let share = split(drive.state.max_force / drive.state.full_force.max(1.0));
                let mut row = [0.0; 10];
                row[..3].copy_from_slice(&force);
                row[3..6].copy_from_slice(&share);
                row[6] = drive.state.field_current as f32;
                row[7] = drive.state.voltage as f32;
                row[8] = traction.total_current as f32;
                row[9] = traction.engine_voltage as f32;
                table[0][6] += row[8];
                table.push(row);
            }
            if matches!(
                vehicle.definition().engine(),
                EngineKind::DieselEngine | EngineKind::DieselElectric
            ) {
                // it takes a place among those with motors
                table.push([0.0; 10]);
            }
            if table.len() > 8 {
                break;
            }
        }
        let demand = split(self.occupied().controllers.integrated.effective);
        let whole = self
            .controlled()
            .traction
            .induction
            .as_ref()
            .map_or(0.0, |drive| drive.state.full_force) as f32;
        let (traction, braking) = (demand[1] * whole, demand[2] * whole);
        table[0][..6].copy_from_slice(&[
            traction - braking,
            traction,
            braking,
            demand[0],
            demand[1],
            demand[2],
        ]);
        table
    }

    /// What a control stands at.
    fn read(
        &mut self,
        control: Control,
        around: &Surroundings,
        has_table: bool,
        second: Option<VehicleId>,
    ) -> Reading {
        use Control as C;
        use Reading::{Heard, Moved, Shows};
        if let Some(reading) = self.read_meter(control, around, second) {
            return reading;
        }
        if let Some(value) = self.read_steam(control) {
            return Shows(value);
        }
        let (occupied, controlled) = (self.occupied(), self.controlled());
        let shown = |state: bool| Shows(on(state));
        match control {
            C::JointCtrl => Heard(self.joint_position(), CabSound::MainController),
            C::MainCtrl => {
                let controllers = &controlled.controllers;
                let both = self.controlled_kind().fiz.control.coupled;
                let position = controllers.main + if both { controllers.second } else { 0 };
                Heard(position as f32, CabSound::MainController)
            }
            C::MainCtrlAct => Shows(actual_position(self.controlled_kind(), controlled, has_table)),
            C::ScndCtrl if !self.is_push(C::ScndCtrl) => {
                // the brake of an ET42 has a position before the first
                let is_braking = self.controlled_kind().train_kind() == TrainKind::Et42
                    && controlled.air.brakes.electrodynamic.on;
                let position = controlled.controllers.second - i32::from(is_braking);
                Heard(position as f32, CabSound::SecondController)
            }
            C::TempomatSwitch if self.is_toggle(C::TempomatSwitch) && self.is_present(control) => Heard(
                on(speed_control::is_engaged(self.controlled_kind(), controlled)),
                CabSound::Switch,
            ),
            C::DirKey => {
                let is_high = self.is_unit()
                    && controlled.traction.min_current == self.controlled_kind().fiz.series.min_current_high;
                let position = controlled.controllers.direction + i32::from(is_high);
                Heard(position as f32, CabSound::Reverser)
            }
            C::BrakeCtrl => Shows(occupied.air.brakes.levers.handle_smooth as f32),
            C::LocalBrake => {
                let steps = f64::from(INDEPENDENT_BRAKE_STEPS);
                Shows((occupied.air.brakes.levers.independent * steps) as f32)
            }
            C::MaxCurrentSwitch => shown(is_threshold_high(self)),
            C::EmergencyMotorsSwitch => shown(controlled.controllers.disconnector.on),
            C::EmergencyExcitationSwitch => shown(controlled.diesel.guard.emergency_excitation),
            C::CoolingAutoSwitch | C::WaterShuttersSwitch | C::OilShuttersSwitch | C::RadiatorFanSwitch => {
                let which = match control {
                    C::CoolingAutoSwitch => CoolingSwitchKind::Automatic,
                    C::WaterShuttersSwitch => CoolingSwitchKind::WaterShutters,
                    C::OilShuttersSwitch => CoolingSwitchKind::OilShutters,
                    _ => CoolingSwitchKind::Fan,
                };
                shown(cooling_switch(which, &controlled.diesel.cooling_switches).1)
            }
            C::AutoRelaySwitch => shown(occupied.controllers.auto_relay),
            C::WiperSwitch(wiper) => {
                let config = &self.occupied_kind().fiz.wipers;
                Shows(occupied.cab.wipers.selector_of(config, usize::from(wiper)) as f32)
            }
            C::WiperCutOffSwitch(wiper) => {
                let cut_off = occupied.cab.wipers.cut_off.get(usize::from(wiper));
                shown(cut_off.copied().unwrap_or(false))
            }
            C::WiperDrive(wiper) => {
                let arm = occupied.cab.wipers.arms.get(usize::from(wiper));
                Shows(arm.map_or(0.0, |arm| arm.position) as f32)
            }
            C::WiperReducer(wiper) => {
                let setting = occupied.cab.wipers.reducers.get(usize::from(wiper));
                Shows(setting.copied().unwrap_or(1.0) as f32)
            }
            C::ConverterSwitch if self.is_present(control) && !has_impulse_converter(self) => {
                // it follows the vehicle when somebody else flips it: the program, the other cab, the pressure switch of a unit
                if self.occupied_kind().fiz.control.starts.converter == Start::Manual {
                    Heard(on(occupied.electrics.converter.allowed), CabSound::Switch)
                } else {
                    Moved
                }
            }
            C::ConverterLocalSwitch if self.is_present(control) => {
                Heard(on(occupied.electrics.converter.allowed_locally), CabSound::Switch)
            }
            C::HelperButton => Shows(around.helper),
            C::CabActivationSwitch
                if self
                    .gauge(control)
                    .is_some_and(|gauge| gauge.kind() != ControlType::Push) =>
            {
                shown(is_cab_master(occupied))
            }
            C::DoorModeSwitch => shown(occupied.doors.remote_only),
            C::CoolingFansSwitch => shown(controlled.traction.resistor_fans_forced),
            C::PantFrontSwitch | C::PantRearSwitch | C::PantFrontOffSwitch | C::PantRearOffSwitch => {
                let [front, rear] = &self.collecting().electrics.pantographs.0;
                shown(match control {
                    C::PantFrontSwitch => front.valve.enabled,
                    C::PantRearSwitch => rear.valve.enabled,
                    C::PantFrontOffSwitch => front.valve.disabled,
                    _ => rear.valve.disabled,
                })
            }
            C::PantSelectSwitch => Shows(occupied.electrics.pantograph_circuit.presets[self.end()] as f32),
            C::RadioSwitch => shown(occupied.cab.radio),
            C::RadioFuseSwitch => shown(occupied.cab.radio_fuse),
            C::CabLightSwitch => shown(self.cab.lights[self.cab.place.index()].is_on),
            C::SpringBrakeToggleButton => shown(occupied.air.brakes.spring.activate),
            C::CouplingDisconnectSwitch => shown(self.cab.helpers.coupling_disconnect),
            C::CouplingDisconnectBackSwitch => shown(self.cab.helpers.coupling_disconnect_back),
            C::MirrorsSwitch => shown(occupied.cab.mirrors_forbidden),
            C::ManualBrake => Shows(occupied.air.brakes.levers.hand_brake as f32),
            C::ShuntModePower => Shows(controlled.controllers.analog as f32),
            C::FmRadioSwitch => shown(self.cab.receiver.is_on),
            C::FmRadioVolumeSwitch => Shows(self.cab.receiver.volume),
            C::FmRadioTuneSwitch | C::FmRadioScale => Shows(self.cab.receiver.dial),
            C::IgnitionKey => self.read_ignition_key(),
            _ => Moved,
        }
    }

    /// The key of a diesel turns by itself while its engine runs or is being started, and back when that stops, unless somebody
    /// turns it. One turned by itself doesn't hold the starter: with the engine stopped by anything but the button for it, the
    /// key would start it again (`ignition_key::follow`, MaSzyna #1343).
    fn read_ignition_key(&mut self) -> Reading {
        let is_diesel = self.controlled_kind().engine() == EngineKind::DieselEngine;
        let key = Control::IgnitionKey;
        let is_held = self.target(key) != 0.0 && !self.cab.helpers.key_by_itself;
        if !is_diesel || !self.is_present(key) || is_held {
            return Reading::Moved;
        }
        let state = self.controlled();
        let is_down = |control| self.is_present(control) && self.target(control) > super::HELD;
        let is_on = state.traction.main.line_breaker.closed
            || state.diesel.engine.startup_requested
            || self.cab.helpers.main_relay_time > 0.0
            || is_down(Control::MainSwitch)
            || is_down(Control::MainOnButton);
        self.cab.helpers.key_by_itself = is_on;
        Reading::Shows(on(is_on))
    }

    /// The joint controller drives above 0 and brakes below it.
    fn joint_position(&self) -> f32 {
        let state = self.controlled();
        let dynamic = &self.controlled_kind().fiz.brakes.dynamic;
        let braking = if dynamic.split_from_pneumatic {
            state.air.brakes.electrodynamic.controller * f64::from(dynamic.controller_positions)
        } else {
            self.occupied().air.brakes.levers.independent * f64::from(INDEPENDENT_BRAKE_STEPS)
        };
        if braking > 0.0 {
            return -braking as f32;
        }
        let both = self.controlled_kind().fiz.control.coupled;
        (state.controllers.main + if both { state.controllers.second } else { 0 }) as f32
    }

    /// The needles. None for a control.
    fn read_meter(
        &mut self,
        control: Control,
        around: &Surroundings,
        second: Option<VehicleId>,
    ) -> Option<Reading> {
        use Control as C;
        let (meters, tachometer) = (self.cab.meters, self.cab.tachometer);
        let (occupied, controlled, collecting) = (self.occupied(), self.controlled(), self.collecting());
        let (air, heat) = (&occupied.air, &controlled.diesel.heat);
        let value = match control {
            C::Tachometer | C::TachometerB => tachometer.jumping.into(),
            C::TachometerSteady | C::TachometerDigital => tachometer.speed.into(),
            C::TotalCurrent | C::TotalCurrentB => meters.currents[0].into(),
            C::Current1 | C::Current1B => meters.currents[1].into(),
            C::Current2 | C::Current2B => meters.currents[2].into(),
            C::Current3 | C::Current3B => meters.currents[3].into(),
            C::HighVoltage => meters.high_voltage.into(),
            C::EngineRevolutions1 => meters.revolutions[1].into(),
            C::EngineRevolutions2 => meters.revolutions[2].into(),
            C::EngineRevolutions3 => meters.revolutions[3].into(),
            C::BrakeCylinderPressure | C::BrakeCylinderPressureB => air.brakes.cylinder_pressure,
            C::BrakePipePressure | C::BrakePipePressureB => air.brake_pipe.pressure,
            C::MainPipePressure => air.main_pipe.pressure,
            C::ControlReservoirPressure => meters.handle_pressure,
            C::PantographPressureCntrl | C::PantographPressure => {
                collecting.electrics.pantograph_air.pressure
            }
            C::SpringBrakePressure => air.brakes.spring.pressure,
            C::EpBrakeForce => air.brakes.ep_force,
            C::MainReservoirPressure | C::MainReservoirPressureB => air.supply.main_reservoir_pressure,
            C::OilPressure => controlled.diesel.oil_pump.pressure.into(),
            C::GensetFuelLevel => controlled.electrics.genset.fuel_level,
            C::OilTemperature => heat.oil_temperature.into(),
            C::Water1Temperature => heat.gauge.into(),
            C::Water2Temperature => heat.auxiliary_gauge.into(),
            C::ClutchPressure => controlled.diesel.engine.clutch_pressure,
            C::Odometer => controlled.cab.odometer.km,
            C::HeatingCurrent => controlled.traction.line_current,
            C::HeatingVoltage => {
                // only a generator of its own is measured
                let is_own = self.controlled_kind().fiz.power.heating.kind == SourceKind::Generator;
                if is_own {
                    controlled.electrics.heating.generator_voltage
                } else {
                    0.0
                }
            }
            C::EngineVoltage => motor_voltage(self.controlled_kind(), controlled),
            C::LowVoltage => {
                let low = &occupied.electrics.low_voltage;
                let nominal = nominal_battery_voltage(self.occupied_kind());
                let of_converter = if low.power_110v { nominal } else { 0.0 };
                let of_battery = if low.power_24v { low.battery_voltage } else { 0.0 };
                of_converter.max(of_battery)
            }
            C::MainGearStatus => {
                if controlled.traction.main.line_breaker.closed {
                    1.1 - controlled.diesel.engine.gear_shift.abs()
                } else {
                    0.0
                }
            }
            C::ClockSeconds => around.second.into(),
            C::SecondUnitCurrent1 => self.current_of(second, 1)?,
            C::SecondUnitCurrent2 => self.current_of(second, 2)?,
            C::SecondUnitCurrent3 => self.current_of(second, 3)?,
            C::SecondUnitTotalCurrent => self.current_of(second, 0)?,
            C::Water1TempB => self.vehicle(second?).state.diesel.heat.gauge.into(),
            C::OilPressB => self.vehicle(second?).state.diesel.oil_pump.pressure.into(),
            _ => return None,
        };
        Some(Reading::Shows(value as f32))
    }

    fn current_of(&mut self, vehicle: Option<VehicleId>, ammeter: i32) -> Option<f64> {
        let vehicle = vehicle?;
        self.fleet.with_turn(vehicle, |turn| show_current(turn, ammeter))
    }

    /// What a button stands for is on, which its other submodel shows.
    fn is_lit_up(&self, subject: Subject, around: &Surroundings) -> bool {
        use Control as C;
        let Subject::Control(control) = subject else {
            return false;
        };
        let direction = self.controlled().controllers.direction;
        match control {
            C::TempomatSwitch
            | C::TempomatOffSwitch
            | C::SpeedIncButton
            | C::SpeedDecButton
            | C::SpeedCtrlPowerIncButton
            | C::SpeedCtrlPowerDecButton
            | C::SpeedButton(_) => self.occupied().controllers.speed_control.active,
            C::DoorLeftPermitSwitch => self.is_permit_lit(self.left(), around),
            C::DoorRightPermitSwitch => self.is_permit_lit(self.right(), around),
            C::DoorAllOffSwitch => self.is_any_door_open(),
            C::DoorStepSwitch => self.occupied().doors.step_enabled,
            C::DirForwardButton => direction > 0,
            C::DirNeutralButton => direction == 0,
            C::DirBackwardButton => direction < 0,
            _ => false,
        }
    }

    pub(super) fn is_any_door_open(&self) -> bool {
        Side::BOTH.iter().any(|side| self.cab.consist.doors_open[*side])
    }

    /// The lamp of the permit of a side: steady, or blinking as long as no door is open, as the definition wants.
    pub(super) fn is_permit_lit(&self, side: Side, around: &Surroundings) -> bool {
        let blinking = self.occupied_kind().fiz.doors.permit_light_blinking;
        let consist = &self.cab.consist;
        self.occupied().doors.sides[side].open_permit
            && (around.blinks()
                || blinking < 1
                || (blinking < 2 && consist.doors_open[side])
                || (blinking < 3 && consist.doors_only_open[side]))
    }
}
