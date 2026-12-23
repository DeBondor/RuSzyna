// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cab/signalcommands.cpp, vehicle/horn.cpp
//! The horns and the whistle, the radio, the broadcast receiver.

use rsz_input::{Command as C, Phase};
use rsz_physics::VehicleCommand as V;
use rsz_physics::types::Horns;
use rsz_vehicle_def::cab::Control;

use crate::cab::{CabInput, CabRequest, RadioCall, Receiver};
use crate::work::{Work, on};

/// How much a press of a button changes the volume.
const VOLUME_STEP: f64 = 0.125;
/// The channels of the radio.
const CHANNELS: std::ops::RangeInclusive<i32> = 1..=10;
/// The channel the radio-stop is tested on.
const TEST_CHANNEL: i32 = 10;

pub(super) fn handle(work: &mut Work, input: &CabInput) {
    let phase = input.phase;
    let (pressed, released) = (input.is_press(), input.is_release());
    match input.command {
        C::HornLowActivate => horn(work, phase, Horns::LOW, Control::HornLowButton),
        C::HornHighActivate => horn(work, phase, Horns::HIGH, Control::HornHighButton),
        C::WhistleActivate => {
            if phase != Phase::Repeat && work.is_present(Control::WhistleButton) {
                let mut horns = work.occupied().cab.horns;
                let changed = if pressed {
                    horns.insert(Horns::THIRD)
                } else {
                    horns.remove(Horns::THIRD)
                };
                if changed {
                    work.tell_occupied(V::SetWarningSignal { horns });
                }
                work.set(Control::WhistleButton, on(pressed));
            }
        }
        // these work without a switch too, so that a train stopped by the radio-stop can go on; the buttons of the two states don't
        // move with them
        C::RadioToggle => {
            if pressed {
                let turn_on = !work.occupied().cab.radio;
                work.tell_occupied(V::SetRadio { on: turn_on });
            }
        }
        C::RadioFuseToggle => {
            if pressed {
                let put_in = !work.occupied().cab.radio_fuse;
                work.tell_occupied(V::SetRadioFuse { on: put_in });
            }
        }
        C::RadioEnable => state_button(work, phase, Control::RadioOnSwitch, V::SetRadio { on: true }),
        C::RadioDisable => state_button(work, phase, Control::RadioOffSwitch, V::SetRadio { on: false }),
        C::RadioFuseEnable => state_button(
            work,
            phase,
            Control::RadioFuseOnSwitch,
            V::SetRadioFuse { on: true },
        ),
        C::RadioFuseDisable => state_button(
            work,
            phase,
            Control::RadioFuseOffSwitch,
            V::SetRadioFuse { on: false },
        ),
        C::RadioChannelIncrease | C::RadioChannelDecrease => {
            let up = input.command == C::RadioChannelIncrease;
            // the buttons of a radio without power do nothing
            if pressed && is_powered(work) {
                let channel = work.cab.radio_channel;
                set_channel(work, if up { channel + 1 } else { channel - 1 });
            }
            let button = if up {
                Control::RadioChannelNextSwitch
            } else {
                Control::RadioChannelPrevSwitch
            };
            press(work, phase, button);
        }
        C::RadioChannelSet => {
            if !released {
                set_channel(work, input.value[0] as i32);
            }
        }
        C::RadioVolumeIncrease | C::RadioVolumeDecrease => {
            let up = input.command == C::RadioVolumeIncrease;
            if pressed && is_powered(work) {
                let step = if up { VOLUME_STEP } else { -VOLUME_STEP };
                set_volume(work, f64::from(work.cab.radio_volume) + step);
            }
            let button = if up {
                Control::RadioVolumeNextSwitch
            } else {
                Control::RadioVolumePrevSwitch
            };
            press(work, phase, button);
        }
        C::RadioVolumeSet => {
            if !released {
                set_volume(work, input.value[0]);
            }
        }
        C::RadioStopSend => {
            if pressed && is_powered(work) {
                request(work, CabRequest::RadioStop);
            }
            press(work, phase, Control::RadioStopSwitch);
        }
        C::RadioStopEnable => {
            // a control which is held down for good
            if pressed
                && work
                    .gauge(Control::RadioStopSwitch)
                    .is_none_or(|gauge| gauge.value() == 0.0)
            {
                if is_powered(work) {
                    request(work, CabRequest::RadioStop);
                }
                work.set(Control::RadioStopSwitch, 1.0);
            }
        }
        C::RadioStopDisable => {
            if pressed {
                work.set(Control::RadioStopSwitch, 0.0);
            }
        }
        C::RadioStopTest => {
            if pressed && work.cab.radio_channel == TEST_CHANNEL && is_powered(work) {
                request(work, CabRequest::RadioStopTest);
            }
            press(work, phase, Control::RadioTestSwitch);
        }
        C::RadioCall1Send | C::RadioCall3Send => {
            let (call, button) = match input.command {
                C::RadioCall1Send => (RadioCall::One, Control::RadioCall1Switch),
                _ => (RadioCall::Three, Control::RadioCall3Switch),
            };
            let channel = work.cab.radio_channel;
            if pressed && channel != TEST_CHANNEL && is_powered(work) {
                request(work, |vehicle| CabRequest::RadioCall(vehicle, call, channel));
            }
            press(work, phase, button);
        }
        command => receiver(work, command, input),
    }
}

fn request(work: &mut Work, make: impl FnOnce(rsz_core::VehicleId) -> CabRequest) {
    let vehicle = work.cab.vehicle;
    work.request(make(vehicle));
}

/// Shows a button pressed or let go.
fn press(work: &mut Work, phase: Phase, button: Control) {
    if phase != Phase::Repeat {
        work.set(button, on(phase == Phase::Press));
    }
}

/// A button for one state of a device, which the cab needn't have.
fn state_button(work: &mut Work, phase: Phase, button: Control, command: V) {
    if phase == Phase::Press {
        work.tell_occupied(command);
    }
    if phase != Phase::Repeat && work.has(button) {
        work.switch(button, on(phase == Phase::Press));
    }
}

/// The radio is on, its fuse is in, and it has its voltage (`RadioPowered`).
pub(crate) fn is_powered(work: &Work) -> bool {
    let cab = &work.occupied().cab;
    cab.radio && cab.radio_fuse && work.has_low_voltage()
}

fn set_channel(work: &mut Work, channel: i32) {
    work.cab.radio_channel = channel.clamp(*CHANNELS.start(), *CHANNELS.end());
    let position = (work.cab.radio_channel - 1) as f32;
    work.set(Control::RadioChannelSwitch, position);
}

fn set_volume(work: &mut Work, volume: f64) {
    work.cab.radio_volume = volume.clamp(0.0, 1.0) as f32;
    let volume = work.cab.radio_volume;
    work.set(Control::RadioVolumeSwitch, volume);
}

/// Both tones have one lever, and no buttons of their own.
fn has_single_lever(work: &Work) -> bool {
    work.is_present(Control::HornButton)
        && !work.is_present(Control::HornLowButton)
        && !work.is_present(Control::HornHighButton)
}

/// The horns after the key of a tone goes down: one lever can't sound both.
fn pressed_horns(horns: Horns, tone: Horns, single_lever: bool) -> Horns {
    let mut horns = horns.with(tone);
    if single_lever {
        horns.remove(other_tone(tone));
    }
    horns
}

fn other_tone(tone: Horns) -> Horns {
    if tone == Horns::LOW {
        Horns::HIGH
    } else {
        Horns::LOW
    }
}

fn horn(work: &mut Work, phase: Phase, tone: Horns, button: Control) {
    if !work.is_present(Control::HornButton) && !work.is_present(button) {
        return;
    }
    let horns = work.occupied().cab.horns;
    match phase {
        Phase::Press if !horns.has(tone) => {
            let horns = pressed_horns(horns, tone, has_single_lever(work));
            work.tell_occupied(V::SetWarningSignal { horns });
            work.set(Control::HornButton, if tone == Horns::LOW { -1.0 } else { 1.0 });
            work.set(button, 1.0);
        }
        Phase::Release => {
            let mut horns = horns;
            horns.remove(tone);
            work.tell_occupied(V::SetWarningSignal { horns });
            // a lever moved to the other tone in the meantime stays there
            if !(has_single_lever(work) && horns.has(other_tone(tone))) {
                work.set(Control::HornButton, 0.0);
            }
            work.set(button, 0.0);
        }
        _ => {}
    }
}

fn receiver(work: &mut Work, command: C, input: &CabInput) {
    let has_switch = work.has(Control::FmRadioSwitch);
    let receiver = &mut work.cab.receiver;
    let is_held = !input.is_release() && receiver.is_present;
    let turned = |up: bool| match (is_held, up) {
        (false, _) => 0,
        (true, true) => 1,
        (true, false) => -1,
    };
    match command {
        C::FmRadioToggle if input.is_press() && receiver.is_present => receiver.is_on = !receiver.is_on,
        // the knobs turn as long as they are held, in the update
        C::FmRadioVolumeIncrease => receiver.volume_change = turned(true),
        C::FmRadioVolumeDecrease => receiver.volume_change = turned(false),
        C::FmRadioTuneIncrease => receiver.tune_change = turned(true),
        C::FmRadioTuneDecrease => receiver.tune_change = turned(false),
        C::FmRadioVolumeSet if is_held => {
            receiver.volume = input.value[0].clamp(0.0, 1.0) as f32;
            if !has_switch {
                // one without a switch goes on with its volume
                receiver.is_on = receiver.volume > 0.0;
            }
        }
        C::FmRadioTuneSet if is_held => {
            receiver.dial = Receiver::dial_of(input.value[0] as f32);
            receiver.is_tuned = true;
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_lever_sounds_one_tone_and_two_buttons_both() {
        let (low, high) = (Horns::LOW, Horns::HIGH);
        assert_eq!(pressed_horns(Horns::NONE, low, false), low);
        assert_eq!(pressed_horns(high, low, false), low.with(high));
        assert_eq!(pressed_horns(high, low, true), low);
        assert_eq!(pressed_horns(low, high, true), high);
        // the whistle is another thing
        assert_eq!(pressed_horns(Horns::THIRD, low, true), low.with(Horns::THIRD));
    }
}
