// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/universaldrag.h, tests/unit/test_universal_drag.cpp
//! Controls of a cab dragged with the mouse to any position between their ends, as a window opened a crack or a blind half
//! way down. A definition asks for it with `drag: <direction>`; a click and the keys still move such a control to its ends.

/// The travel of the cursor, as a share of the whole travel of the control, under which letting go is a click.
pub const CLICK_TRAVEL: f64 = 0.02;

/// The way the mouse moves to open a control.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    /// Up the screen.
    Up,
    /// Down the screen.
    Down,
    /// To the left.
    Left,
    /// To the right.
    Right,
}

/// What the value of `drag:` stands for: a direction, or `None` for a control which can't be dragged. A value the original
/// doesn't know is an error, for a warning about it.
pub fn parse(value: &str) -> Result<Option<Direction>, UnknownDirection> {
    Ok(match value {
        "yes" | "true" | "1" | "up" => Some(Direction::Up),
        "down" => Some(Direction::Down),
        "left" => Some(Direction::Left),
        "right" => Some(Direction::Right),
        "no" | "false" | "0" | "none" => None,
        _ => return Err(UnknownDirection),
    })
}

/// A value of `drag:` which isn't one of those known.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("expected one of up, down, left, right, yes, no")]
pub struct UnknownDirection;

/// The direction a control can really be dragged in: one which springs back when let go can't be left in between.
pub fn effective(direction: Option<Direction>, springs_back: bool) -> Option<Direction> {
    direction.filter(|_| !springs_back)
}

/// How far a move of the cursor by some pixels, `y` downwards, takes a control, as a share of its travel; `size` pixels take it
/// from one end to the other.
pub fn along(direction: Option<Direction>, x: f64, y: f64, size: f64) -> f64 {
    if size <= 0.0 {
        return 0.0;
    }
    match direction {
        Some(Direction::Up) => -y / size,
        Some(Direction::Down) => y / size,
        Some(Direction::Left) => -x / size,
        Some(Direction::Right) => x / size,
        None => 0.0,
    }
}

/// Where the keys and a click move a control to: the end farther from the position it is set to.
pub fn toggled(position: f32) -> f32 {
    if position < 0.5 { 1.0 } else { 0.0 }
}

fn between_ends(position: f64) -> f32 {
    position.clamp(0.0, 1.0) as f32
}

/// A drag of a control, from the press of the button of the mouse to its release.
#[derive(Clone, Copy, Debug)]
pub struct Drag {
    direction: Option<Direction>,
    position: f32,
    start: f32,
    cursor: Option<(f64, f64)>,
    travel: f64,
}

impl Drag {
    /// The button was pressed over a control set to a position.
    pub fn new(direction: Option<Direction>, position: f32) -> Self {
        let position = between_ends(f64::from(position));
        Self {
            direction,
            position,
            start: position,
            cursor: None,
            travel: 0.0,
        }
    }

    /// The cursor is at `x`, `y` now. The first place is only where the drag starts from: a cursor hidden for the drag may be
    /// put elsewhere. Returns whether the control moved.
    pub fn follow(&mut self, x: f64, y: f64, size: f64) -> bool {
        let Some(before) = self.cursor.replace((x, y)) else {
            return false;
        };
        let step = along(self.direction, x - before.0, y - before.1, size);
        self.travel += step.abs();
        // from where the control is, so that past an end moving back takes it back at once
        let position = between_ends(f64::from(self.position) + step);
        let moved = position != self.position;
        self.position = position;
        moved
    }

    /// Where the control is dragged to.
    pub fn position(&self) -> f32 {
        self.position
    }

    /// Where the control was when the drag started.
    pub fn start(&self) -> f32 {
        self.start
    }

    /// Whether letting go now is a click: the cursor barely moved along the direction.
    pub fn is_click(&self) -> bool {
        self.travel < CLICK_TRAVEL
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::near;

    fn close(value: f32, expected: f32) -> bool {
        (value - expected).abs() < 1e-5
    }

    #[test]
    fn the_values_of_the_key() {
        for (value, direction) in [
            ("up", Some(Direction::Up)),
            ("yes", Some(Direction::Up)),
            ("true", Some(Direction::Up)),
            ("1", Some(Direction::Up)),
            ("down", Some(Direction::Down)),
            ("left", Some(Direction::Left)),
            ("right", Some(Direction::Right)),
            ("no", None),
            ("false", None),
            ("0", None),
            ("none", None),
        ] {
            assert_eq!(parse(value), Ok(direction), "{value}");
        }
        for value in ["sideways", "", "Up"] {
            assert_eq!(parse(value), Err(UnknownDirection));
        }
        assert_eq!(effective(Some(Direction::Up), true), None);
        assert_eq!(effective(Some(Direction::Up), false), Some(Direction::Up));
        assert_eq!(effective(None, false), None);
    }

    #[test]
    fn a_move_counts_along_the_direction_only() {
        assert!(near(along(Some(Direction::Up), 0.0, -60.0, 600.0), 0.1));
        assert!(near(along(Some(Direction::Up), 0.0, 60.0, 600.0), -0.1));
        assert!(near(along(Some(Direction::Down), 0.0, 60.0, 600.0), 0.1));
        assert!(near(along(Some(Direction::Left), -150.0, 0.0, 600.0), 0.25));
        assert!(near(along(Some(Direction::Right), -150.0, 0.0, 600.0), -0.25));
        assert_eq!(along(Some(Direction::Up), 300.0, 0.0, 600.0), 0.0);
        assert_eq!(along(None, 100.0, 100.0, 600.0), 0.0);
        assert_eq!(along(Some(Direction::Up), 0.0, -60.0, 0.0), 0.0);
        assert_eq!([0.0, 0.3, 0.5, 0.7, 1.0].map(toggled), [1.0, 1.0, 0.0, 0.0, 0.0]);
    }

    #[test]
    fn a_drag_leaves_the_control_between_its_ends() {
        let mut drag = Drag::new(Some(Direction::Up), 0.0);
        assert!(!drag.follow(400.0, 500.0, 600.0));
        assert!(drag.is_click());
        assert!(drag.follow(400.0, 350.0, 600.0));
        assert!(close(drag.position(), 0.25));
        assert!(!drag.follow(700.0, 350.0, 600.0));
        assert!(drag.follow(700.0, 380.0, 600.0));
        assert!(close(drag.position(), 0.2) && drag.start() == 0.0 && !drag.is_click());
    }

    #[test]
    fn past_an_end_moving_back_takes_it_back_at_once() {
        let mut drag = Drag::new(Some(Direction::Right), 0.9);
        drag.follow(0.0, 0.0, 100.0);
        assert!(drag.follow(50.0, 0.0, 100.0) && drag.position() == 1.0);
        assert!(!drag.follow(200.0, 0.0, 100.0));
        assert!(drag.follow(190.0, 0.0, 100.0) && close(drag.position(), 0.9));
        assert!(drag.follow(0.0, 0.0, 100.0) && drag.position() == 0.0);
        assert_eq!(Drag::new(None, 3.0).position(), 1.0);
        assert_eq!(Drag::new(None, -1.0).position(), 0.0);
        let mut fixed = Drag::new(None, 0.0);
        fixed.follow(0.0, 0.0, 600.0);
        assert!(!fixed.follow(300.0, -300.0, 600.0) && fixed.is_click());
    }

    #[test]
    fn a_jitter_of_the_hand_is_a_click_and_a_drag_there_and_back_is_not() {
        let mut drag = Drag::new(Some(Direction::Down), 0.4);
        for (x, y) in [(10.0, 10.0), (11.0, 13.0), (10.0, 11.0)] {
            drag.follow(x, y, 600.0);
        }
        assert!(drag.is_click() && toggled(drag.position()) == 1.0);
        let mut back = Drag::new(Some(Direction::Down), 0.4);
        for y in [0.0, 60.0, 0.0] {
            back.follow(0.0, y, 600.0);
        }
        assert!(!back.is_click() && close(back.position(), 0.4));
    }
}
