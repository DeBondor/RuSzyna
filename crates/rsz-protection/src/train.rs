// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/securitysystem.cpp
// (Vehicle::SecuritySystemCheck, followAtpOrders, AtpRead), physics/components/setup.cpp, physics/components/commands.cpp
// (cabSignal), vehicle/cab/cabcommands.cpp (alerteracknowledge, cabsignalacknowledge)
//! All the protection a vehicle carries, stepped together in the order the vehicle did it.

use rsz_core::End;
use serde::{Deserialize, Serialize};

use crate::atp::{Atp, AtpConfig, AtpInputs, Telegram};
use crate::config::ConfigFault;
use crate::radio_stop::RadioStop;
use crate::security::{SecurityConfig, SecurityInputs, SecuritySystem};

/// What protection a vehicle carries.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProtectionConfig {
    /// The vigilance device and the cab signal.
    pub security: SecurityConfig,
    /// The units which read the points along the track.
    pub atp: AtpConfig,
    /// The vehicle has a train brake with a driver's valve: without one a radio-stop has nothing to brake with.
    pub train_brake: bool,
}

impl ProtectionConfig {
    /// The configuration of the keys of the `Security:` section, given by a lookup of their values, for a vehicle of the
    /// highest speed `max_speed` \[km/h\] and the length `length` \[m\]. A value which doesn't read leaves the default and
    /// gives a fault.
    pub fn from_keys<'a>(
        lookup: impl Fn(&str) -> Option<&'a str>,
        max_speed: f64,
        length: f64,
        train_brake: bool,
    ) -> (Self, Vec<ConfigFault>) {
        let (security, mut faults) = SecurityConfig::from_keys(&lookup, max_speed);
        let (atp, atp_faults) = AtpConfig::from_keys(&lookup);
        faults.extend(atp_faults);
        let config = Self {
            security,
            atp: AtpConfig {
                // the SHP resonators along the track set off the cab signal, read at the place of its magnet
                shp: security.cab_signal,
                antenna_location: security.antenna_location(length),
                max_speed,
                ..atp
            },
            train_brake,
        };
        (config, faults)
    }
}

/// What the vehicle tells its protection each step.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ProtectionInputs {
    /// \[km/h\], whichever way.
    pub speed: f64,
    /// \[m/s\] signed, positive towards the front of the vehicle.
    pub travel_speed: f64,
    /// The low voltage is there, 24 V or 110 V.
    pub powered: bool,
    /// The cab driven from.
    pub cab: Option<End>,
    /// The vehicle is in its shunt mode.
    pub shunt_mode: bool,
    /// The direction controller is in neutral.
    pub neutral: bool,
    /// \[bar\] the pressure of the brake pipe.
    pub brake_pipe: f64,
    /// See [`AtpInputs::person_driving`].
    pub person_driving: bool,
    /// The battery on, the radio on and its fuse closed.
    pub radio_on: bool,
    /// The debug mode of the simulator: the security system alarms at nothing.
    pub debug: bool,
}

/// What the protection asks of the vehicle and what its lamps and buzzers show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtectionOutputs {
    /// The brake pipe vented: the security system, the ATP or the radio-stop.
    pub emergency_brake: bool,
    /// A full service application of the train brake, unless the driver brakes harder.
    pub service_brake: bool,
    /// No traction force; the electric brake stays.
    pub traction_cut_off: bool,
    /// No traction from a standstill: the pedal of a Sifa.
    pub engine_blocked: bool,
    /// The security system itself brakes: some vehicles cut their excitation on it (`SecurityExcitationOff`).
    pub security_braking: bool,
    /// The pantographs are to be lowered (`true`) or raised again, once as it changes.
    pub pantographs_down: Option<bool>,
    /// The vigilance device alarms: its lamp blinks, see [`crate::VigilanceLamp`].
    pub vigilance_lamp: bool,
    /// The lamp of SHP.
    pub cab_signal_lamp: bool,
    /// The buzzer of the vigilance device, of both where the cab signal has none of its own.
    pub buzzer: bool,
    /// The buzzer of SHP.
    pub cab_signal_buzzer: bool,
    /// The lamp of the radio-stop.
    pub radio_stop_lamp: bool,
}

/// The protection of a vehicle.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TrainProtection {
    /// The vigilance device and the cab signal.
    pub security: SecuritySystem,
    /// The units which read the points along the track.
    pub atp: Atp,
    radio_stop: RadioStop,
    train_brake: bool,
    /// What the train interface did on the orders of the track conditions of the ETCS, undone once they end.
    pantographs_down: bool,
}

impl TrainProtection {
    /// The protection given, switched off.
    pub fn new(config: &ProtectionConfig) -> Self {
        Self {
            security: SecuritySystem::new(config.security),
            atp: Atp::new(config.atp),
            train_brake: config.train_brake,
            ..Self::default()
        }
    }

    /// A step of the simulation, `dt` \[s\] long.
    pub fn update(&mut self, inputs: &ProtectionInputs, dt: f64) -> ProtectionOutputs {
        self.security.update(
            &SecurityInputs {
                speed: inputs.speed,
                powered: inputs.powered,
                cab: inputs.cab,
                shunt_mode: inputs.shunt_mode,
                neutral: inputs.neutral,
                debug: inputs.debug,
            },
            dt,
        );
        let demand = self.atp.update(
            &AtpInputs {
                velocity: inputs.speed,
                powered: inputs.powered,
                cab: inputs.cab,
                moved: inputs.travel_speed * dt * inputs.cab.map_or(0.0, End::sign),
                brake_pipe: inputs.brake_pipe,
                person_driving: inputs.person_driving,
            },
            dt,
        );
        // the pantographs lowered over a powerless section and raised again. a neutral section is the driver's: the DMI tells it,
        // the driver opens the main circuit breaker
        let pantographs_down =
            (demand.lower_pantographs != self.pantographs_down).then_some(demand.lower_pantographs);
        self.pantographs_down = demand.lower_pantographs;
        // the equipment without its power forgets the call
        if !inputs.radio_on {
            self.radio_stop.release(self.train_brake, inputs.travel_speed);
        }
        let security_braking = self.security.is_braking();
        ProtectionOutputs {
            emergency_brake: security_braking || demand.emergency_brake || self.radio_stop.is_braking(),
            service_brake: demand.service_brake,
            traction_cut_off: demand.traction_cut_off,
            engine_blocked: self.security.is_engine_blocked(),
            security_braking,
            pantographs_down,
            vigilance_lamp: self.security.is_vigilance_blinking(),
            cab_signal_lamp: self.security.is_cab_signal_lit(),
            buzzer: self.security.is_beeping(),
            cab_signal_buzzer: self.security.is_cab_signal_beeping(),
            radio_stop_lamp: inputs.radio_on && self.radio_stop.is_braking(),
        }
    }

    /// The antenna of the cab driven from ran over a point: the unit of its system takes it, an SHP resonator sets off the cab
    /// signal. Returns whether a unit acts on it.
    pub fn read(&mut self, telegram: &Telegram) -> bool {
        if !self.atp.read(telegram) {
            return false;
        }
        if self.atp.take_cab_signal() {
            self.security.set_cab_signal();
        }
        true
    }

    /// An SHP event of a scenery, the older way of a resonator: it acts while SHP does, not under the ETCS of the vehicle, but
    /// as its national system.
    pub fn shp_event(&mut self) {
        if self.atp.shp_active() {
            self.security.set_cab_signal();
        }
    }

    /// The vigilance button pressed down: it works with the direction set, and on a multiple unit always.
    pub fn press_acknowledge(&mut self, neutral: bool, multiple_unit: bool) {
        if multiple_unit || !neutral {
            self.security.acknowledge_press();
        }
    }

    /// The vigilance button let go, whatever the direction is set to now.
    pub fn release_acknowledge(&mut self) {
        self.security.acknowledge_release();
    }

    /// The button of the cab signal, which only some vehicles have.
    pub fn press_cab_signal(&mut self) {
        if self.security.config().separate_acknowledge {
            self.security.reset_cab_signal();
        }
    }

    /// A radio-stop comes by the radio, which is on or isn't. Returns whether the train takes it.
    pub fn radio_stop(&mut self, radio_on: bool) -> bool {
        self.security.config().radio_stop && radio_on && self.radio_stop.apply(self.train_brake)
    }

    /// The radio-stop switched by hand or by an event of a scenery, whether the vehicle hears the radio or not
    /// (`RadiostopSwitch`): on, it brakes; off, it lets go once the train stands (`speed` \[m/s\]). Returns whether that was
    /// done.
    pub fn switch_radio_stop(&mut self, on: bool, speed: f64) -> bool {
        if on {
            self.radio_stop.apply(self.train_brake)
        } else {
            self.radio_stop.release(self.train_brake, speed)
        }
    }

    /// The radio-stop of the vehicle.
    pub fn radio_stop_state(&self) -> &RadioStop {
        &self.radio_stop
    }
}
