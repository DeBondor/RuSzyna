// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/carfollowing.h, vehicle/carfollowing.cpp
//! A road vehicle behind another one going the same way: the speed it may go at and the braking it needs to keep its distance.
//!
//! The numbers are those of the car following models (Treiber, Hennecke, Helbing, Phys. Rev. E 62, 1805, 2000), taken over from
//! the original, which says that they weren't checked against the paper.

/// The room left to the one ahead when both stand, bumper to bumper \[m\].
pub const STANDSTILL_GAP: f64 = 2.0;
/// The time a driver keeps behind the one ahead \[s\].
pub const TIME_GAP: f64 = 1.5;
/// The braking of an ordinary slowing down \[m/s2\].
pub const COMFORTABLE_BRAKING: f64 = 2.0;
/// The hardest braking to miss the one ahead \[m/s2\].
pub const HARDEST_BRAKING: f64 = 6.0;
/// A driver doesn't brake for less than this, the car rolls \[m/s2\].
pub const LEAST_BRAKING: f64 = 0.3;
/// Within this of the one ahead a driver keeps an eye on it while either moves \[m\].
pub const WATCH_DISTANCE: f64 = 50.0;

/// What the driver is to do.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Advice {
    /// The most the car may go at now \[km/h\].
    pub velocity: f64,
    /// The braking it needs \[m/s2\], negative; 0 when it needs none.
    pub acceleration: f64,
}

/// A road vehicle going at `own` \[km/h\], `gap` \[m\] between their ends behind one going at `ahead` \[km/h\] the same way.
pub fn follow(own: f64, ahead: f64, gap: f64) -> Advice {
    let own = own.max(0.0) / 3.6;
    let ahead = ahead.max(0.0) / 3.6;
    // what is left of the gap beside what is kept behind the one ahead at its speed
    let room = gap - STANDSTILL_GAP - ahead * TIME_GAP;
    // within the gap a little slower than the one ahead, to open it again
    let velocity = 3.6
        * if room >= 0.0 {
            ahead + (2.0 * COMFORTABLE_BRAKING * room).sqrt()
        } else {
            (ahead + room / TIME_GAP).max(0.0)
        };
    let mut advice = Advice {
        velocity,
        acceleration: 0.0,
    };
    if own <= ahead {
        return advice;
    }
    let closing = own - ahead;
    // the braking jumps at the edge of the room, and is meant to: reckoned over a floor of the room a car stopped too late
    let left = if room > 0.0 { room } else { gap - STANDSTILL_GAP };
    let needed = if left > 0.0 {
        closing * closing / (2.0 * left)
    } else {
        HARDEST_BRAKING
    };
    if needed >= LEAST_BRAKING {
        advice.acceleration = -needed.min(HARDEST_BRAKING);
    }
    advice
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::{near, near_eps};

    struct Run {
        closest: f64,
        speed: f64,
        gap: f64,
    }

    /// A follower who takes the advice once in `reaction` seconds, as the computer driver does.
    fn follow_for(own: f64, ahead: f64, gap: f64, time: f64, reaction: f64) -> Run {
        const STEP: f64 = 0.01;
        let (mut own, mut gap) = (own, gap);
        let mut closest = 1e9_f64;
        let mut advice = Advice::default();
        let mut since = reaction;
        for _ in 0..(time / STEP).ceil() as u32 {
            if since >= reaction {
                advice = follow(own, ahead, gap);
                since = 0.0;
            }
            since += STEP;
            let mut acceleration = advice.acceleration;
            if acceleration == 0.0 {
                let cap = advice.velocity.min(70.0);
                if own > cap + 1.0 {
                    acceleration = -COMFORTABLE_BRAKING;
                } else if own < cap {
                    acceleration = 1.5;
                }
            }
            own = (own + 3.6 * acceleration * STEP).max(0.0);
            gap += (ahead - own) / 3.6 * STEP;
            closest = closest.min(gap);
        }
        Run {
            closest,
            speed: own,
            gap,
        }
    }

    fn kept(ahead: f64) -> f64 {
        STANDSTILL_GAP + ahead / 3.6 * TIME_GAP
    }

    #[test]
    fn no_braking_for_one_going_as_fast_or_faster() {
        assert_eq!(follow(50.0, 50.0, 10.0).acceleration, 0.0);
        assert_eq!(follow(40.0, 60.0, 5.0).acceleration, 0.0);
        assert_eq!(follow(0.0, 0.0, 1.0).acceleration, 0.0);
        let far = follow(70.0, 27.0, 400.0);
        assert_eq!(far.acceleration, 0.0);
        assert!(far.velocity > 150.0);
    }

    #[test]
    fn closing_in_it_brakes_early_and_gently_or_as_hard_as_it_may() {
        let at_200 = follow(70.0, 27.0, 200.0).acceleration;
        let at_100 = follow(70.0, 27.0, 100.0).acceleration;
        assert!(at_200 < 0.0 && at_200 > -COMFORTABLE_BRAKING / 2.0);
        assert!(at_100 < at_200 && at_100 > -COMFORTABLE_BRAKING);
        assert!(near(follow(72.0, 18.5, 20.0).acceleration, -HARDEST_BRAKING));
        assert!(near(follow(72.0, 18.5, 1.0).acceleration, -HARDEST_BRAKING));
    }

    #[test]
    fn within_the_gap_it_keeps_it_goes_no_faster_than_the_one_ahead() {
        let ahead = 30.0;
        assert!(near(follow(30.0, ahead, kept(ahead)).velocity, ahead));
        assert!(near(
            follow(30.0, ahead, kept(ahead) - 1.0).velocity,
            ahead - 3.6 / TIME_GAP
        ));
        assert!(follow(30.0, ahead, kept(ahead) + 10.0).velocity > ahead);
    }

    #[test]
    fn at_the_edge_of_the_gap_the_braking_is_by_the_room_really_left() {
        assert!(follow(9.4, 3.0, 3.65).acceleration < -3.5);
        let ahead = 30.0;
        let outside = follow(ahead + 2.0, ahead, kept(ahead) + 0.01).acceleration;
        assert!(near(outside, -HARDEST_BRAKING));
        assert!(follow(ahead + 2.0, ahead, kept(ahead) - 0.01).acceleration > -COMFORTABLE_BRAKING / 2.0);
        assert!(follow(ahead + 2.0, ahead, kept(ahead) - 2.0).acceleration > -COMFORTABLE_BRAKING / 2.0);
    }

    #[test]
    fn a_car_which_came_into_the_gap_opens_it_again() {
        let run = follow_for(34.0, 30.0, kept(30.0), 120.0, 0.1);
        assert!(run.closest > STANDSTILL_GAP);
        assert!(near_eps(run.gap, kept(30.0), 0.1));
    }

    #[test]
    fn a_car_falls_in_behind_a_slower_one_or_stops_short_of_one_standing() {
        let run = follow_for(70.0, 27.0, 250.0, 120.0, 0.1);
        assert!(run.closest > STANDSTILL_GAP);
        assert!(near_eps(run.speed, 27.0, 0.05));
        assert!(near_eps(run.gap, kept(27.0), 0.25));
        assert!(follow_for(70.0, 27.0, 250.0, 120.0, 0.5).closest > 0.5);
        let run = follow_for(60.0, 0.0, 120.0, 60.0, 0.1);
        assert!(near(run.speed, 0.0));
        assert!(run.closest > 0.5 && run.closest <= STANDSTILL_GAP + 0.5);
    }

    #[test]
    fn right_behind_one_setting_off_it_goes_no_faster() {
        let advice = follow(0.0, 5.1, 3.1);
        assert!(advice.velocity <= 5.1 && advice.velocity > 0.0);
        assert_eq!(advice.acceleration, 0.0);
    }
}
