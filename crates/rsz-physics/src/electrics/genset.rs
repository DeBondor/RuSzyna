// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp (GensetCheck, GensetSwitch, GensetFuel, GensetAuxiliaryPower), physics/components/devices.h (genset_device)
//! The diesel generator set of a dual-mode vehicle. Started, it cranks for its start time, then runs at idle and up to its
//! full revolutions by what the traction asks for; stopped, it coasts down. It burns fuel by what it gives, and with a tank
//! which runs dry it stops until it is asked to start again.
//!
//! With `GensetHeating=Yes` (in the newer original only, feat/gama-physics) the heating and the cars of the high voltage line
//! load it too, and are given their power ahead of the traction.

use rsz_vehicle_def::fiz::{self, SourceKind, Start};

use super::sources::genset_selected;
use super::state::{Genset, GensetFault};
use super::train_line::trainset_high_voltage;
use crate::commands::CommandResult;
use crate::commands::relay::notify;
use crate::commands::wire::WireCommand;
use crate::event::MessageKind;
use crate::fleet::{Own, Turn};
use crate::numbers::{clamp, max, min};
use crate::types::Scope;

/// The share of its power at the present revolutions it burns fuel for idling.
const IDLE_FUEL_SHARE: f64 = 0.08;
/// The density of the fuel \[g/l\].
const FUEL_DENSITY: f64 = 850.0;
/// The revolutions under which it stands \[1/s\].
const STANDING: f64 = 0.001;

impl Genset {
    /// The power it gives at its present revolutions \[kW\] (`available_power`).
    pub fn available_power(&self, definition: &fiz::Genset) -> f64 {
        if definition.max_revolutions > 0.0 {
            definition.power * clamp(self.revolutions / definition.max_revolutions, 0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The most power it leaves for the traction \[kW\]: what the heating doesn't take (`traction_power`).
    pub fn traction_power(&self, definition: &fiz::Genset) -> f64 {
        let left = self.available_power(definition) - self.auxiliary_load;
        max(0.0, left) * definition.traction_share
    }

    /// The share of its revolutions between idle and full the heating needs, 0 to 1 (`gensetAuxiliaryDemand`).
    fn auxiliary_demand(&self, definition: &fiz::Genset) -> f64 {
        if self.auxiliary_load <= 0.0 {
            return 0.0;
        }
        let idle = definition.idle_revolutions / definition.max_revolutions;
        if idle < 1.0 {
            clamp(
                (self.auxiliary_load / definition.power - idle) / (1.0 - idle),
                0.0,
                1.0,
            )
        } else {
            0.0
        }
    }

    /// It has fuel; one without a tank never runs dry (`has_fuel`).
    pub fn has_fuel(&self, definition: &fiz::Genset) -> bool {
        definition.fuel_capacity <= 0.0 || self.fuel_level > 0.0
    }

    /// A tenth of its tank or less is left, for its lamp (`fuel_reserve`).
    pub fn fuel_reserve(&self, definition: &fiz::Genset) -> bool {
        definition.fuel_capacity > 0.0 && self.fuel_level <= 0.1 * definition.fuel_capacity
    }

    /// The share of its power it gives, 0 to 1 (`load`).
    pub fn load(&self, definition: &fiz::Genset) -> f64 {
        if definition.power > 0.0 {
            clamp(self.output / definition.power, 0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The revolutions its sound is mixed by \[1/min\] (`sound_rpm`).
    pub fn sound_rpm(&self) -> f64 {
        self.revolutions * 60.0
    }

    /// The share of the volume factor of its sound, a quarter by the load and three quarters by the revolutions
    /// (`sound_share`).
    pub fn sound_share(&self, definition: &fiz::Genset) -> f64 {
        if definition.max_revolutions > 0.0 {
            0.25 * self.load(definition)
                + 0.75 * clamp(self.revolutions / definition.max_revolutions, 0.0, 1.0)
        } else {
            0.0
        }
    }

    /// The share of the climb from idle to the full revolutions still ahead, 0 to 1 (`rise`).
    pub fn rise(&self, definition: &fiz::Genset) -> f64 {
        let span = definition.max_revolutions - definition.idle_revolutions;
        if self.active && definition.max_revolutions > definition.idle_revolutions {
            clamp((self.target - self.revolutions) / span, 0.0, 1.0)
        } else {
            0.0
        }
    }

    /// How dark its smoke is, as the fill of a diesel engine; 0 unless it runs (`smoke_fill`).
    pub fn smoke_fill(&self, definition: &fiz::Genset) -> f64 {
        if self.active {
            clamp(
                0.2 + 0.35 * self.rise(definition) + 0.5 * self.load(definition),
                0.05,
                1.0,
            )
        } else {
            0.0
        }
    }

    /// The share of the smoke it adds; none unless it runs (`smoke_load`).
    pub fn smoke_load(&self, definition: &fiz::Genset) -> f64 {
        if self.active {
            0.2 + 0.8 * self.load(definition)
        } else {
            0.0
        }
    }

    /// Asked to run it finds its tank emptied under it: it stops as one that ran dry. Returns whether it did
    /// (`gensetLostFuel`).
    fn lost_fuel(&mut self, definition: &fiz::Genset, asked: bool) -> bool {
        let running = self.active || self.cranking;
        if !asked || self.fault != GensetFault::None || self.has_fuel(definition) || !running {
            return false;
        }
        self.fault = GensetFault::Fuel;
        true
    }

    /// `gensetStartStop`
    fn start_stop(&mut self, definition: &fiz::Genset, requested: bool, dt: f64) {
        if !requested {
            self.active = false;
            self.cranking = false;
            self.timer = 0.0;
        } else if !self.active {
            self.cranking = true;
            self.timer += dt;
            if self.timer >= definition.start_time {
                self.cranking = false;
                self.active = true;
            }
        }
    }

    /// The revolutions by the demand of the traction, 0 to 1 (`gensetRevolutions`).
    fn turn_over(&mut self, definition: &fiz::Genset, was_active: bool, demand: f64, dt: f64) {
        let idle = definition.idle_revolutions;
        if self.cranking {
            self.target = idle;
            let share = min(1.0, self.timer / max(definition.start_time, 0.01));
            self.revolutions = max(self.revolutions, idle * share);
        } else if self.active && !was_active {
            self.target = idle;
            self.revolutions = max(self.revolutions, idle);
        } else {
            self.target = if self.active {
                idle + (definition.max_revolutions - idle) * demand
            } else {
                0.0
            };
            self.revolutions += (self.target - self.revolutions) * min(1.0, dt / definition.spin_up_time);
            if self.revolutions < STANDING {
                self.revolutions = 0.0;
            }
        }
    }

    /// The voltage, the power it gives of what the traction takes \[kW\], and the fuel for it. Returns whether the tank ran
    /// dry in the step (`gensetOutput`).
    fn give(&mut self, definition: &fiz::Genset, feeds_traction: bool, traction_power: f64, dt: f64) -> bool {
        // not excited while it cranks; regulated from idle up, below it by the revolutions
        self.voltage = if self.cranking {
            0.0
        } else {
            definition.voltage * clamp(self.revolutions / definition.idle_revolutions, 0.0, 1.0)
        };
        let available = self.available_power(definition);
        // the auxiliary load is 0 without `GensetHeating`: then what the other cars take by the train line isn't counted
        self.output = if self.active {
            let traction = if feeds_traction { traction_power } else { 0.0 };
            clamp(traction + self.auxiliary_load, 0.0, available)
        } else {
            0.0
        };
        self.fuel_flow = if self.active {
            definition.fuel_rate * max(self.output, IDLE_FUEL_SHARE * available) / FUEL_DENSITY
        } else {
            0.0
        };
        let burnt = self.fuel_flow * dt / 3600.0;
        self.fuel_used += burnt;
        if definition.fuel_capacity > 0.0 {
            self.fuel_level = max(0.0, self.fuel_level - burnt);
            if self.fuel_level <= 0.0 && self.active {
                // it coasts down from the next step, and the undervoltage relay opens the line breaker
                self.fault = GensetFault::Fuel;
                self.active = false;
                return true;
            }
        }
        false
    }
}

/// The generator set of a dual-mode vehicle.
pub fn genset_check(turn: &mut Turn<'_, '_>, dt: f64) {
    let Own {
        definition, state, ..
    } = turn.own();
    let Some(fitted) = definition
        .fiz
        .power
        .genset
        .as_ref()
        .filter(|genset| genset.power > 0.0)
    else {
        return;
    };
    let selected = genset_selected(state);
    let feeds_traction = selected && state.traction.main.line_breaker.closed;
    let force_share = state
        .traction
        .induction
        .as_ref()
        .map_or(0.0, |motor| motor.force_share);
    // by the current of the step before
    let traction_power = 0.001 * state.traction.engine_voltage * state.traction.total_current;
    let low_voltage = state.electrics.low_voltage.is_available();
    let genset = &mut state.electrics.genset;
    let was_active = genset.active;
    let start = if definition.fiz.control.starts.genset == Start::Automatic {
        selected
    } else {
        genset.enabled
    };
    let asked = low_voltage && !genset.disabled && start;
    // a fault holds it stopped until the request to start is taken back, with fuel in the tank again
    if genset.fault != GensetFault::None && !asked && genset.has_fuel(fitted) {
        genset.fault = GensetFault::None;
    }
    let lost_fuel = genset.lost_fuel(fitted, asked);
    let requested = asked && genset.fault == GensetFault::None && genset.has_fuel(fitted);
    genset.start_stop(fitted, requested, dt);
    let demand = if feeds_traction {
        clamp(force_share, 0.0, 1.0)
    } else {
        0.0
    };
    let demand = min(1.0, demand + genset.auxiliary_demand(fitted));
    genset.turn_over(fitted, was_active, demand, dt);
    let ran_dry = genset.give(fitted, feeds_traction, traction_power, dt);
    let active = genset.active;
    // Its smoke. Such a vehicle has no diesel engine which would work this fill out: the reader of the definition takes a
    // generator set away from anything but a vehicle with induction motors and pantographs.
    state.diesel.engine.fill = genset.smoke_fill(fitted);

    // at the most one of the two: the set which lost its fuel doesn't run on to burn any
    if lost_fuel || ran_dry {
        turn.message(
            MessageKind::Fault,
            "physics.electrics.genset_out_of_fuel",
            &[],
            None,
        );
    }
    if active != was_active {
        let key = if active {
            "physics.electrics.genset_running"
        } else {
            "physics.electrics.genset_stopped"
        };
        turn.message(MessageKind::Information, key, &[], None);
    }
}

/// What the heating and the cars of the high voltage line take of the generator set \[kW\], by the current of the step before
/// (`GensetAuxiliaryPower`): none without `GensetHeating`, for a heating with a generator of its own, or with the line fed by
/// another vehicle at a higher voltage.
pub fn genset_auxiliary_power(turn: &Turn<'_, '_>) -> f64 {
    let (definition, state) = (turn.definition(), turn.state());
    let power = &definition.fiz.power;
    let genset = &state.electrics.genset;
    let feeds = power.genset.as_ref().is_some_and(|genset| genset.feeds_heating);
    if !feeds
        || !genset_selected(state)
        || power.heating.kind == SourceKind::Generator
        || trainset_high_voltage(turn) > genset.voltage
    {
        return 0.0;
    }
    // a heating straight from the pantographs takes from the wire, and so does the line then
    let supply = state.electrics.pantograph_circuit.supply_voltage;
    if power.heating.kind == SourceKind::CurrentCollector && supply > 0.0 {
        0.0
    } else {
        0.001 * genset.voltage * max(0.0, state.traction.line_current)
    }
}

/// [`crate::VehicleCommand::GensetSwitch`]. One which starts by itself ignores it, but the command goes on to the vehicles
/// behind.
pub fn genset_switch(turn: &mut Turn<'_, '_>, on: bool, scope: Scope) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    let genset = &mut state.electrics.genset;
    let before = genset.enabled;
    if definition.fiz.control.starts.genset != Start::Automatic {
        genset.enabled = on;
    }
    notify(turn, scope, WireCommand::GensetSwitch, f64::from(u8::from(on)));
    Ok(turn.state().electrics.genset.enabled != before)
}

/// [`crate::VehicleCommand::GensetFuel`]: the fuel in the tank, as a scenery sets it. False without a tank.
pub fn genset_fuel(turn: &mut Turn<'_, '_>, litres: f64) -> CommandResult {
    let Own {
        definition, state, ..
    } = turn.own();
    let capacity = definition
        .fiz
        .power
        .genset
        .as_ref()
        .filter(|genset| genset.power > 0.0)
        .map_or(0.0, |genset| genset.fuel_capacity);
    if capacity <= 0.0 {
        return Ok(false);
    }
    state.electrics.genset.fuel_level = clamp(litres, 0.0, capacity);
    Ok(true)
}
