// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_couplers.cpp
//! A hand cart of the track workers, a few hundred kilograms, in the couplings of a train.

use rsz_core::End;
use rsz_physics::types::Damage;
use rsz_physics::{FrameTime, Settings};
use rsz_vehicle_def::fiz::Couplings;

use crate::train::{Text, Train, always_stepped, assert_near, real};

/// A cart on two axles without buffers and couplers of its own (tests/unit/data/hand_cart.json).
fn cart(mass: f64) -> Text {
    Text::of(&[
        "Param. Category=train Vmax=10",
        "Dimensions: L=2.1 H=0.5 W=1.6 Cx=0.1",
        "Wheels: D=0.4 AIM=4.8 Tw=1.435 Axle=1'1 Bd=1 Rmin=20 BearingType=Slide",
        "BuffCoupl. CType=None AllowedFlag=0",
        "Brake: BrakeType=Individual MBF=0.3",
        "Cntrl. BrakeSystem=Individual LocalBrake=ManualBrake MCPN=1 SCDelay=0.2",
    ])
    .set("Param.", "M", mass)
}

/// Next to a locomotive the force of the coupling threw the cart about faster with every step, to millions of km/h. Between the
/// locomotive and a wagon the wagon may push the cart off the rails, not make it run away.
#[test]
fn a_light_cart_coupled_to_a_locomotive_goes_along_with_it() {
    let Some(locomotive) = real("sm42_v1/6d1") else {
        return;
    };
    for mass in [150.0, 300.0, 600.0] {
        for steps in [1, 2, 3, 5] {
            for between in [false, true] {
                let mut train = Train::with(Settings {
                    crash_damage: true,
                    ..always_stepped()
                });
                train.add(locomotive.clone(), 0, Couplings::default(), 5.0);
                train.hold_pipe(0, 5.0);
                // the coupling a bit slack and the cart slower, as the locomotive sets off
                train.add_apart(cart(mass).read(), 0, Couplings::COUPLER, 4.0, 0.01);
                if between {
                    train.add_apart(Text::wagon().read(), 0, Couplings::COUPLER, 4.0, 0.01);
                    train.hold_pipe(2, 5.0);
                }
                let what = format!("{mass} kg, {steps} steps, between {between}");
                for _ in 0..500 / steps {
                    train.fill_held();
                    train.rig.step(FrameTime { dt: 0.01, steps });
                    for index in 0..train.ids.len() {
                        let speed = train.speed(index).abs();
                        assert!(speed < 8.0, "{what}: {speed} km/h of vehicle {index}");
                    }
                }
                let derailed = |index: usize| train.state(index).body.damage.has(Damage::DERAILED);
                assert!(!derailed(0), "{what}");
                if !between {
                    assert_near(train.speed(1), train.speed(0), 0.02);
                    assert!(!derailed(1), "{what}");
                }
            }
        }
    }
}

/// A motor trolley of 4 t next to another one: the steps of the physics follow its springs and damping, no force is held back.
#[test]
fn the_lightest_ordinary_vehicles_get_all_of_the_coupler_force() {
    let trolley = || Text::wagon().set("Param.", "M", 4100).read();
    let mut train = Train::new();
    train.add(trolley(), 0, Couplings::default(), 5.0);
    train.add_apart(trolley(), 0, Couplings::COUPLER, 4.0, 0.02);
    train.step();
    // kC 4500 kN/m, half of the sum of both ends, over the slack; beta 0.58 of it and of the damping by a tenth of FmaxC + FmaxB
    let spring = 4500e3 * 0.02 * 0.58;
    let damping = 0.1 * (850e3 + 320e3) * 0.58 * (1.0 / 3.6);
    let force = train.state(0).couplers[End::Rear].force.abs();
    assert_near(force, spring + damping, 0.05);
}
