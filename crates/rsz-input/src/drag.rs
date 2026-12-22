// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/universaldrag.h
//! Dragging a universal cab control, such as a window or a sun blind, to any position between its ends.

use serde::{Deserialize, Serialize};

/// The way the mouse moves to take the control to its end 1, that is to open it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DragDirection {
    /// The control can't be dragged.
    #[default]
    None,
    /// Up opens.
    Up,
    /// Down opens.
    Down,
    /// Left opens.
    Left,
    /// Right opens.
    Right,
}

impl DragDirection {
    /// The direction a `drag:` entry of a cab definition gives, nothing for a value it doesn't know.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "yes" | "true" | "1" | "up" => Some(Self::Up),
            "down" => Some(Self::Down),
            "left" => Some(Self::Left),
            "right" => Some(Self::Right),
            "no" | "false" | "0" | "none" => Some(Self::None),
            _ => None,
        }
    }

    /// The direction which counts. A push button springs back, so it can't be left anywhere in between.
    pub fn effective(self, springs_back: bool) -> Self {
        if springs_back { Self::None } else { self }
    }

    /// How far a move of the cursor takes the control, as a fraction of its travel. `size` is the move in pixels from one end
    /// to the other; `y` grows downwards.
    fn along(self, x: f64, y: f64, size: f64) -> f64 {
        if size <= 0.0 {
            return 0.0;
        }
        match self {
            Self::None => 0.0,
            Self::Up => -y / size,
            Self::Down => y / size,
            Self::Left => -x / size,
            Self::Right => x / size,
        }
    }
}

/// Where a click and the keys move a control: to the end farther from where it is.
pub fn toggled(position: f64) -> f64 {
    if position < 0.5 { 1.0 } else { 0.0 }
}

/// Moves shorter than this fraction of the travel count as a click.
const CLICK_TRAVEL: f64 = 0.02;

/// One drag, from the press of the button to its release.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Drag {
    direction: DragDirection,
    pub(crate) position: f64,
    travel: f64,
}

impl Drag {
    pub(crate) fn new(direction: DragDirection, position: f64) -> Self {
        Self {
            direction,
            position: clamp(position),
            travel: 0.0,
        }
    }

    /// The cursor moved. Returns whether the control did.
    pub(crate) fn move_by(&mut self, x: f64, y: f64, size: f64) -> bool {
        let step = self.direction.along(x, y, size);
        self.travel += step.abs();
        // The position follows each move from where it is: past the end, moving back takes the control back at once.
        let position = clamp(self.position + step);
        let moved = position != self.position;
        self.position = position;
        moved
    }

    /// Whether letting go now is a click: the cursor barely moved.
    pub(crate) fn is_click(&self) -> bool {
        self.travel < CLICK_TRAVEL
    }
}

fn clamp(position: f64) -> f64 {
    if position.is_nan() {
        0.0
    } else {
        position.clamp(0.0, 1.0)
    }
}

// test_universal_drag.cpp; the cursor there is given by its positions, here by its moves
#[cfg(test)]
mod tests {
    use super::*;
    use DragDirection as D;

    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() < 1e-9
    }

    #[test]
    fn the_values_of_the_drag_key() {
        for (value, direction) in [
            ("up", D::Up),
            ("down", D::Down),
            ("left", D::Left),
            ("right", D::Right),
            ("yes", D::Up),
            ("true", D::Up),
            ("1", D::Up),
            ("no", D::None),
            ("false", D::None),
            ("0", D::None),
            ("none", D::None),
        ] {
            assert_eq!(D::parse(value), Some(direction));
        }
        for unknown in ["sideways", "", "Up"] {
            assert_eq!(D::parse(unknown), None);
        }
    }

    #[test]
    fn a_push_universal_cannot_be_dragged() {
        assert_eq!(D::Up.effective(true), D::None);
        assert_eq!(D::Left.effective(true), D::None);
        assert_eq!(D::Up.effective(false), D::Up);
        assert_eq!(D::None.effective(false), D::None);
    }

    #[test]
    fn the_move_of_the_cursor_along_the_direction() {
        assert!(close(D::Up.along(0.0, -60.0, 600.0), 0.1));
        assert!(close(D::Up.along(0.0, 60.0, 600.0), -0.1));
        assert!(close(D::Down.along(0.0, 60.0, 600.0), 0.1));
        assert!(close(D::Left.along(-150.0, 0.0, 600.0), 0.25));
        assert!(close(D::Right.along(-150.0, 0.0, 600.0), -0.25));
        assert_eq!(D::Up.along(300.0, 0.0, 600.0), 0.0);
        assert_eq!(D::Left.along(0.0, 300.0, 600.0), 0.0);
        assert_eq!(D::None.along(100.0, 100.0, 600.0), 0.0);
        assert_eq!(D::Up.along(0.0, -60.0, 0.0), 0.0);
    }

    #[test]
    fn a_click_moves_the_control_to_the_farther_end() {
        let ends = [0.0, 1.0, 0.3, 0.7, 0.5].map(toggled);
        assert_eq!(ends, [1.0, 0.0, 1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_drag_takes_the_control_to_a_position_between_its_ends() {
        let mut drag = Drag::new(D::Up, 0.0);
        assert!(drag.is_click());
        assert!(drag.move_by(0.0, -150.0, 600.0));
        assert!(close(drag.position, 0.25));
        assert!(!drag.move_by(300.0, 0.0, 600.0));
        assert!(drag.move_by(0.0, 30.0, 600.0));
        assert!(close(drag.position, 0.2));
        assert!(!drag.is_click());
    }

    #[test]
    fn moving_back_from_an_end_takes_the_control_back_at_once() {
        let mut drag = Drag::new(D::Right, 0.9);
        assert!(drag.move_by(50.0, 0.0, 100.0));
        assert_eq!(drag.position, 1.0);
        assert!(!drag.move_by(150.0, 0.0, 100.0));
        assert!(drag.move_by(-10.0, 0.0, 100.0));
        assert!(close(drag.position, 0.9));
        assert!(drag.move_by(-190.0, 0.0, 100.0));
        assert_eq!(drag.position, 0.0);
    }

    #[test]
    fn a_press_with_the_cursor_barely_moved_is_a_click() {
        let mut drag = Drag::new(D::Down, 0.4);
        drag.move_by(1.0, 3.0, 600.0);
        drag.move_by(-1.0, -2.0, 600.0);
        assert!(drag.is_click());
        let mut back = Drag::new(D::Down, 0.4);
        back.move_by(0.0, 60.0, 600.0);
        back.move_by(0.0, -60.0, 600.0);
        assert!(!back.is_click());
        assert!(close(back.position, 0.4));
    }

    #[test]
    fn a_position_out_of_range_is_brought_into_it() {
        assert_eq!(Drag::new(D::Up, 3.0).position, 1.0);
        assert_eq!(Drag::new(D::Up, -1.0).position, 0.0);
        assert_eq!(Drag::new(D::Up, f64::NAN).position, 0.0);
    }
}
