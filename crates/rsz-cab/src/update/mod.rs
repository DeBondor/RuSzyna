// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/update.cpp
//! A frame of the cab: what works by itself as long as a control is held, then the meters, the lamps, the controls and the sounds,
//! in the order of the original.

mod gauges;
mod lamps;
mod sounds;
mod steam;

use rsz_core::End;
use rsz_physics::electrics;
use rsz_physics::traction::gauges::{show_current, show_engine_rotation};
use rsz_physics::types::{Scope, Side};
use rsz_physics::{Fleet, VehicleCommand as V};
use rsz_vehicle::world::network::Heard;
use rsz_vehicle_def::cab::Control;
use rsz_vehicle_def::fiz::{BrakeSystem, CompressorSupply, EngineKind, Start, TrainKind};
use rsz_vehicle_def::mmd::SoundSlot;

use crate::cab::{BreakerControl, Cab, Receiver};
use crate::commands::{BASE_RETURN_DELAY, cuts_off, finish_closing, is_hold_coil_lever, update_remote};
use crate::sound::SoundSource;
use crate::units::{cable, has_automatic_compressor};
use crate::work::Work;

/// How long a converter has to run before the compressor may start, or its overload relay trips \[s\]
/// (`fConverterPrzekaznik`).
pub(crate) const CONVERTER_RELAY_TIME: f32 = 1.5;
/// A control which goes further than this is held down.
const HELD: f32 = 0.95;
/// The clockwork of the speedometer is wound up to this.
const FULLY_WOUND: f64 = 3.0;
/// The speed of the rim of a wheel \[km/h\] for one revolution a second and a metre of its diameter (pi * 3.6).
const RIM_SPEED: f64 = 11.31;

/// What the cab has to know of the world in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surroundings {
    /// The hour, 0 to 23.
    pub hour: u8,
    /// The minute.
    pub minute: u8,
    /// The second.
    pub second: u8,
    /// The part of the second gone \[s\].
    pub part_of_second: f64,
    /// It rains, or it doesn't: how hard, 0 to 1.
    pub rain: f64,
    /// The clouds, 0 to 2: over 1 they mean rain.
    pub overcast: f64,
    /// Whoever listens is out of the cab, so the sounds of riding in it aren't heard.
    pub is_listener_outside: bool,
    /// A window of the cab is open: outside is heard instead of them.
    pub is_window_open: bool,
    /// How much the bogies sway, 0 to 1 (`IsHunting`, `HuntingShake`).
    pub hunting: f64,
    /// The quality of the track, 20 for the usual one.
    pub track_quality: i32,
    /// A message is played on the channel of the radio.
    pub is_radio_speaking: bool,
    /// What the helper's signal shows (`Helper`).
    pub helper: f32,
    /// The first station of the broadcast receiver \[MHz\].
    pub first_station: Option<f32>,
    /// What is heard of the devices of the vehicle, told by the machine which moves it. None: they work here and tell it themselves.
    pub heard: Option<Heard>,
}

impl Default for Surroundings {
    fn default() -> Self {
        Self {
            hour: 12,
            minute: 0,
            second: 0,
            part_of_second: 0.0,
            rain: 0.0,
            overcast: 0.0,
            is_listener_outside: false,
            is_window_open: false,
            hunting: 0.0,
            track_quality: 20,
            is_radio_speaking: false,
            helper: 0.0,
            first_station: None,
            heard: None,
        }
    }
}

impl Surroundings {
    /// Lamps which blink by the clock are lit.
    pub(crate) fn blinks(&self) -> bool {
        self.second.is_multiple_of(2)
    }
}

impl Cab {
    /// The cab goes on for a frame of so many seconds. To be called before the physics of the frame, with the vehicles as the last
    /// one left them.
    pub fn update(&mut self, fleet: &mut Fleet, around: &Surroundings, dt: f64) {
        let dt = if dt.is_finite() { dt.clamp(0.0, 10.0) } else { 0.0 };
        self.go_on(dt, fleet);
        let Some(mut work) = Work::begin(self, fleet) else {
            return;
        };
        work.survey();
        work.update_breaker(dt);
        update_remote(&mut work, dt);
        work.update_timers(dt);
        work.follow_occupied();
        work.return_master_controller(dt);
        work.update_tachometer(around, dt);
        work.update_meters();
        work.update_converter_overload(dt);
        work.update_lamps(around, dt);
        work.update_gauges(around, dt);
        work.hold_anti_slip();
        work.update_receiver(around, dt);
        work.hear_direction_relays();
        work.update_sounds(around, dt);
        work.cab.update_screens(dt);
    }

    /// The vehicle ran so many metres along the track, in the way its front looks: the counter of the length of the train goes on.
    pub fn add_distance(&mut self, distance: f64, fleet: &Fleet) {
        let Some(vehicle) = fleet.vehicle(self.vehicle) else {
            return;
        };
        let has_power = vehicle.state.electrics.low_voltage.is_available();
        if self.distance_counter >= 0.0 && has_power {
            self.distance_counter += (distance * f64::from(vehicle.state.cab.occupied)) as f32;
        } else {
            self.distance_counter = -1.0;
        }
    }
}

impl Work<'_> {
    fn is_held(&self, control: Control) -> bool {
        self.target(control) > HELD
    }

    /// The state of the line breaker the cab keeps goes along with the vehicle and with the controls held
    /// (`updateLineBreakerState`).
    fn update_breaker(&mut self, dt: f64) {
        let state = self.controlled();
        let is_closed = state.traction.main.line_breaker.closed;
        let starts = state.diesel.engine.startup_requested;
        // somebody else closed it, or it was knocked out
        if self.cab.breaker == BreakerControl::Open && is_closed {
            self.cab.breaker = BreakerControl::Closed;
        }
        if self.cab.breaker == BreakerControl::Closed && !(is_closed || starts) {
            self.cab.breaker = BreakerControl::Open;
        }
        if is_hold_coil_lever(&self.cab.panel) && cuts_off(self.target(Control::MainOffButton)) {
            if is_closed {
                // closed by the program or over the cable with the lever off: it goes back to match
                self.set(Control::MainOffButton, 0.0);
            } else if self.cab.breaker == BreakerControl::Closing {
                self.cab.breaker = BreakerControl::Open;
            }
        }
        let is_closing = (self.is_present(Control::MainSwitch) && self.is_held(Control::MainSwitch))
            || (self.is_present(Control::MainOnButton) && self.is_held(Control::MainOnButton))
            || self.is_held(Control::IgnitionKey) && !self.cab.helpers.key_by_itself;
        if !is_closing {
            self.cab.helpers.main_relay_time = 0.0;
        } else if self.can_close_breaker() {
            self.cab.helpers.main_relay_time += dt as f32;
        }
        if self.is_held(Control::MainOffButton) {
            self.cab.helpers.main_relay_time = 0.0;
        }
        let delay =
            rsz_physics::controllers::positions::delays(self.controlled_kind(), self.controlled()).initial;
        if self.cab.breaker == BreakerControl::Open && f64::from(self.cab.helpers.main_relay_time) > delay {
            self.cab.breaker = BreakerControl::Closing;
        }
        // the button of an electric locomotive closes it as it is let go, everything else at once
        let on_release = self.is_present(Control::MainOnButton)
            && self.controlled_kind().engine() == EngineKind::ElectricSeriesMotor;
        if self.cab.breaker == BreakerControl::Closing && !on_release {
            finish_closing(self);
        }
    }

    /// Whether the line breaker would close (`MainSwitchCheck`).
    pub(crate) fn can_close_breaker(&mut self) -> bool {
        let id = self.cab.units.controlled;
        self.fleet
            .with_turn(id, electrics::main_switch::main_switch_check)
            == Some(true)
    }

    fn update_timers(&mut self, dt: f64) {
        let dt = dt as f32;
        for side in Side::BOTH {
            let timer = &mut self.cab.helpers.door_permit_timers[side];
            if *timer >= 0.0 {
                *timer -= dt;
                if *timer < 0.0 {
                    self.tell_occupied(V::OperateDoors {
                        side,
                        open: true,
                        scope: Scope::Consist,
                    });
                }
            }
        }
        for timer in [
            &mut self.cab.helpers.length_timer,
            &mut self.cab.helpers.battery.timer,
        ] {
            if *timer >= 0.0 {
                *timer -= dt;
                if *timer < 0.0 {
                    *timer = -1.0;
                }
            }
        }
    }

    /// A controller which goes back by itself to where its switch group is, once it is let go (`returnMasterController`).
    fn return_master_controller(&mut self, dt: f64) {
        let kind = self.occupied_kind();
        let returns =
            matches!(kind.train_kind(), TrainKind::Et40 | TrainKind::Ep05) || kind.fiz.control.camshaft;
        if !returns || !self.is_person() || self.cab.helpers.master_in_use {
            return;
        }
        self.cab.helpers.master_return_delay -= dt as f32;
        if self.cab.helpers.master_return_delay < 0.0 {
            self.cab.helpers.master_return_delay = BASE_RETURN_DELAY;
            let controllers = &self.occupied().controllers;
            match controllers.main.cmp(&controllers.main_actual) {
                std::cmp::Ordering::Greater => {
                    self.tell_occupied(V::DecMainCtrl { speed: 1 });
                }
                std::cmp::Ordering::Less => {
                    self.tell_occupied(V::IncMainCtrl { speed: 1 });
                }
                std::cmp::Ordering::Equal => {}
            }
        }
    }

    /// The speed is measured at the wheels, so it is wrong when they slip.
    fn update_tachometer(&mut self, around: &Surroundings, dt: f64) {
        let kind = self.controlled_kind();
        let highest = match self.occupied_kind().fiz.control.max_tacho_speed {
            0.0 => kind.fiz.body.max_speed * 1.05,
            highest => highest,
        };
        let turning = self.controlled().body.wheels.revolutions;
        let speed = (RIM_SPEED * kind.wheel_diameter() * turning).abs().min(highest) as f32;
        let has_changed = self.cab.tachometer.second != around.second;
        // it is only what the eye sees, so its dice are the cab's own
        let mut whole = |below: f64| self.cab.rng.range(0.0, below);
        let jump = if speed >= 5.0 {
            speed + ((2.0 - whole(3.0) + whole(3.0)) * 0.5) as f32
        } else {
            // it swings about and stops at some speed
            whole(4.0) as f32
        };
        let tachometer = &mut self.cab.tachometer;
        tachometer.speed = speed;
        if has_changed {
            if speed > 1.0 {
                tachometer.jumping = jump;
            }
            tachometer.second = around.second;
        }
        let winding = f64::from(tachometer.winding);
        tachometer.winding = if speed > 1.0 {
            (winding + dt * 3.0).min(FULLY_WOUND)
        } else {
            // some of them go on ticking for four seconds
            (winding - dt * 0.66).max(0.0)
        } as f32;
    }

    fn update_meters(&mut self) {
        let controlled = self.cab.units.controlled;
        let kind = self.controlled_kind().engine();
        let state = self.controlled();
        let high_voltage = if matches!(
            kind,
            EngineKind::DieselElectric | EngineKind::ElectricInductionMotor
        ) {
            state.traction.engine_voltage
        } else {
            let own = state.electrics.pantograph_circuit.supply_voltage;
            let of_train = self
                .fleet
                .with_turn(controlled, |turn| electrics::trainset_high_voltage(turn));
            own.max(of_train.unwrap_or(0.0))
        };
        let shows_next = self.cab.helpers.shows_next_current;
        let source = if shows_next {
            self.cab.units.second
        } else {
            Some(controlled)
        };
        let mut currents = [0.0_f64; 4];
        if let Some(source) = source {
            let shown = self.fleet.with_turn(source, |turn| {
                [0, 1, 2, 3].map(|ammeter| show_current(turn, ammeter))
            });
            currents = shown.unwrap_or_default();
        }
        // the current of the other vehicle is shown a little too high, as in the original
        let scale = if shows_next { 1.05 } else { 1.0 };
        let genset = self.controlled_kind().fiz.power.genset.is_some();
        let revolutions = match kind {
            EngineKind::DieselElectric | EngineKind::DieselEngine => {
                let shown = self.fleet.with_turn(controlled, |turn| {
                    [0, 1, 2, 3].map(|engine| show_engine_rotation(turn, engine))
                });
                let mut shown = shown.unwrap_or_default();
                if kind == EngineKind::DieselElectric {
                    shown[3] = 0.0;
                }
                shown
            }
            // the tachometer of a dual-mode vehicle shows its generator set
            _ if genset => [0.0, self.controlled().electrics.genset.revolutions, 0.0, 0.0],
            _ => [0.0; 4],
        };
        let handle_pressure = self.occupied().air.brakes.handle.control_pressure();
        let meters = &mut self.cab.meters;
        meters.high_voltage = high_voltage as f32;
        meters.currents = currents.map(|current| (current * scale) as f32);
        meters.revolutions = revolutions.map(|revolutions| revolutions as f32);
        meters.handle_pressure = handle_pressure;
    }

    /// The overload relay of the converter trips if the compressor starts too soon after it (`updateConverterOverload`). The
    /// driver of the program knows better.
    fn update_converter_overload(&mut self, dt: f64) {
        if !self.controlled().electrics.converter.running {
            self.cab.helpers.converter_time = 0.0;
            return;
        }
        self.cab.helpers.converter_time += dt as f32;
        let kind = self.controlled_kind();
        let is_old = kind.engine() == EngineKind::ElectricSeriesMotor || self.is_unit();
        let by_hand = kind.fiz.air.compressor.supply == CompressorSupply::ConverterManual;
        let by_switch = kind.fiz.air.compressor.start == Start::Manual;
        let runs = self.controlled().air.supply.compressor.running;
        if !(runs && by_hand && is_old && self.is_person()) {
            return;
        }
        if self.cab.helpers.converter_time < CONVERTER_RELAY_TIME {
            self.tell_controlled(V::ConverterOverload);
            if !self.is_unit() {
                self.tell_controlled(V::MainSwitch {
                    on: false,
                    scope: Scope::Local,
                });
            }
            return;
        }
        // the vehicles joined since it was switched on get the switch as well. The original tells them so in every frame
        let on = self.controlled().air.supply.compressor.allowed;
        let differs = |id| {
            let vehicle = self.vehicle(id);
            let compressor = &vehicle.definition().fiz.air.compressor;
            compressor.start == Start::Manual
                && !has_automatic_compressor(vehicle.definition())
                && compressor.speed > 0.0
                && vehicle.definition().fiz.air.main_reservoir_volume > 0.0
                && vehicle.state.air.supply.compressor.allowed != on
        };
        let away = if self.controlled().cab.active > 0 {
            End::Rear
        } else {
            End::Front
        };
        if by_switch && cable(self.fleet, self.cab.units.controlled, away).any(differs) {
            self.tell_controlled(V::CompressorSwitch {
                on,
                scope: Scope::Consist,
            });
        }
    }

    /// The brake against the slip works as long as its button is held.
    fn hold_anti_slip(&mut self) {
        let is_electropneumatic = self.occupied_kind().fiz.brakes.system == BrakeSystem::ElectroPneumatic;
        if !is_electropneumatic && self.is_held(Control::AntislipButton) {
            self.tell_controlled(V::AntiSlippingButton);
        }
    }

    /// The broadcast receiver runs on batteries of its own.
    fn update_receiver(&mut self, around: &Surroundings, dt: f64) {
        let has_switch = self.has(Control::FmRadioSwitch);
        let receiver = &mut self.cab.receiver;
        if !receiver.is_present {
            return;
        }
        if let Some(station) = around.first_station.filter(|_| !receiver.is_tuned) {
            receiver.dial = Receiver::dial_of(station);
            receiver.is_tuned = true;
        }
        let dt = dt as f32;
        if receiver.volume_change != 0 {
            receiver.volume = (receiver.volume + receiver.volume_change as f32 * 0.5 * dt).clamp(0.0, 1.0);
            if !has_switch {
                receiver.is_on = receiver.volume > 0.0;
            }
        }
        if receiver.tune_change == 0 {
            receiver.tune_time = 0.0;
            return;
        }
        // the knob turns slowly at first, to tune finely, then quicker [MHz/s]
        receiver.tune_time += dt;
        let rate = 0.15 + (2.5 - 0.15) * (receiver.tune_time * 0.5).clamp(0.0, 1.0);
        let band = Receiver::BAND_END - Receiver::BAND_START;
        let step = 100.0 * receiver.tune_change as f32 * rate * dt / band;
        receiver.dial = (receiver.dial + step).clamp(0.0, 100.0);
    }

    /// The relays of the direction, which click in the vehicle and not on the desk (`UpdateDirectionRelays`,
    /// `SetupDirectionRelays`).
    fn hear_direction_relays(&mut self) {
        let state = self.occupied();
        let (battery, direction) = (state.electrics.low_voltage.power_24v, state.controllers.direction);
        let slot = |direction: i32| match direction.signum() {
            1 => SoundSlot::DirectionRelayForward,
            -1 => SoundSlot::DirectionRelayBackward,
            _ => SoundSlot::DirectionRelayNeutral,
        };
        let helpers = &self.cab.helpers;
        let mut heard = Vec::new();
        if helpers.previous_battery != battery && direction != 0 {
            // they fall back to neutral without the battery
            heard.push(slot(if battery { direction } else { 0 }));
        }
        if helpers.previous_direction != direction && battery {
            heard.push(slot(direction));
        }
        for slot in heard {
            self.cab.noise.play(SoundSource::Vehicle(slot));
        }
        self.cab.helpers.previous_battery = battery;
        self.cab.helpers.previous_direction = direction;
    }
}

#[cfg(test)]
mod tests;
