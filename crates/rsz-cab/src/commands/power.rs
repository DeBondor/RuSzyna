// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/powercommands.cpp, vehicle/linebreaker.cpp, vehicle/holdcoillever.h, vehicle/enginestart.cpp
//! The line breakers, or the starters of the engines, of the own vehicle and of others in multiple; the contactors, the relays, the
//! excitation, the switches of the coolers.

use rsz_core::{End, VehicleId};
use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::controllers::{disconnector, positions};
use rsz_physics::diesel;
use rsz_physics::diesel::state::CoolingSwitches;
use rsz_physics::electrics;
use rsz_physics::traction::cut::current_switch_on;
use rsz_physics::types::{CoolingSwitchKind, Scope};
use rsz_vehicle_def::cab::{Control, ControlType};
use rsz_vehicle_def::fiz::{Couplings, EngineKind, TrainKind};

use super::number;
use crate::cab::{BreakerControl, CabInput, RemoteBreaker};
use crate::panel::Panel;
use crate::work::{Work, on};

/// The controls of the line breakers of the second and the third vehicle: the switch, the button on, the button off.
pub(crate) const REMOTE_CONTROLS: [[Control; 3]; 2] = [
    [
        Control::MainBSwitch,
        Control::MainBOnButton,
        Control::MainBOffButton,
    ],
    [
        Control::MainCSwitch,
        Control::MainCOnButton,
        Control::MainCOffButton,
    ],
];

pub(super) fn handle(work: &mut Work, input: &CabInput) {
    let phase = input.phase;
    match input.command {
        C::LineBreakerToggle => toggle(work, phase),
        C::LineBreakerOpen => open(work, phase),
        C::LineBreakerClose => close(work, phase),
        C::LineBreakerToggleB => remote_toggle(work, phase, 0),
        C::LineBreakerToggleC => remote_toggle(work, phase, 1),
        C::LineBreakerOpenB => remote_open(work, phase, 0),
        C::LineBreakerOpenC => remote_open(work, phase, 1),
        C::LineBreakerCloseB => remote_close(work, phase, 0),
        C::LineBreakerCloseC => remote_close(work, phase, 1),
        C::MotorConnectorsOpen => connectors_open(work, phase),
        C::MotorConnectorsClose => connectors_close(work, phase),
        C::MotorDisconnect => {
            // only in the engine room; in a unit, in the motor car
            let is_there = if work.is_unit() {
                work.cab.units.controlled == work.cab.units.occupied
            } else {
                work.is_engine_room()
            };
            if input.is_press() && is_there {
                work.tell_controlled(V::CutOffEngine);
            }
        }
        C::MotorOverloadRelayThresholdToggle
        | C::MotorOverloadRelayThresholdSetLow
        | C::MotorOverloadRelayThresholdSetHigh => {
            if input.is_press() {
                let high = match input.command {
                    C::MotorOverloadRelayThresholdSetLow => false,
                    C::MotorOverloadRelayThresholdSetHigh => true,
                    _ => !is_threshold_high(work),
                };
                work.tell_controlled(V::CurrentSwitch { on: high });
                let state = on(work.controlled().traction.high_overload_threshold);
                work.switch(Control::MaxCurrentSwitch, state);
            }
        }
        C::MotorOverloadRelayReset => {
            if phase != Phase::Repeat {
                work.switch(Control::FuseButton, on(input.is_press()));
            }
            if input.is_press() {
                work.tell_controlled(V::FuseOn {
                    scope: Scope::Consist,
                });
            }
        }
        C::EmergencyMotorsToggle => {
            // it moves only with the master controller at 0
            if input.is_press() && disconnector::is_available(work.controlled_kind()) {
                let was_on = work.controlled().controllers.disconnector.on;
                work.tell_controlled(V::EmergencyMotorsSwitch { on: !was_on });
                let state = on(work.controlled().controllers.disconnector.on);
                work.switch(Control::EmergencyMotorsSwitch, state);
            }
        }
        C::EmergencyExcitationToggle => {
            if input.is_press() && diesel::guard::has_emergency_excitation(work.controlled_kind()) {
                let was_on = work.controlled().diesel.guard.emergency_excitation;
                work.tell_controlled(V::EmergencyExcitationSwitch { on: !was_on });
                let state = on(work.controlled().diesel.guard.emergency_excitation);
                work.switch(Control::EmergencyExcitationSwitch, state);
            }
        }
        C::CoolingAutomaticToggle => cooling(work, phase, CoolingSwitchKind::Automatic),
        C::WaterShuttersToggle => cooling(work, phase, CoolingSwitchKind::WaterShutters),
        C::OilShuttersToggle => cooling(work, phase, CoolingSwitchKind::OilShutters),
        C::RadiatorFanToggle => cooling(work, phase, CoolingSwitchKind::Fan),
        C::UniversalRelayReset1 | C::UniversalRelayReset2 | C::UniversalRelayReset3 => {
            let button = number(input.command, C::UniversalRelayReset1) as u8;
            if input.is_press() {
                work.tell_occupied(V::UniversalResetButton {
                    button,
                    scope: Scope::Consist,
                });
            }
            if phase != Phase::Repeat {
                work.set(Control::RelayResetButton(button), on(input.is_press()));
            }
        }
        _ => {}
    }
}

/// Whether the button which opens the line breaker is a lever that stays where it is put: it feeds the hold coil of the breaker or
/// cuts it off, and the breaker can't be closed while it does.
pub(crate) fn is_hold_coil_lever(panel: &Panel) -> bool {
    panel.gauge(Control::MainOffButton).is_some_and(|gauge| {
        gauge.is_present() && gauge.declares_kind() && gauge.kind() == ControlType::Toggle
    })
}

/// Whether a position of that lever cuts the coil off.
pub(crate) fn cuts_off(position: f32) -> bool {
    position > 0.5
}

/// What a press of the key of the line breaker does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Pressed {
    /// Nothing.
    Nothing,
    /// The control goes on, and the breaker closes if it can.
    Close,
    /// The control goes off, and the breaker opens.
    Open,
}

/// `stays` tells of a single lever which stays where it was put, `is_lever_on` that it stands on. Such a lever doesn't follow the
/// breaker: knocked out, by the relay of the converter say, the breaker opens with the lever left on, and the lever has to go off
/// before it can go on again.
fn pressed(state: BreakerControl, stays: bool, is_lever_on: bool) -> Pressed {
    match state {
        BreakerControl::Closed => Pressed::Open,
        BreakerControl::Closing => Pressed::Nothing,
        BreakerControl::Open if stays && is_lever_on => Pressed::Open,
        BreakerControl::Open => Pressed::Close,
    }
}

fn is_plain_toggle(work: &Work, control: Control) -> bool {
    work.gauge(control)
        .is_none_or(|gauge| gauge.kind() == ControlType::Toggle)
}

fn toggle(work: &mut Work, phase: Phase) {
    match phase {
        Phase::Press => {
            let stays = !work.is_present(Control::MainOnButton)
                && !work.is_present(Control::MainOffButton)
                && work.is_present(Control::MainSwitch)
                && is_plain_toggle(work, Control::MainSwitch);
            let is_lever_on = work.target(Control::MainSwitch) > 0.5;
            match pressed(work.cab.breaker, stays, is_lever_on) {
                Pressed::Close => {
                    if is_hold_coil_lever(&work.cab.panel) && cuts_off(work.target(Control::MainOffButton)) {
                        // the one key works both controls: the lever goes back first, or the breaker couldn't close
                        work.switch(Control::MainOffButton, 0.0);
                    }
                    close(work, phase);
                }
                Pressed::Open => open(work, phase),
                Pressed::Nothing => {}
            }
        }
        Phase::Release => {
            // only what springs back cares about being let go
            if work.is_present(Control::MainOnButton) || !is_plain_toggle(work, Control::MainSwitch) {
                if work.cab.breaker == BreakerControl::Open {
                    // after opening, or holding for too short a time to close
                    open(work, phase);
                } else {
                    close(work, phase);
                }
            }
            // the ignition key works without a submodel, so that vehicles without any drawn controls can be started
            work.set(Control::IgnitionKey, 0.0);
        }
        Phase::Repeat => {}
    }
}

fn open(work: &mut Work, phase: Phase) {
    match phase {
        Phase::Press => {
            if is_hold_coil_lever(&work.cab.panel) {
                // it goes over to its other position and stays there
                let cuts = !cuts_off(work.target(Control::MainOffButton));
                work.switch(Control::MainOffButton, on(cuts));
                if !cuts {
                    // the coil is fed again, which by itself doesn't close the breaker
                    return;
                }
            } else if work.is_present(Control::MainOffButton) {
                work.switch(Control::MainOffButton, 1.0);
            } else if work.is_present(Control::MainSwitch) {
                work.switch(Control::MainSwitch, 0.0);
            } else if work.is_present(Control::MainOnButton) && !stops_with_starter(work) {
                // there is nothing to open it with; the button moves so that the key does something to be seen
                work.switch(Control::MainOnButton, 1.0);
                return;
            }
            // a diesel with only the button of its starter gets its engine stopped, and the button stays put: held down it would
            // start the engine again
            work.cab.helpers.main_relay_time = 0.0;
            // the ignition key goes back as well: left turned, it would start the engine again (MaSzyna #1343)
            work.set(Control::IgnitionKey, 0.0);
            if work.cab.breaker == BreakerControl::Open {
                return;
            }
            let scope = electrics::main_switch::main_switch_scope(work.controlled_kind());
            if work.tell_controlled(V::MainSwitch { on: false, scope }) {
                work.cab.breaker = BreakerControl::Open;
                if scope != Scope::Local {
                    // the others stopped along: their switches go off too, left on they'd start them again
                    for [switch, ..] in REMOTE_CONTROLS {
                        if work.is_present(switch) && is_plain_toggle(work, switch) {
                            work.set(switch, 0.0);
                        }
                    }
                }
            }
        }
        Phase::Release => {
            // which of the two buttons was used isn't known
            if work.is_present(Control::MainOnButton) {
                work.switch(Control::MainOnButton, 0.0);
            }
            if work.is_present(Control::MainOffButton) && !is_hold_coil_lever(&work.cab.panel) {
                work.switch(Control::MainOffButton, 0.0);
            }
            if work.is_present(Control::MainSwitch) {
                let rest = if is_plain_toggle(work, Control::MainSwitch) {
                    0.0
                } else {
                    0.5
                };
                work.switch(Control::MainSwitch, rest);
            }
        }
        Phase::Repeat => {}
    }
}

/// A diesel which has only the button of its starter stops by the key all the same (`MainCircuitOpensWithStarterOnly`).
fn stops_with_starter(work: &Work) -> bool {
    matches!(
        work.controlled_kind().engine(),
        EngineKind::DieselEngine | EngineKind::DieselElectric
    )
}

fn close(work: &mut Work, phase: Phase) {
    match phase {
        Phase::Press => {
            // the breaker itself closes in the update, once the control was held long enough
            if work.is_present(Control::MainOnButton) {
                work.switch(Control::MainOnButton, 1.0);
            } else if work.is_present(Control::MainSwitch) {
                work.switch(Control::MainSwitch, 1.0);
            } else {
                work.set(Control::IgnitionKey, 1.0);
                work.cab.helpers.key_by_itself = false;
            }
        }
        Phase::Release => {
            if work.is_present(Control::MainOnButton) {
                work.switch(Control::MainOnButton, 0.0);
            } else if work.is_present(Control::MainSwitch) && !is_plain_toggle(work, Control::MainSwitch) {
                work.switch(Control::MainSwitch, 0.5);
            }
            // the key held in place of a switch
            work.set(Control::IgnitionKey, 0.0);
            if work.cab.breaker == BreakerControl::Closed {
                return;
            }
            // a diesel started in the update already; the others close as the button is let go
            let is_series = work.controlled_kind().engine() == EngineKind::ElectricSeriesMotor;
            if work.cab.breaker == BreakerControl::Closing && is_series {
                finish_closing(work);
            }
            work.cab.helpers.main_relay_time = 0.0;
        }
        Phase::Repeat => {}
    }
}

/// Closes the breaker, or finds that it doesn't.
pub(crate) fn finish_closing(work: &mut Work) {
    let scope = electrics::main_switch::main_switch_scope(work.controlled_kind());
    let closed = work.tell_controlled(V::MainSwitch { on: true, scope });
    work.cab.breaker = if closed {
        BreakerControl::Closed
    } else {
        BreakerControl::Open
    };
}

/// The vehicle the switch of a remote breaker works.
pub(crate) fn remote_engine(work: &Work, index: usize) -> Option<VehicleId> {
    let cab = work.occupied().cab.occupied;
    work.cab.units.engine(work.fleet, cab, index + 2)
}

/// Its breaker is closed, or its engine runs or starts.
pub(crate) fn is_running(work: &Work, engine: VehicleId) -> bool {
    let state = &work.vehicle(engine).state;
    state.traction.main.line_breaker.closed || state.diesel.engine.startup_requested
}

fn remote_toggle(work: &mut Work, phase: Phase, index: usize) {
    let [switch, on_button, _] = REMOTE_CONTROLS[index];
    match phase {
        Phase::Press => {
            // a switch which stays goes the other way than it stands, one which springs back the other way than the engine is
            let close = if work.is_present(switch) && is_plain_toggle(work, switch) {
                work.target(switch) < 0.5
            } else {
                remote_engine(work, index).is_none_or(|engine| !is_running(work, engine))
            };
            if close {
                remote_close(work, phase, index);
            } else {
                remote_open(work, phase, index);
            }
        }
        Phase::Release => {
            if work.is_present(on_button) || !is_plain_toggle(work, switch) {
                remote_release(work, index);
            }
            work.cab.remote_breakers[index].held_without_switch = false;
        }
        Phase::Repeat => {}
    }
}

fn remote_open(work: &mut Work, phase: Phase, index: usize) {
    let [switch, _, off_button] = REMOTE_CONTROLS[index];
    match phase {
        Phase::Press => {
            if work.is_present(off_button) {
                work.switch(off_button, 1.0);
            } else if work.is_present(switch) {
                work.switch(switch, 0.0);
            }
            work.cab.remote_breakers[index].held_without_switch = false;
            if let Some(engine) = remote_engine(work, index) {
                work.tell(
                    engine,
                    V::MainSwitch {
                        on: false,
                        scope: Scope::Local,
                    },
                );
            }
        }
        Phase::Release => remote_release(work, index),
        Phase::Repeat => {}
    }
}

fn remote_close(work: &mut Work, phase: Phase, index: usize) {
    let [switch, on_button, _] = REMOTE_CONTROLS[index];
    match phase {
        Phase::Press => {
            if work.is_present(on_button) {
                work.switch(on_button, 1.0);
            } else if work.is_present(switch) {
                work.switch(switch, 1.0);
            } else {
                // no switch in the cab, the command alone holds it
                work.cab.remote_breakers[index].held_without_switch = true;
            }
        }
        Phase::Release => remote_release(work, index),
        Phase::Repeat => {}
    }
}

/// What springs back does so, whichever way it was pressed.
fn remote_release(work: &mut Work, index: usize) {
    let [switch, on_button, off_button] = REMOTE_CONTROLS[index];
    for button in [on_button, off_button] {
        if work.is_present(button) {
            work.switch(button, 0.0);
        }
    }
    if work.is_present(switch) && !is_plain_toggle(work, switch) {
        work.switch(switch, 0.5);
    }
    work.cab.remote_breakers[index].held_without_switch = false;
}

/// The switches of the other engines for a time \[s\] (`update_remote_linebreakers`): each has to be held closed for the delay of its
/// vehicle, with that ready for it.
pub(crate) fn update_remote(work: &mut Work, dt: f64) {
    for (index, [switch, on_button, off_button]) in REMOTE_CONTROLS.into_iter().enumerate() {
        let is_down = |work: &Work, control| work.is_present(control) && work.target(control) > 0.95;
        let is_closing = work.cab.remote_breakers[index].held_without_switch
            || is_down(work, switch)
            || is_down(work, on_button);
        let is_opening = is_down(work, off_button);
        let engine = remote_engine(work, index);
        // the button of an electric locomotive closes the breaker when it is let go
        let on_release = work.is_present(on_button)
            && engine
                .is_some_and(|id| work.vehicle(id).definition().engine() == EngineKind::ElectricSeriesMotor);
        step_remote(work, index, engine, is_closing, is_opening, on_release, dt);
    }
}

fn step_remote(
    work: &mut Work,
    index: usize,
    engine: Option<VehicleId>,
    is_closing: bool,
    is_opening: bool,
    on_release: bool,
    dt: f64,
) {
    let mut breaker = work.cab.remote_breakers[index];
    if breaker.engine != engine {
        // another vehicle under the switch
        breaker = RemoteBreaker {
            held_without_switch: breaker.held_without_switch,
            engine,
            ..RemoteBreaker::default()
        };
    }
    if let Some(engine) = engine {
        if is_opening || is_running(work, engine) {
            (breaker.held_time, breaker.ready) = (0.0, false);
        } else {
            let can_close = is_closing
                && work
                    .fleet
                    .with_turn(engine, electrics::main_switch::main_switch_check)
                    == Some(true);
            if can_close {
                breaker.held_time += dt;
            }
            let vehicle = work.vehicle(engine);
            let delay = positions::delays(vehicle.definition(), &vehicle.state).initial;
            breaker.ready |= breaker.held_time > delay;
            if breaker.ready && !(on_release && is_closing) {
                work.tell(
                    engine,
                    V::MainSwitch {
                        on: true,
                        scope: Scope::Local,
                    },
                );
                (breaker.held_time, breaker.ready) = (0.0, false);
            }
            if !is_closing {
                breaker.held_time = 0.0;
            }
        }
    }
    work.cab.remote_breakers[index] = breaker;
}

/// The contactors of the other half of an ET41 or an ET42 are held open along (`set_paired_open_motor_connectors_button`).
fn force_paired(work: &mut Work, forced: bool) {
    if !matches!(
        work.controlled_kind().train_kind(),
        TrainKind::Et41 | TrainKind::Et42
    ) {
        return;
    }
    let halves: Vec<_> = End::BOTH
        .into_iter()
        .filter_map(|end| {
            let coupler = &work.controlled().couplers[end];
            coupler
                .coupled
                .filter(|_| coupler.couplings.has(Couplings::PERMANENT))
        })
        .map(|half| half.vehicle)
        .collect();
    for half in halves {
        if work.fleet.vehicle(half).is_some() {
            work.tell(half, V::ForceLineContactorsOpen { on: forced });
        }
    }
}

fn force_contactors(work: &mut Work, forced: bool) {
    work.tell_controlled(V::ForceLineContactorsOpen { on: forced });
    force_paired(work, forced);
}

/// The switch of the contactors stays where it is put.
fn has_contactor_switch(work: &Work) -> bool {
    work.controlled_kind().fiz.control.switches.line_contactors == "toggle"
}

fn connectors_open(work: &mut Work, phase: Phase) {
    if !work.is_present(Control::StlinOffButton) {
        return;
    }
    match phase {
        Phase::Press if !work.controlled().traction.main.contactors.forced_open => {
            work.switch(Control::StlinOffButton, 1.0);
            force_contactors(work, true);
        }
        Phase::Press => connectors_close(work, phase),
        Phase::Release if !has_contactor_switch(work) => {
            work.switch(Control::StlinOffButton, 0.0);
            force_contactors(work, false);
        }
        _ => {}
    }
}

fn connectors_close(work: &mut Work, phase: Phase) {
    if !work.is_present(Control::StlinOffButton) || phase != Phase::Press {
        return;
    }
    if has_contactor_switch(work) {
        work.switch(Control::StlinOffButton, 0.0);
    }
    if work.controlled().traction.main.contactors.forced_open {
        force_contactors(work, false);
    }
}

/// The switch of the overload relay stands on its high threshold, or on the shunting mode where it switches that.
pub(crate) fn is_threshold_high(work: &Work) -> bool {
    current_switch_on(work.controlled_kind(), work.controlled())
}

/// The control and the state of a switch of the coolers.
pub(crate) fn cooling_switch(which: CoolingSwitchKind, switches: &CoolingSwitches) -> (Control, bool) {
    match which {
        CoolingSwitchKind::Automatic => (Control::CoolingAutoSwitch, switches.automatic),
        CoolingSwitchKind::WaterShutters => (Control::WaterShuttersSwitch, switches.water_shutters),
        CoolingSwitchKind::OilShutters => (Control::OilShuttersSwitch, switches.oil_shutters),
        CoolingSwitchKind::Fan => (Control::RadiatorFanSwitch, switches.fan),
    }
}

fn cooling(work: &mut Work, phase: Phase, which: CoolingSwitchKind) {
    if phase != Phase::Press || !work.controlled_kind().fiz.diesel_electric.cooling.enabled {
        return;
    }
    let (_, was_on) = cooling_switch(which, &work.controlled().diesel.cooling_switches);
    work.tell_controlled(V::CoolingSwitch { which, on: !was_on });
    let (control, state) = cooling_switch(which, &work.controlled().diesel.cooling_switches);
    work.switch(control, on(state));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_goes_by_what_the_cab_knows_of_the_breaker() {
        use BreakerControl as B;
        // a lever which stays, and buttons, with the breaker open
        assert_eq!(pressed(B::Open, false, false), Pressed::Close);
        assert_eq!(pressed(B::Open, true, false), Pressed::Close);
        // knocked out: the lever left on has to go off first
        assert_eq!(pressed(B::Open, true, true), Pressed::Open);
        assert_eq!(pressed(B::Open, false, true), Pressed::Close);
        for (stays, is_on) in [(false, false), (false, true), (true, false), (true, true)] {
            assert_eq!(pressed(B::Closed, stays, is_on), Pressed::Open);
            assert_eq!(pressed(B::Closing, stays, is_on), Pressed::Nothing);
        }
        assert!(!cuts_off(0.0) && !cuts_off(0.5) && cuts_off(1.0));
    }
}
