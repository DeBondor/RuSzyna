// SPDX-License-Identifier: MPL-2.0

use rsz_input::Command as C;
use rsz_vehicle_def::cab::ControlType;
use rsz_vehicle_def::fiz::Couplings;

use super::*;
use crate::bench::{Bench, add};
use crate::cab::CabInput;

/// The cab of a bench written down and read again.
fn again(bench: &Bench) -> Cab {
    let memory = bench.cab.memory();
    let bytes = postcard::to_allocvec(&memory).expect("it can be written");
    let read: CabMemory = postcard::from_bytes(&bytes).expect("and read");
    assert_eq!(read, memory);
    Cab::from_memory(&bench.rig.fleet, Arc::clone(bench.cab.kit()), &read).expect("the vehicle is there")
}

#[test]
fn a_remembered_cab_is_the_same_one() {
    let mut bench = Bench::train(2, Couplings(255), |_, mmd| {
        add(mmd, Control::Universal(3), Some(ControlType::Toggle));
        let cab = mmd.cabs.front.as_mut().expect("a cab");
        for control in &mut cab.controls {
            control.gauge.friction = 0.4;
        }
    })
    .powered();
    bench.hold(C::LineBreakerClose, 1.0);
    bench.click(C::GenericToggle3);
    bench.press(C::HornLowActivate);
    bench.press(C::TrainBrakeIncrease);
    bench.run(0.13);
    // in the middle of it: a needle on its way, a lever moving, the horn held
    let gauges = bench.cab.panel().gauges();
    assert!(gauges.iter().any(|gauge| gauge.value() != gauge.target()));
    assert!(bench.cab.held.active().count() > 0);
    let cab = again(&bench);
    assert_eq!(cab.memory(), bench.cab.memory());
    assert_eq!(cab.panel(), bench.cab.panel());
    assert!(cab.poses().eq(bench.cab.poses()));
}

#[test]
fn it_goes_on_as_the_one_which_was_never_away() {
    let start = || {
        let mut bench = Bench::new().powered();
        bench.hold(C::LineBreakerClose, 1.0);
        bench.press(C::HornLowActivate);
        bench.press(C::LineBreakerOpen);
        bench.run(0.11);
        bench.cab.take_orders();
        bench.cab.take_requests();
        bench.cab.noise_mut().take_cues();
        bench
    };
    let commands = [
        (C::LineBreakerOpen, Phase::Release),
        (C::LineBreakerClose, Phase::Press),
        (C::LineBreakerClose, Phase::Release),
        (C::ReverserIncrease, Phase::Press),
        (C::HornLowActivate, Phase::Release),
        (C::MasterControllerIncrease, Phase::Press),
        (C::BatteryToggle, Phase::Press),
    ];
    let (mut one, mut other) = (start(), start());
    other.cab = again(&other);
    for (command, phase) in commands {
        for bench in [&mut one, &mut other] {
            bench.send(CabInput::new(command, phase));
            bench.run(0.7);
        }
        assert_eq!(one.cab.memory(), other.cab.memory(), "after {command:?}");
        assert_eq!(one.cab.take_orders(), other.cab.take_orders());
        assert_eq!(one.cab.take_requests(), other.cab.take_requests());
        assert_eq!(one.cab.noise_mut().take_cues(), other.cab.noise_mut().take_cues());
        assert_eq!(one.rig.fleet.snapshot(), other.rig.fleet.snapshot());
    }
}

#[test]
fn a_handle_held_in_the_lap_position_is_remembered_so() {
    for held in [false, true] {
        assert_eq!(is_held(detent(held)), held);
    }
    let mut key = KeyDetent::default();
    assert!(!is_held(key));
    key.move_to(0.2, 0.7, true);
    assert!(is_held(key));
}

#[test]
fn a_cab_with_other_controls_is_not_the_one() {
    let bench = Bench::new();
    let memory = bench.cab.memory();
    let other = Bench::changed(|_, mmd| add(mmd, Control::Universal(5), None));
    let kit = Arc::clone(other.cab.kit());
    assert!(Cab::from_memory(&bench.rig.fleet, kit, &memory).is_none());
}
