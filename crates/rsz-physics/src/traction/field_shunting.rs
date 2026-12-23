// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/traction.cpp (ShuntFieldRelaysCheck, ShuntFieldRelaysType2, ShuntFieldRelaysType3, ShuntFieldRelaysType41, ShuntFieldRelaysType45, ShuntFieldRelaysType46), physics/components/selective.cpp (shuntFieldRelaysType4), physics/components/shuntcurrentrelay.h, physics/components/shuntresistancerelay.h
//! The relays which shunt the field of the motors of a diesel-electric, by the `RelayType=` of its definition: each kind by its
//! own conditions on the current, the speed or the power.

use rsz_vehicle_def::fiz::{self, ShuntRelay};

use super::state::ShuntCurrentRelay;
use crate::controllers::positions;
use crate::definition::VehicleDefinition;
use crate::event::VehicleSound;
use crate::fleet::{Own, Turn};
use crate::state::VehicleState;

/// How long going down a stage takes the relays of type 3 \[s\].
const DOWN_DELAY: f64 = 0.1;

/// A row of `MotorParamTable:` as the relays read it. One which isn't there is all zeros.
fn relay(definition: &VehicleDefinition, stage: i32) -> ShuntRelay {
    usize::try_from(stage)
        .ok()
        .and_then(|stage| definition.fiz.series.shunt_relays.get(stage))
        .cloned()
        .unwrap_or_default()
}

/// The shunt relays of a diesel-electric (`ShuntFieldRelaysCheck`): they move the second controller by the speed of the rims
/// \[m/s\], the share of the power of the position and the power the engine gives \[kW\].
pub fn shunt_field_relays_check(
    turn: &mut Turn<'_, '_>,
    speed: f64,
    position_ratio: f64,
    power: f64,
    dt: f64,
) {
    let Own {
        definition, state, ..
    } = turn.own();
    let electric = &definition.fiz.diesel_electric;
    let by_resistance = electric
        .resistance_relay
        .as_ref()
        .filter(|relay| relay.pick_up[0] > 0.0);
    let by_current = Some(&electric.current_relay).filter(|relay| relay.block > 0.0);
    let before = state.controllers.second;
    match electric.relay_type {
        0 => by_motor_current(definition, state, position_ratio),
        // older builds of the original, without the relays of types 4 and 3, shunt by the speed: such definitions say type 1
        1 => {
            if let Some(relay) = by_resistance {
                go_by_resistance(definition, state, relay, dt);
            } else if let Some(relay) = by_current {
                go_by_current(definition, state, relay, speed, dt);
            } else {
                by_speed(definition, state);
            }
        }
        2 => by_spare_power(definition, state, power),
        3 => {
            if let Some(relay) = by_current {
                go_by_current(definition, state, relay, speed, dt);
            }
        }
        4 => {
            if let Some(relay) = by_resistance {
                go_by_resistance(definition, state, relay, dt);
            }
        }
        41 => at_full_power(definition, state, speed),
        45 => from_position_11(definition, state),
        46 => from_position_12(definition, state),
        _ => {}
    }
    if state.controllers.second != before {
        turn.sound(VehicleSound::Relay);
        turn.sound(VehicleSound::ShuntField);
    }
}

/// How many stages the second controller has.
fn stages(definition: &VehicleDefinition) -> i32 {
    definition.fiz.control.second_positions
}

/// Type 0: by the current of the motors, whose thresholds go with the power.
fn by_motor_current(definition: &VehicleDefinition, state: &mut VehicleState, position_ratio: f64) {
    let current = state.traction.motor_current;
    let stage = &mut state.controllers.second;
    if *stage < stages(definition) && current <= relay(definition, *stage).up * position_ratio {
        *stage += 1;
    }
    if *stage > 0 && current >= relay(definition, *stage).down * position_ratio {
        *stage -= 1;
    }
}

/// Type 1: by the speed.
fn by_speed(definition: &VehicleDefinition, state: &mut VehicleState) {
    let speed = state.body.speed;
    let stage = &mut state.controllers.second;
    if *stage < stages(definition) && relay(definition, *stage).up < speed {
        *stage += 1;
    }
    if *stage > 0 && relay(definition, *stage).down > speed {
        *stage -= 1;
    }
}

/// Type 2: up by the speed while the engine has power to spare, down by the current.
fn by_spare_power(definition: &VehicleDefinition, state: &mut VehicleState, power: f64) {
    let speed = state.body.speed;
    let traction = &state.traction;
    let stage = &mut state.controllers.second;
    if *stage < stages(definition)
        && relay(definition, *stage).up < speed
        && traction.engine_power < power * 0.99
    {
        *stage += 1;
    }
    if *stage > 0 && relay(definition, *stage).down < traction.motor_current {
        *stage -= 1;
    }
}

/// Type 3, as on the SM31 (S. Węclewski, "Lokomotywy spalinowe serii SM31", p. 114-115): up by the speed, with a delay, while
/// the current relay of a motor is released; down by the speed, or at once to the full field when that relay picks up.
fn go_by_current(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    config: &fiz::ShuntCurrentRelay,
    speed: f64,
    dt: f64,
) {
    let stage = state.controllers.second;
    let row = relay(definition, stage);
    let axles = state.controllers.disconnector.powered_axles.max(1);
    let input = CurrentRelayInputs {
        motor_current: state.traction.motor_current.abs() / f64::from(axles),
        // the contacts are those of the speedometer, driven from a wheelset
        speed: speed.abs() * 3.6,
        stage,
        stages: stages(definition),
        up_speed: row.up,
        down_speed: row.down,
        dt,
    };
    state.controllers.second = state.traction.shunt_current_relay.update(config, &input);
}

/// What a step of the relays of type 3 goes by.
#[derive(Clone, Copy, Debug, Default)]
struct CurrentRelayInputs {
    /// Of one motor, its magnitude \[A\].
    motor_current: f64,
    /// \[km/h\]
    speed: f64,
    /// The stage of shunting now.
    stage: i32,
    /// The last stage.
    stages: i32,
    /// The speed of going up from the stage \[km/h\].
    up_speed: f64,
    /// The speed of going down from it \[km/h\], which has the hysteresis of its contact in it already.
    down_speed: f64,
    /// \[s\]
    dt: f64,
}

impl ShuntCurrentRelay {
    /// A step of the relays: the stage of shunting they leave.
    fn update(&mut self, config: &fiz::ShuntCurrentRelay, input: &CurrentRelayInputs) -> i32 {
        if config.block > 0.0 {
            if input.motor_current >= config.block {
                self.blocked = true;
            } else if input.motor_current <= config.release {
                self.blocked = false;
            }
        }
        let target = self.target_stage(config, input);
        if target == input.stage {
            self.pending = 0;
            self.timer = 0.0;
            return input.stage;
        }
        let direction = if target > input.stage { 1 } else { -1 };
        if direction != self.pending {
            // a change the other way starts its wait anew
            self.pending = direction;
            self.timer = 0.0;
        }
        self.timer += input.dt;
        if self.timer < if direction > 0 { config.delay } else { DOWN_DELAY } {
            return input.stage;
        }
        self.pending = 0;
        self.timer = 0.0;
        target
    }

    /// The stage the relays aim at.
    fn target_stage(&self, config: &fiz::ShuntCurrentRelay, input: &CurrentRelayInputs) -> i32 {
        if self.blocked {
            return 0;
        }
        // The speed contact of the next stage, closed at its threshold, opens again only under it less the hysteresis: the
        // excitation at its minimum while the stage waits must not stop it from coming.
        let up_speed = if self.pending > 0 {
            input.up_speed - config.speed_hysteresis
        } else {
            input.up_speed
        };
        if input.stage < input.stages && input.speed >= up_speed {
            return input.stage + 1;
        }
        if input.stage > 0 && input.speed <= input.down_speed {
            return input.stage - 1;
        }
        input.stage
    }
}

/// Type 4, as the relays RP1 and RP2 of the ST44 (E. Domański, Z. Ożóg, "Lokomotywy spalinowe serii ST44", WKiŁ 1984, ch. 7):
/// by the resistance the generator works on, which grows with the speed.
fn go_by_resistance(
    definition: &VehicleDefinition,
    state: &mut VehicleState,
    config: &fiz::ShuntResistanceRelay,
    dt: f64,
) {
    let input = ResistanceRelayInputs {
        voltage: state.traction.engine_voltage.abs(),
        current: state.traction.motor_current.abs(),
        stage: state.controllers.second,
        last_stage: stages(definition),
        dt,
    };
    state.controllers.second =
        update_resistance_relay(config, &mut state.traction.shunt_resistance_timer, &input);
}

/// What a step of the relays of type 4 goes by.
#[derive(Clone, Copy, Debug, Default)]
struct ResistanceRelayInputs {
    /// Of the generator \[V\].
    voltage: f64,
    /// Of the generator \[A\].
    current: f64,
    /// The stage of shunting now.
    stage: i32,
    /// The last position of the second controller.
    last_stage: i32,
    /// \[s\]
    dt: f64,
}

/// How many stages have relays: from the first, as long as each picks up at a value over 0 and drops out under it.
fn relayed_stages(config: &fiz::ShuntResistanceRelay) -> i32 {
    let stages = config
        .pick_up
        .iter()
        .zip(&config.drop_out)
        .take_while(|(up, down)| **up > 0.0 && down < up);
    i32::try_from(stages.count()).unwrap_or(0)
}

/// A step of the relays of type 4: the stage of shunting they leave.
fn update_resistance_relay(
    config: &fiz::ShuntResistanceRelay,
    timer: &mut f64,
    input: &ResistanceRelayInputs,
) -> i32 {
    // the relay which takes a stage in is the one of that stage, and the one which lets it go that of the stage before
    let of_stage = |values: &[f64; 2], stage: i32| {
        usize::try_from(stage)
            .ok()
            .and_then(|stage| values.get(stage))
            .copied()
    };
    let mut target = input.stage;
    if input.current >= config.least_current {
        let resistance = input.voltage / input.current;
        let top = input.last_stage.min(relayed_stages(config));
        let picks_up = |up: f64| resistance >= up;
        let drops_out = |down: f64| resistance <= down;
        if input.stage < top && of_stage(&config.pick_up, input.stage).is_some_and(picks_up) {
            target = input.stage + 1;
        } else if input.stage > top
            || (input.stage > 0 && of_stage(&config.drop_out, input.stage - 1).is_some_and(drops_out))
        {
            // a stage over those the relays have, set by hand before, goes down as well
            target = input.stage - 1;
        }
    }
    if target == input.stage {
        *timer = 0.0;
        return input.stage;
    }
    *timer += input.dt;
    if *timer < config.delay {
        return input.stage;
    }
    *timer = 0.0;
    target
}

/// Type 41: up by the speed at full power, the engine slowed down, down by the current.
fn at_full_power(definition: &VehicleDefinition, state: &mut VehicleState, speed: f64) {
    let full_power = positions::is_max_power(definition, state);
    let traction = &mut state.traction;
    let stage = &mut state.controllers.second;
    if *stage < stages(definition) && full_power && speed * 3.6 > relay(definition, *stage).up {
        *stage += 1;
        traction.revolutions *= 0.73;
    }
    if *stage > 0 && traction.motor_current > relay(definition, *stage).down {
        *stage -= 1;
    }
}

/// The stages the lower positions of the controller leave: two under the 11th, none under the 8th.
fn limit_by_position(main: i32, stage: &mut i32) {
    if main < 11 {
        *stage = (*stage).min(2);
    }
    if main < 8 {
        *stage = 0;
    }
}

/// Type 45: by the current and the speed, up from the 11th position.
fn from_position_11(definition: &VehicleDefinition, state: &mut VehicleState) {
    let (speed, current) = (state.body.speed, state.traction.motor_current);
    let main = state.controllers.main;
    let stage = &mut state.controllers.second;
    if *stage < stages(definition) && main >= 11 {
        if current < relay(definition, *stage).up {
            *stage += 1;
        }
        // too slow for the second or the third stage
        if *stage > 1 && speed < relay(definition, *stage - 1).down {
            *stage -= 1;
        }
    }
    if *stage > 0 && main < 11 {
        let down = if *stage == 1 {
            current > relay(definition, 0).down
        } else {
            speed < relay(definition, *stage).down
        };
        if down {
            *stage -= 1;
        }
    }
    limit_by_position(main, stage);
}

/// Type 46: by the current and the speed, up from the 12th position, down under it below 50 km/h; what is on already stays
/// above that speed.
fn from_position_12(definition: &VehicleDefinition, state: &mut VehicleState) {
    let (speed, current) = (state.body.speed, state.traction.motor_current);
    let main = state.controllers.main;
    let stage = &mut state.controllers.second;
    let row = |stage| relay(definition, stage);
    if main >= 12 && *stage < stages(definition) {
        // an even stage goes by the current, an odd one by the current of the row before it and the speed of its own
        let up = if *stage % 2 == 0 {
            row(*stage).up > current
        } else {
            row(*stage - 1).up > current && row(*stage).up < speed
        };
        if up {
            *stage += 1;
        }
    }
    if main < 12 && *stage > 0 && speed < 50.0 {
        let down = if *stage % 2 == 0 {
            row(*stage).down < current
        } else {
            row(*stage + 1).down < current && row(*stage).down > speed
        };
        if down {
            *stage -= 1;
        }
    }
    limit_by_position(main, stage);
}

#[cfg(test)]
mod tests;
