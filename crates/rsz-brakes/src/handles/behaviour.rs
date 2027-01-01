// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_brake_handles.cpp
//! How the valves behave on the brake pipe of a locomotive standing alone, and of a train.

use super::*;
use crate::flags::UniversalButtons;
use crate::{HandlePosition, PIPE_SECTION, Reservoir};
use proptest::prelude::*;

/// The models of the train brake, with their running positions.
const TRAIN: [HandleKind; 12] = [
    HandleKind::FV4a,
    HandleKind::MHZ_EN57,
    HandleKind::MHZ_K8P,
    HandleKind::MHZ_K5P,
    HandleKind::MHZ_6P,
    HandleKind::M394,
    HandleKind::Knorr,
    HandleKind::St113,
    HandleKind::D2,
    HandleKind::FVel6,
    HandleKind::FVE408,
    HandleKind::Test,
];

/// A valve on a brake pipe which leaks a little, fed from a full main pipe.
struct Cab {
    handle: AnyHandle,
    pipe: Reservoir,
    supply: f64,
    /// What of its air the pipe loses in a second.
    leak: f64,
}

impl Cab {
    fn new(handle: AnyHandle, length: f64) -> Self {
        let mut cab = Self {
            handle,
            pipe: Reservoir::new(length * PIPE_SECTION),
            supply: 8.0,
            leak: 0.0002,
        };
        cab.handle.init(0.0);
        cab
    }

    /// The valve of a locomotive alone, with settings of a definition which says nothing of it.
    fn locomotive(kind: HandleKind) -> Self {
        Self::new(AnyHandle::new(kind, &HandleParams::default()), 16.0)
    }

    /// The same charged to the running pressure, after a minute and a half in the running position.
    fn charged(kind: HandleKind) -> Self {
        let mut cab = Self::locomotive(kind);
        cab.at(HandlePosition::Running, 90.0);
        cab
    }

    /// Holds the handle at a position and gives the pressure in the pipe after it.
    fn hold(&mut self, position: f64, seconds: f64) -> f64 {
        let dt = 0.01;
        for _ in 0..(seconds / dt).round() as usize {
            let pipe = self.pipe.pressure();
            let flow = self.handle.step(&HandleInput {
                position,
                pipe,
                supply: self.supply,
                dt,
                train_pipe: pipe,
            });
            self.pipe.flow(-flow);
            self.pipe.flow(-self.leak * self.pipe.volume() * dt);
            self.pipe.act();
        }
        self.pipe.pressure()
    }

    fn at(&mut self, position: HandlePosition, seconds: f64) -> f64 {
        let position = self.handle.position(position);
        self.hold(position, seconds)
    }

    fn press(&mut self, buttons: UniversalButtons) {
        self.handle.base_mut().buttons = buttons;
    }
}

/// `doctest::Approx(expected).epsilon(epsilon)`.
fn near(value: f64, expected: f64, epsilon: f64) -> bool {
    (value - expected).abs() < epsilon * (1.0 + value.abs().max(expected.abs()))
}

#[track_caller]
fn assert_near(value: f64, expected: f64, epsilon: f64) {
    assert!(near(value, expected, epsilon), "{value} is not near {expected}");
}

#[test]
fn every_model_charges_the_pipe_to_the_running_pressure() {
    for kind in TRAIN {
        for length in [16.0, 300.0] {
            let mut cab = Cab::new(AnyHandle::new(kind, &HandleParams::default()), length);
            cab.leak = 0.0;
            let begun = cab.at(HandlePosition::Running, 1.0);
            assert!(begun > 0.01, "{kind:?}: {begun}");
            let charged = cab.at(HandlePosition::Running, 299.0);
            assert!(
                (charged - 5.0).abs() < 0.02,
                "{kind:?} over {length} m: {charged}"
            );
        }
    }
}

#[test]
fn no_model_fills_the_pipe_over_what_feeds_it() {
    for kind in TRAIN {
        let mut cab = Cab::locomotive(kind);
        cab.supply = 3.0;
        let charged = cab.at(HandlePosition::Running, 200.0);
        assert!((2.5..=3.0 + 1e-9).contains(&charged), "{kind:?}: {charged}");
    }
}

#[test]
fn the_emergency_brake_empties_the_pipe() {
    for kind in TRAIN {
        let mut cab = Cab::charged(kind);
        let emergency = match kind {
            HandleKind::Test => 6.0, // it tells no positions
            _ => cab.handle.position(HandlePosition::Emergency),
        };
        let left = cab.hold(emergency, 15.0);
        assert!(left < 0.1, "{kind:?}: {left}");
        // and it is heard with the ones which make a sound at all
        cab.hold(cab.handle.position(HandlePosition::Running), 60.0);
        cab.hold(emergency, 0.05);
        let silent = matches!(
            kind,
            HandleKind::M394 | HandleKind::Knorr | HandleKind::St113 | HandleKind::Test
        );
        let heard = cab.handle.sound(HandleSound::Emergency);
        assert_eq!(heard > 0.0, !silent, "{kind:?}: {heard}");
        assert_eq!(cab.handle.sound(HandleSound::Braking), 0.0, "{kind:?}");
    }
}

#[test]
fn the_filling_stroke_is_faster_than_running() {
    let params = HandleParams {
        automatic_overload: true,
        overpressure: 0.4,
        filling_stroke: 1.0,
        ..HandleParams::default()
    };
    for kind in [
        HandleKind::FV4a,
        HandleKind::MHZ_EN57,
        HandleKind::MHZ_K5P,
        HandleKind::MHZ_6P,
        HandleKind::M394,
        HandleKind::Knorr,
        HandleKind::St113,
        HandleKind::D2,
    ] {
        let after = |position| {
            let mut cab = Cab::new(AnyHandle::new(kind, &params), 500.0);
            cab.pipe.fill(3.5);
            cab.handle.init(3.5);
            cab.at(position, 5.0)
        };
        let (stroke, running) = (
            after(HandlePosition::FillingStroke),
            after(HandlePosition::Running),
        );
        assert!(stroke > running + 0.02, "{kind:?}: {stroke}, running {running}");
    }
}

// the FV4a

#[test]
fn the_steps_of_the_fv4a() {
    let mut cab = Cab::charged(HandleKind::FV4a);
    for (position, pressure) in [
        (1.0, 4.6),
        (1.5, 4.4),
        (2.0, 4.2),
        (3.0, 3.8),
        (4.0, 3.4),
        (5.0, 2.8),
    ] {
        assert_near(cab.hold(position, 40.0), pressure, 0.003);
    }
    // straight back to running
    assert_near(cab.hold(0.0, 60.0), 5.0, 0.005);
    // cut off: nothing makes up the leaks
    let before = cab.pipe.pressure();
    let after = cab.at(HandlePosition::CutOff, 60.0);
    assert!(after < before - 0.03 && after > before - 0.1, "{after}");
    assert_eq!(cab.handle.sound(HandleSound::Releasing), 0.0);
}

#[test]
fn the_overcharge_of_the_fv4a_goes_away_slowly() {
    let mut cab = Cab::charged(HandleKind::FV4a);
    cab.leak = 0.0;
    assert_eq!(cab.handle.control_pressure(), 0.0);
    let filled = cab.at(HandlePosition::FillingStroke, 15.0);
    assert!(filled > 5.35, "{filled}");
    // the time reservoir charges at half the speed up to 1, and up to 5
    assert!((cab.handle.control_pressure() - 5.0).abs() < 0.05);
    assert!(cab.handle.sound(HandleSound::Timed) > 0.0);

    let first = cab.at(HandlePosition::Running, 10.0);
    assert!((first - cab.handle.running_pressure()).abs() < 0.02, "{first}");
    assert!((5.3..5.45).contains(&first), "{first}");
    // 0.045 of the time reservoir a second is 0.0036 bar
    let second = cab.at(HandlePosition::Running, 40.0);
    assert!(
        (first - second - 40.0 * 0.0036).abs() < 0.01,
        "{first} to {second}"
    );
    let last = cab.at(HandlePosition::Running, 120.0);
    assert!((last - 5.0).abs() < 0.01, "{last}");
    assert_eq!(cab.handle.control_pressure(), 0.0);
    assert_eq!(cab.handle.sound(HandleSound::Timed), 0.0);
}

#[test]
fn a_release_of_the_fv4a_has_a_wave() {
    // a locomotive alone gets well over the running pressure for a second or two
    let mut cab = Cab::charged(HandleKind::FV4a);
    cab.hold(4.0, 60.0);
    let wave = cab.hold(0.0, 1.0);
    assert!(wave > 6.0, "{wave}");
    assert!(cab.handle.sound(HandleSound::Wave) > 0.0);
    let settled = cab.hold(0.0, 5.0);
    assert!((settled - 5.0).abs() < 0.01, "{settled}");
    assert_eq!(cab.handle.sound(HandleSound::Wave), 0.0);
    // in the pipe of a train, which fills slower than the wave lasts, it is over before
    let mut cab = Cab::new(AnyHandle::new(HandleKind::FV4a, &HandleParams::default()), 200.0);
    cab.hold(0.0, 200.0);
    cab.hold(4.0, 60.0);
    let highest = (0..60).map(|_| cab.hold(0.0, 0.5)).fold(0.0, f64::max);
    assert!((4.98..5.01).contains(&highest), "{highest}");
}

#[test]
fn the_older_fv4a_brakes_and_releases_too() {
    let mut cab = Cab::new(Fv4a::default().into(), 16.0);
    cab.hold(0.0, 120.0);
    for (position, pressure) in [(1.0, 4.6), (3.0, 3.8), (5.0, 2.8)] {
        assert_near(cab.hold(position, 60.0), pressure, 0.02);
    }
    assert_near(cab.hold(0.0, 120.0), 5.0, 0.01);
    assert!(cab.hold(-1.0, 10.0) > 5.3);
    let first = cab.hold(0.0, 5.0);
    assert!(first > 5.05 && cab.hold(0.0, 60.0) < first);
    assert!(cab.hold(6.0, 10.0) < 0.1);
}

// the combined brake

#[test]
fn the_en57_handle_brakes_by_its_angle() {
    let mut cab = Cab::charged(HandleKind::MHZ_EN57);
    for position in [1.0, 2.0, 4.5, 8.0] {
        let expected = 5.0 - 0.15 * position - 0.1;
        assert_near(cab.hold(position, 30.0), expected, 0.003);
        assert_eq!(cab.handle.ep_at(position), 0.125 * position);
    }
    assert_near(cab.hold(9.0, 30.0), 3.3, 0.003);
    assert_eq!(cab.handle.control_pressure(), 1.0);
    // the EP brake lets go in the emergency position, where the air brakes
    assert_eq!((cab.handle.ep_at(9.0), cab.handle.ep_at(10.0)), (1.0, 0.0));
    assert_eq!(cab.handle.ep_at(-1.0), 0.0);
}

#[test]
fn the_buttons_of_the_mhz_handles() {
    // the numbers are those of the test of the original, which runs whole vehicles
    let params = HandleParams {
        manual_overload: true,
        overpressure: 0.4,
        ..HandleParams::default()
    };
    for kind in [HandleKind::MHZ_K5P, HandleKind::MHZ_6P, HandleKind::MHZ_EN57] {
        let mut cab = Cab::new(AnyHandle::new(kind, &params), 16.0);
        let running = cab.at(HandlePosition::Running, 60.0);
        assert_near(running, 5.0, 0.01);
        cab.press(UniversalButtons::OVERLOAD);
        let overloaded = cab.at(HandlePosition::Running, 30.0);
        assert!(overloaded > running + 0.3, "{kind:?}: {overloaded}");
        cab.press(UniversalButtons::NONE);
        let decayed = cab.at(HandlePosition::Running, 240.0);
        assert!(decayed < overloaded, "{kind:?}: {decayed}");
        let without = cab.clone_at_filling_stroke(10.0);
        cab.press(UniversalButtons::HIGH_PRESSURE);
        let filled = cab.at(HandlePosition::FillingStroke, 10.0);
        assert!(filled >= decayed - 0.05, "{kind:?}: {filled}");
        assert!(
            filled > without + 0.3,
            "{kind:?}: {filled}, {without} without the button"
        );
        assert!(cab.handle.base().manual_overload_active);
    }
}

impl Cab {
    /// The pressure a filling stroke would give from here.
    fn clone_at_filling_stroke(&self, seconds: f64) -> f64 {
        let mut other = Self {
            handle: self.handle.clone(),
            ..*self
        };
        other.at(HandlePosition::FillingStroke, seconds)
    }
}

#[test]
fn the_timed_handles_brake_for_as_long_as_they_are_held() {
    for (kind, braking, holding) in [
        (HandleKind::MHZ_K5P, 2.0, 1.0),
        (HandleKind::MHZ_6P, 3.0, 2.0),
        (HandleKind::Knorr, 3.0, 2.0),
        (HandleKind::St113, 4.0, 3.0),
        (HandleKind::M394, 4.0, 2.0),
    ] {
        let mut cab = Cab::charged(kind);
        assert!(cab.handle.base().timed, "{kind:?}");
        cab.leak = 0.0;
        let mut before = cab.pipe.pressure();
        for _ in 0..3 {
            let braked = cab.hold(braking, 1.5);
            assert!(braked < before - 0.05, "{kind:?}: {before} to {braked}");
            // the pipe follows the control reservoir for a moment, then stays
            let held = cab.hold(holding, 10.0);
            assert!(held > braked - 0.2, "{kind:?}: {braked} to {held}");
            let later = cab.hold(holding, 60.0);
            assert!((later - held).abs() < 0.01, "{kind:?}: {held} to {later}");
            before = later;
        }
        let released = cab.at(HandlePosition::Running, 60.0);
        assert!((released - 5.0).abs() < 0.03, "{kind:?}: {released}");
    }
}

#[test]
fn a_timed_mhz_handle_goes_no_lower_than_the_full_service_brake() {
    for (kind, braking) in [(HandleKind::MHZ_K5P, 2.0), (HandleKind::MHZ_6P, 3.0)] {
        let mut cab = Cab::charged(kind);
        assert_near(cab.hold(braking, 60.0), 3.4, 0.003);
    }
}

#[test]
fn the_overcharge_of_a_timed_mhz_handle_stays_while_it_brakes() {
    let params = HandleParams {
        automatic_overload: true,
        overload_max: 0.5,
        overload_decrease: 0.01,
        ..HandleParams::default()
    };
    let mut cab = Cab::new(AnyHandle::new(HandleKind::MHZ_K5P, &params), 16.0);
    cab.at(HandlePosition::Running, 90.0);
    cab.at(HandlePosition::FillingStroke, 60.0);
    let overcharged = cab.handle.running_pressure();
    assert!((overcharged - 5.5).abs() < 0.01, "{overcharged}");
    cab.hold(2.0, 5.0);
    let braking = cab.handle.running_pressure();
    cab.hold(2.0, 30.0);
    assert_eq!(cab.handle.running_pressure(), braking);
    // and goes away once released
    cab.at(HandlePosition::Running, 80.0);
    assert!((cab.pipe.pressure() - 5.0).abs() < 0.02);
}

// how the K5P releases with the keys of the newer original: tests/unit/test_handle_release.cpp

const RELEASE: f64 = 0.0;
const HOLD: f64 = 1.0;
const BRAKE: f64 = 2.0;

/// A handle with a full pipe, which follows it as that of a lone locomotive does.
struct Releasing {
    handle: AnyHandle,
    pipe: f64,
    highest: f64,
}

impl Releasing {
    fn new(overcharge: f64, rate: f64) -> Self {
        Self::with(HandleParams {
            overpressure: 0.4,
            overload_max: 0.4,
            release_overcharge: overcharge,
            release_rate: rate,
            ..HandleParams::default()
        })
    }

    fn with(params: HandleParams) -> Self {
        let mut handle = AnyHandle::new(HandleKind::MHZ_K5P, &params);
        handle.init(5.0);
        Self {
            handle,
            pipe: 5.0,
            highest: 0.0,
        }
    }

    fn run(&mut self, position: f64, seconds: f64) {
        let dt = 0.01;
        for _ in 0..(seconds / dt).round() as usize {
            let flow = self.handle.step(&HandleInput {
                position,
                pipe: self.pipe,
                supply: 8.0,
                dt,
                train_pipe: 0.0,
            });
            self.pipe -= flow * 0.2;
            self.highest = self.highest.max(self.pipe);
        }
    }

    fn full_braking(mut self) -> Self {
        while self.handle.control_pressure() > 3.5 {
            self.run(BRAKE, 0.01);
        }
        self
    }

    /// How long the pressure it sets takes to rise to this one \[s\].
    fn time_to(&mut self, pressure: f64) -> f64 {
        let mut steps = 0;
        while self.handle.control_pressure() < pressure && steps < 6000 {
            self.run(RELEASE, 0.01);
            steps += 1;
        }
        f64::from(steps) * 0.01
    }

    fn overcharge(&self) -> f64 {
        self.handle.running_pressure() - 5.0
    }
}

#[test]
fn a_k5p_raises_its_pressure_at_the_rate_of_the_key() {
    let mut plain = Releasing::new(0.0, 0.0).full_braking();
    let mut quick = Releasing::new(0.0, 0.28).full_braking();
    assert!(plain.time_to(4.9) > 6.0);
    assert_near(quick.time_to(4.9), 5.0, 0.01);
    quick.run(RELEASE, 5.0);
    let reached = quick.handle.control_pressure();
    assert!(reached <= 5.0 && reached > 4.99, "{reached}");
    // the braking and the hold aren't touched
    for handle in [&mut plain, &mut quick] {
        handle.run(RELEASE, 60.0);
        handle.run(BRAKE, 3.0);
    }
    let held = quick.handle.control_pressure();
    assert_near(held, plain.handle.control_pressure(), 0.001);
    quick.run(HOLD, 5.0);
    assert_eq!(quick.handle.control_pressure(), held);
}

#[test]
fn a_k5p_lets_its_overcharge_in_after_a_braking_once() {
    let mut handle = Releasing::new(0.2, 0.0);
    handle.run(RELEASE, 30.0);
    assert_near(handle.overcharge(), 0.0, 1e-5);
    let mut handle = handle.full_braking();
    assert_near(handle.overcharge(), 0.0, 1e-5);
    handle.run(HOLD, 10.0);
    assert_near(handle.overcharge(), 0.0, 1e-5);
    let mut most = 0.0_f64;
    for _ in 0..20 {
        handle.run(RELEASE, 1.0);
        most = most.max(handle.overcharge());
    }
    assert!((most - 0.2).abs() < 0.004, "{most}");
    assert!(handle.highest <= 5.21, "{}", handle.highest);
    // once it is in, it falls and isn't let in again
    let at = handle.overcharge();
    handle.run(RELEASE, 50.0);
    assert!((handle.overcharge() - (at - 0.1)).abs() < 0.002);
    handle.run(RELEASE, 100.0);
    assert!(handle.overcharge().abs() < 0.001);
}

#[test]
fn a_k5p_lets_the_whole_overcharge_in_after_a_quick_release_too() {
    let mut handle = Releasing::new(0.2, 0.28).full_braking();
    handle.run(RELEASE, 4.0);
    assert_eq!(handle.overcharge(), 0.0);
    handle.run(RELEASE, 9.0);
    let at = handle.overcharge();
    assert!((at - 0.2).abs() < 0.01, "{at}");
    handle.run(RELEASE, 50.0);
    assert!((handle.overcharge() - (at - 0.1)).abs() < 0.002);
}

#[test]
fn a_braking_ends_at_the_same_pressure_with_the_overcharge_and_without() {
    let mut plain = Releasing::new(0.0, 0.28).full_braking();
    let mut charged = Releasing::new(0.2, 0.28).full_braking();
    // short of 4.9 bar, and with some of the overcharge in
    for seconds in [3.0, 3.0, 8.0, 12.0] {
        for handle in [&mut plain, &mut charged] {
            handle.run(RELEASE, seconds);
            handle.run(BRAKE, 30.0);
        }
        assert_eq!(charged.overcharge(), 0.0);
        assert_eq!(charged.handle.control_pressure(), plain.handle.control_pressure());
        assert_near(charged.pipe, plain.pipe, 0.001);
    }
}

#[test]
fn the_overcharge_of_a_release_stays_within_that_of_the_button_and_of_the_wave() {
    let mut handle = Releasing::new(0.2, 0.0).full_braking();
    handle.handle.base_mut().buttons = UniversalButtons::OVERLOAD;
    handle.run(RELEASE, 30.0);
    assert!(
        (handle.overcharge() - 0.4).abs() < 0.008,
        "{}",
        handle.overcharge()
    );
    handle.handle.base_mut().buttons = UniversalButtons::NONE;
    handle.run(RELEASE, 1.0);
    assert!(handle.overcharge() > 0.38);

    for overcharge in [0.0, 0.2] {
        let mut handle = Releasing::with(HandleParams {
            manual_overload: true, // the wave is there without its button
            overpressure: 0.4,
            overload_max: 0.4,
            release_overcharge: overcharge,
            ..HandleParams::default()
        })
        .full_braking();
        handle.handle.base_mut().buttons = UniversalButtons::HIGH_PRESSURE;
        handle.run(-1.0, 20.0);
        assert_near(handle.pipe, 5.4, 0.005);
    }
}

#[test]
fn a_six_position_handle_has_no_such_release() {
    let params = HandleParams {
        release_overcharge: 0.2,
        release_rate: 0.28,
        ..HandleParams::default()
    };
    let made = |params: &HandleParams| AnyHandle::new(HandleKind::MHZ_6P, params);
    assert_eq!(made(&params), made(&HandleParams::default()));
}

// the Matrosov

#[test]
fn the_matrosov_loses_its_overcharge_slowly() {
    let mut cab = Cab::charged(HandleKind::M394);
    cab.leak = 0.0;
    let filled = cab.at(HandlePosition::FillingStroke, 4.0);
    assert!(filled > 5.5, "{filled}");
    let overcharged = cab.handle.control_pressure();
    assert!(overcharged > 5.2, "{overcharged}");
    assert_eq!(cab.handle.running_pressure(), overcharged);
    // 0.002 bar/s
    cab.at(HandlePosition::Running, 50.0);
    assert!((overcharged - cab.handle.control_pressure() - 0.1).abs() < 1e-6);
    assert!((cab.pipe.pressure() - cab.handle.control_pressure()).abs() < 0.02);
}

#[test]
fn the_matrosov_makes_up_leaks_holding_but_not_cut_off() {
    let mut cab = Cab::charged(HandleKind::M394);
    cab.hold(4.0, 3.0);
    let held = cab.hold(2.0, 10.0);
    assert!((cab.hold(2.0, 100.0) - held).abs() < 0.005);
    let cut_off = cab.hold(1.0, 100.0);
    assert!(cut_off < held - 0.05, "{held} to {cut_off}");
    // the third position brakes slower than the fourth
    let after = |position| Cab::charged(HandleKind::M394).hold(position, 5.0);
    assert!(after(3.0) > after(4.0) + 0.1);
}

// the Knorr

#[test]
fn the_h14k1_a_hair_under_the_filling_stroke_is_cut_off() {
    let mut cab = Cab::charged(HandleKind::Knorr);
    let pipe = cab.pipe.pressure();
    assert!(cab.hold(-1.1, 5.0) <= pipe);
    assert!(cab.hold(-1.0, 5.0) > 7.0);
}

#[test]
fn the_positions_of_the_st113_ep_brake() {
    let mut cab = Cab::locomotive(HandleKind::St113);
    let mut ep_at = |position| {
        cab.hold(position, 0.1);
        cab.handle.ep()
    };
    assert_eq!(ep_at(0.0), -1.0); // releases
    assert_eq!(ep_at(1.0), 1.0); // applies
    assert_eq!(ep_at(3.0), 0.0); // holds, the middle of the handle
    let cab = Cab::locomotive(HandleKind::St113);
    let at = |position| cab.handle.position(position);
    assert_eq!(at(HandlePosition::Running), 0.0);
    assert_eq!(at(HandlePosition::EpRelease), 0.0);
    assert_eq!(at(HandlePosition::EpBrake), 1.0);
    assert_eq!(at(HandlePosition::FullService), 4.0);
    // the EP brake doesn't touch the pipe
    let mut cab = Cab::charged(HandleKind::St113);
    cab.leak = 0.0;
    let pipe = cab.pipe.pressure();
    assert!((cab.hold(1.0, 10.0) - pipe).abs() < 0.005);
}

#[test]
fn the_positions_of_the_knorr_d2() {
    let mut cab = Cab::locomotive(HandleKind::D2);
    for (position, expected) in [
        (HandlePosition::FillingStroke, -1.0),
        (HandlePosition::Running, 0.0),
        (HandlePosition::CutOff, 1.0),
        (HandlePosition::FirstStep, 2.0),
        (HandlePosition::FullService, 10.0),
        (HandlePosition::Emergency, 11.0),
    ] {
        assert_eq!(cab.handle.position(position), expected);
    }

    assert_near(cab.at(HandlePosition::Running, 90.0), 5.0, 0.005);
    for step in 0..9 {
        let pressure = 4.6 - 0.15 * f64::from(step);
        assert_near(cab.hold(2.0 + f64::from(step), 20.0), pressure, 0.01);
    }
    // neutral: the relay valve is cut off, nothing makes up the leaks of the pipe any more (the leak test)
    let applied = cab.pipe.pressure();
    let neutral = cab.at(HandlePosition::CutOff, 20.0);
    assert!(neutral < applied && neutral > applied - 0.1);
    assert_near(cab.at(HandlePosition::Running, 60.0), 5.0, 0.005);
    assert!(cab.at(HandlePosition::Emergency, 10.0) < 0.1);
    assert_near(cab.at(HandlePosition::Running, 90.0), 5.0, 0.005);

    // the filling stroke: the pipe from the main reservoir, then the overcharge let out slowly in running
    assert!(cab.at(HandlePosition::FillingStroke, 3.0) > 5.5);
    let overcharged = cab.at(HandlePosition::Running, 10.0);
    assert!(overcharged > 5.1);
    assert!(cab.at(HandlePosition::Running, 30.0) < overcharged);
    assert_near(cab.at(HandlePosition::Running, 120.0), 5.0, 0.005);

    // the overcharging lever held in running does the same
    cab.press(UniversalButtons::OVERLOAD);
    assert!(cab.at(HandlePosition::Running, 3.0) > 5.5);
    cab.press(UniversalButtons::NONE);
    assert!(cab.at(HandlePosition::Running, 10.0) > 5.1);
    assert_near(cab.at(HandlePosition::Running, 150.0), 5.0, 0.005);

    // the lever does nothing in a service step or in neutral
    cab.press(UniversalButtons::OVERLOAD);
    assert_near(cab.hold(6.0, 20.0), 4.0, 0.01);
    let held = cab.pipe.pressure();
    let leaking = cab.at(HandlePosition::CutOff, 20.0);
    assert!(leaking < held && leaking > held - 0.1);
    cab.press(UniversalButtons::NONE);
    assert_near(cab.at(HandlePosition::Running, 90.0), 5.0, 0.005);
}

// the Oerlikon handles

#[test]
fn the_ep_brake_of_the_oerlikon_handles() {
    let ep = |kind, position| {
        let mut cab = Cab::charged(kind);
        cab.hold(position, 0.01);
        cab.handle.ep()
    };
    for (position, expected) in [
        (-1.0, -1.0),
        (0.0, 0.0),
        (1.0, 1.0),
        (4.0, 1.0),
        (4.7, 0.0),
        (5.0, 0.0),
    ] {
        assert_eq!(ep(HandleKind::FVel6, position), expected, "FVel6 at {position}");
    }
    for (position, expected) in [
        (0.0, 0.0),
        (1.0, 1.15),
        (2.0, 1.40),
        (3.0, 2.64),
        (4.0, 3.84),
        (5.0, 3.99),
        (5.5, 3.99),
        (6.0, 0.0),
        (9.0, 0.0),
    ] {
        assert_eq!(ep(HandleKind::FVE408, position), expected, "FVE408 at {position}");
    }
}

#[test]
fn the_oerlikon_handles_let_the_pipe_out_past_the_ep_brake() {
    let after = |kind, position| Cab::charged(kind).hold(position, 1.0);
    // the pipe stays filled with the EP brake on, and stays as it is cut off
    for (kind, position) in [
        (HandleKind::FVel6, 1.0),
        (HandleKind::FVel6, 4.0),
        (HandleKind::FVel6, 6.0),
        (HandleKind::FVE408, 5.0),
        (HandleKind::FVE408, 7.0),
        (HandleKind::FVE408, 10.0),
    ] {
        let pipe = after(kind, position);
        assert!((pipe - 5.0).abs() < 0.02, "{kind:?} at {position}: {pipe}");
    }
    // the FVel6 opens with the angle
    let (little, more, all) = (
        after(HandleKind::FVel6, 4.4),
        after(HandleKind::FVel6, 4.7),
        after(HandleKind::FVel6, 5.0),
    );
    assert!(
        5.0 > little && little > more && more > all,
        "{little} {more} {all}"
    );
    assert!(after(HandleKind::FVE408, 8.0) > after(HandleKind::FVE408, 9.0));
}

// the independent brake

/// The pressure in the cylinders of a locomotive after its independent brake was held so.
fn cylinders(handle: &mut AnyHandle, cylinder: &mut Reservoir, position: f64, seconds: f64) -> f64 {
    for _ in 0..(seconds * 100.0).round() as usize {
        let flow = handle.step(&HandleInput {
            position,
            pipe: cylinder.pressure(),
            supply: 8.0,
            dt: 0.01,
            train_pipe: 0.0,
        });
        cylinder.flow(flow);
        cylinder.act();
    }
    handle.control_pressure()
}

#[test]
fn the_fd1_goes_by_its_angle() {
    for multiple_unit in [false, true] {
        let mut handle = AnyHandle::independent(HandleKind::FD1, 3.8, multiple_unit);
        let mut cylinder = Reservoir::new(1.0);
        assert!(!handle.base().timed);
        for position in [0.25, 0.5, 1.0, 0.5, 0.0] {
            let pressure = cylinders(&mut handle, &mut cylinder, position, 30.0);
            assert!((pressure - 3.8 * position).abs() < 0.03, "{position}: {pressure}");
        }
    }
    let after_a_second = |multiple_unit| {
        let mut handle = AnyHandle::independent(HandleKind::FD1, 3.8, multiple_unit);
        cylinders(&mut handle, &mut Reservoir::new(1.0), 1.0, 1.0)
    };
    let (slow, fast) = (after_a_second(false), after_a_second(true));
    assert!(fast > 2.0 * slow && slow > 0.3, "{slow}, {fast}");
}

#[test]
fn the_h1405_goes_by_the_time() {
    let mut handle = AnyHandle::independent(HandleKind::Knorr, 3.8, false);
    let mut cylinder = Reservoir::new(1.0);
    assert!(handle.base().timed);
    let first = cylinders(&mut handle, &mut cylinder, 0.75, 1.0);
    let second = cylinders(&mut handle, &mut cylinder, 0.75, 1.0);
    assert!(first > 0.3 && second > first + 0.3, "{first}, {second}");
    assert_eq!(cylinders(&mut handle, &mut cylinder, 0.5, 60.0), second); // lap
    let full = cylinders(&mut handle, &mut cylinder, 1.0, 60.0);
    assert!((full - 3.8).abs() < 0.01, "{full}");
    let less = cylinders(&mut handle, &mut cylinder, 0.25, 2.0);
    assert!(less < full - 0.3 && less > 0.5, "{less}");
    // it takes over what the train brake has put into the cylinders
    cylinder.fill(3.0);
    assert!(cylinders(&mut handle, &mut cylinder, 0.51, 0.01) >= 3.0);
    assert!(cylinders(&mut handle, &mut cylinder, 0.0, 60.0) < 0.01);
}

// all of them

#[test]
fn the_makers_choose_the_model() {
    let params = HandleParams::default();
    let made = |kind| format!("{:?}", AnyHandle::new(kind, &params));
    for (kind, name) in [
        (HandleKind::FV4a, "Fv4aM(Fv4aM"),
        (HandleKind::MHZ_K8P, "MhzEn57(MhzEn57"),
        (HandleKind::Knorr, "H14K1(H14K1"),
        (HandleKind::D2, "KnorrD2(KnorrD2"),
        (HandleKind::West, "Plain(PlainHandle"),
        (HandleKind::FD1, "Plain(PlainHandle"),
        (HandleKind::NoHandle, "Plain(PlainHandle"),
    ] {
        assert!(made(kind).starts_with(name), "{kind:?}: {}", made(kind));
    }
    let last = |kind| AnyHandle::new(kind, &params).position(HandlePosition::Emergency);
    assert_eq!((last(HandleKind::MHZ_K5P), last(HandleKind::MHZ_6P)), (3.0, 4.0));
    let independent = |kind| AnyHandle::independent(kind, 3.8, false);
    assert!(matches!(independent(HandleKind::Knorr), AnyHandle::H1405(_)));
    assert!(matches!(independent(HandleKind::FD1), AnyHandle::Fd1(_)));
    assert!(matches!(independent(HandleKind::West), AnyHandle::Plain(_)));
}

#[test]
fn the_cap_of_the_reductor_moves_the_running_pressure() {
    for kind in [
        HandleKind::FV4a,
        HandleKind::MHZ_EN57,
        HandleKind::MHZ_K5P,
        HandleKind::MHZ_6P,
        HandleKind::M394,
        HandleKind::Knorr,
        HandleKind::St113,
        HandleKind::D2,
    ] {
        let mut cab = Cab::charged(kind);
        cab.handle.set_reductor(0.2);
        let raised = cab.at(HandlePosition::Running, 120.0);
        assert!((raised - 5.2).abs() < 0.03, "{kind:?}: {raised}");
        // the M394 already has the cap in the control reservoir the pressure is taken from
        let told = cab.handle.running_pressure();
        let expected = if kind == HandleKind::M394 { 5.4 } else { 5.2 };
        assert!((told - expected).abs() < 0.03, "{kind:?}: {told}");
    }
}

fn any_kind() -> impl Strategy<Value = HandleKind> {
    prop::sample::select(TRAIN.to_vec())
}

/// Whatever the handle is told: a position, the buttons, the cap, the pressure which feeds it, for so many steps.
fn any_orders() -> impl Strategy<Value = Vec<(f64, u32, f64, f64, usize)>> {
    prop::collection::vec(
        (
            -4.0..14.0_f64,
            0_u32..32,
            -0.5..0.5_f64,
            0.0..10.0_f64,
            1_usize..400,
        ),
        1..12,
    )
}

proptest! {
    #[test]
    fn pressures_stay_finite(
        kind in any_kind(),
        length in 15.0..800.0_f64,
        start in 0.0..6.0_f64,
        overpressure in -1.0..2.0_f64,
        orders in any_orders(),
    ) {
        let params = HandleParams {
            automatic_overload: length > 400.0,
            manual_overload: start > 3.0,
            overpressure,
            ..HandleParams::default()
        };
        let mut cab = Cab::new(AnyHandle::new(kind, &params), length);
        cab.pipe.fill(start);
        cab.handle.init(start);
        for (position, buttons, cap, supply, steps) in orders {
            cab.press(UniversalButtons::from_bits(buttons).expect("five buttons"));
            cab.handle.set_reductor(cap);
            cab.supply = supply;
            let before = cab.pipe.pressure();
            let after = cab.hold(position, steps as f64 * 0.01);
            prop_assert!((0.0..=before.max(supply) + 0.05).contains(&after), "{after}");
            for value in [cab.handle.control_pressure(), cab.handle.running_pressure(), cab.handle.ep()] {
                prop_assert!(value.is_finite() && value.abs() < 20.0, "{value}");
            }
            // under 0 where a valve which feeds the pipe finds more in it than in what feeds the valve
            for sound in cab.handle.base().sounds {
                prop_assert!(sound.is_finite(), "{sound}");
            }
        }
    }

    #[test]
    fn a_position_out_of_reach_is_no_panic(kind in any_kind(), position in any::<f64>()) {
        let mut cab = Cab::charged(kind);
        cab.hold(position, 0.02);
        let mut old = Cab::new(Fv4a::default().into(), 16.0);
        old.hold(position, 0.02);
    }

    #[test]
    fn a_snapshot_goes_on_as_the_valve_itself(kind in any_kind(), orders in any_orders()) {
        let mut cab = Cab::locomotive(kind);
        for &(position, buttons, _, _, steps) in &orders {
            cab.press(UniversalButtons::from_bits(buttons).expect("five buttons"));
            cab.hold(position, steps as f64 * 0.01);
        }
        let saved = serde_json::to_value(&cab.handle).expect("serialises");
        let mut other = Cab { handle: serde_json::from_value(saved).expect("reads back"), ..cab };
        prop_assert_eq!(&other.handle, &cab.handle);
        for (position, _, _, _, steps) in orders {
            let seconds = steps as f64 * 0.01;
            prop_assert_eq!(other.hold(position, seconds).to_bits(), cab.hold(position, seconds).to_bits());
        }
    }
}
