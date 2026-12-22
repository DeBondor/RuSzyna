// SPDX-License-Identifier: MPL-2.0
//! How the valves brake. The numbers are those of the port, which `reference.rs` holds to the bits of the C++; here they
//! are to be read, and to say what a change does to the braking.

use super::super::{AnyDistributor, DistributorInput};
use super::rig::Rig;
use super::valves::{REFERENCES, Reference, named};
use crate::flags::{BrakeDelays, DistributorSounds, UniversalButtons};

const G: BrakeDelays = BrakeDelays::G;
const P: BrakeDelays = BrakeDelays::P;
const R: BrakeDelays = BrakeDelays::R;

/// The valves which brake by the pipe: all but the CV1-L-TR, whose chamber the pipe doesn't get into.
fn by_the_pipe() -> impl Iterator<Item = &'static Reference> {
    REFERENCES.iter().filter(|reference| reference.name != "CV1-L-TR")
}

/// A charged vehicle, on a main pipe if it has one.
fn charged(name: &str, delay: BrakeDelays) -> Rig {
    let mut rig = Rig::new(named(name).make_charged(delay));
    if name.starts_with("LSt") {
        rig.main = 8.0;
    }
    rig.run(60.0);
    rig
}

fn assert_near(value: f64, expected: f64, tolerance: f64, what: &str) {
    assert!(
        (value - expected).abs() <= tolerance,
        "{what}: {value}, not {expected}"
    );
}

#[test]
fn a_cold_vehicle_fills_and_stays_released() {
    for reference in by_the_pipe() {
        let name = reference.name;
        let mut rig = charged(name, P);
        rig.valve.empty();
        let mut before = (0.0, 0.0);
        for _ in 0..96 {
            rig.run(10.0);
            let now = (rig.auxiliary(), rig.valve.control_pressure());
            // a leak in 10 s, and a chamber which came to rest
            assert!(
                now.0 > before.0 - 1e-3 && now.1 > before.1 - 1e-3,
                "{name}: {now:?} after {before:?}"
            );
            assert!(rig.cylinder() < 0.05, "{name}: {}", rig.cylinder());
            before = now;
        }
        assert!(before.0 > 4.9 && before.1 > 4.9, "{name}: {before:?}");
    }
}

#[test]
fn the_brake_goes_on_and_off_in_steps() {
    for reference in by_the_pipe() {
        let name = reference.name;
        let mut rig = charged(name, P);
        let mut on = vec![rig.cylinder()];
        for pipe in [4.6, 4.2, 3.9, 3.5] {
            rig.hold(pipe, 30.0);
            let reached = rig.cylinder();
            assert_near(rig.hold(pipe, 10.0), reached, 0.03, name); // it holds
            on.push(reached);
        }
        assert!(on.windows(2).all(|step| step[1] >= step[0]), "{name}: {on:?}");
        assert!(on[4] > 1.8, "{name}: {on:?}");

        let off = [3.9, 4.2, 4.6].map(|pipe| rig.hold(pipe, 40.0));
        if rig.valve.has_control_reservoir() {
            // the same steps back, but for the friction of the valve
            for (off, on) in off.iter().zip([on[3], on[2], on[1]]) {
                assert_near(*off, on, 0.25, name);
            }
        } else {
            assert!(off[2] < 0.1, "{name}: {off:?}"); // all at once
        }
        assert!(rig.hold(5.0, 60.0) < 0.11, "{name}: {}", rig.cylinder());
    }
}

/// The pipe emptied and filled at once: the seconds to 95 % of the pressure, and back down to 0.4 bar.
#[test]
fn emergency_braking_and_the_release_in_g_and_p() {
    // the valve, then for G and for P: the pressure in the cylinders, the time to fill and the one to let out
    for (name, goods, passenger) in [
        ("West", (3.80, 4.3, 15.4), (3.80, 4.3, 15.4)),
        ("KE, discs", (3.80, 25.9, 45.7), (3.80, 4.1, 15.2)),
        ("ESt3, 16 inches", (4.05, 21.2, 46.1), (4.05, 3.9, 12.3)),
        ("ESt3 with AL2, braked", (3.80, 18.8, 42.6), (3.80, 3.2, 13.8)),
        ("ESt4, 14 inches", (2.26, 2.9, 4.6), (2.26, 2.8, 4.6)),
        (
            "ESt4 with REL2 of 16 inches",
            (1.90, 15.2, 21.8),
            (1.90, 2.6, 9.9),
        ),
        ("LSt", (3.80, 17.1, 56.8), (3.80, 5.7, 23.7)),
        ("EStED", (3.80, 26.5, 40.8), (3.80, 4.9, 10.5)),
        ("EP2", (3.71, 6.5, 7.9), (3.71, 6.5, 7.9)),
        ("CV1", (4.07, 27.2, 69.9), (4.07, 4.2, 18.9)),
        ("ESt", (4.05, 5.1, 18.7), (4.05, 5.1, 18.7)),
        ("old ESt3", (4.05, 27.1, 69.7), (4.05, 4.2, 18.9)),
    ] {
        for (delay, (pressure, fill, release)) in [(G, goods), (P, passenger)] {
            let what = format!("{name} in {delay:?}");
            let mut rig = charged(name, delay);
            rig.run(120.0);
            rig.pipe = 0.0;
            let course: Vec<f64> = (0..6000)
                .map(|_| {
                    rig.step();
                    rig.cylinder()
                })
                .collect();
            let reached = rig.cylinder();
            assert_near(reached, pressure, 0.02, &what);
            let filled = course.iter().filter(|&&at| at < 0.95 * reached).count() as f64 * 0.01;
            assert_near(filled, fill, 0.03 * fill, &what);
            rig.pipe = 5.0;
            let released = rig.until(|rig| rig.cylinder() < 0.4);
            assert_near(released, release, 0.03 * release, &what);
        }
    }
}

/// The full service braking standing and at speed, in R and in P.
#[test]
fn the_rapid_setting_brakes_harder_at_speed() {
    for (name, slow, fast) in [
        ("KE, blocks", 2.70, 3.77),
        ("ESt4, 14 inches", 1.94, 3.87),
        ("ESt4d with ED", 1.90, 3.80),
        ("LSt", 3.76, 6.27),
        ("EStED", 3.80, 6.33),
        ("old ESt4 with the rapid step", 2.00, 3.80),
        // with discs the step stays in; here with all the auxiliary reservoir has
        ("ESt4 with REL2 of 16 inches", 3.80, 3.80),
        ("KE, discs", 3.99, 3.99),
        // and one without it
        ("ESt3, 16 inches", 3.80, 3.80),
    ] {
        for (delay, speed, expected) in [(R, 0.0, slow), (R, 120.0, fast)] {
            let mut rig = charged(name, delay);
            rig.speed = speed;
            rig.run(10.0);
            assert_near(rig.hold(3.5, 40.0), expected, 0.02, &format!("{name} at {speed}"));
        }
        // and with P the speed changes nothing
        let mut rig = charged(name, P);
        let standing = rig.hold(3.5, 40.0);
        rig.speed = 120.0;
        assert_near(rig.hold(3.5, 20.0), standing, 0.01, name);
    }
}

/// Between its two speeds the step stays as it was.
#[test]
fn the_rapid_step_goes_in_and_out_at_different_speeds() {
    for name in [
        "KE, blocks",
        "ESt4, 14 inches",
        "LSt with two speeds, braked",
        "old ESt4 with the rapid step",
    ] {
        let braked = |speeds: [f64; 2]| {
            let mut rig = charged(name, R);
            for speed in speeds {
                rig.speed = speed;
                rig.run(20.0);
            }
            rig.hold(4.2, 40.0)
        };
        let (from_below, from_above) = (braked([20.0, 62.0]), braked([110.0, 62.0]));
        assert!(
            from_above > 1.3 * from_below,
            "{name}: {from_below} and {from_above}"
        );
        assert_near(braked([110.0, 40.0]), from_below, 0.02, name);
        assert_near(braked([20.0, 110.0]), from_above, 0.02, name);
    }
}

/// Full service braking for 8 s with 6 s of release in between, again and again.
#[test]
fn the_westinghouse_valve_is_exhausted_and_the_others_are_not() {
    let brake_on = |name: &str| -> (Rig, Vec<f64>) {
        let mut rig = charged(name, P);
        let braked = (0..12)
            .map(|_| {
                let braked = rig.hold(3.5, 8.0);
                rig.hold(5.0, 6.0);
                braked
            })
            .collect();
        (rig, braked)
    };
    let (mut west, braked) = brake_on("West");
    assert!(braked[0] > 3.7, "{braked:?}");
    assert!(braked[11] < 0.2, "{braked:?}");
    assert!(west.auxiliary() < 3.8);
    // it recovers with the pipe filled for long enough
    west.hold(5.0, 300.0);
    assert!(west.hold(3.5, 8.0) > 3.7);

    for (name, left) in [
        ("KE, discs", 0.99),
        ("ESt4 with REL2 of 16 inches", 0.99),
        ("LSt", 0.99),
        ("EStED", 0.99),
        ("CV1", 0.99),
        ("ESt", 0.99),
        // small reservoirs for the cylinders
        ("ESt3, 16 inches", 0.90),
        ("ESt3, 10 inches", 0.85),
        ("EP2", 0.90),
    ] {
        let (_, braked) = brake_on(name);
        assert!(braked[11] > left * braked[0], "{name}: {braked:?}");
    }
}

/// With a control reservoir the leaks are made up for all the time the brake is on.
#[test]
fn a_long_braking_holds() {
    for name in [
        "KE, discs",
        "ESt3, 16 inches",
        "ESt4, 14 inches",
        "EStED",
        "EP2",
        "ESt",
    ] {
        let mut rig = charged(name, P);
        let first = rig.hold(4.2, 30.0);
        assert_near(rig.hold(4.2, 1200.0), first, 0.05, name);
    }
}

/// The handle of the releaser pulled until the cylinders are empty, with the pipe still at full service. The vehicle says so
/// every step.
#[test]
fn the_releaser_lets_the_brake_go() {
    for reference in by_the_pipe() {
        let name = reference.name;
        let mut rig = charged(name, P);
        let braked = rig.hold(3.5, 30.0);
        for _ in 0..4000 {
            if rig.cylinder() > 0.1 {
                rig.valve.base_mut().set_releaser(true);
            }
            rig.step();
        }
        rig.valve.base_mut().set_releaser(false);
        let left = rig.hold(3.5, 10.0);
        if name == "CV1" {
            assert_near(left, braked, 0.02, name); // the original lets nothing out for it
        } else {
            assert!(left < 0.11, "{name}: {left}");
        }
        // charged again it brakes as before
        assert!(rig.hold(5.0, 300.0) < 0.1, "{name}: {}", rig.cylinder());
        assert_near(rig.hold(3.5, 30.0), braked, 0.06, name);
    }
}

/// Pulled once it stays open until the control reservoir is down, but for the ESt3d and ESt4d, which want it held.
#[test]
fn one_pull_of_the_releaser() {
    for reference in by_the_pipe() {
        let name = reference.name;
        let mut rig = charged(name, P);
        let braked = rig.hold(3.5, 30.0);
        rig.valve.base_mut().set_releaser(true);
        let left = rig.hold(3.5, 60.0);
        match name {
            "ESt3d with PZZ" | "ESt4d with ED" | "CV1" => assert_near(left, braked, 0.02, name),
            // a little stays with the ESt ones, whose releaser shuts early
            _ => assert!(left < 0.4, "{name}: {left} of {braked}"),
        }
    }
}

#[test]
fn the_accelerator_opens_once_at_the_start() {
    for name in ["KE, discs", "ESt3, 16 inches", "EStED", "ESt"] {
        let mut rig = charged(name, P);
        rig.valve.base_mut().take_sounds();
        let mut opened = 0;
        for pipe in [4.6, 4.2, 3.5] {
            rig.pipe = pipe;
            let mut lowest = f64::INFINITY;
            for _ in 0..2000 {
                rig.step();
                let sounds = rig.valve.base_mut().take_sounds();
                opened += u32::from(sounds.contains(DistributorSounds::ACCELERATOR));
                lowest = lowest.min(rig.valve.base().chamber_pressure());
            }
            // the chamber let out with the first step, and only following the pipe after it
            assert_eq!(lowest < pipe - 0.2, pipe == 4.6, "{name}: {lowest} at {pipe}");
        }
        assert_eq!(opened, 1, "{name}");
    }
}

/// The load weighed: 20 t is the tare, with 1.5 bar of 3.8, and 60 t the whole load.
#[test]
fn a_light_vehicle_brakes_less() {
    for name in [
        "West",
        "ESt3 with AL2, braked",
        "EStED",
        "EP2",
        "old ESt3 with AL2",
    ] {
        let braked = [80.0, 40.0, 20.0].map(|mass| {
            let mut rig = charged(name, P);
            rig.valve.weigh(mass);
            rig.hold(3.0, 40.0)
        });
        let [full, half, tare] = braked.map(|pressure| pressure / braked[0]);
        assert_eq!(full, 1.0);
        assert_near(half, (1.5 + 3.8) / 2.0 / 3.8, 0.03, name);
        assert_near(tare, 1.5 / 3.8, 0.03, name);
    }
}

/// The cylinders filled by the independent brake alone, and by the train brake over it.
#[test]
fn the_independent_brake() {
    for name in [
        "West",
        "KE, discs",
        "ESt3d with PZZ",
        "LSt",
        "EStED",
        "EP2",
        "CV1-L-TR",
    ] {
        let mut rig = charged(name, P);
        rig.main = 8.0;
        rig.run(60.0);
        rig.valve.set_local_pressure(2.0);
        assert_near(rig.hold(5.0, 30.0), 2.0, 0.03, name);
        if name != "CV1-L-TR" {
            // the higher of the two
            assert!(rig.hold(3.5, 30.0) > 3.4, "{name}: {}", rig.cylinder());
        }
        rig.valve.set_local_pressure(0.0);
        assert!(rig.hold(5.0, 60.0) < 0.1, "{name}: {}", rig.cylinder());
    }
}

/// The electrodynamic brake keeps the pneumatic one of its locomotive off, and tells how hard it would brake.
#[test]
fn the_electrodynamic_brake_takes_over() {
    for name in ["LSt", "EStED"] {
        let mut rig = charged(name, P);
        rig.valve.set_electrodynamic(1.0);
        assert!(rig.hold(3.5, 30.0) < 0.1, "{name}: {}", rig.cylinder());
        assert_near(rig.valve.electrodynamic_pressure(), 3.8, 0.1, name);
        rig.valve.set_electrodynamic(0.0);
        assert_near(rig.hold(3.5, 30.0), 3.8, 0.1, name);
    }
}

#[test]
fn the_electropneumatic_brake_by_steps() {
    // the Westinghouse one lets go again when the pistons are not out yet
    for (name, seconds) in [("EP2", 2.0), ("West", 5.0)] {
        let mut rig = charged(name, P);
        let pipe = 5.0;
        rig.valve.set_ep(1.0);
        rig.hold(pipe, seconds);
        rig.valve.set_ep(0.0);
        let first = rig.hold(pipe, 5.0);
        assert!(first > 0.3, "{name}: {first}");
        assert_near(rig.hold(pipe, 10.0), first, 0.05, name); // it holds
        rig.valve.set_ep(1.0);
        rig.hold(pipe, 2.0);
        rig.valve.set_ep(0.0);
        let second = rig.hold(pipe, 5.0);
        assert!(second > first + 0.3, "{name}: {second} after {first}");
        rig.valve.set_ep(-1.0);
        assert!(rig.hold(pipe, 30.0) < 0.1, "{name}: {}", rig.cylinder());
        // the brake pipe has kept its brake ready
        rig.valve.set_ep(0.0);
        assert!(rig.hold(3.5, 30.0) > 3.0, "{name}: {}", rig.cylinder());
    }
}

#[test]
fn the_electropneumatic_brake_by_the_share() {
    let mut rig = charged("EP1", P);
    for share in [0.25, 0.5, 0.9, 0.5, 0.0] {
        rig.valve.set_ep(share);
        assert_near(rig.hold(5.0, 40.0), 3.8 * share, 0.06, "EP1");
    }
    // the whole part is not for this brake
    rig.valve.set_ep(2.5);
    assert_near(rig.hold(5.0, 40.0), 1.9, 0.06, "EP1");
}

/// While the wheels slip the cylinders are let out, and filled again after it.
#[test]
fn the_anti_slip_protection_lets_the_cylinders_out() {
    for (name, hold, release) in [
        ("KE, blocks", true, false),
        ("ESt4, 14 inches", true, false),
        ("EStED", false, true),
        ("old ESt4 with the rapid step", true, false),
    ] {
        let mut rig = charged(name, P);
        let braked = rig.hold(3.5, 30.0);
        rig.valve.base_mut().set_anti_slip(hold, release);
        rig.run(3.0);
        assert!(
            rig.cylinder() < 0.3 * braked,
            "{name}: {} of {braked}",
            rig.cylinder()
        );
        rig.valve.base_mut().set_anti_slip(false, false);
        rig.run(20.0);
        assert_near(rig.cylinder(), braked, 0.05, name);
    }
}

/// The button of the locomotives which presses the blocks on a little against slipping.
#[test]
fn the_anti_slip_button_brakes_lightly() {
    for (name, pressure) in [("LSt", 1.0), ("EStED against slipping, braked", 1.5)] {
        let mut rig = charged(name, P);
        rig.valve.base_mut().buttons = UniversalButtons::ANTI_SLIP_BRAKE;
        assert_near(rig.hold(5.0, 10.0), pressure, 0.05, name);
        rig.valve.base_mut().buttons = UniversalButtons::NONE;
        assert!(rig.hold(5.0, 30.0) < 0.1, "{name}: {}", rig.cylinder());
    }
}

/// What the brake of a train is foreseen by: the share of the pressure for a share of the drop.
#[test]
fn the_ratio_foretells_the_braking() {
    for name in ["ESt3, 16 inches", "ESt3 with AL2, braked"] {
        let mut rig = charged(name, P);
        for pipe in [4.8, 4.5, 4.0, 3.5] {
            let foreseen = 3.8 * rig.valve.brake_ratio((5.0 - pipe) / 1.5);
            // a valve stops filling a little early
            assert_near(rig.hold(pipe, 40.0), foreseen, 0.12, name);
        }
    }
}

/// The game makes steps of 0.01 s and shorter ones. (With 0.02 s an ESt4 with the AL2 already swings: the chamber of its
/// relay is small.)
#[test]
fn a_shorter_step_brakes_the_same() {
    for reference in by_the_pipe() {
        let braked = |dt: f64| {
            let mut valve: AnyDistributor = reference.make_charged(P);
            [4.4, 3.5, 4.4].map(|pipe| {
                for _ in 0..(20.0 / dt) as usize {
                    valve.step(&DistributorInput {
                        pipe,
                        dt,
                        speed: 60.0,
                    });
                }
                valve.base().cylinder_pressure()
            })
        };
        for (usual, short) in braked(0.01).into_iter().zip(braked(0.004)) {
            assert_near(usual, short, 0.05, reference.name);
        }
    }
}
