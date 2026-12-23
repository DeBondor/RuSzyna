// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ai/engine.cpp (PrepareEngine, PrepareHeating, PrepareDirection), application/driverhints.cpp
//! The assistant: from the real state of the vehicle it names the next thing to do to get it ready and moving.
//!
//! The order is that of the driver of the program, who gets every vehicle ready, and the conditions a step is over at are those of
//! his hints. He works the devices directly, though, and a person has the controls of a cab: so each step looks for the control
//! which does it, in this cab or in the engine room, and a button may have to be held.

use rsz_core::End;
use rsz_input::{Command, cab_control};
use rsz_physics::Fleet;
use rsz_physics::controllers::{positions, rows};
use rsz_physics::electrics::main_switch::is_main_circuit_initialised;
use rsz_physics::electrics::sources::genset_selected;
use rsz_physics::types::{Damage, Relays, Side};
use rsz_vehicle_def::cab::{CabPlace, Control, ControlType};
use rsz_vehicle_def::fiz::{CompressorSupply, DoorControl, EngineKind, LocalBrakeKind, Start};

use super::obstacles::{ENOUGH_AIR, RELEASED};
use super::steps::{Obstacle, Step};
use crate::cab::{BreakerControl, Cab};
use crate::commands::{cuts_off, is_hold_coil_lever};
use crate::units::has_pantographs;
use crate::update::CONVERTER_RELAY_TIME;
use crate::work::Work;

/// The small compressor may stop at this pressure \[bar\]: it wouldn't start over 4.8.
const PUMPED: f64 = 4.6;
/// The air of the main pipe \[bar\] the pantographs can be fed with again.
const FEEDS_PANTOGRAPHS: f64 = 4.3;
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
}

impl Advice {
    fn wait(step: Step) -> Self {
        Self {
            step,
            act: Act::Wait,
            control: None,
            obstacles: Vec::new(),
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
            return self.watch().unwrap_or(Advice::wait(Step::Drive));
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
            let [command, _] = cab_control(&control.key())?;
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

    fn pantographs(&mut self) -> Option<Advice> {
        let vehicle = self.vehicle(self.cab.units.pantographs);
        if !has_pantographs(vehicle) || genset_selected(self.controlled()) || self.has_wire_voltage() {
            return None;
        }
        self.pantograph_air()
            .or_else(|| self.pantograph_valves())
            .or_else(|| {
                let is_up = self
                    .collecting()
                    .electrics
                    .pantographs
                    .0
                    .iter()
                    .any(|pantograph| pantograph.active);
                let reason = if is_up {
                    Obstacle::DeadWire
                } else {
                    Obstacle::NoHighVoltage
                };
                Some(Advice::wait(Step::WaitForVoltage).because(vec![reason]))
            })
    }

    /// A device of the engine room which the cab may have too: where it is worked.
    fn in_engine_room(&mut self, control: Control) -> Result<(), Advice> {
        let is_here = self.is_present(control)
            || (self.cab.units.occupied == self.cab.units.pantographs && self.is_engine_room());
        if is_here {
            return Ok(());
        }
        let cabs = &self.cab.kit.cabs;
        // a unit has these devices in its motor car, and the keys don't reach there
        if cabs.middle.is_none() || self.cab.units.occupied != self.cab.units.pantographs {
            return Err(Advice::wait(Step::Stuck).because(vec![Obstacle::NoPantographAir]));
        }
        Err(self.walk(Step::GoToEngineRoom, 0))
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

    fn pantograph_air(&mut self) -> Option<Advice> {
        let air = &self.collecting().electrics.pantograph_air;
        let target = if air.compressor_running {
            PUMPED
        } else {
            self.least_pantograph_air()
        };
        if air.pressure >= target {
            return None;
        }
        let kind = self.vehicle(self.cab.units.pantographs).definition();
        let starts = &kind.fiz.control.starts;
        let is_joined = air.connected_to_main && !starts.pantograph_auto_valve;
        if is_joined {
            if let Err(advice) = self.in_engine_room(Control::PantCompressorValveSwitch) {
                return Some(advice);
            }
            let control =
                Some(Control::PantCompressorValveSwitch).filter(|control| self.is_present(*control));
            return Some(Advice::press(
                Step::SetPantographsToSmallCompressor,
                Command::PantographCompressorValveDisable,
                control,
            ));
        }
        if let Err(advice) = self.in_engine_room(Control::PantCompressorSwitch) {
            return Some(advice);
        }
        let control = Some(Control::PantCompressorSwitch).filter(|control| self.is_present(*control));
        Some(Advice::hold(
            Step::PumpPantographs,
            Command::PantographCompressorActivate,
            control,
        ))
    }

    fn pantograph_valves(&mut self) -> Option<Advice> {
        let electrics = &self.collecting().electrics;
        let kind = self.vehicle(self.cab.units.pantographs).definition();
        let starts = &kind.fiz.control.starts;
        if electrics.pantograph_circuit.all_down {
            let controls = [Control::PantAllOffSwitch];
            return Some(self.press_first(Step::OpenPantographValve, &controls, Command::PantographLowerAll));
        }
        if !electrics.pantograph_air.valve.active && starts.pantograph_ep_valve.start == Start::Manual {
            let controls = [Control::PantSelectedSwitch];
            return Some(self.press_first(
                Step::OpenPantographValve,
                &controls,
                Command::PantographRaiseSelected,
            ));
        }
        let is_open = electrics
            .pantographs
            .0
            .iter()
            .any(|pantograph| pantograph.valve.active);
        if is_open || starts.pantograph_valve.start != Start::Manual {
            return None;
        }
        // the one behind the cab, unless the vehicle hasn't got it
        let layout = kind
            .fiz
            .power
            .engine
            .collector()
            .map_or(0, |collector| collector.layout);
        let behind = if self.occupied().cab.active < 0 {
            End::Front
        } else {
            End::Rear
        };
        let has = |end: End| layout & (1 << end.index()) != 0;
        let end = if has(behind) { behind } else { behind.other() };
        if self.has(Control::PantSelectSwitch) {
            return Some(self.select_pantograph(end));
        }
        let (control, key) = match end {
            End::Front => (Control::PantFrontSwitch, Command::PantographToggleFront),
            End::Rear => (Control::PantRearSwitch, Command::PantographToggleRear),
        };
        if self.is_engine_room() || self.is_present(control) {
            let control = Some(control).filter(|control| self.is_present(*control));
            return Some(Advice::press(Step::RaisePantograph, key, control));
        }
        Some(self.walk(Step::GoToEngineRoom, 0))
    }

    /// With a selector: to a preset which raises the pantograph, and that carried out.
    fn select_pantograph(&self, end: End) -> Advice {
        let presets = self
            .occupied_kind()
            .fiz
            .control
            .switches
            .pantograph_presets
            .as_bytes();
        let bit = if end == self.end() { 1 } else { 2 };
        let raises = |digit: &u8| digit.wrapping_sub(b'0') & bit != 0;
        let now = usize::try_from(self.cab.pantograph_presets[self.end()]).unwrap_or(0);
        let wanted = presets
            .iter()
            .position(raises)
            .or_else(|| presets.iter().position(|digit| *digit != b'0'));
        let selector = Some(Control::PantSelectSwitch).filter(|control| self.is_present(*control));
        match wanted {
            Some(wanted) if !presets.get(now).is_some_and(raises) && wanted != now => {
                let command = if wanted > now {
                    Command::PantographSelectNext
                } else {
                    Command::PantographSelectPrevious
                };
                Advice::press(Step::RaisePantograph, command, selector)
            }
            // the preset is right, and is carried out by its button, or by the switch of the common valve
            _ => {
                let controls = [Control::PantValvesUpdateButton, Control::PantValvesSwitch];
                self.press_first(Step::RaisePantograph, &controls, Command::PantographValvesUpdate)
            }
        }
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
        let needs_fuel = self.controlled_kind().engine() == EngineKind::DieselEngine;
        if needs_fuel && !self.is_idling() {
            let command = Command::MasterControllerIncrease;
            return Some(Advice::press(Step::SetIdle, command, self.master()));
        }
        if is_hold_coil_lever(&self.cab.panel) && cuts_off(self.target(Control::MainOffButton)) {
            let lever = Some(Control::MainOffButton);
            return Some(Advice::press(Step::FeedHoldCoil, Command::LineBreakerOpen, lever));
        }
        let breaker = &self.controlled().traction.main.line_breaker;
        if !is_main_circuit_initialised(breaker) {
            return Some(Advice::wait(Step::WaitForMainCircuit).because(vec![Obstacle::MainCircuitNotReady]));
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
            && rows::resistors(kind, state.controllers.main).motors > 0
            && positions::power_position(kind, state) <= self.idle_position()
    }

    /// The first position with a clutch, of a diesel engine.
    fn idle_position(&self) -> i32 {
        let kind = self.controlled_kind();
        let first = (0..=kind.fiz.control.main_positions)
            .find(|position| rows::resistors(kind, *position).motors > 0);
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

    /// The cock of the pantographs back to the main reservoir, once that is full.
    fn pantographs_on_main_air(&mut self) -> Option<Advice> {
        let vehicle = self.vehicle(self.cab.units.pantographs);
        let is_automatic = vehicle.definition().fiz.control.starts.pantograph_auto_valve;
        let is_joined = vehicle.state.electrics.pantograph_air.connected_to_main;
        let has_air = vehicle.state.air.main_pipe.pressure > FEEDS_PANTOGRAPHS;
        if !has_pantographs(vehicle) || is_automatic || is_joined || !has_air {
            return None;
        }
        if let Err(advice) = self.in_engine_room(Control::PantCompressorValveSwitch) {
            return Some(advice).filter(|advice| advice.step != Step::Stuck);
        }
        let control = Some(Control::PantCompressorValveSwitch).filter(|control| self.is_present(*control));
        Some(Advice::press(
            Step::SetPantographsToMainReservoir,
            Command::PantographCompressorValveEnable,
            control,
        ))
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

    fn brakes(&mut self) -> Option<Advice> {
        use rsz_brakes::{HandleKind, HandlePosition};
        let has_handle = self.occupied_kind().brakes.handle != HandleKind::NoHandle;
        let state = self.occupied();
        let brakes = &state.air.brakes;
        if brakes.alarm_chain {
            let controls = [Control::AlarmChain];
            return Some(self.press_first(Step::PutAlarmChainBack, &controls, Command::AlarmChainDisable));
        }
        if self.is_unit() && !brakes.ep_fuse {
            let controls = [Control::EpBrakeButton];
            return Some(self.press_first(Step::SwitchEpBrakeOn, &controls, Command::EpBrakeControlToggle));
        }
        // the brake of the locomotive holds the train while the others are released
        let has_local = self.occupied_kind().fiz.brakes.local == LocalBrakeKind::Pneumatic;
        let running = brakes.handle.position(HandlePosition::Running);
        let is_braked = (has_handle && (brakes.levers.handle_smooth - running).abs() > 0.2)
            || brakes.spring.activate
            || brakes.levers.hand_brake > 0;
        let local = [Control::LocalBrake, Control::JointCtrl]
            .into_iter()
            .find(|control| self.is_present(*control));
        if has_local && !self.is_unit() && is_braked && brakes.levers.independent < 0.5 && local.is_some()
        {
            let key = Command::IndependentBrakeIncreaseFast;
            return Some(Advice::press(Step::ApplyLocomotiveBrake, key, local));
        }
        if has_handle {
            let unlock = self.occupied_kind().fiz.brakes.pipe_lock.unlock_position;
            if brakes.pipe_lock.locked && (brakes.levers.handle_smooth - unlock).abs() > 0.1 && unlock > -3.0
            {
                let control = Some(Control::BrakeCtrl).filter(|control| self.is_present(*control));
                let command = if unlock < 0.0 {
                    Command::TrainBrakeCharging
                } else {
                    Command::TrainBrakeRelease
                };
                return Some(Advice::hold(Step::UnlockBrakePipe, command, control));
            }
            if !brakes.pipe_lock.locked && (brakes.levers.handle_smooth - running).abs() > 0.2 {
                let control = Some(Control::BrakeCtrl).filter(|control| self.is_present(*control));
                let command = handle_command(running);
                return Some(Advice::press(Step::ReleaseTrainBrake, command, control));
            }
        }
        if brakes.spring.activate {
            let controls = [Control::SpringBrakeOffButton, Control::SpringBrakeToggleButton];
            return Some(self.press_first(Step::ReleaseParkingBrake, &controls, Command::SpringBrakeDisable));
        }
        if brakes.levers.hand_brake > 0 {
            // its control is turned back with the right button
            let control = Some(Control::ManualBrake).filter(|control| self.is_present(*control));
            return Some(Advice::press(
                Step::ReleaseHandBrake,
                Command::ManualBrakeDecrease,
                control,
            ));
        }
        let pipe = state.air.brake_pipe.pressure;
        let full = state.individual.pipe_high_pressure;
        (has_handle && pipe < full - 0.5)
            .then(|| Advice::wait(Step::WaitForBrakes).because(vec![Obstacle::BrakesOn]))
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
        if brakes.cylinder_pressure > RELEASED || brakes.spring.active || self.braked_vehicles() > 0 {
            let mut obstacles = self.traction_obstacles();
            obstacles.retain(|obstacle| {
                matches!(
                    obstacle,
                    Obstacle::BrakesOn
                        | Obstacle::ParkingBrake
                        | Obstacle::OtherVehicleBrakes
                        | Obstacle::VigilanceBrakes
                        | Obstacle::RadioStop
                        | Obstacle::BrakePipeLocked
                )
            });
            return Advice::wait(Step::WaitForBrakes).because(obstacles);
        }
        if self.controlled().traction.main.contactors.forced_open {
            let controls = [Control::StlinOffButton];
            return self.press_first(Step::ReleaseContactors, &controls, Command::MotorConnectorsClose);
        }
        let state = self.controlled();
        let pulls = state.body.smooth_acceleration.abs() > PULLS_WELL;
        let was_given = positions::power_position(self.controlled_kind(), state) > 0;
        let is_settling = was_given && state.body.since_switching < PATIENCE;
        let is_highest = positions::is_max_power(self.controlled_kind(), state);
        if self.is_current_high() || pulls || is_settling || is_highest {
            let obstacles = if is_highest && !pulls {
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
}

/// The key which puts the handle of the brake where it runs: at 0 or nearly for all of the valves.
fn handle_command(running: f64) -> Command {
    if running < -0.5 {
        Command::TrainBrakeCharging
    } else {
        Command::TrainBrakeRelease
    }
}

#[cfg(test)]
mod tests;
