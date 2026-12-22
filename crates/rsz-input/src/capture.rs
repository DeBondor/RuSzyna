// SPDX-License-Identifier: MPL-2.0
//! "Press a key to bind": waits for the key, the button or the axis the player chooses.

use crate::gamepad::{PadAxis, PadButton, PadState};
use crate::key::{Chord, Key, Modifiers};
use std::collections::{BTreeMap, BTreeSet};

/// How waiting for a key ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Captured {
    /// The combination chosen.
    Chord(Chord),
    /// The player pressed Escape.
    Cancelled,
}

/// Waits for a combination of keys, to be given all key events of the window in the meantime.
#[derive(Clone, Debug, Default)]
pub struct KeyCapture {
    modifiers: BTreeSet<Key>,
    escape_counts: bool,
}

impl KeyCapture {
    /// Starts waiting. Escape cancels.
    pub fn new() -> Self {
        Self::default()
    }

    /// Lets Escape be chosen too, for actions which may have it. The application needs another way to cancel then.
    pub fn with_escape(mut self) -> Self {
        self.escape_counts = true;
        self
    }

    /// Takes in a key going down or up. A modifier held only decides when it goes up without another key: then it was meant
    /// by itself, as Shift for running.
    pub fn key(&mut self, key: Key, pressed: bool) -> Option<Captured> {
        if key.is_modifier() {
            if pressed {
                self.modifiers.insert(key);
                return None;
            }
            return self
                .modifiers
                .remove(&key)
                .then_some(Captured::Chord(Chord::plain(key)));
        }
        if !pressed {
            // the key which opened the window for binding, most likely
            return None;
        }
        if key == Key::Escape && !self.escape_counts {
            return Some(Captured::Cancelled);
        }
        let modifiers = self
            .modifiers
            .iter()
            .map(|k| k.modifier())
            .fold(Modifiers::NONE, Modifiers::union);
        Some(Captured::Chord(Chord::new(key, modifiers)))
    }
}

/// What the player moved on a gamepad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadControl {
    /// A button.
    Button(PadButton),
    /// An axis.
    Axis(PadAxis),
}

/// Waits for a button or an axis of any gamepad.
#[derive(Clone, Debug)]
pub struct PadCapture {
    /// What was held and where the axes were at the start, by device.
    start: BTreeMap<u32, PadState>,
}

/// How far an axis has to go from where it was, of a travel of 2.
const AXIS_TRAVEL: f64 = 0.5;

impl PadCapture {
    /// Starts from the present state of the devices.
    pub fn new(pads: &[PadState]) -> Self {
        Self {
            start: pads.iter().map(|pad| (pad.id, pad.clone())).collect(),
        }
    }

    /// Looks for what changed. Returns the device and the control.
    pub fn poll(&mut self, pads: &[PadState]) -> Option<(u32, PadControl)> {
        for pad in pads {
            let start = self.start.entry(pad.id).or_insert_with(|| pad.clone());
            if let Some(button) = pad.buttons.difference(&start.buttons).next() {
                return Some((pad.id, PadControl::Button(*button)));
            }
            // a button held at the start counts once it was let go
            start.buttons.retain(|button| pad.buttons.contains(button));
            for (axis, value) in &pad.axes {
                let rest = *start.axes.entry(*axis).or_insert(*value);
                if (value - rest).abs() > AXIS_TRAVEL {
                    return Some((pad.id, PadControl::Axis(*axis)));
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_taken_with_its_modifiers() {
        let mut capture = KeyCapture::new();
        // the click on the button "change" ends
        assert_eq!(capture.key(Key::MouseLeft, false), None);
        assert_eq!(capture.key(Key::RightCtrl, true), None);
        assert_eq!(capture.key(Key::LeftShift, true), None);
        assert_eq!(
            capture.key(Key::F, true),
            Some(Captured::Chord(Chord::ctrl_shift(Key::F)))
        );
    }

    #[test]
    fn a_modifier_alone_is_taken_when_it_goes_up() {
        let mut capture = KeyCapture::new();
        assert_eq!(capture.key(Key::LeftShift, true), None);
        let shift = Captured::Chord(Chord::plain(Key::LeftShift));
        assert_eq!(capture.key(Key::LeftShift, false), Some(shift));
        // one held since before the start isn't meant
        assert_eq!(KeyCapture::new().key(Key::LeftCtrl, false), None);
    }

    #[test]
    fn escape_cancels_unless_it_is_wanted() {
        assert_eq!(
            KeyCapture::new().key(Key::Escape, true),
            Some(Captured::Cancelled)
        );
        let escape = Captured::Chord(Chord::plain(Key::Escape));
        assert_eq!(
            KeyCapture::new().with_escape().key(Key::Escape, true),
            Some(escape)
        );
    }

    #[test]
    fn a_pad_control_is_taken_when_it_changes() {
        let mut pad = PadState {
            id: 3,
            buttons: [PadButton(1)].into(),
            axes: [(PadAxis(4), -1.0), (PadAxis(0), 0.1)].into(),
            ..PadState::default()
        };
        let mut capture = PadCapture::new(&[pad.clone()]);
        assert_eq!(capture.poll(&[pad.clone()]), None);
        pad.axes.insert(PadAxis(0), -0.2);
        assert_eq!(capture.poll(&[pad.clone()]), None);
        let mut trigger = pad.clone();
        trigger.axes.insert(PadAxis(4), 0.0);
        assert_eq!(
            capture.clone().poll(&[trigger]),
            Some((3, PadControl::Axis(PadAxis(4))))
        );
        pad.buttons.clear();
        assert_eq!(capture.poll(&[pad.clone()]), None);
        pad.buttons.insert(PadButton(1));
        assert_eq!(capture.poll(&[pad]), Some((3, PadControl::Button(PadButton(1)))));
    }
}
