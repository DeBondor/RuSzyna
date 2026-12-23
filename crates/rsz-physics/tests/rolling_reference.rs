// SPDX-License-Identifier: MPL-2.0
//! Wagons which roll, brake by hand and pull and push each other, against the original: `tests/reference/run.sh` runs the
//! scenarios of that folder through tools/cpp-reference first and tells where the results are.

mod support;

use std::path::Path;

use rsz_core::End;
use rsz_physics::Vehicle;
use support::folder;
use support::replay::{Column, replay};

const COLUMNS: &[Column] = &[
    ("Vel", |v| v.state.body.speed),
    ("travelSpeed", |v| v.state.body.velocity),
    ("accS", |v| v.state.body.acceleration),
    ("accSVBased", |v| v.state.body.smooth_acceleration),
    ("accN", |v| v.state.body.lateral),
    ("physicActivation", |v| f64::from(u8::from(v.state.body.awake))),
    ("FStand", |v| v.state.body.forces.resisting),
    ("FTrain", |v| v.state.body.forces.driving),
    ("FTotal", |v| v.state.body.forces.total),
    ("brakingForce", |v| v.state.body.forces.braking),
    ("totalMass", |v| v.state.body.mass.total),
    ("nrotValue", |v| v.state.body.wheels.revolutions),
    ("slippingWheels", |v| {
        f64::from(u8::from(v.state.body.wheels.slipping))
    }),
    ("wheelFlat", |v| v.state.body.wheels.flat),
    ("brakeWeather.water", |v| v.state.body.brake_weather.water),
    ("brakeWeather.ice", |v| v.state.body.brake_weather.ice),
    ("brakes.distributor.WeatherFactor", |v| {
        v.state.air.brakes.distributor.base().weather_factor
    }),
    ("distCounter", |v| v.state.body.distance),
    ("brakes.handBrakePosition", |v| {
        f64::from(v.state.air.brakes.levers.hand_brake)
    }),
    ("Couplers.0.CForce", |v| v.state.couplers[End::Front].force),
    ("Couplers.1.CForce", |v| v.state.couplers[End::Rear].force),
    ("Couplers.0.Dist", |v| v.state.couplers[End::Front].deflection),
    ("Couplers.1.Dist", |v| v.state.couplers[End::Rear].deflection),
    ("Couplers.0.CouplingFlag", |v| {
        f64::from(v.state.couplers[End::Front].couplings.0)
    }),
    ("Couplers.1.CouplingFlag", |v| {
        f64::from(v.state.couplers[End::Rear].couplings.0)
    }),
    ("Couplers.0.AutomaticCouplingAllowed", |v| {
        f64::from(u8::from(v.state.couplers[End::Front].automatic_allowed))
    }),
    ("Couplers.1.AutomaticCouplingAllowed", |v| {
        f64::from(u8::from(v.state.couplers[End::Rear].automatic_allowed))
    }),
    ("Couplers.0.closing", |v| v.state.couplers[End::Front].closing),
    ("Couplers.1.closing", |v| v.state.couplers[End::Rear].closing),
    ("Couplers.0.CheckCollision", |v| {
        f64::from(u8::from(v.state.couplers[End::Front].collides))
    }),
    ("Couplers.1.CheckCollision", |v| {
        f64::from(u8::from(v.state.couplers[End::Rear].collides))
    }),
];

fn as_the_original(scenario: &str, share: f64) {
    let (Some(installation), Some(results)) = (folder("RSZ_MASZYNA_DIR"), folder("RSZ_REF_PHYSICS")) else {
        println!("RSZ_MASZYNA_DIR or RSZ_REF_PHYSICS isn't set");
        return;
    };
    let scenarios = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/reference");
    let nothing = |_: &mut Vehicle, _: &dyn Fn(&str) -> Option<f64>| {};
    let outcome = replay(scenario, &scenarios, &results, &installation, COLUMNS, nothing);
    outcome.print(scenario);
    outcome.assert_within(share);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn one_wagon_coasts() {
    as_the_original("coast", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_chain_goes_over_a_hump() {
    as_the_original("chain", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_chain_with_physical_couplers_goes_over_a_hump() {
    as_the_original("chain_physical", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn hand_brakes_stop_a_mixed_train() {
    as_the_original("mixed", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn wagons_meet_and_are_coupled_by_hand() {
    as_the_original("meet", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn wagons_meet_with_physical_couplers() {
    as_the_original("meet_physical", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn automatic_couplers_catch() {
    as_the_original("automatic", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn standing_wagons_rest() {
    as_the_original("rest", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_weather_holds_wagons_back() {
    as_the_original("weather", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn wheels_lock_on_slippery_rails() {
    as_the_original("skid", 1e-9);
}

// Two steps in a frame, as the game runs: the way of the quick step counts for the couplers until the frame ends

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_chain_in_frames_of_two_steps() {
    as_the_original("chain_steps", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_chain_with_physical_couplers_in_frames_of_two_steps() {
    as_the_original("chain_physical_steps", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn wagons_meet_in_frames_of_two_steps() {
    as_the_original("meet_steps", 1e-9);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn wagons_with_physical_couplers_meet_in_frames_of_two_steps() {
    as_the_original("meet_physical_steps", 1e-9);
}
