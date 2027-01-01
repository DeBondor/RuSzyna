// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/scrollstep.h
//! Notches of the wheel, also from a trackpad which scrolls by many small steps.

/// Gathers the scrolling of one direction until it makes a notch.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ScrollSteps {
    gathered: f64,
    /// What is over after a step counts for the next one. On a Mac, where fingers scroll by nothing but parts of notches: they would have to go
    /// further for a step the faster they are.
    keeps_rest: bool,
}

impl Default for ScrollSteps {
    fn default() -> Self {
        Self {
            gathered: 0.0,
            keeps_rest: cfg!(target_os = "macos"),
        }
    }
}

impl ScrollSteps {
    /// Takes in a scroll of `offset` notches, up being positive. Returns 1 or -1 for a step and 0 for none. However far one
    /// event scrolls, it is one step.
    pub(crate) fn step(&mut self, offset: f64) -> i8 {
        if !offset.is_finite() {
            return 0;
        }
        if offset * self.gathered < 0.0 {
            // the direction changed
            self.gathered = 0.0;
        }
        self.gathered += offset;
        if self.gathered.abs() < 1.0 {
            return 0;
        }
        self.gathered = if self.keeps_rest {
            self.gathered.fract()
        } else {
            0.0
        };
        if offset > 0.0 { 1 } else { -1 }
    }
}

// test_scroll_step.cpp; what Ctrl does there is a binding here
#[cfg(test)]
mod tests {
    use super::*;

    fn steps_with(keeps_rest: bool, offsets: &[f64]) -> Vec<i8> {
        let mut scroll = ScrollSteps {
            gathered: 0.0,
            keeps_rest,
        };
        offsets.iter().map(|offset| scroll.step(*offset)).collect()
    }

    /// The same on each system.
    fn steps(offsets: &[f64]) -> Vec<i8> {
        let steps = steps_with(false, offsets);
        assert_eq!(steps, steps_with(true, offsets));
        steps
    }

    #[test]
    fn fast_fingers_make_as_many_steps_as_slow_ones_on_a_mac() {
        let count = |keeps_rest, part: f64, parts| {
            let all = steps_with(keeps_rest, &vec![part; parts]);
            all.iter().map(|step| i32::from(*step)).sum::<i32>()
        };
        // twelve notches, slowly and fast
        assert_eq!((count(true, 0.125, 96), count(true, 0.75, 16)), (12, 12));
        assert_eq!((count(false, 0.125, 96), count(false, 0.75, 16)), (12, 8));
        assert_eq!(count(true, -0.75, 16), -12);
        // and still no more than one at a time
        assert_eq!(steps_with(true, &[7.5, 0.25, 0.25]), [1, 0, 1]);
    }

    #[test]
    fn each_notch_of_a_wheel_is_a_step_however_far_it_scrolls() {
        assert_eq!(steps(&[1.0, 1.0, -1.0, 3.0, -2.5]), [1, 1, -1, 1, -1]);
    }

    #[test]
    fn the_small_steps_of_a_trackpad_make_a_step_once_they_amount_to_a_notch() {
        assert_eq!(steps(&[0.3, 0.3, 0.3, 0.3, 0.5, 0.5]), [0, 0, 0, 1, 0, 1]);
        assert_eq!(steps(&[-0.6, -0.6]), [0, -1]);
    }

    #[test]
    fn a_change_of_direction_starts_over() {
        assert_eq!(steps(&[0.9, -0.5, 0.9]), [0, 0, 0]);
        assert_eq!(steps(&[0.9, -0.5, -0.5]), [0, 0, -1]);
    }

    #[test]
    fn nonsense_does_not_stick() {
        assert_eq!(steps(&[f64::NAN, 1.0, f64::INFINITY, -1.0]), [0, 1, 0, -1]);
    }
}
