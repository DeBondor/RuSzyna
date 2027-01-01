// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/cellcommand.h
//! Whose the command of a cell beside the track is, with vehicles between it and the driver.

/// Whether the command of a cell so many metres ahead of the head of the train is for its driver, and not for a vehicle nearer to
/// the cell (`is_for_driver`).
///
/// - `obstacle`: how far the nearest vehicle ahead is \[m\];
/// - `has_driver`: that one has a driver, or is in the train of one;
/// - `pushes`: he pushes vehicles which aren't coupled, or helps to push a train, and so has them before him all the time. Those
///   without a driver take no commands, so they keep none from him.
pub fn is_for_driver(distance: f64, obstacle: f64, has_driver: bool, pushes: bool) -> bool {
    distance < obstacle || (pushes && !has_driver)
}

#[cfg(test)]
mod tests {
    //! The cases of `test_cell_command.cpp`.

    use super::is_for_driver;

    /// With nothing ahead \[m\].
    const NOTHING: f64 = 10_000.0;

    #[test]
    fn the_command_is_his_with_nothing_before_the_cell() {
        for pushes in [false, true] {
            assert!(is_for_driver(20.0, NOTHING, false, pushes));
            // a vehicle past the cell changes nothing
            assert!(is_for_driver(20.0, 35.0, true, pushes));
        }
    }

    #[test]
    fn wagons_pushed_uncoupled_dont_keep_it_from_the_engine() {
        assert!(is_for_driver(20.0, 0.1, false, true));
        // the buffers pressed together
        assert!(is_for_driver(20.0, -0.05, false, true));
    }

    #[test]
    fn another_drivers_train_nearer_to_the_cell_has_it() {
        assert!(!is_for_driver(20.0, 0.1, true, true));
        assert!(!is_for_driver(20.0, 0.1, true, false));
    }

    #[test]
    fn who_doesnt_push_leaves_it_past_any_vehicle() {
        assert!(!is_for_driver(20.0, 12.0, false, false));
        assert!(!is_for_driver(20.0, 20.0, false, false));
    }
}
