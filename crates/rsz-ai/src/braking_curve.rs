// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/brakingcurve.h, vehicle/brakingcurve.cpp
//! The deceleration on the way down to a lower speed or to a stop.

use crate::state::{BRAKE_TABLE_ROWS, BrakeTable};

/// Into how many parts the speed is divided to add up the way to stop.
const PARTS: u32 = 24;
/// The most a train is asked for, as a multiple of its full service brake.
const HARDEST: f64 = 3.0;
/// How often the ratio of the full brake is halved in on.
const HALVINGS: u32 = 30;
/// Slower than this in the last metres down a gradient a train stops where it is \[km/h\].
const WALKING_PACE: f64 = 5.0;
/// The last metres \[m\].
const LAST_METRES: f64 = 2.0;
/// How long an independent brake worked by time takes to act \[s\], and the pressure it fills its cylinder to \[bar\], as measured on
/// an ET21.
const FILL_TIME: f64 = 4.0;
const FILL_PRESSURE: f64 = 4.1;
/// The speed of shunting up to a stop \[km/h\].
const SHUNTING_PACE: f64 = 10.0;
/// The gradient which counts as going down, 2.5 per mille \[m/s2\].
const DESCENT: f64 = 0.025;

impl BrakeTable {
    /// The deceleration of the full service brake at a speed \[m/s2\], the table reaching up to `max_speed` \[km/h\].
    pub fn full_braking(&self, speed: f64, max_speed: f64) -> f64 {
        let size = BRAKE_TABLE_ROWS as i32;
        let row = (f64::from(size) * speed / max_speed.max(1.0)) as i32;
        let row = row.clamp(1, size) as usize;
        (self.first[row] + 12.0 * self.quarter[row]).max(0.01)
    }

    /// Whether it was worked out: then it has at least the resistance of the rolling at every speed. In shunting it isn't.
    pub fn is_known(&self) -> bool {
        self.first[BRAKE_TABLE_ROWS] > 0.0
    }
}

/// Where the train is on its way down to a speed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Approach {
    /// Its speed the way it goes \[km/h\].
    pub speed: f64,
    /// The speed to get down to \[km/h\].
    pub target: f64,
    /// To where it is to have it \[m\].
    pub distance: f64,
    /// It aims at a point so far short of that \[m\].
    pub offset: f64,
    /// The acceleration of the gradient, under 0 uphill \[m/s2\].
    pub gravity: f64,
    /// The acceleration of the train \[m/s2\].
    pub acceleration: f64,
    /// The brake it slows down with is applied.
    pub brake_applied: bool,
    /// How long it goes on speeding up as it does \[s\].
    pub speedup_horizon: f64,
    /// How long the brake takes to fill \[s\].
    pub fill_horizon: f64,
}

/// The way from a speed down to another with a share of the full brake \[m\], none if it never gets there.
fn way(ratio: f64, speed: f64, target: f64, gravity: f64, table: &BrakeTable, max_speed: f64) -> Option<f64> {
    let step = (speed - target) / f64::from(PARTS);
    let mut distance = 0.0;
    for part in 0..PARTS {
        let at = target + (f64::from(part) + 0.5) * step;
        let deceleration = ratio * table.full_braking(at, max_speed) - gravity;
        if deceleration <= 0.001 {
            return None;
        }
        distance += (at / 3.6) * (step / 3.6) / deceleration;
    }
    Some(distance)
}

/// The acceleration to ask for now, so that a steady application of the air brake takes the train from a speed down to another
/// \[km/h\] over a distance \[m\], the force of the brake following the speed as the table says (`shaped_demand`): blocks of cast iron
/// grip harder as the train slows down.
pub fn shaped_demand(
    speed: f64,
    target: f64,
    distance: f64,
    gravity: f64,
    table: &BrakeTable,
    max_speed: f64,
) -> f64 {
    let too_long =
        |ratio| way(ratio, speed, target, gravity, table, max_speed).is_none_or(|way| way > distance);
    let demand = |ratio: f64| gravity - ratio * table.full_braking(speed, max_speed);
    let (mut low, mut high) = (0.0, HARDEST);
    if too_long(high) {
        return demand(high);
    }
    for _ in 0..HALVINGS {
        let middle = 0.5 * (low + high);
        if too_long(middle) {
            low = middle;
        } else {
            high = middle;
        }
    }
    demand(high)
}

/// Whether the train brakes already: the handle of the train brake is past running, or the independent brake is on, which one
/// going alone brakes with.
pub fn is_brake_acting(train_brake: f64, independent_brake: f64) -> bool {
    train_brake > 0.0 || independent_brake > 0.0
}

/// The acceleration to ask for now, under 0 to brake \[m/s2\]. With the `table` of an air brake and the highest speed of the
/// vehicle it follows the brake, from the state the train is in once that has responded. Without one, or with one never worked
/// out, it is the constant deceleration over the distance left.
pub fn demand(approach: &Approach, table: Option<(&BrakeTable, f64)>) -> f64 {
    let table = table.filter(|(table, _)| table.is_known());
    let (mut speed, mut distance) = (approach.speed, approach.distance);
    if table.is_some() && approach.acceleration > 0.0 {
        // still speeding up: planned from there more is asked for at once
        let horizon = approach.speedup_horizon;
        speed = approach.speed + 3.6 * horizon * approach.acceleration;
        distance =
            (0.5 * approach.distance).max(approach.distance - (approach.speed + speed) * 0.5 / 3.6 * horizon);
    }
    let whole_room = (distance - approach.offset).max(distance.min(approach.offset));
    let Some((table, max_speed)) = table.filter(|_| speed > approach.target) else {
        return (approach.target * approach.target - speed * speed) / (25.92 * whole_room + 0.1);
    };
    let mut room = whole_room;
    if approach.acceleration <= 0.0 && !approach.brake_applied {
        // the way it goes while the brake fills; once it acts that is behind
        room = (0.5 * whole_room).max(whole_room - approach.speed / 3.6 * approach.fill_horizon);
    }
    shaped_demand(
        speed,
        approach.target,
        room + 0.1 / 25.92,
        approach.gravity,
        table,
        max_speed,
    )
}

/// How long it takes from moving the handle of an independent brake worked by time until the train slows down \[s\] (`fill_time`);
/// `max_pressure` is the most its cylinder gets \[bar\]. The flow of the valve goes with the absolute pressure it fills to, so the
/// lower that is the slower.
pub fn fill_time(max_pressure: f64) -> f64 {
    FILL_TIME * (FILL_PRESSURE + 1.0) / (max_pressure.max(0.0) + 1.0)
}

/// How far a shunting train goes at a speed \[km/h\] before such a brake gets hold of it \[m\] (`fill_run`), so much sooner the last
/// metres to a stop begin. With the brake on already (`braking`) it is no shorter than at 10 km/h, or the brake would be let off as
/// it slows the train.
pub fn fill_run(speed: f64, braking: bool, fill_time: f64) -> f64 {
    let speed = if braking { speed.max(SHUNTING_PACE) } else { speed };
    speed / 3.6 * fill_time
}

/// Whether a train down a gradient stops where it is rather than creep on to the point it aims at, `room` \[m\] ahead or under 0
/// past it: the brake let off for the next metre would let the gradient take it again.
pub fn stops_where_it_is(speed: f64, room: f64, gravity: f64) -> bool {
    gravity > DESCENT && speed < WALKING_PACE && room < LAST_METRES
}

#[cfg(test)]
mod tests {
    //! The cases of `test_braking_curve.cpp`.

    use super::*;

    const SHUNTING: BrakeTable = BrakeTable {
        first: [0.0; BRAKE_TABLE_ROWS + 1],
        quarter: [0.0; BRAKE_TABLE_ROWS + 1],
    };
    /// The same deceleration at every speed, 1.25 m/s2 in full.
    const FLAT: BrakeTable = BrakeTable {
        first: [0.05; BRAKE_TABLE_ROWS + 1],
        quarter: [0.1; BRAKE_TABLE_ROWS + 1],
    };
    /// He leaves the brake alone in shunting for less than this.
    const THRESHOLD: f64 = -0.2;

    fn stop_at(speed: f64, distance: f64) -> Approach {
        Approach {
            speed,
            distance,
            speedup_horizon: 30.0 / 3.6,
            fill_horizon: 30.0 / 3.6,
            ..Approach::default()
        }
    }

    fn near(value: f64, expected: f64, share: f64) {
        assert!(
            (value - expected).abs() <= share * expected.abs(),
            "{value}, not {expected}"
        );
    }

    #[test]
    fn a_table_of_zeros_isnt_known() {
        assert!(!SHUNTING.is_known() && FLAT.is_known());
    }

    #[test]
    fn shunting_asks_for_the_constant_deceleration() {
        for acceleration in [0.0, 0.2] {
            let approach = Approach {
                acceleration,
                ..stop_at(33.0, 186.0)
            };
            let asked = demand(&approach, Some((&SHUNTING, 100.0)));
            near(asked, -33.0 * 33.0 / (25.92 * 186.0 + 0.1), 1e-9);
            assert_eq!(asked, demand(&approach, None));
            assert!(asked < THRESHOLD);
        }
    }

    #[test]
    fn a_shunting_engine_gets_down_to_walking_pace_short_of_the_point() {
        for (speed, distance) in [(33.0, 186.0), (40.0, 186.0), (33.0, 120.0), (25.0, 60.0)] {
            let ask = |speed, left| demand(&stop_at(speed, left), Some((&SHUNTING, 100.0)));
            assert!(ask(speed, distance) < THRESHOLD);
            let (mut now, mut left) = (speed, distance);
            while now > (if left > 10.0 { 10.0 } else { 5.0 }) && left > -50.0 {
                let asked = ask(now, left);
                let acceleration = if asked < THRESHOLD { asked } else { 0.0 };
                now = f64::max(0.0, now + 3.6 * acceleration * 0.1);
                left -= now / 3.6 * 0.1;
            }
            assert!(left > 0.0 && now <= 10.0, "{speed} {distance}: {now} {left}");
        }
    }

    #[test]
    fn a_brake_worked_by_time_fills_the_slower_the_less_its_cylinder_gets() {
        near(fill_time(4.1), 4.0, 1e-9);
        // SM03 and EU04
        near(fill_time(3.5), 4.53, 0.01);
        near(fill_time(2.8), 5.37, 0.01);
        // with no pressure in the data it stays finite
        near(fill_time(0.0), 20.4, 1e-9);
        assert_eq!(fill_time(-5.0), fill_time(0.0));
    }

    #[test]
    fn the_way_before_it_acts_grows_with_the_speed_and_doesnt_shrink_as_it_brakes() {
        assert_eq!(fill_run(0.0, false, 4.0), 0.0);
        near(fill_run(9.0, false, 4.0), 10.0, 1e-9);
        near(fill_run(18.0, false, 4.0), 20.0, 1e-9);
        for speed in [10.0, 7.0, 3.0, 0.0] {
            assert_eq!(fill_run(speed, true, 4.0), fill_run(10.0, false, 4.0), "{speed}");
        }
        assert_eq!(fill_run(20.0, true, 4.0), fill_run(20.0, false, 4.0));
    }

    #[test]
    fn a_train_plans_along_the_shape_of_its_brake() {
        let approach = Approach {
            offset: 20.0,
            fill_horizon: 6.0,
            speedup_horizon: 5.0,
            ..stop_at(80.0, 600.0)
        };
        let ask = |approach| demand(&approach, Some((&FLAT, 120.0)));
        let shaped = |speed, room| shaped_demand(speed, 0.0, room + 0.1 / 25.92, 0.0, &FLAT, 120.0);
        let room = 580.0 - 80.0 / 3.6 * 6.0;
        near(ask(approach), shaped(80.0, room), 1e-9);
        near(ask(approach), -(80.0_f64 / 3.6).powi(2) / (2.0 * room), 0.01);
        let braked = Approach {
            brake_applied: true,
            ..approach
        };
        near(ask(braked), shaped(80.0, 580.0), 1e-9);
        let faster = Approach {
            acceleration: 0.3,
            ..approach
        };
        let reached = 80.0 + 3.6 * 5.0 * 0.3;
        let distance = 600.0 - (80.0 + reached) * 0.5 / 3.6 * 5.0;
        near(ask(faster), shaped(reached, distance - 20.0), 1e-9);
    }

    #[test]
    fn either_brake_counts() {
        for (train, independent, acts) in [
            (0.0, 0.0, false),
            (-1.0, 0.0, false),
            (1.0, 0.0, true),
            (0.5, 0.0, true),
            (0.0, 0.25, true),
            (-1.0, 1.0, true),
            (2.0, 0.5, true),
        ] {
            assert_eq!(is_brake_acting(train, independent), acts, "{train} {independent}");
        }
        // with a brake on the whole distance is used, with none more is asked for
        let ask = |train, independent| {
            let approach = Approach {
                offset: 20.0,
                fill_horizon: 8.0,
                brake_applied: is_brake_acting(train, independent),
                ..stop_at(60.0, 300.0)
            };
            demand(&approach, Some((&FLAT, 120.0)))
        };
        near(
            ask(0.0, 0.3),
            shaped_demand(60.0, 0.0, 280.0 + 0.1 / 25.92, 0.0, &FLAT, 120.0),
            1e-9,
        );
        assert_eq!(ask(0.0, 0.3), ask(1.0, 0.0));
        assert!(ask(0.0, 0.0) < ask(0.0, 0.3));
    }

    #[test]
    fn the_numbers_of_the_original() {
        let mut table = BrakeTable::default();
        for row in 1..=BRAKE_TABLE_ROWS {
            table.first[row] = 0.12 - 0.003 * row as f64;
            table.quarter[row] = 0.06 - 0.001 * row as f64;
        }
        near(table.full_braking(80.0, 120.0), 0.645, 1e-9);
        near(table.full_braking(10.0, 120.0), 0.825, 1e-9);
        let down = Approach {
            offset: 20.0,
            gravity: 0.1,
            speedup_horizon: 5.0,
            fill_horizon: 6.0,
            ..stop_at(80.0, 600.0)
        };
        let braked = Approach {
            brake_applied: true,
            ..down
        };
        let faster = Approach {
            acceleration: 0.3,
            ..down
        };
        let up = Approach {
            target: 40.0,
            offset: 0.0,
            gravity: -0.08,
            speed: 100.0,
            distance: 900.0,
            ..down
        };
        for (approach, expected) in [
            (down, -0.492_665_680_106_729_3),
            (braked, -0.377_399_059_082_381_47),
            (faster, -0.533_011_741_526_424_9),
            (up, -0.409_307_105_392_217_65),
        ] {
            near(demand(&approach, Some((&table, 120.0))), expected, 1e-7);
        }
    }

    #[test]
    fn down_a_gradient_it_stops_in_the_last_metres() {
        for (speed, room, gravity, stops) in [
            (3.5, 1.3, 0.196, true),
            (0.2, -1.2, 0.196, true),
            (5.8, 2.6, 0.196, false),
            (3.5, 10.0, 0.196, false),
            (3.5, 1.3, 0.0, false),
            (3.5, 1.3, -0.196, false),
        ] {
            assert_eq!(stops_where_it_is(speed, room, gravity), stops, "{speed} {room}");
        }
    }
}
