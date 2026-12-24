// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/components/electrics.cpp (PowerCouplersCheck, LocalPowerVoltage, PowerCouplersVoltage, PowerCouplersCurrent, ConnectedPowerCoupling, GetTrainsetVoltage, GetTrainsetHighVoltage)
//! The power which goes along the train: what a vehicle gives into the cables of its couplers, and what it gets out of them.
//!
//! Each end of a vehicle shows what comes through the vehicle from its other end, or from its own sources. The neighbour
//! there takes it from there in its own step, so a voltage goes along the train by a vehicle in a step.

use rsz_core::End;
use rsz_vehicle_def::fiz::{Couplings, SourceDetails, SourceKind};

use super::battery::nominal_battery_voltage;
use super::sources::{induction_braking_factor, main_circuit_powered, traction_source_voltage};
use crate::couplers::state::{PowerCoupling, PowerCouplings, PowerLine};
use crate::fleet::Turn;
use crate::numbers::max;
use crate::state::VehicleState;
use crate::types::CouplingSet;

/// The voltage from which a vehicle counts as a source \[V\].
const SOURCE: f64 = 1.0;
/// The voltage from which a line is live \[V\].
const LIVE: f64 = 0.1;
/// The resistance of the line in a vehicle \[Ohm\].
const RESISTANCE: f64 = 0.02;

/// The lines of a vehicle coupled with an end: what it shows there, and the currents at its far end \[A\]. No vehicle changes them
/// while another one has its turn, so they are looked up once for all three.
#[derive(Clone, Copy)]
struct Joined {
    near: PowerCouplings,
    beyond: [f64; 3],
}

/// The vehicles coupled with the front and with the rear end.
type BothEnds = [Option<Joined>; 2];

fn look_up(turn: &Turn<'_, '_>) -> BothEnds {
    let at = |end: End| {
        let next = turn.coupled(end)?;
        let far = &next.far_coupler().power;
        Some(Joined {
            near: next.coupler().power,
            beyond: [far.high.current, far.v110.current, far.v24.current],
        })
    };
    // written out: a map over the two ends makes slower code of it
    [at(End::Front), at(End::Rear)]
}

/// The voltage and the current of one kind of a cable go through the couplers of this vehicle. Called for the high voltage,
/// 110 V and 24 V; other couplings carry none.
pub fn power_couplers_check(turn: &mut Turn<'_, '_>, kind: Couplings) {
    let Some(line) = PowerLine::of(kind) else { return };
    let joined = look_up(turn);
    pass_line(turn, line, &joined);
}

/// The same for all three of them, one after another. Returns the voltages the train gives then through the cables of 24 V and of
/// 110 V, as [`trainset_voltage`] tells them.
pub fn all_power_couplers_check(turn: &mut Turn<'_, '_>) -> [f64; 2] {
    let joined = look_up(turn);
    for line in PowerLine::ALL {
        pass_line(turn, line, &joined);
    }
    [
        (PowerLine::V24, Couplings::POWER_24V),
        (PowerLine::V110, Couplings::POWER_110V),
    ]
    .map(|(line, kind)| {
        let at = |end: End| voltage_at(turn, end, joined[end.index()].as_ref(), line, kind);
        max(at(End::Front), at(End::Rear))
    })
}

fn pass_line(turn: &mut Turn<'_, '_>, line: PowerLine, joined: &BothEnds) {
    let voltage = own_voltage(turn, line).abs();
    let source = voltage > SOURCE;
    pass_voltage(turn, line, voltage, source, joined);
    pass_current(turn, line, source, joined);
}

/// The voltage of the sources of the vehicle itself \[V\], noted for the low voltage circuits (`LocalPowerVoltage`).
fn own_voltage(turn: &mut Turn<'_, '_>, line: PowerLine) -> f64 {
    match line {
        PowerLine::High => own_high_voltage(turn),
        PowerLine::V110 => {
            let nominal = nominal_battery_voltage(turn.definition());
            let electrics = &mut turn.state_mut().electrics;
            let voltage = if electrics.converter.running { nominal } else { 0.0 };
            electrics.circuits.v110.voltage = voltage;
            voltage
        }
        PowerLine::V24 => {
            let electrics = &mut turn.state_mut().electrics;
            let voltage = if electrics.low_voltage.battery_on {
                electrics.low_voltage.battery_voltage
            } else {
                0.0
            };
            electrics.circuits.v24.voltage = voltage;
            voltage
        }
    }
}

/// The voltage of the source of the heating, or of the source of the traction if it is higher.
fn own_high_voltage(turn: &Turn<'_, '_>) -> f64 {
    let (definition, state) = (turn.definition(), turn.state());
    let electrics = &state.electrics;
    let mut voltage = 0.0;
    if electrics.heating.on {
        voltage = match definition.fiz.power.heating.kind {
            SourceKind::Generator => {
                electrics.heating.generator_voltage - state.traction.line_current * RESISTANCE
            }
            SourceKind::CurrentCollector => electrics.pantograph_circuit.supply_voltage,
            // the main circuit can be fed by the train, so the source of the vehicle itself is asked for
            SourceKind::Main if main_circuit_powered(turn) => traction_source_voltage(state),
            _ => 0.0,
        };
    }
    if definition.has_collectors() {
        voltage = max(voltage, traction_source_voltage(state));
    }
    voltage
}

/// Whether the far coupling of the vehicle has a cable of the line, and whether the vehicle may feed it by itself.
fn is_led_out(turn: &Turn<'_, '_>, end: End, line: PowerLine, source: bool) -> (bool, bool) {
    let (definition, state) = (turn.definition(), turn.state());
    let couplings = state.couplers[end].couplings;
    if line == PowerLine::High {
        let high = couplings.any(Couplings::HIGH_VOLTAGE);
        let heating = couplings.any(Couplings::HEATING);
        let fed = high || (heating && source && state.electrics.heating.on);
        return (high || heating, fed);
    }
    let coupler = &definition.fiz.couplers[end];
    let present = couplings.has(coupler.power_coupling) && coupler.power.any(line.coupling());
    (present, present)
}

/// The voltage at each end, from the vehicle coupled at the other one or from the own source (`PowerCouplersVoltage`).
fn pass_voltage(turn: &mut Turn<'_, '_>, line: PowerLine, own: f64, source: bool, joined: &BothEnds) {
    for end in End::BOTH {
        let far = end.other();
        let (present, fed) = is_led_out(turn, far, line, source);
        let received = joined[end.index()].as_ref().map(|next| {
            let power = next.near.line(line);
            if power.live { power.voltage } else { 0.0 }
        });
        let couplers = &mut turn.state_mut().couplers;
        let drop = couplers[end].power.line(line).current * RESISTANCE;
        let power = couplers[far].power.line_mut(line);
        power.voltage = own;
        power.live = false;
        power.local = source;
        if let Some(received) = received {
            power.voltage = max(power.voltage, received - drop);
            power.live = received > LIVE && present;
        }
        if source {
            power.voltage = max(power.voltage, own - drop);
            power.live |= own > LIVE && fed;
        }
    }
}

/// What the vehicle draws from a line \[A\] (`PowerCircuitCurrent`).
fn drawn_mut(state: &mut VehicleState, line: PowerLine) -> &mut f64 {
    match line {
        PowerLine::High => &mut state.traction.line_current,
        PowerLine::V110 => &mut state.electrics.circuits.v110.current,
        PowerLine::V24 => &mut state.electrics.circuits.v24.current,
    }
}

/// The currents through the couplers: of a vehicle without a source shared by their voltages, of one with a source added to
/// what it draws itself (`PowerCouplersCurrent`).
///
/// The voltage of an end is what came from the other one, so the current of a vehicle goes through the end away from the
/// source. What the last vehicle of a train draws is lost by that, as in the original.
fn pass_current(turn: &mut Turn<'_, '_>, line: PowerLine, source: bool, joined: &BothEnds) {
    let state = turn.state();
    let at = |end: End| state.couplers[end].power.line(line).voltage;
    // cut to whole volts, as in the original
    let total = f64::from((at(End::Front) + at(End::Rear)) as i32);
    let motors = if line == PowerLine::High {
        state.traction.total_current.abs() * induction_braking_factor(state)
    } else {
        0.0
    };
    for end in End::BOTH {
        turn.state_mut().couplers[end].power.line_mut(line).current = 0.0;
        let Some(next) = &joined[end.index()] else {
            continue;
        };
        let beyond = next.beyond[line as usize];
        let state = turn.state_mut();
        let live = state.couplers[end].power.line(line).live;
        if source {
            if live {
                *drawn_mut(state, line) += beyond;
            }
        } else if total != 0.0 {
            let drawn = *drawn_mut(state, line) + motors;
            let power: &mut PowerCoupling = state.couplers[end].power.line_mut(line);
            power.current = drawn * power.voltage / total;
            if live {
                power.current += beyond;
            }
        }
    }
}

/// The voltage the train gives through these cables \[V\], the higher of both ends (`GetTrainsetVoltage`). Of several kinds of
/// cables the high voltage is taken before 110 V, and this before 24 V.
pub fn trainset_voltage(turn: &Turn<'_, '_>, kinds: Couplings) -> f64 {
    let line = if kinds.any(Couplings::HIGH_VOLTAGE.with(Couplings::HEATING)) {
        PowerLine::High
    } else if kinds.any(Couplings::POWER_110V) {
        PowerLine::V110
    } else if kinds.any(Couplings::POWER_24V) {
        PowerLine::V24
    } else {
        return 0.0;
    };
    let joined = look_up(turn);
    let at = |end: End| voltage_at(turn, end, joined[end.index()].as_ref(), line, kinds);
    max(at(End::Front), at(End::Rear))
}

/// The voltage the vehicle coupled with an end gives through some kinds of cables \[V\].
fn voltage_at(
    turn: &Turn<'_, '_>,
    end: End,
    next: Option<&Joined>,
    line: PowerLine,
    kinds: Couplings,
) -> f64 {
    let Some(next) = next else { return 0.0 };
    let power = next.near.line(line);
    if !power.live {
        return 0.0;
    }
    let couplings = turn.state().couplers[end].couplings;
    let coupler = &turn.definition().fiz.couplers[end];
    let joined = if couplings.has(coupler.power_coupling) {
        couplings.with(coupler.power)
    } else {
        couplings
    };
    if joined.any(kinds) { power.voltage } else { 0.0 }
}

/// The voltage the train gives through the cables of the high voltage, and with the heating switched on through those of the
/// heating \[V\] (`GetTrainsetHighVoltage`).
pub fn trainset_high_voltage(turn: &Turn<'_, '_>) -> f64 {
    let heating = if turn.state().electrics.heating.allowed {
        trainset_voltage(turn, Couplings::HEATING)
    } else {
        0.0
    };
    max(trainset_voltage(turn, Couplings::HIGH_VOLTAGE), heating)
}

/// Whether the heating is fed by the electricity of the train (`HeatingPowerSource.PowerType` of a power cable).
pub(super) fn is_heated_by_train(details: &SourceDetails) -> bool {
    matches!(
        details,
        SourceDetails::PowerCable {
            power: rsz_vehicle_def::fiz::PowerKind::Electric,
            ..
        }
    )
}
