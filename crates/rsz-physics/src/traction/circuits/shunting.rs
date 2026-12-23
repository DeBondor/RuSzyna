// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/sm41/fieldshuntsequence.h
//! The field shunting of the SM41 let in by its relays one after another (S. Bolewski, "Lokomotywy spalinowe serii SM40 i
//! SM41", WKiL 1968, p. 116, 183).
//!
//! The relay Sr picks up when the generator, at the top of its voltage, takes about 16 A in its separate winding. It cuts the
//! valve which lets the engine's governor past its first step, so the engine slows down and the current of the circuit with
//! it, and starts the time relay Rk; that one closes the shunting contactor of the first group of motors (Sk1), whose contacts
//! close that of the second (Sk2), and the valve gets its air back. The thermal relay Br opens the contactors again when the
//! current of the generator has been too high for too long.

use rsz_core::math;
use rsz_vehicle_def::fiz::FieldShunting;

use crate::traction::num::min;
use crate::types::state_macro::state;

state! {
    /// The contactors shunting the fields one after another (`FieldShuntSequence::State`).
    pub struct FieldShuntState {
        /// The relay Sr picked up.
        pub picked_up: bool,
        /// The time relay holds itself: the sequence runs.
        pub running: bool,
        /// The contactors closed, Sk1 and Sk2.
        pub closed: [bool; 2],
        /// The time of the time relay \[s\].
        pub timer: f64,
        /// How long ago the first contactor closed \[s\].
        pub next_timer: f64,
        /// The heat of the thermal relay, 1 trips it.
        pub heat: f64,
        /// The thermal relay Br tripped.
        pub tripped: bool,
    }
}

/// What a step goes by.
pub(super) struct ShuntingInputs {
    /// Of the generator's separate winding \[A\].
    pub field_current: f64,
    /// \[A\]
    pub generator_current: f64,
    /// The relays of the excitation picked up.
    pub excited: bool,
    /// A group of motors out.
    pub one_group: bool,
    /// The driver's button of the shunting pressed.
    pub manual: bool,
    /// \[s\]
    pub dt: f64,
}

/// The current of the generator the thermal relay stands for good \[A\].
pub(super) fn standing_current(config: &FieldShunting, one_group: bool) -> f64 {
    let trip = if one_group && config.trip_current_one_group > 0.0 {
        config.trip_current_one_group
    } else {
        config.trip_current
    };
    trip * (1.0 - math::exp(-config.trip_time / config.thermal_time)).sqrt()
}

impl FieldShuntState {
    /// A shunting contactor is closed.
    pub fn is_any_closed(&self) -> bool {
        self.closed.contains(&true)
    }

    /// The valve of the governor's further steps is cut: Sr picked up or the sequence on its way.
    pub fn is_valve_cut(&self) -> bool {
        self.picked_up || self.running
    }

    /// A step.
    pub(super) fn update(&mut self, config: &FieldShunting, input: &ShuntingInputs) {
        if config.pickup_current <= 0.0 || input.dt <= 0.0 {
            return;
        }
        self.update_thermal_relay(config, input);
        let any_closed = self.is_any_closed();
        if input.excited
            && !self.picked_up
            && input.field_current >= config.pickup_current
            && !self.tripped
            && !any_closed
        {
            self.picked_up = true;
        }
        if self.picked_up
            && (input.field_current < config.return_share * config.pickup_current || !input.excited)
        {
            self.picked_up = false;
        }
        // the pulse of Sr starts the time relay, which holds itself until the second contactor is in
        if self.picked_up && !any_closed {
            self.running = true;
        }
        self.update_contactors(config, input);
    }

    fn update_thermal_relay(&mut self, config: &FieldShunting, input: &ShuntingInputs) {
        let standing = standing_current(config, input.one_group);
        if standing <= 0.0 {
            return;
        }
        let load = input.generator_current / standing;
        // no further than the heat the load leads to, however long the step against ThermalTime
        self.heat += (load * load - self.heat) * min(input.dt / config.thermal_time, 1.0);
        if self.heat >= 1.0 {
            self.tripped = true;
        } else if self.heat < config.reset_heat {
            self.tripped = false;
        }
    }

    fn update_contactors(&mut self, config: &FieldShunting, input: &ShuntingInputs) {
        if self.running && !self.closed[0] {
            self.timer += input.dt;
            if self.timer >= config.delay {
                self.closed[0] = true;
                self.next_timer = 0.0;
            }
        } else {
            self.timer = 0.0;
        }
        if self.closed[0] && !self.closed[1] {
            self.next_timer += input.dt;
            self.closed[1] = self.next_timer >= config.next_delay;
        }
        if input.manual && input.excited {
            self.closed = [true; 2];
        }
        if self.tripped || !input.excited {
            // the time relay drops out with them: let in again, the shunting waits its whole delay
            self.closed = [false; 2];
            self.running = false;
            self.timer = 0.0;
        }
        if self.closed[1] {
            self.running = false;
        }
    }
}
