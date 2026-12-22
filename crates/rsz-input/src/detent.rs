// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/knorrbrakedetent.h
//! The notch of the lap position of a Knorr brake valve, which a handle moved by keys or by the mouse stops in.

/// The lap position as a fraction of the travel. At exactly 0.5 the TH1405 valve releases pressure.
pub const LAP_POSITION: f64 = 0.5005;

fn crosses_lap(current: f64, requested: f64) -> bool {
    (current < LAP_POSITION && requested >= LAP_POSITION)
        || (current > LAP_POSITION && requested <= LAP_POSITION)
}

/// Stops a handle moved by a held key in the lap position, until the key is pressed again.
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyDetent {
    held: bool,
}

impl KeyDetent {
    /// Where the handle goes from `current` when `requested` is asked for. `pressed` is true for the press of the key, false
    /// for the steps after it.
    pub fn move_to(&mut self, current: f64, requested: f64, pressed: bool) -> f64 {
        // a fresh press can leave lap, even if its first step has no length
        if pressed || current != LAP_POSITION {
            self.held = false;
        }
        self.held = self.held || crosses_lap(current, requested);
        if self.held { LAP_POSITION } else { requested }
    }
}

/// Holds a handle dragged with the mouse in the lap position while the cursor is near it.
#[derive(Clone, Copy, Debug)]
pub struct MouseDetent {
    position: f64,
    last_request: f64,
}

/// How far from the lap position the mouse still holds the handle in it.
const HALF_WIDTH: f64 = 0.02;

impl MouseDetent {
    /// Starts from the position of the handle.
    pub fn new(position: f64) -> Self {
        Self {
            position,
            last_request: position,
        }
    }

    /// Where the handle goes when the mouse asks for `requested`.
    pub fn move_to(&mut self, requested: f64) -> f64 {
        // a sideways move must not undo a stop caused by a fast drag across lap
        if requested != self.last_request {
            self.last_request = requested;
            let at_lap =
                (requested - LAP_POSITION).abs() <= HALF_WIDTH || crosses_lap(self.position, requested);
            self.position = if at_lap { LAP_POSITION } else { requested };
        }
        self.position
    }
}

// test_knorr_brake_detent.cpp
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_stop_at_lap_in_both_directions_until_pressed_again() {
        let mut detent = KeyDetent::default();
        assert_eq!(detent.move_to(0.4, 0.6, false), LAP_POSITION);
        assert_eq!(detent.move_to(LAP_POSITION, 0.6, false), LAP_POSITION);
        assert_eq!(detent.move_to(LAP_POSITION, 0.6, true), 0.6);
        assert_eq!(detent.move_to(0.6, 0.4, false), LAP_POSITION);
        assert_eq!(detent.move_to(LAP_POSITION, 0.4, false), LAP_POSITION);
        assert_eq!(detent.move_to(LAP_POSITION, 0.4, true), 0.4);
    }

    #[test]
    fn a_new_press_can_leave_lap_on_its_first_nonzero_step() {
        let mut detent = KeyDetent::default();
        assert_eq!(detent.move_to(0.4, LAP_POSITION, false), LAP_POSITION);
        assert_eq!(detent.move_to(LAP_POSITION, LAP_POSITION, true), LAP_POSITION);
        assert_eq!(detent.move_to(LAP_POSITION, 0.6, false), 0.6);
    }

    #[test]
    fn dragging_snaps_to_lap_and_requires_travel_beyond_the_notch() {
        let mut detent = MouseDetent::new(0.4);
        let moves = [0.45, 0.49, 0.51, 0.55, 0.51, 0.49, 0.45].map(|p| detent.move_to(p));
        let lap = LAP_POSITION;
        assert_eq!(moves, [0.45, lap, lap, 0.55, lap, lap, 0.45]);
    }

    #[test]
    fn a_large_drag_cannot_skip_lap() {
        let mut detent = MouseDetent::new(0.0);
        let moves = [0.7, 0.7, 1.0, 0.3, 0.3, 0.0].map(|p| detent.move_to(p));
        assert_eq!(
            moves,
            [LAP_POSITION, LAP_POSITION, 1.0, LAP_POSITION, LAP_POSITION, 0.0]
        );
    }
}
