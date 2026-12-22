// SPDX-License-Identifier: MPL-2.0
//! The gamepads and joysticks connected to this computer, through the `gilrs` library.

use crate::gamepad::{PadAxis, PadButton, PadSource, PadState};
use gilrs::{Axis, Button, Gamepad, Gilrs, GilrsBuilder, MappingSource};
use std::collections::{BTreeMap, BTreeSet};

/// The gamepads of this computer.
pub struct GilrsPads {
    gilrs: Gilrs,
}

/// Why gamepads can't be used.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("can't use gamepads: {0}")]
pub struct PadError(String);

impl GilrsPads {
    /// Looks for the devices and goes on watching them. Dead zones are left to [`crate::AxisSettings`].
    pub fn new() -> Result<Self, PadError> {
        let built = GilrsBuilder::new().with_default_filters(false).build();
        built
            .map(|gilrs| Self { gilrs })
            .map_err(|e| PadError(e.to_string()))
    }
}

impl std::fmt::Debug for GilrsPads {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GilrsPads").finish_non_exhaustive()
    }
}

impl PadSource for GilrsPads {
    fn pads(&mut self) -> Vec<PadState> {
        // taking the events brings the state up to date
        while self.gilrs.next_event().is_some() {}
        let gamepads = self.gilrs.gamepads();
        gamepads
            .map(|(id, pad)| state(u32::try_from(usize::from(id)).unwrap_or(u32::MAX), &pad))
            .collect()
    }
}

const BUTTONS: [(Button, PadButton); 15] = [
    (Button::South, PadButton::SOUTH),
    (Button::East, PadButton::EAST),
    (Button::West, PadButton::WEST),
    (Button::North, PadButton::NORTH),
    (Button::LeftTrigger, PadButton::LEFT_BUMPER),
    (Button::RightTrigger, PadButton::RIGHT_BUMPER),
    (Button::Select, PadButton::BACK),
    (Button::Start, PadButton::START),
    (Button::Mode, PadButton::GUIDE),
    (Button::LeftThumb, PadButton::LEFT_THUMB),
    (Button::RightThumb, PadButton::RIGHT_THUMB),
    (Button::DPadUp, PadButton::DPAD_UP),
    (Button::DPadRight, PadButton::DPAD_RIGHT),
    (Button::DPadDown, PadButton::DPAD_DOWN),
    (Button::DPadLeft, PadButton::DPAD_LEFT),
];

/// The sticks with the sign which makes down and right positive, as GLFW has them.
const STICKS: [(Axis, PadAxis, f64); 4] = [
    (Axis::LeftStickX, PadAxis::LEFT_X, 1.0),
    (Axis::LeftStickY, PadAxis::LEFT_Y, -1.0),
    (Axis::RightStickX, PadAxis::RIGHT_X, 1.0),
    (Axis::RightStickY, PadAxis::RIGHT_Y, -1.0),
];

fn state(id: u32, pad: &Gamepad<'_>) -> PadState {
    let (buttons, axes) = if pad.mapping_source() == MappingSource::None {
        raw(pad)
    } else {
        known(pad)
    };
    PadState {
        id,
        name: pad.name().to_owned(),
        buttons,
        axes,
    }
}

/// A gamepad whose layout is known.
fn known(pad: &Gamepad<'_>) -> (BTreeSet<PadButton>, BTreeMap<PadAxis, f64>) {
    let buttons = BUTTONS
        .iter()
        .filter(|(button, _)| pad.is_pressed(*button))
        .map(|(_, number)| *number);
    let mut axes = BTreeMap::new();
    for (axis, number, sign) in STICKS {
        if pad.axis_code(axis).is_some() {
            axes.insert(number, f64::from(pad.value(axis)) * sign);
        }
    }
    for (trigger, number) in [
        (Button::LeftTrigger2, PadAxis::LEFT_TRIGGER),
        (Button::RightTrigger2, PadAxis::RIGHT_TRIGGER),
    ] {
        if pad.button_code(trigger).is_some() {
            let value = pad.button_data(trigger).map_or(0.0, |d| f64::from(d.value()));
            axes.insert(number, value * 2.0 - 1.0);
        }
    }
    (buttons.collect(), axes)
}

/// Any other device, by the numbers of its buttons and axes. An axis appears when it first moves.
fn raw(pad: &Gamepad<'_>) -> (BTreeSet<PadButton>, BTreeMap<PadAxis, f64>) {
    let state = pad.state();
    let pressed = state.buttons().filter(|(_, data)| data.is_pressed());
    let buttons = pressed.filter_map(|(code, _)| button_number(code.into_u32()));
    let axes = state.axes().filter_map(|(code, data)| {
        let number = axis_number(code.into_u32())?;
        Some((number, f64::from(data.value())))
    });
    (buttons.collect(), axes.collect())
}

/// The number of a button from the code the system gives it. Windows counts from 0. Linux has joystick buttons from 0x120
/// and, when those run out, from 0x2C0.
fn button_number(code: u32) -> Option<PadButton> {
    let number = match code & 0xFFFF {
        low @ 0x120..0x2C0 => low - 0x120,
        low @ 0x2C0..0x2E8 => low - 0x2C0 + 32,
        low => low,
    };
    u8::try_from(number).ok().map(PadButton)
}

/// The number of an axis. The hats of a joystick on Windows are of a kind of their own (2) and follow from 64.
fn axis_number(code: u32) -> Option<PadAxis> {
    let hats = if cfg!(windows) && code >> 16 == 2 { 64 } else { 0 };
    u8::try_from((code & 0xFFFF) + hats).ok().map(PadAxis)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_become_numbers() {
        assert_eq!(button_number(3), Some(PadButton(3)));
        assert_eq!(button_number(0x1_0123), Some(PadButton(3)));
        assert_eq!(button_number(0x1_02C1), Some(PadButton(33)));
        assert_eq!(button_number(0x1_0500), None);
        assert_eq!(axis_number(0x1_0004), Some(PadAxis(4)));
        assert_eq!(axis_number(0x1_0999), None);
    }

    #[test]
    fn every_known_button_has_its_own_number() {
        let numbers: BTreeSet<_> = BUTTONS.iter().map(|(_, number)| *number).collect();
        assert_eq!(numbers.len(), BUTTONS.len());
    }
}
