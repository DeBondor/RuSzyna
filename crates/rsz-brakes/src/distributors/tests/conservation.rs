// SPDX-License-Identifier: MPL-2.0
//! Where the air goes. A valve on a brake pipe of a volume of its own, driven at random: the pressures stay numbers
//! between nothing and the highest one around, and the air in the pipe and the reservoirs is never more than what came
//! from outside.
//!
//! The original makes a little air in four places, and the port with it, so the tests allow for as much:
//! - filling the control reservoir of the ESt, KE, LSt, EP and CV1 valves, the pipe gets 0.96 of the air instead of losing
//!   it (`fill_control`);
//! - the releaser of the LSt and the EStED evens the control reservoir out with the impulse chamber, whose air stays;
//! - the impulse chamber of the ESt4R and the pressure of the electropneumatic brakes come from nowhere. The first is left
//!   out of the count here, the second is no reservoir;
//! - the nozzle of the release of the ESt lets air in when the cylinders are a little under the pressure it stops at
//!   (`Nest3::release_flow`). This is counted step by step.
//!
//! The CV1-L-TR is left out: the air its pipe loses goes nowhere, and comes from nowhere, as its chamber never gets it.

use super::super::{AnyDistributor, DistributorInput};
use super::valves::{REFERENCES, Reference};
use crate::flags::{BrakeDelays, UniversalButtons};
use crate::flow::pf;
use crate::reservoir::Reservoir;
use proptest::prelude::*;
use serde_json::Value;

/// The air in all the reservoirs of a valve, l at 1 bar, but for the ones with these names.
fn air_in(value: &Value, left_out: &[&str]) -> f64 {
    match value {
        Value::Object(fields) => match fields.get("volume") {
            Some(volume) => volume.as_f64().expect("a number"),
            None => fields
                .iter()
                .filter(|(name, _)| !left_out.contains(&name.as_str()))
                .map(|(_, field)| air_in(field, left_out))
                .sum(),
        },
        Value::Array(items) => items.iter().map(|item| air_in(item, left_out)).sum(),
        _ => 0.0,
    }
}

/// How much air is made for each litre the control reservoir gets, and the reservoirs not to count.
fn made_by(reference: &Reference) -> (f64, &'static [&'static str]) {
    match reference.name {
        "old ESt4 with the rapid step" => (1.92, &["impulse"]),
        name if name.starts_with("EStED") => (1.0, &["intermediate"]),
        name if name.starts_with("ESt3") || name.starts_with("ESt4") => (0.0, &["intermediate"]),
        name if name.starts_with("West") => (0.0, &[]),
        _ => (1.92, &[]),
    }
}

/// Something done to the vehicle: what, how much of it (0 to 1), and the seconds until the next.
type Event = (u8, f64, f64);

/// The vehicle and the counts of its air.
struct Closed {
    valve: AnyDistributor,
    pipe: Reservoir,
    /// What the driver's valve sets the pipe to, bar, and how wide it opens.
    target: f64,
    opening: f64,
    main: f64,
    speed: f64,
    /// The air which came from outside, less what went out by the driver's valve.
    received: f64,
    /// The capacity of the control reservoir, l, and the air it has got.
    control_capacity: f64,
    control: f64,
    /// The air made by the nozzle of the release of the ESt, l.
    released: f64,
}

impl Closed {
    fn new(reference: &Reference) -> Self {
        let mut pipe = Reservoir::new(12.0);
        pipe.fill(5.0);
        Self {
            valve: reference.make_charged(BrakeDelays::P),
            pipe,
            target: 5.0,
            opening: 0.01,
            main: 0.0,
            speed: 0.0,
            received: 0.0,
            control_capacity: if reference.name.starts_with("KE") {
                5.0
            } else {
                15.0
            },
            control: 0.0,
            released: 0.0,
        }
    }

    /// The air in the pipe and the valve.
    fn air(&self, left_out: &[&str]) -> f64 {
        let valve = serde_json::to_value(&self.valve).expect("serialises");
        self.pipe.volume() + air_in(&valve, left_out)
    }

    fn apply(&mut self, what: u8, how: f64) {
        let valve = &mut self.valve;
        let yes = how > 0.5;
        match what {
            0..=5 => {
                self.target = [5.0, 0.0, 3.5, 4.5, 5.4, 4.0][usize::from(what)];
                self.opening = 0.002 + 0.05 * how;
            }
            6 => valve.set_local_pressure(4.0 * how),
            7 => valve.set_ep(4.0 * how - 2.0),
            8 => valve.weigh(80.0 * how),
            9 => valve.base_mut().set_releaser(yes),
            10 => valve.base_mut().set_anti_slip(yes, how * 4.0 % 2.0 > 1.0),
            11 => {
                valve.base_mut().buttons = if yes {
                    UniversalButtons::RELEASE | UniversalButtons::ANTI_SLIP_BRAKE
                } else {
                    UniversalButtons::NONE
                };
            }
            12 => valve.set_electrodynamic(how),
            13 => {
                let delay = [BrakeDelays::G, BrakeDelays::P, BrakeDelays::R][(how * 2.99) as usize];
                valve.base_mut().set_delay(delay);
            }
            14 => self.speed = 160.0 * how,
            15 => self.main = 10.0 * how,
            16 => valve.leak(how),
            _ => {
                if yes {
                    valve.empty();
                }
            }
        }
    }

    fn step(&mut self) {
        let control = self.control_air();
        if let AnyDistributor::Nest3(valve) = &self.valve {
            self.released += valve.made_by_releasing(0.01);
        }
        let given = self.valve.step(&DistributorInput {
            pipe: self.pipe.pressure(),
            dt: 0.01,
            speed: self.speed,
        });
        let driver = pf(self.pipe.pressure(), self.target, self.opening) * 0.01;
        self.pipe.flow(given + driver);
        // a pipe can't lose more than it has
        let short = -(self.pipe.volume() + self.pipe.pending()).min(0.0);
        self.pipe.act();
        let main = self.valve.main_pipe_flow(self.main, 0.01);
        self.received += driver + short - main;
        self.control += (self.control_air() - control).max(0.0);
    }

    fn control_air(&self) -> f64 {
        self.control_capacity * self.valve.control_pressure()
    }

    fn pressures(&self) -> [f64; 5] {
        let base = self.valve.base();
        [
            self.pipe.pressure(),
            base.cylinder_pressure(),
            base.auxiliary_pressure(),
            base.chamber_pressure(),
            self.valve.control_pressure(),
        ]
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 1500, failure_persistence: None, ..ProptestConfig::default() })]

    #[test]
    fn no_air_is_made_and_the_pressures_stay_in_bounds(
        which in 0..REFERENCES.len(),
        events in prop::collection::vec((0_u8..18, 0.0..1.0_f64, 0.05..6.0_f64), 1..40),
    ) {
        let reference = &REFERENCES[which];
        prop_assume!(reference.name != "CV1-L-TR");
        check(reference, &events)?;
    }
}

fn check(reference: &Reference, events: &[Event]) -> Result<(), TestCaseError> {
    let (made, left_out) = made_by(reference);
    let mut closed = Closed::new(reference);
    let start = closed.air(left_out);
    // the LSt starts with 8 bar in its auxiliary reservoir
    let mut highest: f64 = 8.0;
    for &(what, how, seconds) in events {
        closed.apply(what, how);
        highest = highest.max(closed.main);
        for _ in 0..(seconds * 100.0) as usize {
            closed.step();
            for pressure in closed.pressures() {
                prop_assert!(
                    (0.0..highest + 0.1).contains(&pressure),
                    "{}: {:?}",
                    reference.name,
                    closed.pressures()
                );
            }
        }
        let allowed = start + closed.received + made * closed.control + closed.released;
        let now = closed.air(left_out);
        prop_assert!(
            now <= allowed + 1e-6,
            "{}: {now} l, not {allowed}",
            reference.name
        );
    }
    Ok(())
}

/// With the brake released nothing goes out, so while a cold vehicle fills the count comes out even, with the air made by
/// the wrong sign.
#[test]
fn the_air_adds_up_while_filling() {
    for reference in REFERENCES.iter().filter(|reference| reference.name != "CV1-L-TR") {
        let name = reference.name;
        let (made, left_out) = made_by(reference);
        // the releaser stays shut
        let made = if name.starts_with("EStED") { 0.0 } else { made };
        let mut closed = Closed::new(reference);
        closed.valve.empty();
        closed.pipe.fill(0.0);
        if name.starts_with("LSt") {
            closed.main = 8.0;
        }
        let start = closed.air(left_out);
        let mut braked: f64 = 0.0;
        for _ in 0..30_000 {
            closed.step();
            braked = braked.max(closed.valve.base().cylinder_pressure());
        }
        let gained = closed.air(left_out) - start;
        assert!(closed.valve.base().auxiliary_pressure() > 4.0, "{name}");
        assert!(gained > 200.0, "{name}: {gained} l");
        let expected = closed.received + made * closed.control;
        if name.starts_with("EStED") {
            // the original leaves its intermediate volume full when it empties the vehicle, so the control reservoir gets
            // ahead of the pipe and the brake goes on for a moment, and that air goes out
            assert!(
                braked > 0.0 && gained < expected,
                "{name}: {gained} l, not {expected}"
            );
        } else {
            assert_eq!(braked, 0.0, "{name}");
            assert!(
                (gained - expected).abs() < 1e-6,
                "{name}: {gained} l, not {expected}"
            );
        }
    }
}
