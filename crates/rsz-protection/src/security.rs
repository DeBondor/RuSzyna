// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/securitysystem.cpp, physics/vehicle.h
// (TSecuritySystem), vehicle/cab/update.cpp (the lamp of the vigilance device)
//! The security system of a cab: the vigilance device (CA, also as a Sifa pedal) and the cab signal (SHP), their lamps,
//! buzzers, buttons, delays and the emergency braking which follows.

use rsz_core::End;
use serde::{Deserialize, Serialize};

use crate::config::{ConfigFault, Keys};

/// What the security system of a vehicle is, the `Security:` section of its definition.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct SecurityConfig {
    /// `AwareSystem=Active`: the vigilance device.
    pub vigilance: bool,
    /// `AwareSystem=Passive`: a vigilance device which is held pressed all the time, as the WNC-5 of the SM42 (S. Bolewski,
    /// E. Kowalczyk, "Lokomotywy spalinowe serii SM42", p. 10, 128): let go for [`Self::aware_delay`] with the direction
    /// controller out of neutral it alarms, at any speed. Needs [`Self::vigilance`] with it.
    pub passive: bool,
    /// `AwareSystem=CabSignal`: the cab signal, which the SHP points along the track set off.
    pub cab_signal: bool,
    /// `AwareSystem=Sifa`: a Sifa-like pedal, with inverted input for convenient keyboard usage.
    pub sifa: bool,
    /// `AwareSystem=SeparateAcknowledge`: the reset button of the cab signal is separate from that of the vigilance.
    pub separate_acknowledge: bool,
    /// `RadioStop`: the vehicle takes a radio-stop.
    pub radio_stop: bool,
    /// `AwareDelay` \[s\]: from the last press to the lamp of the vigilance device.
    pub aware_delay: f64,
    /// `AwareMinSpeed` \[km/h\]: the vigilance device counts above it.
    pub aware_min_speed: f64,
    /// `SoundSignalDelay` \[s\]: from the lamp to the buzzer.
    pub sound_signal_delay: f64,
    /// `EmergencyBrakeDelay` \[s\]: from the buzzer to the braking.
    pub emergency_brake_delay: f64,
    /// `MaxHoldTime` \[s\]: the button held longer alarms too.
    pub max_hold_time: f64,
    /// `CabDependent`: the cab signal goes off as a cab is activated.
    pub cab_dependent: bool,
    /// `AwareOffInShuntMode`: the shunt mode of the vehicle switches the vigilance device off, as on the SM42.
    pub off_in_shunt_mode: bool,
    /// `StandAwareDelay` \[s\]: under [`Self::stand_max_speed`] with the direction controller in neutral the device resets
    /// itself every so often, as on the SM31 (S. Weclewski, "Lokomotywy spalinowe serii SM31", p. 102-105); 0, it doesn't.
    pub stand_aware_delay: f64,
    /// `StandMaxSpeed` \[km/h\].
    pub stand_max_speed: f64,
    /// `MagnetLocation` \[m\] from the end of the vehicle at the cab driven from, inwards; 0 for none given, see
    /// [`Self::antenna_location`].
    pub magnet_location: f64,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        Self {
            vigilance: false,
            passive: false,
            cab_signal: false,
            sifa: false,
            separate_acknowledge: false,
            radio_stop: false,
            aware_delay: 30.0,
            aware_min_speed: 0.0,
            sound_signal_delay: 5.0,
            emergency_brake_delay: 5.0,
            max_hold_time: 1.5,
            cab_dependent: false,
            off_in_shunt_mode: false,
            stand_aware_delay: 0.0,
            stand_max_speed: 0.0,
            magnet_location: 0.0,
        }
    }
}

impl SecurityConfig {
    /// The configuration of the keys of the `Security:` section, given by a lookup of their values, for a vehicle of the
    /// highest speed `max_speed` \[km/h\]. A value which doesn't read leaves the default and gives a fault.
    pub fn from_keys<'a>(
        lookup: impl Fn(&str) -> Option<&'a str>,
        max_speed: f64,
    ) -> (Self, Vec<ConfigFault>) {
        let mut keys = Keys::new(lookup);
        let default = Self::default();
        let system = keys.text("AwareSystem");
        let config = Self {
            vigilance: system.contains("Active") || system.contains("Passive"),
            passive: system.contains("Passive"),
            cab_signal: system.contains("CabSignal"),
            sifa: system.contains("Sifa"),
            separate_acknowledge: system.contains("SeparateAcknowledge"),
            radio_stop: keys.flag("RadioStop", default.radio_stop),
            aware_delay: keys.number("AwareDelay", default.aware_delay),
            aware_min_speed: keys.number("AwareMinSpeed", 0.1 * max_speed),
            sound_signal_delay: keys.number("SoundSignalDelay", default.sound_signal_delay),
            emergency_brake_delay: keys.number("EmergencyBrakeDelay", default.emergency_brake_delay),
            max_hold_time: keys.number("MaxHoldTime", default.max_hold_time),
            cab_dependent: keys.flag("CabDependent", default.cab_dependent),
            off_in_shunt_mode: keys.flag("AwareOffInShuntMode", default.off_in_shunt_mode),
            stand_aware_delay: keys.number("StandAwareDelay", default.stand_aware_delay),
            stand_max_speed: keys.number("StandMaxSpeed", default.stand_max_speed),
            magnet_location: keys.number("MagnetLocation", default.magnet_location),
        };
        if config.stand_aware_delay > 0.0 && config.stand_max_speed <= 0.0 {
            keys.faults.push(ConfigFault {
                key: "StandAwareDelay",
                value: keys.text("StandAwareDelay").to_owned(),
                expected: "StandMaxSpeed with it: the vigilance device never resets itself standing without",
            });
        }
        (config, keys.faults)
    }

    /// \[m\] from the end of the vehicle at the cab driven from, inwards: where the magnet and the antennas are. By default half
    /// a metre before the middle of the vehicle.
    pub fn antenna_location(&self, vehicle_length: f64) -> f64 {
        let location = if self.magnet_location == 0.0 {
            vehicle_length / 2.0 - 0.5
        } else {
            self.magnet_location
        };
        location.max(0.0).min(vehicle_length)
    }

    /// The vehicle has something the security system watches with.
    fn is_fitted(&self) -> bool {
        self.vigilance || self.cab_signal || self.radio_stop
    }
}

/// What the security system gets of the vehicle each step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SecurityInputs {
    /// \[km/h\], whichever way.
    pub speed: f64,
    /// The low voltage is there.
    pub powered: bool,
    /// The cab driven from.
    pub cab: Option<End>,
    /// The vehicle is in its shunt mode.
    pub shunt_mode: bool,
    /// The direction controller is in neutral.
    pub neutral: bool,
    /// The debug mode of the simulator: nothing alarms.
    pub debug: bool,
}

/// The vigilance device and the cab signal of a cab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SecuritySystem {
    config: SecurityConfig,
    cab_signal_active: bool,
    pressed: bool,
    enabled: bool,
    cab_signal_lock: bool,
    /// The vigilance device switched off by the shunt mode of the vehicle.
    vigilance_suspended: bool,
    neutral: bool,
    vigilance_timer: f64,
    alert_timer: f64,
    press_timer: f64,
    /// Since the vigilance device last reset itself, standing in neutral.
    stand_timer: f64,
    /// \[km/h\]
    velocity: f64,
    power: bool,
    cab: Option<End>,
}

impl SecuritySystem {
    /// A system switched off.
    pub fn new(config: SecurityConfig) -> Self {
        Self {
            config,
            ..Self::default()
        }
    }

    /// What the system is.
    pub fn config(&self) -> &SecurityConfig {
        &self.config
    }

    /// Switched on with the activation of a cab, and off with its deactivation.
    pub fn set_enabled(&mut self, enabled: bool) {
        if self.config.is_fitted() {
            self.enabled = enabled;
        }
        if self.config.cab_dependent {
            self.cab = None;
        }
    }

    /// The vigilance button pressed down.
    pub fn acknowledge_press(&mut self) {
        self.pressed = true;
        if self.vigilance_timer > self.config.aware_delay {
            self.alert_timer = 0.0;
            self.vigilance_timer = 0.0;
            return;
        }
        self.vigilance_timer = 0.0;
        if !self.config.separate_acknowledge {
            self.reset_cab_signal();
        }
    }

    /// The vigilance button let go. Without a press before it changes nothing: the cab passes on every release, but the press
    /// only with the reverser set.
    pub fn acknowledge_release(&mut self) {
        self.pressed = false;
        if self.press_timer > self.config.max_hold_time {
            self.alert_timer = 0.0;
        }
        self.press_timer = 0.0;
    }

    /// The button of the cab signal, on a vehicle with a separate one.
    pub fn reset_cab_signal(&mut self) {
        if self.cab_signal_active && !self.cab_signal_lock {
            self.cab_signal_active = false;
            self.alert_timer = 0.0;
        }
    }

    /// All acknowledged at once, as the computer driver does it.
    pub fn reset(&mut self) {
        self.acknowledge_press();
        self.acknowledge_release();
        self.reset_cab_signal();
    }

    /// The cab signal set off: the train ran over an SHP resonator.
    pub fn set_cab_signal(&mut self) {
        if self.config.cab_signal && self.power {
            self.cab_signal_active = true;
        }
    }

    /// The cab signal can't be reset while the magnet of the vehicle is over the resonator.
    pub fn set_cab_signal_lock(&mut self, locked: bool) {
        self.cab_signal_lock = locked;
    }

    /// A step of the simulation, `dt` \[s\] long.
    pub fn update(&mut self, inputs: &SecurityInputs, dt: f64) {
        self.vigilance_suspended = inputs.shunt_mode && self.config.off_in_shunt_mode;
        self.neutral = inputs.neutral;
        if !self.enabled || !inputs.powered || inputs.debug {
            self.power = inputs.powered;
            self.cab_signal_active = false;
            self.vigilance_timer = 0.0;
            self.alert_timer = 0.0;
            self.press_timer = 0.0;
            self.stand_timer = 0.0;
            return;
        }
        // enabling battery
        let just_powered_on = !self.power;
        let just_activated = self.config.cab_dependent && self.cab != inputs.cab;
        if self.config.cab_signal && (just_powered_on || just_activated) {
            self.cab_signal_active = true;
            self.alert_timer = self.config.sound_signal_delay;
        }
        self.power = inputs.powered;
        self.velocity = inputs.speed;
        self.cab = inputs.cab;

        if self.vigilance_suspended {
            // the vigilance device is switched off: no time counts towards a new alarm, of the alerter or of the button held too
            // long. an alarm already on, with the emergency braking it leads to, stays until it's acknowledged as usual
            if self.vigilance_timer <= self.config.aware_delay {
                self.vigilance_timer = 0.0;
            }
            if self.press_timer <= self.config.max_hold_time {
                self.press_timer = 0.0;
            }
        } else {
            let moving = self.velocity > self.config.aware_min_speed;
            self.count_vigilance(moving, dt);
            self.reset_standing(dt);
            // a passive device is meant to be held: there is no alarm of it held too long
            if self.pressed && !self.config.passive && (!self.config.sifa || moving) {
                self.press_timer += dt;
            }
        }
        if self.vigilance_alarm() || self.cab_signal_active {
            self.alert_timer += dt;
        }
    }

    /// The time since the vigilance was last answered (`count_vigilance`).
    fn count_vigilance(&mut self, moving: bool, dt: f64) {
        if !self.config.passive {
            if self.config.vigilance && moving {
                self.vigilance_timer += dt;
            }
            return;
        }
        if self.neutral {
            // its valve and its relay are fed past the button (the contacts K11-K12 of the SM42), so it resets, an alarm on
            // included
            self.vigilance_timer = 0.0;
            if !self.cab_signal_active {
                self.alert_timer = 0.0;
            }
        } else if !self.pressed {
            self.vigilance_timer += dt;
        } else if self.vigilance_timer <= self.config.aware_delay {
            // an alarm already on stays until it's acknowledged, pressing again
            self.vigilance_timer = 0.0;
        }
    }

    /// Standing or slow in neutral, the device resets itself every `StandAwareDelay`, before its alarm: no alarm comes.
    fn reset_standing(&mut self, dt: f64) {
        if self.config.stand_aware_delay <= 0.0
            || !self.neutral
            || self.velocity >= self.config.stand_max_speed
        {
            self.stand_timer = 0.0;
            return;
        }
        self.stand_timer += dt;
        if self.stand_timer < self.config.stand_aware_delay {
            return;
        }
        self.stand_timer = 0.0;
        // an alarm already on stays until it's acknowledged
        if self.vigilance_timer <= self.config.aware_delay {
            self.vigilance_timer = 0.0;
        }
    }

    fn vigilance_alarm(&self) -> bool {
        self.vigilance_timer > self.config.aware_delay || self.press_timer > self.config.max_hold_time
    }

    /// Some lamp calls for an acknowledgement.
    pub fn is_blinking(&self) -> bool {
        self.power && self.alert_timer > 0.0
    }

    /// The lamp of the vigilance device blinks.
    pub fn is_vigilance_blinking(&self) -> bool {
        self.power && self.vigilance_alarm()
    }

    /// The lamp of the cab signal (SHP) is lit.
    pub fn is_cab_signal_lit(&self) -> bool {
        self.power && self.cab_signal_active
    }

    /// The buzzer of the vigilance device, of both where the cab signal has none of its own.
    pub fn is_beeping(&self) -> bool {
        self.power
            && self.alert_timer > self.config.sound_signal_delay
            && (!self.config.separate_acknowledge || self.is_vigilance_blinking())
    }

    /// The buzzer of the cab signal.
    pub fn is_cab_signal_beeping(&self) -> bool {
        self.alert_timer > self.config.sound_signal_delay && self.is_cab_signal_lit()
    }

    /// The emergency braking: of an alarm not acknowledged, and of the power lost while switched on.
    pub fn is_braking(&self) -> bool {
        (!self.power && self.enabled)
            || self.alert_timer > self.config.sound_signal_delay + self.config.emergency_brake_delay
    }

    /// Sifa: no traction from a standstill with the pedal not held (its input is inverted).
    pub fn is_engine_blocked(&self) -> bool {
        self.config.sifa && self.velocity < self.config.aware_min_speed && self.pressed
    }

    /// The state as the snapshots of MaSzyna keep it, the cab last. Those of a device without `StandAwareDelay` have two
    /// figures less.
    pub fn snapshot(&self) -> Vec<f64> {
        let flag = |set: bool| if set { 1.0 } else { 0.0 };
        let mut values = vec![
            self.vigilance_timer,
            self.alert_timer,
            self.press_timer,
            self.velocity,
            flag(self.cab_signal_active),
            flag(self.pressed),
            flag(self.enabled),
            flag(self.cab_signal_lock),
            flag(self.vigilance_suspended),
            flag(self.power),
        ];
        if self.config.stand_aware_delay > 0.0 {
            values.push(self.stand_timer);
            values.push(flag(self.neutral));
        }
        values.push(self.cab.map_or(0.0, End::sign));
        values
    }

    /// The state read back of a snapshot, of either length. Returns whether it reads; one which doesn't changes nothing.
    pub fn restore(&mut self, state: &[f64]) -> bool {
        let (base, stand_timer, neutral, cab) = match *state {
            [ref base @ .., cab] if base.len() == 10 => (base, 0.0, false, cab),
            [ref base @ .., stand_timer, neutral, cab] if base.len() == 10 => {
                (base, stand_timer, neutral != 0.0, cab)
            }
            _ => return false,
        };
        let cab = match cab {
            0.0 => None,
            1.0 => Some(End::Front),
            -1.0 => Some(End::Rear),
            _ => return false,
        };
        let &[
            vigilance,
            alert,
            press,
            velocity,
            active,
            pressed,
            enabled,
            lock,
            suspended,
            power,
        ] = base
        else {
            return false;
        };
        *self = Self {
            config: self.config,
            cab_signal_active: active != 0.0,
            pressed: pressed != 0.0,
            enabled: enabled != 0.0,
            cab_signal_lock: lock != 0.0,
            vigilance_suspended: suspended != 0.0,
            neutral,
            vigilance_timer: vigilance,
            alert_timer: alert,
            press_timer: press,
            stand_timer,
            velocity,
            power: power != 0.0,
            cab,
        };
        true
    }
}

/// The blinking of the lamp of the vigilance device in the cab.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VigilanceLamp {
    timer: f64,
}

impl VigilanceLamp {
    /// \[s\] the lamp is lit, and dark, at a time.
    const BLINK: f64 = 0.15;

    /// A step `dt` \[s\] long with the device alarming or not: whether the lamp is lit.
    pub fn update(&mut self, alarming: bool, dt: f64) -> bool {
        if !alarming {
            self.timer = 0.0;
            return false;
        }
        if self.timer > Self::BLINK {
            self.timer = -Self::BLINK;
        } else {
            self.timer += dt;
        }
        self.timer > 0.0
    }
}
