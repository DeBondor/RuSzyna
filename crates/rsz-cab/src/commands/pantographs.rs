// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/pantographcommands.cpp
//! The pantographs: their valves one by one, by a selector or all together, and their small compressor.

use rsz_core::End;
use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::types::{Operation, Scope};
use rsz_vehicle_def::cab::{Control, ControlType};

use crate::cab::CabInput;
use crate::work::{Work, on};

/// Over this pressure \[bar\] the small compressor doesn't start.
const COMPRESSOR_LIMIT: f64 = 4.8;

pub(super) fn handle(work: &mut Work, input: &CabInput) {
    let phase = input.phase;
    match input.command {
        C::PantographToggleFront => toggle(work, phase, End::Front),
        C::PantographToggleRear => toggle(work, phase, End::Rear),
        C::PantographRaiseFront => operate(work, phase, End::Front, true),
        C::PantographRaiseRear => operate(work, phase, End::Rear, true),
        C::PantographLowerFront => operate(work, phase, End::Front, false),
        C::PantographLowerRear => operate(work, phase, End::Rear, false),
        C::PantographLowerAll => lower_all(work, phase),
        C::PantographSelectNext | C::PantographSelectPrevious => {
            if input.is_press() && work.has(Control::PantSelectSwitch) {
                let up = input.command == C::PantographSelectNext;
                change_selection(work, if up { 1 } else { -1 });
            }
        }
        C::PantographToggleSelected => toggle_selected(work, phase),
        C::PantographRaiseSelected => operate_selected(work, phase, true),
        C::PantographLowerSelected => operate_selected(work, phase, false),
        C::PantographValvesUpdate | C::PantographValvesOff => {
            valves(work, phase, input.command == C::PantographValvesUpdate)
        }
        C::PantographCompressorValveToggle
        | C::PantographCompressorValveEnable
        | C::PantographCompressorValveDisable => {
            if input.is_press() && has_device(work, work.is_present(Control::PantCompressorValveSwitch)) {
                let main = match input.command {
                    C::PantographCompressorValveEnable => true,
                    C::PantographCompressorValveDisable => false,
                    _ => !work.controlled().electrics.pantograph_air.connected_to_main,
                };
                work.tell_controlled(V::PantographsToMainReservoir { on: main });
                work.set(Control::PantCompressorValveSwitch, on(!main));
            }
        }
        C::PantographCompressorActivate => compressor(work, phase),
        _ => {}
    }
}

/// The devices of the engine room are there in a cab only with a control of their own.
fn has_device(work: &Work, has_control: bool) -> bool {
    has_control || (work.cab.units.occupied == work.cab.units.pantographs && work.is_engine_room())
}

/// The switches of the pantographs spring back.
fn is_impulse(work: &Work) -> bool {
    work.occupied_kind().fiz.control.switches.pantograph == "impulse"
}

/// What is done in the engine room is done by hand at the valves of this vehicle.
fn scope(work: &Work) -> Scope {
    if work.is_engine_room() {
        Scope::Local
    } else {
        Scope::Consist
    }
}

fn tell_valve(work: &mut Work, end: End, operation: Operation) {
    let scope = scope(work);
    work.tell_occupied(V::OperatePantographValve {
        end,
        operation,
        scope,
    });
}

fn toggle(work: &mut Work, phase: Phase, end: End) {
    // with a selector the valves can't be worked one by one
    if work.has(Control::PantSelectSwitch) {
        return;
    }
    match phase {
        Phase::Press => {
            let pantograph = &work.collecting().electrics.pantographs[end];
            // it is up also after a switch which springs back
            let is_up = pantograph.valve.enabled || pantograph.active;
            operate(work, phase, end, !is_up);
        }
        Phase::Release if is_impulse(work) => tell_valve(work, end, Operation::None),
        _ => {}
    }
}

fn operate(work: &mut Work, phase: Phase, end: End, up: bool) {
    if work.has(Control::PantSelectSwitch) {
        return;
    }
    let (raise, lower) = match end {
        End::Front => (Control::PantFrontSwitch, Control::PantFrontOffSwitch),
        End::Rear => (Control::PantRearSwitch, Control::PantRearOffSwitch),
    };
    let impulse = is_impulse(work);
    let control = if up || !impulse { raise } else { lower };
    if !work.is_engine_room() && !work.has(control) {
        return;
    }
    match phase {
        Phase::Press => {
            let operation = match (up, impulse) {
                (true, true) => Operation::EnableOn,
                (true, false) => Operation::Enable,
                (false, true) => Operation::DisableOn,
                (false, false) => Operation::Disable,
            };
            tell_valve(work, end, operation);
        }
        Phase::Release if impulse => tell_valve(work, end, Operation::None),
        _ => {}
    }
}

fn lower_all(work: &mut Work, phase: Phase) {
    if phase == Phase::Repeat || !work.is_present(Control::PantAllOffSwitch) {
        return;
    }
    let stays = work
        .gauge(Control::PantAllOffSwitch)
        .is_some_and(|gauge| gauge.kind() == ControlType::Toggle);
    if !stays {
        let pressed = phase == Phase::Press;
        work.tell_controlled(V::DropAllPantographs {
            on: pressed,
            scope: Scope::Consist,
        });
        work.switch(Control::PantAllOffSwitch, on(pressed));
    } else if phase == Phase::Press {
        let down = !work.collecting().electrics.pantograph_circuit.all_down;
        work.tell_collecting(V::DropAllPantographs {
            on: down,
            scope: Scope::Consist,
        });
        let state = on(work.collecting().electrics.pantograph_circuit.all_down);
        work.switch(Control::PantAllOffSwitch, state);
    }
}

/// The valve of all pantographs asked for something.
fn tell_common_valve(work: &mut Work, operation: Operation) {
    work.tell_occupied(V::OperatePantographsValve {
        operation,
        scope: Scope::Consist,
    });
}

fn stays(work: &Work, control: Control) -> bool {
    work.gauge(control)
        .is_none_or(|gauge| gauge.kind() == ControlType::Toggle)
}

fn toggle_selected(work: &mut Work, phase: Phase) {
    match phase {
        Phase::Press => {
            // the selector may not have been moved since somebody came into the cab: the valves are set by it. A cab without one
            // leaves them to the switches of the pantographs (MaSzyna #1343)
            if work.has(Control::PantSelectSwitch) && !work.has(Control::PantValvesSwitch) {
                update_valves(work);
            }
            let valve = &work.collecting().electrics.pantograph_air.valve;
            let is_open = valve.enabled || valve.active;
            operate_selected(work, phase, !is_open);
        }
        Phase::Release => release_selected(work),
        Phase::Repeat => {}
    }
}

/// What springs back does so.
fn release_selected(work: &mut Work) {
    if work.has(Control::PantSelectedOffSwitch) {
        if !stays(work, Control::PantSelectedSwitch) {
            tell_common_valve(work, Operation::EnableOff);
            work.switch(Control::PantSelectedSwitch, 0.0);
        }
        if !stays(work, Control::PantSelectedOffSwitch) {
            tell_common_valve(work, Operation::DisableOff);
            work.switch(Control::PantSelectedOffSwitch, 0.0);
        }
    } else if !stays(work, Control::PantSelectedSwitch) {
        // one switch for both, with its rest in the middle
        tell_common_valve(work, Operation::None);
        work.switch(Control::PantSelectedSwitch, 0.5);
    }
}

fn operate_selected(work: &mut Work, phase: Phase, up: bool) {
    match phase {
        Phase::Press if up => {
            let springs = !stays(work, Control::PantSelectedSwitch);
            tell_common_valve(
                work,
                if springs {
                    Operation::EnableOn
                } else {
                    Operation::Enable
                },
            );
            work.switch(Control::PantSelectedSwitch, 1.0);
        }
        Phase::Press => {
            let springs = !stays(work, Control::PantSelectedOffSwitch);
            tell_common_valve(
                work,
                if springs {
                    Operation::DisableOn
                } else {
                    Operation::Disable
                },
            );
            if work.has(Control::PantSelectedOffSwitch) {
                work.switch(Control::PantSelectedOffSwitch, 1.0);
            } else {
                work.switch(Control::PantSelectedSwitch, 0.0);
            }
        }
        Phase::Release => release_selected(work),
        Phase::Repeat => {}
    }
}

/// Sets both valves by the preset of the cab (`update_pantograph_valves`): a digit tells the pantographs which are to be up, 1 the
/// one ahead, 2 the one behind.
fn update_valves(work: &mut Work) {
    let end = work.end();
    let selection = usize::try_from(work.occupied().electrics.pantograph_circuit.presets[end]).unwrap_or(0);
    let presets = &work.occupied_kind().fiz.control.switches.pantograph_presets;
    let Some(preset) = presets
        .as_bytes()
        .get(selection)
        .map(|digit| digit.wrapping_sub(b'0'))
    else {
        return;
    };
    for (pantograph, bit) in [(end, 1), (end.other(), 2)] {
        let operation = if preset & bit != 0 {
            Operation::Enable
        } else {
            Operation::Disable
        };
        work.tell_occupied(V::OperatePantographValve {
            end: pantograph,
            operation,
            scope: Scope::Consist,
        });
    }
}

/// Goes on in the list of the presets, or back (`change_pantograph_selection`).
pub(crate) fn change_selection(work: &mut Work, change: i32) {
    let end = work.end();
    let last = work
        .occupied_kind()
        .fiz
        .control
        .switches
        .pantograph_presets
        .len()
        .saturating_sub(1);
    let last = i32::try_from(last).unwrap_or(0);
    let before = work.occupied().electrics.pantograph_circuit.presets[end];
    let after = before.saturating_add(change).clamp(0, last);
    if after != before {
        // the vehicle keeps it: another computer, and a saved drive, have it from there
        work.tell_occupied(V::SetPantographPreset { end, preset: after });
    }
    if after != before && !work.has(Control::PantValvesSwitch) {
        update_valves(work);
    }
}

fn valves(work: &mut Work, phase: Phase, update: bool) {
    let has_two = work.has(Control::PantValvesUpdateButton) && work.has(Control::PantValvesOffButton);
    let (control, active, rest) = match (has_two, update) {
        (true, true) => (Control::PantValvesUpdateButton, 1.0, 0.5),
        (true, false) => (Control::PantValvesOffButton, 1.0, 0.0),
        (false, true) => (Control::PantValvesSwitch, 1.0, 0.5),
        (false, false) => (Control::PantValvesSwitch, 0.0, 0.5),
    };
    match phase {
        Phase::Press => {
            if update {
                update_valves(work);
            } else {
                for end in End::BOTH {
                    let operation = Operation::Disable;
                    work.tell_occupied(V::OperatePantographValve {
                        end,
                        operation,
                        scope: Scope::Consist,
                    });
                }
            }
            work.switch(control, active);
        }
        Phase::Release => work.switch(control, rest),
        Phase::Repeat => {}
    }
}

fn compressor(work: &mut Work, phase: Phase) {
    if !has_device(work, work.has(Control::PantCompressorSwitch)) {
        return;
    }
    let held = phase != Phase::Release;
    let state = &work.collecting().electrics;
    let can_run = state.pantograph_air.pressure < COMPRESSOR_LIMIT && state.low_voltage.power_24v;
    if !held || can_run {
        work.tell_collecting(V::PantographCompressorSwitch { on: held });
    }
    work.set(Control::PantCompressorSwitch, on(held));
}
