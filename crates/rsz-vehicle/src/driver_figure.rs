// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/driverfigure.h
//! The figure of the driver a model carries, `mechanik1` and `mechanik2`, seen from outside.
//!
//! A vehicle with one desk for both directions has two virtual cabs on the same spot, so the computer changes the cab to drive
//! the other way and its figure turns round. A player usually stays in the cab and only moves the reverser, so there the
//! figure follows the direction instead. A character who sits at the desk takes the place of these figures.
//!
//! Whether a vehicle has a single desk is `rsz_vehicle_def::mmd::Internal::single_desk`.

/// Which of the figures shows: 1 for `mechanik1`, -1 for `mechanik2`, 0 for neither.
///
/// `cab` is the occupied one, `direction` the selected way of travel against the couplers, both 1, -1 or 0. The figure follows
/// the direction when a player drives a vehicle with a single desk; without a direction the figure of the cab shows.
pub fn shown(cab: i32, direction: i32, follows_direction: bool) -> i32 {
    if cab == 0 {
        0
    } else if !follows_direction || direction == 0 {
        cab.signum()
    } else {
        direction.signum()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_figure_shows_the_cab_or_the_way_of_travel() {
        for direction in [-1, 0, 1] {
            assert_eq!(shown(1, direction, false), 1);
            assert_eq!(shown(-1, direction, false), -1);
        }
        assert_eq!(shown(1, 1, true), 1);
        assert_eq!(shown(1, -1, true), -1);
        assert_eq!(shown(-1, -1, true), -1);
        assert_eq!(shown(-1, 1, true), 1);
        assert_eq!(shown(1, 0, true), 1);
        assert_eq!(shown(-1, 0, true), -1);
        for direction in [-1, 0, 1] {
            assert_eq!(shown(0, direction, true), 0);
            assert_eq!(shown(0, direction, false), 0);
        }
    }
}
