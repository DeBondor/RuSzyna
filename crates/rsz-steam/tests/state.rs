// SPDX-License-Identifier: MPL-2.0
//! Saving, sending and putting back a locomotive, and whatever nonsense may come instead of one.

mod common;

use std::sync::Arc;

use common::*;
use proptest::prelude::*;
use rsz_steam::*;

fn working() -> Controls {
    Controls {
        regulator: 0.7,
        reverser: 0.5,
        firing: 0.4,
        exhaust_steam_injector: 0.5,
        air_pump: 1.0,
        ..Controls::default()
    }
}

/// A locomotive which has been running for a while.
fn warm() -> Locomotive {
    let mut locomotive = new_locomotive();
    locomotive
        .set_ambient(Ambient {
            pressure: 0.99e5,
            temperature: 271.0,
        })
        .unwrap();
    for _ in 0..50 {
        locomotive.step(0.02, 9.0, &working(), &Environment::default());
    }
    locomotive
}

#[test]
fn a_locomotive_put_back_goes_on_to_the_bit() {
    let mut original = warm();
    let bytes = postcard::to_stdvec(&original.state()).unwrap();
    assert!(bytes.len() < 1500, "{} bytes", bytes.len());
    let state: LocomotiveState = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(state, original.state());
    let mut copy = new_locomotive();
    copy.restore(state).unwrap();
    for step in 0..50 {
        let controls = Controls {
            reverser: 0.5 - 0.02 * f64::from(step),
            ..working()
        };
        let environment = Environment { relative_speed: 8.0 };
        assert_eq!(
            original.step(0.02, 9.0, &controls, &environment),
            copy.step(0.02, 9.0, &controls, &environment)
        );
    }
    assert_eq!(original.state(), copy.state());
}

#[test]
fn a_state_of_no_locomotive_is_refused_and_changes_nothing() {
    let mut locomotive = warm();
    let good = locomotive.state();
    type Spoil = fn(&mut LocomotiveState);
    let spoilt: [(Spoil, &str); 6] = [
        (|state| state.engine.chest.mass = 0.0, "engine"),
        (|state| state.engine.crank = f64::NAN, "engine"),
        (|state| state.boiler.pressure = -1.0, "boiler"),
        (|state| state.boiler.last.enthalpy_taken = f64::INFINITY, "boiler"),
        (|state| state.stores.coal = -5.0, "stores"),
        (|state| state.ambient.temperature = 0.0, "air"),
    ];
    for (spoil, part) in spoilt {
        let mut state = good.clone();
        spoil(&mut state);
        assert_eq!(locomotive.restore(state), Err(StateError(part)));
        assert_eq!(locomotive.state(), good);
    }
    assert_eq!(locomotive.restore(good), Ok(()));
}

#[test]
fn bad_figures_make_no_locomotive() {
    let make = |spoil: fn(&mut Parameters)| {
        let mut data = Parameters::default();
        spoil(&mut data);
        Locomotive::new(Arc::new(data), tables())
    };
    assert!(make(|_| ()).is_ok());
    assert!(matches!(
        make(|data| data.cylinders.bore = -1.0),
        Err(ParameterError::OutOfRange {
            name: "cylinders.bore",
            ..
        })
    ));
    // an eccentric rod too short to reach the link
    assert!(matches!(
        make(|data| data.valve_gear.eccentric_rod = 1.0),
        Err(ParameterError::ValveGear { .. })
    ));
    assert!(make(|data| data.valve_gear.lifting_link = f64::NAN).is_err());
}

#[test]
fn air_nothing_stands_in_is_refused() {
    let mut locomotive = new_locomotive();
    let before = locomotive.state();
    for (pressure, temperature) in [(0.0, 288.0), (1.0e5, f64::NAN), (f64::INFINITY, 288.0)] {
        assert!(
            locomotive
                .set_ambient(Ambient {
                    pressure,
                    temperature
                })
                .is_err()
        );
    }
    assert_eq!(locomotive.state(), before);
}

#[test]
fn a_boiler_drained_to_nothing_still_gives_numbers() {
    let mut boiler = new_boiler();
    let input = BoilerInput {
        auxiliary_flow: 50.0,
        ..BoilerInput::default()
    };
    for _ in 0..400 {
        boiler.step(1.0, &input);
    }
    assert!(boiler.state.mass >= 1.0);
    boiler.state.validate().unwrap();
}

/// The dampers shut at speed, the wheels stopped after: the C++ has no number left in the exhaust passages by the end.
#[test]
fn dampers_slammed_shut_leave_numbers() {
    let mut locomotive = warm();
    let controls = Controls {
        ashpan_dampers: 0.0,
        ..working()
    };
    let output = locomotive.step(0.02, 9.0, &controls, &Environment::default());
    assert!(output.smokebox_vacuum <= 0.5e5);
    let shut = Controls {
        ashpan_dampers: 0.0,
        ..Controls::default()
    };
    for _ in 0..200 {
        let output = locomotive.step(0.02, 0.0, &shut, &Environment::default());
        assert!(output.exhaust_pressure > -0.55, "{} bar", output.exhaust_pressure);
    }
    locomotive.state().validate().unwrap();
}

fn any_number() -> impl Strategy<Value = f64> {
    prop_oneof![
        4 => 0.0..1.0_f64,
        2 => -1.5..1.5_f64,
        1 => any::<f64>(),
        1 => prop::sample::select(vec![f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 0.0, 1.0, -1.0]),
    ]
}

fn any_controls() -> impl Strategy<Value = Controls> {
    (
        prop::array::uniform12(any_number()),
        prop::array::uniform3(any::<bool>()),
    )
        .prop_map(|(n, b)| Controls {
            regulator: n[0],
            reverser: n[1],
            cylinder_cocks: b[0],
            blower: n[2],
            ashpan_dampers: n[3],
            firehole_door: n[4],
            firing: n[5],
            live_steam_injector: n[6],
            exhaust_steam_injector: n[7],
            blowdown: n[8],
            clinkering: n[9],
            air_pump: n[10],
            generator: b[1],
            train_heating: n[11],
            sanding: b[2],
        })
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 48, failure_persistence: None, ..ProptestConfig::default() })]

    /// Whatever the driver, the wheels and the clock do, the locomotive stays one.
    #[test]
    fn any_driving_leaves_a_locomotive(
        steps in prop::collection::vec((any_controls(), prop_oneof![-160.0..160.0_f64, any::<f64>()], prop_oneof![0.0..0.1_f64, any::<f64>()], any_number()), 1..12),
    ) {
        let mut locomotive = new_locomotive();
        for (controls, omega, dt, relative_speed) in steps {
            let output = locomotive.step(dt, omega, &controls, &Environment { relative_speed });
            prop_assert!(output.rim_force.is_finite());
            prop_assert!(output.boiler_pressure.is_finite());
            prop_assert!(output.effects.chimney_velocity.is_finite());
            prop_assert!((0.0..=1.0).contains(&output.effects.smoke_darkness));
            prop_assert_eq!(locomotive.state().validate(), Ok(()));
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig { cases: 256, failure_persistence: None, ..ProptestConfig::default() })]

    /// A state damaged on its way is refused or run, but never a crash.
    #[test]
    fn a_damaged_state_is_no_crash(damage in prop::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..6)) {
        let mut locomotive = new_locomotive();
        let mut bytes = postcard::to_stdvec(&locomotive.state()).unwrap();
        for (place, byte) in damage {
            let place = place.index(bytes.len());
            bytes[place] = byte;
        }
        if let Ok(state) = postcard::from_bytes::<LocomotiveState>(&bytes)
            && locomotive.restore(state).is_ok()
        {
            locomotive.step(0.01, 5.0, &working(), &Environment::default());
        }
    }
}
