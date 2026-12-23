// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/crossingyield.h, vehicle/crossingyield.cpp
//! A road vehicle at a level crossing whose road tells it nothing of the trains: it waits short of the crossing while a rail
//! vehicle is on it or comes to it soon, as lights and barriers would tell it. The warning time is an estimate of the original.

use rsz_core::glam::DVec3;

use super::following::{self, Advice, HARDEST_BRAKING, STANDSTILL_GAP};
use crate::num::plan;

/// A rail vehicle which comes to the crossing sooner than this closes it \[s\].
pub const WARNING_TIME: f64 = 30.0;
/// How far along the rails from the crossing the rail vehicles are looked for \[m\].
pub const LOOK_RANGE: f64 = 1500.0;
/// How far short of the room of the rails the front of a waiting car stops \[m\].
pub const STOP_SHORT: f64 = 2.5;
/// A car whose front is nearer than this to the room of the rails goes on over the crossing \[m\].
pub const COMMITTED: f64 = 0.5;
/// A rail vehicle closing in slower than this stands \[m/s\].
pub const STANDING: f64 = 0.1;
/// A car standing nearer than this to where it is to stop stays \[m\].
pub const CREEP: f64 = 1.0;

/// A rail vehicle near the crossing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Train {
    /// From its nearer end to the room of the road over the rails \[m\], 0 or less on it.
    pub distance: f64,
    /// Towards the crossing \[m/s\], negative going away.
    pub closing: f64,
}

/// Whether the rail vehicles keep the crossing closed to the road.
pub fn closed(trains: impl IntoIterator<Item = Train>) -> bool {
    trains.into_iter().any(|train| {
        train.distance <= 0.0 || (train.closing > STANDING && train.distance / train.closing < WARNING_TIME)
    })
}

/// Whether a car going at `own` \[km/h\] with its front so many metres short of the room of the rails stops at a closed crossing:
/// not when it is on it already, nor when it couldn't stop short of it.
pub fn stops(own: f64, front: f64) -> bool {
    if front < COMMITTED {
        return false;
    }
    let speed = own.max(0.0) / 3.6;
    speed * speed / (2.0 * (front - COMMITTED)) <= HARDEST_BRAKING
}

/// The gap to give [`following::follow`] as to a vehicle standing ahead, for the car to stop [`STOP_SHORT`] of the rails.
pub fn stopping_gap(front: f64) -> f64 {
    front - STOP_SHORT + STANDSTILL_GAP
}

/// What a car which stops is to do. It stands where it is within [`CREEP`] of the stop.
pub fn advise(own: f64, front: f64) -> Advice {
    let mut advice = following::follow(own, 0.0, stopping_gap(front));
    if front - STOP_SHORT < CREEP {
        advice.velocity = 0.0;
    }
    advice
}

/// A rail vehicle of a length seen from a crossing, the room of the road being `half_road` to each side of it along the rails.
/// The distance is straight, never longer than along the rails, so a train is found as near as it is or nearer.
pub fn train_at(crossing: DVec3, half_road: f64, position: DVec3, length: f64, velocity: DVec3) -> Train {
    let apart = plan(crossing - position);
    let distance = apart.length();
    Train {
        distance: distance - 0.5 * length - half_road,
        closing: if distance > 1e-3 {
            plan(velocity).dot(apart / distance)
        } else {
            0.0
        },
    }
}

/// Where along a road a vehicle comes into the room of the rails, and where it leaves it \[m\].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges {
    /// Where it comes in.
    pub entry: f64,
    /// Where it goes out.
    pub exit: f64,
}

/// [`Edges`] of a room for a vehicle going to the end of the road track, or to its start.
pub fn edges_of(forwards: bool, from: f64, to: f64) -> Edges {
    let (low, high) = (from.min(to), from.max(to));
    if forwards {
        Edges {
            entry: low,
            exit: high,
        }
    } else {
        Edges {
            entry: high,
            exit: low,
        }
    }
}

/// How far a point is ahead of an end of a vehicle along its heading, seen from above \[m\]. On a bend it is never further this
/// way than along the road, so a car brakes early rather than late.
pub fn ahead(end: DVec3, heading: DVec3, point: DVec3) -> f64 {
    plan(point - end).dot(plan(heading))
}

#[cfg(test)]
mod tests {
    use super::super::following::COMFORTABLE_BRAKING;
    use super::*;
    use crate::num::near;

    struct Approach {
        front: f64,
        speed: f64,
        went_on: bool,
    }

    fn approach(own: f64, front: f64, time: f64, reaction: f64) -> Approach {
        const STEP: f64 = 0.02;
        let (mut front, mut velocity) = (front, own / 3.6);
        let (mut braking, mut cap, mut since) = (0.0, 70.0_f64, reaction);
        let (mut decided, mut stopping) = (false, false);
        for _ in 0..(time / STEP).ceil() as u32 {
            since += STEP;
            if since >= reaction {
                since = 0.0;
                if !decided || stopping {
                    stopping = stops(velocity * 3.6, front);
                    decided = true;
                }
                (cap, braking) = (70.0, 0.0);
                if stopping {
                    let advice = advise(velocity * 3.6, front);
                    cap = cap.min(advice.velocity.floor());
                    braking = advice.acceleration;
                }
            }
            let acceleration = if braking < 0.0 {
                braking
            } else if velocity * 3.6 > cap + 1.0 {
                -COMFORTABLE_BRAKING
            } else if velocity * 3.6 < cap {
                1.5
            } else {
                0.0
            };
            velocity = (velocity + acceleration * STEP).max(0.0);
            front -= velocity * STEP;
        }
        Approach {
            front,
            speed: velocity * 3.6,
            went_on: front < 0.0,
        }
    }

    fn train(distance: f64, closing: f64) -> Train {
        Train { distance, closing }
    }

    #[test]
    fn a_train_on_the_crossing_or_coming_soon_closes_it() {
        assert!(closed([train(-1.0, 0.0)]));
        assert!(!closed([]));
        assert!(closed([train(600.0, 120.0 / 3.6)]));
        assert!(!closed([train(1400.0, 120.0 / 3.6)]));
        assert!(!closed([train(20.0, 0.0)]));
        assert!(!closed([train(5.0, -15.0)]));
        assert!(closed([train(30.0, -20.0), train(300.0, 25.0)]));
    }

    #[test]
    fn a_car_stops_where_it_still_can() {
        assert!(stops(50.0, 60.0));
        assert!(stops(0.0, STOP_SHORT));
        assert!(!stops(50.0, 5.0));
        assert!(!stops(0.0, -1.0));
        assert!(!stops(10.0, 0.2));
        assert!(approach(60.0, 8.0, 5.0, 0.1).went_on);
    }

    #[test]
    fn a_car_closing_in_stops_short_of_the_rails_and_stays() {
        for own in [30.0, 50.0, 70.0] {
            let end = approach(own, 150.0, 60.0, 0.1);
            assert!(!end.went_on, "{own}");
            assert!(end.speed < 0.5);
            assert!(end.front > COMMITTED && end.front < STOP_SHORT + CREEP + 0.5);
        }
        let slow = approach(10.0, 15.0, 30.0, 0.1);
        assert!(slow.front > STOP_SHORT - 0.5 && slow.front < STOP_SHORT + CREEP + 0.5);
    }

    #[test]
    fn a_car_standing_near_the_stop_does_not_creep_up_to_it() {
        assert_eq!(advise(0.0, 3.3).velocity, 0.0);
        assert!(near(approach(0.0, 3.3, 30.0, 2.0).front, 3.3));
        assert!(advise(0.0, 20.0).velocity > 10.0);
        let moved_up = approach(0.0, 20.0, 60.0, 2.0);
        assert!(!moved_up.went_on && moved_up.front < 10.0);
        assert!(near(stopping_gap(20.0) - STANDSTILL_GAP, 20.0 - STOP_SHORT));
        assert_eq!(
            following::follow(0.0, 0.0, stopping_gap(STOP_SHORT)).velocity,
            0.0
        );
    }

    #[test]
    fn a_train_is_seen_as_coming_or_going_away() {
        let at = |z: f64, speed: f64| {
            train_at(
                DVec3::ZERO,
                3.0,
                DVec3::new(0.0, 0.0, z),
                20.0,
                DVec3::new(0.0, 0.0, speed),
            )
        };
        let coming = at(100.0, -120.0 / 3.6);
        assert!(near(coming.distance, 87.0) && near(coming.closing, 120.0 / 3.6));
        assert!(closed([coming]));
        let going = at(100.0, 120.0 / 3.6);
        assert!(near(going.closing, -120.0 / 3.6) && !closed([going]));
        assert!(near(at(-100.0, 120.0 / 3.6).closing, 120.0 / 3.6));
        assert!(closed([at(12.0, 0.0)]));
        let across = at(0.0, 10.0);
        assert!(near(across.closing, 0.0) && near(across.distance, -13.0));
        // the height doesn't count, nor does a motion across
        let above = train_at(
            DVec3::ZERO,
            3.0,
            DVec3::new(0.0, 8.0, 100.0),
            20.0,
            DVec3::new(20.0, 0.0, -20.0),
        );
        assert!(near(above.distance, 87.0) && near(above.closing, 20.0));
    }

    #[test]
    fn a_car_meets_the_nearer_edge_first() {
        let to_the_end = Edges {
            entry: 10.0,
            exit: 16.0,
        };
        assert_eq!(edges_of(true, 10.0, 16.0), to_the_end);
        assert_eq!(edges_of(true, 16.0, 10.0), to_the_end);
        assert_eq!(edges_of(false, 10.0, 16.0).entry, 16.0);
    }

    #[test]
    fn a_point_of_a_bend_is_never_further_ahead_than_along_the_road() {
        let end = DVec3::new(5.0, 1.0, 5.0);
        assert!(near(ahead(end, DVec3::Z, DVec3::new(9.0, 30.0, 25.0)), 20.0));
        assert!(near(ahead(end, DVec3::Z, DVec3::new(5.0, 1.0, 2.0)), -3.0));
        for along in [5.0, 20.0, 40.0, 70.0] {
            let angle: f64 = along / 50.0;
            let point = end + DVec3::new(50.0 * (1.0 - angle.cos()), 0.0, 50.0 * angle.sin());
            let ahead = ahead(end, DVec3::Z, point);
            assert!(ahead <= along && ahead > 0.0);
        }
    }
}
