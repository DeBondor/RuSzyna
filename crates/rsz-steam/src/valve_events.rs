// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/steam/valve_gear.cpp
//! The valve events of one setting of the gear, as the valve setting table of a drawing gives them.

use std::f64::consts::TAU;

use crate::valve_gear::{GearSolution, MILLIMETRES, ValveGear, mid_gear, radians};

/// The events of a revolution: in per cent of the stroke, the lengths in m. A pair is the front end of the cylinder and
/// the back end; an event which doesn't come is `None`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ValveEvents {
    /// Whether the gear is set for running forwards.
    pub forward: bool,
    /// The mean place of the die block on the link.
    pub die_block_mean: f64,
    /// How far from the pivot the die block gets.
    pub die_block_max: f64,
    /// How far the die block slides in the link.
    pub die_block_slip: f64,
    /// The greatest travel of the valve forwards.
    pub valve_travel_forward: f64,
    /// The greatest travel of the valve backwards.
    pub valve_travel_back: f64,
    /// The steam is cut off.
    pub cutoff: [Option<f64>; 2],
    /// The steam is let out.
    pub release: [Option<f64>; 2],
    /// The rest of it is shut in, per cent before the dead centre.
    pub compression: [Option<f64>; 2],
    /// Fresh steam is let in, per cent past the other dead centre.
    pub admission: [Option<f64>; 2],
    /// The greatest opening to the steam chest.
    pub admission_opening: [f64; 2],
    /// The greatest opening to the exhaust.
    pub exhaust_opening: [f64; 2],
}

/// Where one of the curves of a valve event crosses zero, as the piston's way there.
#[derive(Default)]
struct Crossings {
    rising: Option<f64>,
    falling: Option<f64>,
}

/// `std::lerp` of the C++ library, which rounds differently from the plain formula.
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    if (a <= 0.0 && b >= 0.0) || (a >= 0.0 && b <= 0.0) {
        return t * b + (1.0 - t) * a;
    }
    if t == 1.0 {
        return b;
    }
    let x = a + t * (b - a);
    if (t > 1.0) == (b > a) {
        if b < x { x } else { b }
    } else if b > x {
        x
    } else {
        b
    }
}

/// The first crossings of zero of the curve round the revolution, interpolated between the steps.
fn first_crossings(curve: &[f64], way: &[f64]) -> Crossings {
    let mut result = Crossings::default();
    let followers = |values: &[f64]| {
        let mut turned = values.to_vec();
        turned.rotate_left(1);
        turned
    };
    let (next_curve, next_way) = (followers(curve), followers(way));
    for (((&here, &next), &from), &to) in curve.iter().zip(&next_curve).zip(way).zip(&next_way) {
        let crossing = match (here < 0.0, next < 0.0) {
            (true, false) => &mut result.rising,
            (false, true) => &mut result.falling,
            _ => continue,
        };
        crossing.get_or_insert_with(|| lerp(from, to, here / (here - next)));
    }
    result
}

/// A revolution of the gear, step by step.
struct Revolution {
    /// mm.
    valve: Vec<f64>,
    /// mm.
    die_block: Vec<f64>,
    /// Of the piston from the front, per cent of the stroke.
    way: Vec<f64>,
}

fn run_revolution(gear: &ValveGear, weighshaft: f64, steps: u16) -> Revolution {
    let count = usize::from(steps);
    let mut result = Revolution {
        valve: vec![0.0; count],
        die_block: vec![0.0; count],
        way: vec![0.0; count],
    };
    let mut last = GearSolution::default();
    // twice round, for the solution to settle on its continuous branch
    for _ in 0..2 {
        for step in 0..count {
            let crank = TAU * step as f64 / count as f64;
            let position = gear.solve(&mut last, crank, weighshaft);
            result.valve[step] = position.valve * MILLIMETRES;
            result.die_block[step] = position.die_block * MILLIMETRES;
            result.way[step] = gear.piston(crank) / gear.stroke() * 100.0;
        }
    }
    result
}

fn mean(values: &[f64]) -> f64 {
    values.iter().sum::<f64>() / values.len() as f64
}

fn min_max(values: &[f64]) -> (f64, f64) {
    values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), &value| {
            (low.min(value), high.max(value))
        })
}

/// The events of one end of the cylinder, from the travel of the valve which opens its admission.
fn end_events(events: &mut ValveEvents, back: bool, revolution: &Revolution, gear: &ValveGear) {
    let index = usize::from(back);
    let steam_lap = gear.steam_lap() * MILLIMETRES;
    let exhaust_lap = gear.exhaust_lap() * MILLIMETRES;
    let port_width = gear.port_width() * MILLIMETRES;
    let direction = if back { -1.0 } else { 1.0 };
    let curve = |sign: f64, lap: f64| -> Vec<f64> {
        revolution
            .valve
            .iter()
            .map(|travel| sign * travel - lap)
            .collect()
    };
    let admission = curve(direction, steam_lap);
    let exhaust = curve(-direction, exhaust_lap);
    // the working stroke of the front end takes the piston from 0 to 100 per cent, that of the back end from 100 to 0
    let worked = |way: f64| if back { 100.0 - way } else { way };
    let admitted = first_crossings(&admission, &revolution.way);
    let exhausted = first_crossings(&exhaust, &revolution.way);
    events.cutoff[index] = admitted.falling.map(worked);
    events.admission[index] = admitted.rising.map(|way| 100.0 - worked(way));
    events.release[index] = exhausted.rising.map(worked);
    events.compression[index] = exhausted.falling.map(|way| 100.0 - worked(way));
    events.admission_opening[index] = min_max(&admission).1.min(port_width) / MILLIMETRES;
    events.exhaust_opening[index] = min_max(&exhaust).1.min(port_width) / MILLIMETRES;
}

/// How many steps of a revolution [`valve_timing`] usually takes.
pub const TIMING_STEPS: u16 = 1440;

/// The valve events with the lifting arm at the given angle, from a revolution of so many steps (one at least).
pub fn valve_timing(gear: &ValveGear, weighshaft: f64, steps: u16) -> ValveEvents {
    let mut revolution = run_revolution(gear, weighshaft, steps.max(1));
    let die_block_mean = mean(&revolution.die_block);
    let forward = die_block_mean < 0.0;
    if !forward {
        // running backwards the crank angle falls: the revolution is gone through the other way
        revolution.valve.reverse();
        revolution.die_block.reverse();
        revolution.way.reverse();
    }
    let (block_low, block_high) = min_max(&revolution.die_block);
    let (valve_low, valve_high) = min_max(&revolution.valve);
    let mut events = ValveEvents {
        forward,
        die_block_mean: mean(&revolution.die_block) / MILLIMETRES,
        die_block_max: block_low.abs().max(block_high.abs()) / MILLIMETRES,
        die_block_slip: (block_high - block_low) / MILLIMETRES,
        valve_travel_forward: valve_high / MILLIMETRES,
        valve_travel_back: -valve_low / MILLIMETRES,
        cutoff: [None; 2],
        release: [None; 2],
        compression: [None; 2],
        admission: [None; 2],
        admission_opening: [0.0; 2],
        exhaust_opening: [0.0; 2],
    };
    end_events(&mut events, false, &revolution, gear);
    end_events(&mut events, true, &revolution, gear);
    events
}

/// The angle of the lifting arm giving the cutoff (per cent) at the front end of the cylinder. It takes some hundred
/// thousand solutions of the gear: work it out once and keep it.
pub fn weighshaft_for_cutoff(gear: &ValveGear, cutoff: f64, forward: bool) -> f64 {
    const BISECTIONS: usize = 40;
    const STEPS: u16 = 720;
    let middle_gear = mid_gear(gear);
    let (mut low, mut high) = if forward {
        (middle_gear - radians(40.0), middle_gear - radians(0.5))
    } else {
        (middle_gear + radians(0.5), middle_gear + radians(40.0))
    };
    let later =
        |weighshaft: f64| valve_timing(gear, weighshaft, STEPS).cutoff[0].is_some_and(|at| at > cutoff);
    let mut at_low = later(low);
    for _ in 0..BISECTIONS {
        let middle = 0.5 * (low + high);
        let at_middle = later(middle);
        if at_middle == at_low {
            low = middle;
            at_low = at_middle;
        } else {
            high = middle;
        }
    }
    0.5 * (low + high)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerp_reaches_both_ends() {
        assert_eq!(lerp(3.0, 7.0, 0.0), 3.0);
        assert_eq!(lerp(3.0, 7.0, 1.0), 7.0);
        assert_eq!(lerp(3.0, 7.0, 0.25), 4.0);
        assert_eq!(lerp(-1.0, 1.0, 0.5), 0.0);
    }

    #[test]
    fn the_first_crossing_each_way_is_taken() {
        let way = [0.0, 10.0, 20.0, 30.0, 40.0];
        let found = first_crossings(&[-1.0, 1.0, -1.0, 1.0, 1.0], &way);
        assert_eq!((found.rising, found.falling), (Some(5.0), Some(15.0)));
        let none = first_crossings(&[1.0; 5], &way);
        assert_eq!((none.rising, none.falling), (None, None));
        // the revolution closes: the last step is followed by the first
        let round = first_crossings(&[-1.0, 1.0, 1.0, 1.0, 1.0], &way);
        assert_eq!(round.falling, Some(20.0));
    }
}
