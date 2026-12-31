// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/engine.cpp (PrepareEngine, PrepareHeating, PrepareDirection), application/driverhints.cpp
//! The assistant: from the real state of the vehicle it names the next thing to do to get it ready and moving.
//!
//! The order is that of the driver of the program, who gets every vehicle ready, and the conditions a step is over at are those of
//! his hints. He works the devices directly, though, and a person has the controls of a cab: so each step looks for the control
//! which does it, in this cab or in the engine room, and a button may have to be held.

mod brakes;
mod pantographs;
mod steam;

use rsz_core::{End, VehicleId};
use rsz_input::Command;
use rsz_physics::Fleet;
use rsz_physics::controllers::{connectors, positions, rows};
use rsz_physics::electrics::main_switch::is_main_circuit_initialised;
use rsz_physics::types::{Damage, Relays, Side};
use rsz_vehicle_def::cab::{CabPlace, Control, ControlType};
use rsz_vehicle_def::fiz::{CompressorSupply, Couplings, DoorControl, EimController, EngineKind, Start};

use super::obstacles::{ENOUGH_AIR, RELEASED};
use super::steps::{Obstacle, Step};
use crate::cab::{BreakerControl, Cab};
use crate::commands::{cuts_off, is_hold_coil_lever};
use crate::hands::commands_of;
use crate::units;
use crate::update::CONVERTER_RELAY_TIME;
use crate::work::Work;

/// The speed \[km/h\] from which a train counts as moving.
const MOVING: f64 = 5.0;
/// Slower than this \[km/h\] it stands.
const STANDING: f64 = 0.5;
/// How long \[s\] the motors are given before they get more.
const PATIENCE: f64 = 1.5;
/// So much acceleration \[m/s2\] is enough for a start.
const PULLS_WELL: f64 = 0.15;

/// How far the assistant leads.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Goal {
    /// The vehicle ready to go, held by the brake of the locomotive.
    Ready,
    /// The train moving.
    #[default]
    Moving,
}

/// What the hands do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// Nothing: wait.
    Wait,
    /// Press and let go.
    Press(Command),
    /// Press and hold as long as the advice stays the same.
    Hold(Command),
}

/// What to do next.
#[derive(Clone, Debug, PartialEq)]
pub struct Advice {
    /// The step.
    pub step: Step,
    /// What the hands do for it.
    pub act: Act,
    /// The control which does it, to be shown to the player; none where the cab has no control for it and the key works all the same.
    pub control: Option<Control>,
    /// What stands in the way, or what is being waited for.
    pub obstacles: Vec<Obstacle>,
    /// The vehicle to walk to and stand beside, for what can't be done from the cab: the command is then given from there
    /// ([`crate::Standing::Outside`]).
    pub beside: Option<VehicleId>,
}

impl Advice {
    fn wait(step: Step) -> Self {
        Self {
            step,
            act: Act::Wait,
            control: None,
            obstacles: Vec::new(),
            beside: None,
        }
    }

    fn press(step: Step, command: Command, control: Option<Control>) -> Self {
        Self {
            act: Act::Press(command),
            control,
            ..Self::wait(step)
        }
    }

    fn hold(step: Step, command: Command, control: Option<Control>) -> Self {
        Self {
            act: Act::Hold(command),
            control,
            ..Self::wait(step)
        }
    }

    fn because(mut self, obstacles: Vec<Obstacle>) -> Self {
        self.obstacles = obstacles;
        self
    }
}

impl Cab {
    /// The next thing to do. None without the vehicle.
    pub fn advise(&mut self, goal: Goal, fleet: &mut Fleet) -> Option<Advice> {
        let mut work = Work::begin(self, fleet)?;
        work.survey();
        Some(work.advise(goal))
    }
}

/// The steps in their order. Each gives an advice as long as it isn't done.
const PREPARATION: &[fn(&mut Work) -> Option<Advice>] = &[
    |work| work.watch(),
    |work| work.low_voltage(),
    |work| work.steam(),
    |work| work.seat(),
    |work| work.radio(),
    |work| work.diesel_pumps(),
    |work| work.early_breaker(),
    |work| work.pantographs(),
    |work| work.back_to_cab(),
    |work| work.direction(),
    |work| work.relays(),
    |work| work.breaker(),
    |work| work.converter(),
    |work| work.compressor(),
    |work| work.air(),
    |work| work.pantographs_on_main_air(),
    |work| work.back_to_cab(),
    |work| work.direction(),
    |work| work.blowers(),
    |work| work.brakes(),
    |work| work.doors(),
];

impl Work<'_> {
    fn advise(&mut self, goal: Goal) -> Advice {
        if self.controlled().body.damage.has(Damage::DERAILED) {
            return Advice::wait(Step::Stuck).because(vec![Obstacle::Derailed]);
        }
        if self.occupied().body.speed > MOVING {
            let advice = self.watch().or_else(|| self.run_with_steam());
            return advice.unwrap_or(Advice::wait(Step::Drive));
        }
        for step in PREPARATION {
            if let Some(advice) = step(self) {
                return advice;
            }
        }
        match goal {
            Goal::Ready => Advice::wait(Step::Ready),
            Goal::Moving => self.go(),
        }
    }

    /// The first of the controls which is in the cab, with the command a click on it gives.
    fn first_of(&self, controls: &[Control]) -> Option<(Control, Command)> {
        controls.iter().find_map(|control| {
            let [command, _] = commands_of(*control);
            let command = command.filter(|_| self.is_present(*control))?;
            Some((*control, command))
        })
    }

    /// Press the first of the controls there is, or the key where there is none.
    fn press_first(&self, step: Step, controls: &[Control], key: Command) -> Advice {
        match self.first_of(controls) {
            Some((control, command)) if self.has_to_be_held(control) => {
                Advice::hold(step, command, Some(control))
            }
            Some((control, command)) => Advice::press(step, command, Some(control)),
            None => Advice::press(step, key, None),
        }
    }

    /// A button which works only as long as it is held.
    fn has_to_be_held(&self, control: Control) -> bool {
        matches!(
            control,
            Control::FuelPumpSwitch
                | Control::OilPumpSwitch
                | Control::OilFuelPumpSwitch
                | Control::WaterPumpSwitch
                | Control::MotorBlowersFrontSwitch
                | Control::MotorBlowersRearSwitch
        ) && self.is_plain_push(control)
    }

    /// What can't wait: the devices which would stop the train.
    fn watch(&mut self) -> Option<Advice> {
        let state = self.occupied();
        let security = &state.security.protection.security;
        let is_separate = security.config().separate_acknowledge;
        let (vigilance, cab_signal) = (security.is_vigilance_blinking(), security.is_cab_signal_lit());
        // the button works with the reverser set, on a unit always
        let answers = self.is_unit() || state.controllers.direction != 0;
        if cab_signal && is_separate {
            let button = Some(Control::ShpResetButton).filter(|button| self.is_present(*button));
            return Some(Advice::press(
                Step::AnswerCabSignal,
                Command::CabSignalAcknowledge,
                button,
            ));
        }
        if (vigilance || cab_signal) && answers {
            let button = Some(Control::SecurityResetButton).filter(|button| self.is_present(*button));
            let step = if vigilance {
                Step::AnswerVigilance
            } else {
                Step::AnswerCabSignal
            };
            return Some(Advice::press(step, Command::AlerterAcknowledge, button));
        }
        let stops = state.security.protection.radio_stop_state().is_braking();
        if stops && state.body.speed < STANDING && state.cab.radio {
            let controls = [Control::RadioSwitch, Control::RadioOffSwitch];
            let advice = self.press_first(Step::EndRadioStop, &controls, Command::RadioToggle);
            return Some(advice.because(vec![Obstacle::RadioStop]));
        }
        None
    }

    fn low_voltage(&mut self) -> Option<Advice> {
        if self.occupied().electrics.low_voltage.is_available() {
            return None;
        }
        if self.occupied().cab.pullee_mode {
            return Some(Advice::wait(Step::Stuck).because(vec![Obstacle::HauledDead]));
        }
        if self.occupied().electrics.low_voltage.battery_on {
            // it is on, and its voltage comes with the next step
            return Some(Advice::wait(Step::SwitchBatteryOn));
        }
        if matches!(
            self.controlled_kind().engine(),
            EngineKind::WheelsDriven | EngineKind::SteamEngine
        ) {
            // the older ones have none, and do without
            return None;
        }
        let train = units::train(self.fleet, self.cab.vehicle, End::Front, Couplings::CONTROL);
        let has_battery = train.iter().any(|member| {
            let vehicle = self.fleet.vehicle(member.vehicle);
            vehicle.is_some_and(|vehicle| vehicle.definition().fiz.control.starts.battery != Start::Disabled)
        });
        if !has_battery {
            return Some(Advice::wait(Step::Stuck).because(vec![Obstacle::BatteryElsewhere]));
        }
        let controls = [Control::BatteryOnSwitch, Control::BatterySwitch];
        let mut advice = self.press_first(Step::SwitchBatteryOn, &controls, Command::BatteryEnable);
        let starts = &self.occupied_kind().fiz.control.starts;
        if starts.battery_button_impulse
            && starts.battery_button_held
            && let Act::Press(command) = advice.act
        {
            advice.act = Act::Hold(command);
        }
        Some(advice)
    }

    /// Somebody has to drive from a cab. The engine room may be needed first.
    fn seat(&mut self) -> Option<Advice> {
        let state = self.occupied();
        if self.is_engine_room() || state.cab.occupied == 0 || state.cab.active == state.cab.occupied {
            return None;
        }
        let controls = [Control::CabActivationSwitch];
        Some(self.press_first(Step::ActivateCab, &controls, Command::CabActivationEnable))
    }

    /// Only where the cab has a radio; nothing waits for it.
    fn radio(&mut self) -> Option<Advice> {
        if self.is_engine_room() {
            return None;
        }
        let cab = &self.occupied().cab;
        if !cab.radio_fuse {
            let controls = [Control::RadioFuseOnSwitch, Control::RadioFuseSwitch];
            return Some(self.press_first(Step::PutRadioFuseIn, &controls, Command::RadioFuseEnable));
        }
        let controls = [Control::RadioOnSwitch, Control::RadioSwitch];
        let has_radio = self.first_of(&controls).is_some();
        (!cab.radio && has_radio)
            .then(|| self.press_first(Step::SwitchRadioOn, &controls, Command::RadioEnable))
    }

    /// The oil, the warmth and the fuel of a diesel engine which doesn't run.
    fn diesel_pumps(&mut self) -> Option<Advice> {
        let state = self.controlled();
        let is_running = state.traction.main.line_breaker.closed || state.diesel.engine.startup_requested;
        if !self.is_diesel() || is_running {
            return None;
        }
        let starts = &self.controlled_kind().fiz.control.starts;
        let (oil, fuel) = (&state.diesel.oil_pump, &state.diesel.fuel_pump);
        if matches!(starts.oil_pump, Start::Manual | Start::Mixed) && !oil.active {
            let controls = [Control::OilPumpSwitch, Control::OilFuelPumpSwitch];
            return Some(self.press_first(Step::SwitchOilPumpOn, &controls, Command::OilPumpEnable));
        }
        if self.is_engine_cold() {
            return Some(self.warm_up());
        }
        if matches!(starts.fuel_pump, Start::Manual | Start::Mixed) && !fuel.active {
            let controls = [Control::FuelPumpSwitch, Control::OilFuelPumpSwitch];
            return Some(self.press_first(Step::SwitchFuelPumpOn, &controls, Command::FuelPumpEnable));
        }
        let least = self.controlled_kind().fiz.diesel.min_oil_pressure;
        (oil.active && oil.pressure < least)
            .then(|| Advice::wait(Step::WaitForOil).because(vec![Obstacle::NoOil]))
    }

    /// The heater, whose water has to flow first (`PrepareHeating`).
    fn warm_up(&mut self) -> Advice {
        let diesel = &self.controlled().diesel;
        let heater = &diesel.water_heater;
        if !diesel.water_pump_breaker {
            let controls = [Control::WaterPumpBreakerSwitch];
            return self.press_first(
                Step::CloseWaterPumpBreaker,
                &controls,
                Command::WaterPumpBreakerClose,
            );
        }
        if !diesel.water_pump.active {
            let controls = [Control::WaterPumpSwitch];
            return self.press_first(Step::SwitchWaterPumpOn, &controls, Command::WaterPumpEnable);
        }
        if !heater.breaker {
            let controls = [Control::WaterHeaterBreakerSwitch];
            return self.press_first(
                Step::CloseHeaterBreaker,
                &controls,
                Command::WaterHeaterBreakerClose,
            );
        }
        if !heater.enabled {
            let controls = [Control::WaterHeaterSwitch];
            return self.press_first(Step::SwitchHeaterOn, &controls, Command::WaterHeaterEnable);
        }
        if self.controlled_kind().fiz.diesel.heat.auxiliary_circuit && !diesel.water_circuits_link {
            let controls = [Control::WaterCircuitsLinkSwitch];
            return self.press_first(
                Step::LinkWaterCircuits,
                &controls,
                Command::WaterCircuitsLinkEnable,
            );
        }
        Advice::wait(Step::WaitForWarmth).because(vec![Obstacle::EngineCold])
    }

    /// Where the pantographs rise only through the closed line breaker, that comes first.
    fn early_breaker(&mut self) -> Option<Advice> {
        let is_first = self
            .controlled_kind()
            .fiz
            .control
            .starts
            .pantographs_require_line_breaker;
        if !is_first || self.controlled().traction.main.line_breaker.closed {
            return None;
        }
        self.back_to_cab()
            .or_else(|| self.direction())
            .or_else(|| self.relays())
            .or_else(|| self.breaker())
    }

    /// To another cab of the vehicle.
    fn walk(&self, step: Step, to: i32) -> Advice {
        let is_forward = to > self.occupied().cab.occupied;
        let command = if is_forward {
            Command::CabChangeForward
        } else {
            Command::CabChangeBackward
        };
        Advice::press(step, command, None)
    }

    /// Back from the engine room to the cab he came from.
    fn back_to_cab(&mut self) -> Option<Advice> {
        if !self.is_engine_room() {
            return None;
        }
        let cabs = &self.cab.kit.cabs;
        let to = match (&cabs.front, &cabs.rear) {
            (None, None) => return None,
            (None, Some(_)) => CabPlace::Rear,
            _ => CabPlace::Front,
        };
        Some(self.walk(Step::GoToCab, to.number()))
    }

    fn direction(&mut self) -> Option<Advice> {
        if self.occupied().controllers.direction != 0 {
            return None;
        }
        let kind = self.controlled_kind();
        if self.controlled().controllers.main > kind.fiz.control.max_direction_change_position {
            return Some(self.controller_down());
        }
        let controls = [Control::DirForwardButton, Control::DirKey];
        Some(self.press_first(Step::SetDirection, &controls, Command::ReverserIncrease))
    }

    fn master(&self) -> Option<Control> {
        [Control::MainCtrl, Control::JointCtrl]
            .into_iter()
            .find(|control| self.is_present(*control))
    }

    fn controller_down(&self) -> Advice {
        if self.controlled().controllers.second > 0 {
            let control = Some(Control::ScndCtrl).filter(|control| self.is_present(*control));
            return Advice::press(
                Step::PutControllersToZero,
                Command::SecondControllerDecrease,
                control,
            );
        }
        Advice::press(
            Step::PutControllersToZero,
            Command::MasterControllerDecrease,
            self.master(),
        )
    }

    fn relays(&mut self) -> Option<Advice> {
        let state = self.controlled();
        let starts = &self.controlled_kind().fiz.control.starts;
        let converter = &state.electrics.converter;
        if self.cab.consist.converter_overloaded
            && converter.overloaded
            && !starts.converter_overload_with_line_breaker
        {
            if self.occupied().electrics.converter.allowed || converter.allowed {
                let controls = [Control::ConverterOffSwitch, Control::ConverterSwitch];
                return Some(self.press_first(
                    Step::SwitchConverterOff,
                    &controls,
                    Command::ConverterDisable,
                ));
            }
            if starts.converter_overload_relay == Start::Manual {
                let buttons = self.reset_buttons(Relays::CONVERTER_PRIMARY, Control::ConverterFuseButton);
                let key = Command::ConverterOverloadRelayReset;
                return Some(self.press_first(Step::ResetConverterRelay, &buttons, key));
            }
        }
        let is_ground = !state.traction.main.relays.ground_holds;
        if !(is_ground || state.traction.fuse_blown) {
            return None;
        }
        if !self.is_without_power() {
            return Some(self.controller_down());
        }
        let relay = if is_ground {
            Relays::MAIN_GROUND
        } else {
            Relays::MOTOR_OVERLOAD
        };
        let buttons = self.reset_buttons(relay, Control::FuseButton);
        Some(self.press_first(Step::ResetMotorRelays, &buttons, Command::MotorOverloadRelayReset))
    }

    /// The controllers stand where the motors get nothing.
    pub(super) fn is_without_power(&self) -> bool {
        let (kind, state) = (self.controlled_kind(), self.controlled());
        positions::is_no_power(kind, state)
            && (state.controllers.second == 0 || kind.engine() == EngineKind::ElectricInductionMotor)
    }

    /// The button of a relay, or those with a freely chosen meaning which reset it.
    fn reset_buttons(&self, relay: Relays, own: Control) -> Vec<Control> {
        let meanings = &self.occupied_kind().fiz.control.switches.reset_buttons;
        let others = (0_u8..)
            .zip(meanings)
            .filter(|(_, relays)| Relays((**relays & 0xff) as u8).has(relay));
        std::iter::once(own)
            .chain(others.map(|(number, _)| Control::RelayResetButton(number)))
            .collect()
    }

    fn breaker(&mut self) -> Option<Advice> {
        if self.steam_engine().is_some() {
            // nobody's hand: it is open as long as there is steam
            return None;
        }
        let state = self.controlled();
        if state.traction.main.line_breaker.closed {
            return None;
        }
        let is_diesel = self.is_diesel();
        if state.diesel.engine.startup_requested {
            return Some(Advice::wait(Step::WaitForEngine));
        }
        if self.cab.breaker == BreakerControl::Closing {
            return Some(Advice::wait(Step::LetGoOfLineBreaker));
        }
        if !self.is_without_power() && !self.is_idling() {
            return Some(self.controller_down());
        }
        let (kind, state) = (self.controlled_kind(), self.controlled());
        let has_fuel = kind.engine() != EngineKind::DieselEngine
            || rows::resistors(kind, state.controllers.main).resistance != 0.0;
        if !has_fuel {
            let command = Command::MasterControllerIncrease;
            return Some(Advice::press(Step::SetIdle, command, self.master()));
        }
        if is_hold_coil_lever(&self.cab.panel) && cuts_off(self.target(Control::MainOffButton)) {
            let lever = Some(Control::MainOffButton);
            return Some(Advice::press(Step::FeedHoldCoil, Command::LineBreakerOpen, lever));
        }
        let breaker = &self.controlled().traction.main.line_breaker;
        if !is_main_circuit_initialised(breaker) {
            return Some(Advice::wait(Step::WaitForMainCircuit).because(self.breaker_obstacles()));
        }
        let step = if is_diesel {
            Step::StartEngine
        } else {
            Step::CloseLineBreaker
        };
        let obstacles = self.breaker_obstacles();
        let starts_itself = self.controlled_kind().fiz.control.starts.line_breaker != Start::Manual;
        if starts_itself {
            return Some(Advice::wait(step).because(obstacles));
        }
        let controls = [Control::MainOnButton, Control::MainSwitch, Control::IgnitionKey];
        let found = controls.into_iter().find(|control| self.is_present(*control));
        let is_lever = found == Some(Control::MainSwitch)
            && self
                .gauge(Control::MainSwitch)
                .is_some_and(|gauge| gauge.kind() == ControlType::Toggle);
        if is_lever && self.target(Control::MainSwitch) > 0.5 && self.can_close_breaker() {
            // the lever is on, and the breaker follows after its delay
            return Some(Advice {
                control: found,
                ..Advice::wait(step)
            });
        }
        let command = if found == Some(Control::MainSwitch) && !is_lever {
            Command::LineBreakerToggle
        } else {
            Command::LineBreakerClose
        };
        Some(Advice::hold(step, command, found).because(obstacles))
    }

    /// The controller of a diesel engine stands where that gets fuel to idle with.
    fn is_idling(&self) -> bool {
        let (kind, state) = (self.controlled_kind(), self.controlled());
        kind.engine() == EngineKind::DieselEngine
            && rows::resistors(kind, state.controllers.main).resistance != 0.0
            && (positions::is_no_power(kind, state)
                || positions::power_position(kind, state) <= self.idle_position())
    }

    /// The first position which gives a diesel engine fuel: it starts at no other.
    fn idle_position(&self) -> i32 {
        let kind = self.controlled_kind();
        let first = (0..=kind.fiz.control.main_positions)
            .find(|position| rows::resistors(kind, *position).resistance != 0.0);
        first.unwrap_or(0).saturating_sub(positions::no_power(kind))
    }

    fn converter(&mut self) -> Option<Advice> {
        let consist = &self.cab.consist;
        if !consist.has_converter || consist.converter_enabled {
            return None;
        }
        let converter = &self.occupied().electrics.converter;
        if !converter.allowed_locally && self.is_present(Control::ConverterLocalSwitch) {
            let control = Some(Control::ConverterLocalSwitch);
            let step = Step::SwitchLocalConverterOn;
            return Some(Advice::press(step, Command::ConverterToggleLocal, control));
        }
        let controls = [Control::ConverterSwitch];
        Some(self.press_first(Step::SwitchConverterOn, &controls, Command::ConverterEnable))
    }

    fn compressor(&mut self) -> Option<Advice> {
        let consist = &self.cab.consist;
        if !consist.has_compressor || consist.compressor_enabled {
            return None;
        }
        let supply = self.controlled_kind().fiz.air.compressor.supply;
        let runs = self.controlled().electrics.converter.running;
        let has_run = self.cab.helpers.converter_time >= CONVERTER_RELAY_TIME;
        if consist.has_converter
            && !self.is_diesel()
            && supply == CompressorSupply::ConverterManual
            && !(runs && has_run)
        {
            return Some(Advice::wait(Step::WaitForConverter));
        }
        let controls = [Control::CompressorSwitch];
        Some(self.press_first(Step::SwitchCompressorOn, &controls, Command::CompressorEnable))
    }

    fn air(&mut self) -> Option<Advice> {
        let volume = self.controlled_kind().fiz.air.main_reservoir_volume;
        let is_low = volume > 0.0 && self.controlled().air.main_pipe.pressure < ENOUGH_AIR;
        is_low.then(|| Advice::wait(Step::WaitForAir).because(vec![Obstacle::NoAir]))
    }

    fn blowers(&mut self) -> Option<Advice> {
        let kind = self.controlled_kind();
        if kind.fiz.engine.motor_blowers.speed == 0.0
            || kind.fiz.control.starts.motor_blowers != Start::Manual
        {
            return None;
        }
        let blowers = &self.controlled().traction.blowers;
        let (_, control, key) = [
            (
                End::Front,
                Control::MotorBlowersFrontSwitch,
                Command::MotorBlowersToggleFront,
            ),
            (
                End::Rear,
                Control::MotorBlowersRearSwitch,
                Command::MotorBlowersToggleRear,
            ),
        ]
        .into_iter()
        .find(|(end, control, _)| {
            !blowers[*end].active && !blowers[*end].enabled && self.is_present(*control)
        })?;
        Some(self.press_first(Step::SwitchBlowersOn, &[control], key))
    }

    /// The doors the driver closes.
    fn doors(&mut self) -> Option<Advice> {
        let control = self.occupied_kind().fiz.doors.close_control;
        let open = Side::BOTH
            .into_iter()
            .find(|side| self.cab.consist.doors_open[*side])?;
        if !matches!(control, DoorControl::Driver | DoorControl::Mixed) {
            return None;
        }
        let own = if open == self.left() {
            [
                Control::DoorAllOffSwitch,
                Control::DoorLeftOffSwitch,
                Control::DoorLeftSwitch,
            ]
        } else {
            [
                Control::DoorAllOffSwitch,
                Control::DoorRightOffSwitch,
                Control::DoorRightSwitch,
            ]
        };
        self.first_of(&own)
            .map(|(control, command)| Advice::press(Step::CloseDoors, command, Some(control)))
    }

    /// Everything is ready: the last brake off, and power.
    fn go(&mut self) -> Advice {
        let brakes = &self.occupied().air.brakes;
        if brakes.levers.independent > 0.0 {
            let control = [Control::LocalBrake, Control::JointCtrl]
                .into_iter()
                .find(|control| self.is_present(*control));
            let key = Command::IndependentBrakeDecreaseFast;
            return Advice::press(Step::ReleaseLocomotiveBrake, key, control);
        }
        let is_full =
            self.occupied().air.brake_pipe.pressure > self.occupied().individual.pipe_high_pressure - 0.1;
        if brakes.cylinder_pressure > RELEASED && is_full && self.is_present(Control::ReleaserButton) {
            let control = Some(Control::ReleaserButton);
            return Advice::hold(Step::UseReleaser, Command::IndependentBrakeBailOff, control);
        }
        // the cylinders of a modern unit keep it standing by themselves until it is given power
        let holds_itself = is_full
            && self.occupied_kind().is_multiple_unit()
            && self.has_joint_demand()
            && !brakes.spring.active;
        let is_held =
            brakes.cylinder_pressure > RELEASED || brakes.spring.active || self.braked_vehicles() > 0;
        if is_held && !holds_itself {
            let obstacles = self.brake_obstacles();
            return Advice::wait(Step::WaitForBrakes).because(obstacles);
        }
        if self.controlled().traction.main.contactors.forced_open {
            let controls = [Control::StlinOffButton];
            return self.press_first(Step::ReleaseContactors, &controls, Command::MotorConnectorsClose);
        }
        if let Some(advice) = self.gear() {
            return advice;
        }
        let state = self.controlled();
        let pulls = state.body.smooth_acceleration.abs() > PULLS_WELL;
        let was_given = positions::power_position(self.controlled_kind(), state) > 0;
        // each step of the controller keeps the line contactors open for a while
        let contactors = &state.traction.main.contactors;
        let is_series = self.controlled_kind().engine() == EngineKind::ElectricSeriesMotor;
        let since_contactors = if is_series {
            contactors.since_switch
        } else {
            PATIENCE
        };
        let since = state.body.since_switching.min(since_contactors);
        let is_settling = was_given && since < PATIENCE;
        if let Some(advice) = self.start_with_steam(pulls, is_settling) {
            return advice;
        }
        let state = self.controlled();
        let contactors = &state.traction.main.contactors;
        // open though they were given their time: more of the controller wouldn't close them
        let is_open = was_given
            && is_series
            && !contactors.closed
            && !connectors::is_under_line_contactors_position(self.controlled_kind(), state);
        let is_highest = positions::is_max_power(self.controlled_kind(), state);
        if self.is_current_high() || pulls || is_settling || is_open || is_highest {
            let is_stuck = !pulls && !is_settling && (is_highest || is_open);
            let obstacles = if is_stuck {
                self.traction_obstacles()
            } else {
                Vec::new()
            };
            return Advice {
                control: self.master(),
                ..Advice::wait(Step::WaitForMovement)
            }
            .because(obstacles);
        }
        let obstacles = if was_given {
            self.traction_obstacles()
        } else {
            Vec::new()
        };
        Advice::press(Step::GivePower, Command::MasterControllerIncrease, self.master()).because(obstacles)
    }

    /// One demand drives and brakes, and the brakes of the train are worked out from it.
    fn has_joint_demand(&self) -> bool {
        let kind = self.controlled_kind();
        kind.engine() == EngineKind::ElectricInductionMotor
            || kind.fiz.control.eim_controller != EimController::Direct
    }

    /// A gearbox shifted by hand which stands in neutral.
    fn gear(&mut self) -> Option<Advice> {
        let (kind, state) = (self.controlled_kind(), self.controlled());
        let second = state.controllers.second;
        let is_by_hand = kind.engine() == EngineKind::DieselEngine
            && kind.fiz.control.eim_controller == EimController::Direct
            && second < kind.fiz.control.second_positions;
        let row = rows::motor(kind, second);
        if !is_by_hand || row.auto_switch || row.m_isat != 0.0 {
            return None;
        }
        let control = Some(Control::ScndCtrl).filter(|control| self.is_present(*control));
        Some(Advice::press(
            Step::SelectGear,
            Command::SecondControllerIncrease,
            control,
        ))
    }
}

#[cfg(test)]
mod tests;
