// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/lightcommands.cpp
//! The lamps of the vehicle one by one or by the selector, the dimmer, and the lights of the cab and of the compartments.

use rsz_core::{ByEnd, End, VehicleId};
use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::electrics::lights::{clamp_dimmer_position, preset_cab_light};
use rsz_physics::types::{LampSet, Scope};
use rsz_vehicle::lights::{CUSTOM_POSITION, RED_LAMPS, lamps_of, withdraws_other_request};
use rsz_vehicle_def::cab::{CabPlace, Control};

use crate::cab::{CabInput, CabRequest, RoomLight};
use crate::work::{Work, on};

const ALL: Scope = Scope::Consist;

/// What the driver wants of a lamp.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wish {
    Toggle,
    On,
    Off,
}

/// A lamp with a switch of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Lamp {
    /// Of the end behind the cab.
    is_behind: bool,
    /// The lamp of that end.
    lamp: LampSet,
    control: Control,
    wish: Wish,
}

/// The lamp a command is for. Those behind are named as the driver sees them: the left one there is the right one of that end.
fn lamp_of(command: C) -> Option<Lamp> {
    use LampSet as L;
    let (is_behind, lamp, control, wish) = match command {
        C::HeadlightToggleLeft => (false, L::HEADLIGHT_LEFT, Control::LeftLightSwitch, Wish::Toggle),
        C::HeadlightEnableLeft => (false, L::HEADLIGHT_LEFT, Control::LeftLightSwitch, Wish::On),
        C::HeadlightDisableLeft => (false, L::HEADLIGHT_LEFT, Control::LeftLightSwitch, Wish::Off),
        C::HeadlightToggleRight => (false, L::HEADLIGHT_RIGHT, Control::RightLightSwitch, Wish::Toggle),
        C::HeadlightEnableRight => (false, L::HEADLIGHT_RIGHT, Control::RightLightSwitch, Wish::On),
        C::HeadlightDisableRight => (false, L::HEADLIGHT_RIGHT, Control::RightLightSwitch, Wish::Off),
        C::HeadlightToggleUpper => (false, L::HEADLIGHT_UPPER, Control::UpperLightSwitch, Wish::Toggle),
        C::HeadlightEnableUpper => (false, L::HEADLIGHT_UPPER, Control::UpperLightSwitch, Wish::On),
        C::HeadlightDisableUpper => (false, L::HEADLIGHT_UPPER, Control::UpperLightSwitch, Wish::Off),
        C::RedMarkerToggleLeft => (false, L::RED_LEFT, Control::LeftEndSwitch, Wish::Toggle),
        C::RedMarkerEnableLeft => (false, L::RED_LEFT, Control::LeftEndSwitch, Wish::On),
        C::RedMarkerDisableLeft => (false, L::RED_LEFT, Control::LeftEndSwitch, Wish::Off),
        C::RedMarkerToggleRight => (false, L::RED_RIGHT, Control::RightEndSwitch, Wish::Toggle),
        C::RedMarkerEnableRight => (false, L::RED_RIGHT, Control::RightEndSwitch, Wish::On),
        C::RedMarkerDisableRight => (false, L::RED_RIGHT, Control::RightEndSwitch, Wish::Off),
        C::HeadlightToggleRearLeft => (
            true,
            L::HEADLIGHT_RIGHT,
            Control::RearLeftLightSwitch,
            Wish::Toggle,
        ),
        C::HeadlightEnableRearLeft => (true, L::HEADLIGHT_RIGHT, Control::RearLeftLightSwitch, Wish::On),
        C::HeadlightDisableRearLeft => (true, L::HEADLIGHT_RIGHT, Control::RearLeftLightSwitch, Wish::Off),
        C::HeadlightToggleRearRight => (
            true,
            L::HEADLIGHT_LEFT,
            Control::RearRightLightSwitch,
            Wish::Toggle,
        ),
        C::HeadlightEnableRearRight => (true, L::HEADLIGHT_LEFT, Control::RearRightLightSwitch, Wish::On),
        C::HeadlightDisableRearRight => (true, L::HEADLIGHT_LEFT, Control::RearRightLightSwitch, Wish::Off),
        C::HeadlightToggleRearUpper => (
            true,
            L::HEADLIGHT_UPPER,
            Control::RearUpperLightSwitch,
            Wish::Toggle,
        ),
        C::HeadlightEnableRearUpper => (true, L::HEADLIGHT_UPPER, Control::RearUpperLightSwitch, Wish::On),
        C::HeadlightDisableRearUpper => (true, L::HEADLIGHT_UPPER, Control::RearUpperLightSwitch, Wish::Off),
        C::RedMarkerToggleRearLeft => (true, L::RED_RIGHT, Control::RearLeftEndSwitch, Wish::Toggle),
        C::RedMarkerEnableRearLeft => (true, L::RED_RIGHT, Control::RearLeftEndSwitch, Wish::On),
        C::RedMarkerDisableRearLeft => (true, L::RED_RIGHT, Control::RearLeftEndSwitch, Wish::Off),
        C::RedMarkerToggleRearRight => (true, L::RED_LEFT, Control::RearRightEndSwitch, Wish::Toggle),
        C::RedMarkerEnableRearRight => (true, L::RED_LEFT, Control::RearRightEndSwitch, Wish::On),
        C::RedMarkerDisableRearRight => (true, L::RED_LEFT, Control::RearRightEndSwitch, Wish::Off),
        _ => return None,
    };
    Some(Lamp {
        is_behind,
        lamp,
        control,
        wish,
    })
}

/// Returns whether the command was one of the lights.
pub(super) fn handle(work: &mut Work, input: &CabInput) -> bool {
    if let Some(lamp) = lamp_of(input.command) {
        if input.is_press() {
            switch_lamp(work, lamp);
        }
        return true;
    }
    match input.command {
        C::LightsPresetActivateNext => step_selector(work, input, true),
        C::LightsPresetActivatePrevious => step_selector(work, input, false),
        C::LightsSet => {
            let vehicle = work.cab.vehicle;
            let lamps = ByEnd(input.value.map(|lamps| lamps_of(lamps as i32)));
            work.request(CabRequest::CustomLamps(vehicle, lamps));
            work.tell_occupied(V::SetLightsPos {
                position: CUSTOM_POSITION,
            });
            work.request(CabRequest::SetLamps(vehicle));
        }
        C::ModernLightDimmerIncrease => step_dimmer(work, input, 1),
        C::ModernLightDimmerDecrease => step_dimmer(work, input, -1),
        C::RedMarkersToggle => toggle_outside(work, input, RED_LAMPS),
        C::EndSignalsToggle => toggle_outside(work, input, LampSet::END_BOARDS),
        C::HeadlightsDimToggle | C::HeadlightsDimEnable | C::HeadlightsDimDisable => {
            if input.is_press() && !has_modern_dimmer(work) {
                let dim = match input.command {
                    C::HeadlightsDimEnable => true,
                    C::HeadlightsDimDisable => false,
                    _ => work.occupied().electrics.lights.dimmer == 0,
                };
                if work.is_present(Control::DimHeadlightsSwitch) {
                    work.switch(Control::DimHeadlightsSwitch, on(dim));
                }
                let position = if dim {
                    clamp_dimmer_position(work.occupied_kind(), 1)
                } else {
                    0
                };
                work.tell_occupied(V::SetDimmerPosition { position });
                follow_dimmer(work);
            }
        }
        C::InteriorLightToggle | C::InteriorLightEnable | C::InteriorLightDisable => {
            // the switch follows the light by itself
            if input.is_press() && work.has(Control::CabLightSwitch) {
                let was_on = work.cab.lights[work.cab.place.index()].is_on;
                let lit = wanted(
                    input.command,
                    was_on,
                    C::InteriorLightEnable,
                    C::InteriorLightDisable,
                );
                each_room(work, |light| light.is_on = lit);
            }
        }
        C::InteriorLightDimToggle | C::InteriorLightDimEnable | C::InteriorLightDimDisable => {
            if input.is_press() && work.is_present(Control::CabLightDimSwitch) {
                let was_on = work.cab.lights[work.cab.place.index()].is_dimmed;
                let dim = wanted(
                    input.command,
                    was_on,
                    C::InteriorLightDimEnable,
                    C::InteriorLightDimDisable,
                );
                work.switch(Control::CabLightDimSwitch, on(dim));
                each_room(work, |light| light.is_dimmed = dim);
            }
        }
        C::CompartmentLightsToggle => match input.phase {
            Phase::Press => {
                let lights = &work.occupied().electrics.lights.compartments;
                let turn_on = !lights.active && !lights.enabled;
                compartments(work, input.phase, turn_on);
            }
            // the press changed what the command is picked by: letting go is for both buttons
            Phase::Release => {
                compartments(work, input.phase, true);
                compartments(work, input.phase, false);
            }
            Phase::Repeat => {}
        },
        C::CompartmentLightsEnable => compartments(work, input.phase, true),
        C::CompartmentLightsDisable => compartments(work, input.phase, false),
        C::InstrumentLightToggle | C::InstrumentLightEnable | C::InstrumentLightDisable => {
            if input.is_press() && work.is_present(Control::InstrumentLightSwitch) {
                let was_on = work.cab.instrument_light;
                let lit = wanted(
                    input.command,
                    was_on,
                    C::InstrumentLightEnable,
                    C::InstrumentLightDisable,
                );
                work.switch(Control::InstrumentLightSwitch, on(lit));
                work.cab.instrument_light = lit;
            }
        }
        C::DashboardLightToggle | C::DashboardLightEnable | C::DashboardLightDisable => {
            if input.is_press() && work.is_present(Control::DashboardLightSwitch) {
                let was_on = work.cab.dashboard_light;
                let lit = wanted(
                    input.command,
                    was_on,
                    C::DashboardLightEnable,
                    C::DashboardLightDisable,
                );
                if lit != was_on {
                    work.switch(Control::DashboardLightSwitch, on(lit));
                }
                work.cab.dashboard_light = lit;
            }
        }
        C::TimetableLightToggle | C::TimetableLightEnable | C::TimetableLightDisable => {
            if input.is_press() && work.is_present(Control::TimetableLightSwitch) {
                let was_on = work.cab.timetable_light;
                let lit = wanted(
                    input.command,
                    was_on,
                    C::TimetableLightEnable,
                    C::TimetableLightDisable,
                );
                if lit != was_on {
                    work.switch(Control::TimetableLightSwitch, on(lit));
                }
                work.cab.timetable_light = lit;
            }
        }
        _ => return false,
    }
    true
}

/// What one of three commands wants: to switch over, on or off.
fn wanted(command: C, was_on: bool, enable: C, disable: C) -> bool {
    command == enable || (command != disable && !was_on)
}

/// The lights are set by the selector, their own switches do nothing.
fn has_selector(work: &Work) -> bool {
    work.occupied_kind().fiz.lights.preset_positions > 0
}

fn lit_at(work: &Work, end: End) -> LampSet {
    work.occupied().electrics.lights.lit[end]
}

fn set_lamps(work: &mut Work, end: End, lamps: LampSet) {
    work.tell_occupied(V::SetLitLights { end, lamps });
}

fn switch_lamp(work: &mut Work, lamp: Lamp) {
    if has_selector(work) {
        return;
    }
    let end = if lamp.is_behind {
        work.end().other()
    } else {
        work.end()
    };
    let lit = lit_at(work, end);
    let is_lit = lit.has(lamp.lamp);
    // the switches of the lamps ahead at the sides may have the red lamp on their other side
    let other = match lamp.lamp {
        LampSet::HEADLIGHT_LEFT => Some((LampSet::RED_LEFT, Control::LeftEndSwitch)),
        LampSet::HEADLIGHT_RIGHT => Some((LampSet::RED_RIGHT, Control::RightEndSwitch)),
        _ => None,
    };
    let red = other.filter(|(_, switch)| !lamp.is_behind && !work.is_present(*switch));
    match lamp.wish {
        Wish::Toggle => {
            // one switch for both goes round: white, red, off
            let (white, dark) = (
                Lamp {
                    wish: Wish::On,
                    ..lamp
                },
                Lamp {
                    wish: Wish::Off,
                    ..lamp
                },
            );
            let three_way = red.filter(|_| work.is_present(lamp.control));
            let next = match three_way {
                Some((red, control)) => {
                    let red_lamp = |wish| Lamp {
                        is_behind: false,
                        lamp: red,
                        control,
                        wish,
                    };
                    if is_lit {
                        red_lamp(Wish::On)
                    } else if lit.has(red) {
                        red_lamp(Wish::Off)
                    } else {
                        white
                    }
                }
                None if is_lit => dark,
                None => white,
            };
            switch_lamp(work, next);
        }
        // a red lamp lit already leaves the white one of its switch alone
        Wish::On if is_lit && white_of_one_switch(work, lamp).is_some() => {}
        Wish::On => {
            // the original moves the switches of the lamps at the sides even if they are lit
            let moves = !is_lit || (other.is_some() && !lamp.is_behind);
            if moves {
                show_switch(work, lamp, true);
            }
            let mut lamps = lit.with(lamp.lamp);
            if let Some((red, _)) = red {
                lamps.remove(red);
            }
            if let Some(white) = white_of_one_switch(work, lamp) {
                lamps.remove(white);
            }
            if lamps != lit {
                set_lamps(work, end, lamps);
            }
        }
        Wish::Off if is_lit => {
            let mut lamps = lit;
            lamps.remove(lamp.lamp);
            set_lamps(work, end, lamps);
            show_switch(work, lamp, false);
        }
        Wish::Off => {}
    }
}

/// The headlight which shares its switch with a red lamp ahead: the cab hasn't got a switch for the red one.
fn white_of_one_switch(work: &Work, lamp: Lamp) -> Option<LampSet> {
    let white = match lamp.lamp {
        LampSet::RED_LEFT => LampSet::HEADLIGHT_LEFT,
        LampSet::RED_RIGHT => LampSet::HEADLIGHT_RIGHT,
        _ => return None,
    };
    (!lamp.is_behind && !work.is_present(lamp.control)).then_some(white)
}

/// Moves the switch of a lamp: that of a headlight to its other side for the red lamp which has none.
fn show_switch(work: &mut Work, lamp: Lamp, lit: bool) {
    match (white_of_one_switch(work, lamp), lamp.lamp) {
        (Some(_), LampSet::RED_LEFT) => work.switch(Control::LeftLightSwitch, if lit { -1.0 } else { 0.0 }),
        (Some(_), _) => work.switch(Control::RightLightSwitch, if lit { -1.0 } else { 0.0 }),
        (None, _) => work.switch(lamp.control, on(lit)),
    }
}

fn step_selector(work: &mut Work, input: &CabInput, forward: bool) {
    let lights = &work.occupied_kind().fiz.lights;
    let (count, wraps) = (lights.preset_positions, lights.presets_wrap);
    if count == 0 || !input.is_press() {
        return;
    }
    let now = work.occupied().electrics.lights.position;
    let is_at_end = if forward { now >= count } else { now <= 1 };
    if is_at_end && !wraps {
        return;
    }
    let position = match (is_at_end, forward) {
        (false, true) => now + 1,
        (false, false) => now - 1,
        (true, true) => 1,
        (true, false) => count,
    };
    work.tell_occupied(V::SetLightsPos { position });
    let vehicle = work.cab.vehicle;
    work.request(CabRequest::SetLamps(vehicle));
    follow_preset(work);
    if work.is_present(Control::LightsSwitch) {
        let shown = (position - 1) as f32;
        if is_at_end {
            work.switch_round(Control::LightsSwitch, shown, forward, count);
        } else {
            work.switch(Control::LightsSwitch, shown);
        }
    }
}

/// The light of the cab as the selected position sets it, if it does (`set_cab_light_from_lights_preset`).
pub(super) fn follow_preset(work: &mut Work) {
    let position = work.occupied().electrics.lights.position;
    let Some(light) = preset_cab_light(work.occupied_kind(), position) else {
        return;
    };
    each_room(work, |room| {
        *room = RoomLight {
            is_on: light.on,
            is_dimmed: light.dimmed,
        };
    });
    if work.is_present(Control::CabLightDimSwitch) {
        work.set(Control::CabLightDimSwitch, on(light.dimmed));
    }
}

/// Changes the light of the cab, or of all of them where they are one room.
fn each_room(work: &mut Work, change: impl Fn(&mut RoomLight)) {
    if work.cab.kit.joint_cabs {
        work.cab.lights.iter_mut().for_each(change);
    } else {
        let place: CabPlace = work.cab.place;
        change(&mut work.cab.lights[place.index()]);
    }
}

/// The dimmer has positions, not only two (`enableModernDimmer`).
fn has_modern_dimmer(work: &Work) -> bool {
    work.occupied_kind().fiz.control.switches.modern_dimmer
}

fn follow_dimmer(work: &mut Work) {
    let vehicle = work.cab.vehicle;
    work.request(CabRequest::FollowDimmer(vehicle));
}

fn step_dimmer(work: &mut Work, input: &CabInput, step: i32) {
    if input.is_press() && has_modern_dimmer(work) && work.tell_occupied(V::StepDimmerPosition { step }) {
        follow_dimmer(work);
        if work.is_present(Control::ModernDimmerSwitch) {
            let position = work.occupied().electrics.lights.dimmer as f32;
            work.switch(Control::ModernDimmerSwitch, position);
        }
    }
}

/// Lamps switched by somebody at the end of a vehicle.
fn toggle_outside(work: &mut Work, input: &CabInput, lamps: LampSet) {
    let place: Option<(VehicleId, End)> = input.end_outside().filter(|_| input.is_press());
    let Some((vehicle, end)) = place else { return };
    let Some(there) = work.fleet.vehicle(vehicle) else {
        return;
    };
    let lit = there.state.electrics.lights.lit[end];
    let mut after = lit;
    if lit.has(lamps) {
        after.remove(lamps);
    } else {
        after.insert(lamps);
    }
    work.tell(vehicle, V::SetLitLights { end, lamps: after });
}

/// The lights of the compartments have a request to be on and one to be off.
fn compartments(work: &mut Work, phase: Phase, turn_on: bool) {
    let request = |on: bool, value: bool| match on {
        true => V::CompartmentLightsSwitch {
            on: value,
            scope: ALL,
        },
        false => V::CompartmentLightsSwitchOff {
            on: value,
            scope: ALL,
        },
    };
    let has_switch = work.has(Control::CompartmentLightsSwitch);
    let [button, other_button] = match turn_on {
        true => [
            Control::CompartmentLightsOnSwitch,
            Control::CompartmentLightsOffSwitch,
        ],
        false => [
            Control::CompartmentLightsOffSwitch,
            Control::CompartmentLightsOnSwitch,
        ],
    };
    match phase {
        Phase::Press => {
            work.tell_occupied(request(turn_on, true));
            let stays = work.is_toggle(Control::CompartmentLightsSwitch);
            if withdraws_other_request(has_switch, stays, work.has(other_button)) {
                work.tell_occupied(request(!turn_on, false));
            }
            if has_switch {
                work.switch(Control::CompartmentLightsSwitch, on(turn_on));
            }
            if work.has(button) {
                work.switch(button, 1.0);
            }
        }
        Phase::Release => {
            if has_switch && work.is_plain_push(Control::CompartmentLightsSwitch) {
                work.tell_occupied(request(true, false));
                work.tell_occupied(request(false, false));
                work.set(Control::CompartmentLightsSwitch, 0.5);
            }
            if work.has(button) {
                work.tell_occupied(request(turn_on, false));
                work.switch(button, 0.0);
            }
        }
        Phase::Repeat => {}
    }
}
