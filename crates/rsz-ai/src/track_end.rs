// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/trackend.h
//! The end of the rails as a place to stop at.

/// The acceleration which brings a train at so many km/h to a stand at the end, so many metres ahead of its head \[m/s2\]. A
/// standing train needs none.
pub fn stop_acceleration(speed: f64, distance: f64) -> f64 {
    -speed * speed / (25.92 * distance)
}

/// Whether the end becomes the place to stop at: it asks for no more acceleration than the places before it.
///
/// A standing train with nothing before it which asks for anything takes it as well. Otherwise the last track, which imposes
/// no speed, would become the place to drive to, at its start, and a train standing near that start would never take power.
pub fn is_target(stop_acceleration: f64, acceleration: f64) -> bool {
    stop_acceleration <= acceleration
}

#[cfg(test)]
mod tests {
    //! The cases of `test_track_end.cpp`.
    use super::*;

    #[test]
    fn a_standing_train_takes_the_end_as_its_stop() {
        let stop = stop_acceleration(0.0, 8.0 + 216.0);
        assert_eq!(stop, 0.0);
        assert!(is_target(stop, 0.0));
    }

    #[test]
    fn a_moving_train_takes_the_end_as_its_stop() {
        let stop = stop_acceleration(25.0, 224.0);
        assert!((stop + 25.0 * 25.0 / (25.92 * 224.0)).abs() < 1e-12);
        assert!(is_target(stop, 0.0));
        // a harder stop before it stays
        assert!(!is_target(stop, -0.5));
    }

    #[test]
    fn a_place_which_asks_for_speed_doesnt_hide_the_end() {
        assert!(is_target(stop_acceleration(0.0, 224.0), 6.0));
    }
}
