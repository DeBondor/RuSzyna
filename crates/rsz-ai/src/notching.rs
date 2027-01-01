// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/ainotching.h
//! Notching up a diesel-electric by its ammeter, of which the main circuit has overcurrent relays of its own.
//!
//! With a heavy train at a few km/h the current of a high position goes on rising for seconds after the controller stopped, as the
//! engine runs up; a relay which trips takes the power off until the controller is back at 0, and the train rolls back meanwhile.

use serde::{Deserialize, Serialize};

/// No further up from this share of the setting of the relays: 1100 of the 1250 A of the ST43.
pub const HOLD_SHARE: f64 = 0.88;
/// A position back from this share.
pub const BACK_SHARE: f64 = 0.94;
/// How far ahead he reads the rise \[s\].
pub const LOOK_AHEAD: f64 = 2.0;
/// The rise counts from this share on: under it the current is far from the relays however fast it rises.
pub const WATCH_SHARE: f64 = 0.8;

/// What he does with the controller for the current there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// There is room for the next position.
    Up,
    /// No further up.
    Hold,
    /// A position back.
    Down,
}

/// By the current as a share of the setting of the relays, and how fast it changes \[1/s\]. A vehicle without such relays has the
/// share 0, and goes up.
pub fn by_current(share: f64, rate: f64) -> Step {
    let ahead = if share >= WATCH_SHARE {
        share + rate.max(0.0) * LOOK_AHEAD
    } else {
        share
    };
    if share >= BACK_SHARE || ahead >= 1.0 {
        Step::Down
    } else if share >= HOLD_SHARE || ahead >= BACK_SHARE {
        Step::Hold
    } else {
        Step::Up
    }
}

/// No further up from this far under the speed of the overspeed relay \[km/h\].
pub const OVERSPEED_HOLD_MARGIN: f64 = 1.5;
/// A position back from this far under it \[km/h\].
pub const OVERSPEED_BACK_MARGIN: f64 = 0.5;
/// How far ahead he reads the rise of the speed \[s\].
pub const OVERSPEED_LOOK_AHEAD: f64 = 5.0;
/// Between two positions taken back for the speed \[s\]: the force follows the controller late.
pub const OVERSPEED_BACK_INTERVAL: f64 = 2.0;

/// By the speed \[km/h\] and the acceleration along the way \[m/s²\], on a diesel-electric with an overspeed relay on its
/// excitation, which goes off over `relay` \[km/h\]; 0, no such relay (`by_speed`).
///
/// Over that speed the excitation and the line contactors go, and come back only with the controller at 0, after which the load
/// regulator needs seconds to bring the force back. So he takes positions off as the speed comes near to it. REF lets him run into
/// the relay over and over; this is as in the newer MaSzyna (pull request 1068).
pub fn by_speed(speed: f64, acceleration: f64, relay: f64) -> Step {
    if relay <= 0.0 {
        return Step::Up;
    }
    let ahead = speed + acceleration.max(0.0) * 3.6 * OVERSPEED_LOOK_AHEAD;
    if ahead >= relay - OVERSPEED_BACK_MARGIN {
        Step::Down
    } else if ahead >= relay - OVERSPEED_HOLD_MARGIN {
        Step::Hold
    } else {
        Step::Up
    }
}

/// The ammeter as he watches it (`ammeter`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Ammeter {
    /// The current by the setting of the relays: 1 where they trip.
    pub share: f64,
    /// How fast it changes \[1/s\].
    pub rate: f64,
    /// When he last looked \[s\].
    pub time: Option<f64>,
}

impl Ammeter {
    /// A look at it at a time \[s\].
    pub fn update(&mut self, share: f64, now: f64) {
        match self.time {
            Some(time) if now > time => {
                // the looks come a fraction of a second apart, and the current jumps with every position: smoothed over a second
                let rate = (share - self.share) / (now - time);
                self.rate += (rate - self.rate) * (now - time).min(1.0);
            }
            Some(time) if now == time => {}
            _ => self.rate = 0.0,
        }
        self.share = share;
        self.time = Some(now);
    }

    /// What he does by it.
    pub fn advice(&self) -> Step {
        by_current(self.share, self.rate)
    }
}

#[cfg(test)]
mod tests {
    //! The cases of `test_ai_notching.cpp`.

    use super::*;

    /// The setting of the relays of the ST43 \[A\].
    const RELAY: f64 = 1250.0;

    #[test]
    fn without_such_relays_he_goes_up() {
        assert_eq!(by_current(0.0, 0.0), Step::Up);
        let mut ammeter = Ammeter::default();
        assert_eq!(ammeter.advice(), Step::Up);
        ammeter.update(0.0, 10.0);
        ammeter.update(0.0, 10.5);
        assert_eq!(ammeter.advice(), Step::Up);
    }

    #[test]
    fn by_the_current_and_its_rise() {
        // 66 A/s, as on the last position of the ST43 with 1000 t behind it at 8 km/h
        let rate = 66.0 / RELAY;
        for (amperes, rate, step) in [
            (1000.0, 0.0, Step::Up),
            (1095.0, 0.0, Step::Up),
            (1100.0, 0.0, Step::Hold),
            (1170.0, 0.0, Step::Hold),
            (1175.0, 0.0, Step::Down),
            (RELAY, 0.0, Step::Down),
            (1200.0, -0.1, Step::Down),
            (1050.0, rate, Step::Hold),
            (1120.0, rate, Step::Down),
            (700.0, rate, Step::Up),
            (1050.0, -rate, Step::Up),
        ] {
            assert_eq!(by_current(amperes / RELAY, rate), step, "{amperes} A, {rate}");
        }
    }

    #[test]
    fn far_from_the_relays_the_rise_isnt_counted() {
        for (share, rate, step) in [
            (0.5, 0.2, Step::Up),
            (0.79, 0.2, Step::Up),
            (0.8, 0.08, Step::Hold),
            (0.8, 0.2, Step::Down),
        ] {
            assert_eq!(by_current(share, rate), step, "{share} {rate}");
        }
    }

    #[test]
    fn the_ammeter_gives_the_rise_over_the_looks() {
        let mut ammeter = Ammeter::default();
        ammeter.update(0.5, 100.0);
        assert_eq!(ammeter.rate, 0.0);
        let (mut share, mut now) = (0.5, 100.0);
        for _ in 0..40 {
            share += 0.0125;
            now += 0.25;
            ammeter.update(share, now);
        }
        assert!((ammeter.share - 1.0).abs() < 1e-9 && (ammeter.rate - 0.05).abs() < 5e-4);
        // two looks at the same moment change nothing
        let rate = ammeter.rate;
        ammeter.update(share, now);
        assert_eq!(ammeter.rate, rate);
    }

    #[test]
    fn one_position_isnt_the_whole_rise_at_once() {
        let mut ammeter = Ammeter::default();
        ammeter.update(0.5, 0.0);
        ammeter.update(0.55, 0.1);
        assert!((ammeter.rate - 0.05).abs() < 1e-9);
        assert_eq!(ammeter.advice(), Step::Up);
    }

    #[test]
    fn under_the_speed_of_the_overspeed_relay_he_holds_and_goes_back() {
        // that of the SM31 (OverspeedExcitationOff=80)
        for (speed, acceleration, relay, step) in [
            // without such a relay at any speed
            (79.9, 0.0, 0.0, Step::Up),
            (120.0, 0.5, 0.0, Step::Up),
            (78.0, 0.0, 80.0, Step::Up),
            (78.5, 0.0, 80.0, Step::Hold),
            (79.4, 0.0, 80.0, Step::Hold),
            (79.5, 0.0, 80.0, Step::Down),
            (80.5, 0.0, 80.0, Step::Down),
            // 0.2 m/s² is 3.6 km/h in 5 s
            (74.0, 0.2, 80.0, Step::Up),
            (75.0, 0.2, 80.0, Step::Hold),
            (76.0, 0.2, 80.0, Step::Down),
            // slowing down the speed there is counts
            (78.0, -0.3, 80.0, Step::Up),
            (79.6, -0.3, 80.0, Step::Down),
        ] {
            assert_eq!(
                by_speed(speed, acceleration, relay),
                step,
                "{speed} {acceleration}"
            );
        }
    }

    #[test]
    fn time_going_back_starts_it_anew() {
        let mut ammeter = Ammeter::default();
        ammeter.update(0.2, 50.0);
        ammeter.update(0.6, 51.0);
        assert!(ammeter.rate > 0.3);
        ammeter.update(0.6, 5.0);
        assert_eq!((ammeter.rate, ammeter.advice()), (0.0, Step::Up));
    }
}
