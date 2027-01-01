// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_auto_sand.cpp
//! `AutoSand` of the newer original: whether slipping wheels of an induction drive get sand by themselves.

use rsz_physics::VehicleCommand as C;
use rsz_physics::body::sand;
use rsz_physics::types::Scope;

use crate::common::{Change, count_alone, dragon, hold_alone, notch_up, ready, state, unblended};
use crate::driven::Driven;

const WITHOUT: Change<'_> = ("Param.", "AutoSand", "No");
/// The brake of the motors on a lever of its own, as the original tests it.
const SPLIT: [Change<'_>; 2] = [
    ("Cntrl.", "SplitEDPneumaticBrake", "Yes"),
    ("Cntrl.", "DBPN", "10"),
];

/// The Dragon ready to run at a stand, its motors off.
fn locomotive(changes: &[Change<'_>]) -> Option<Driven> {
    let mut driven = dragon(&[&SPLIT, changes].concat())?;
    driven.train.rig.track.friction = 0.15;
    ready(&mut driven);
    unblended(&mut driven);
    hold_alone(&mut driven, 0.0, 6000);
    Some(driven)
}

/// A step of the vehicle by itself.
fn step_alone(driven: &mut Driven) {
    count_alone(driven);
    driven.train.step();
}

/// Full power on a slippery rail for so many steps at most, until this is so.
fn slip_until(driven: &mut Driven, steps: u32, done: impl Fn(&Driven) -> bool) -> bool {
    driven.train.rig.track.friction = 0.03;
    driven.cab(C::DynamicBrakeLevelSet { position: 0.0 });
    notch_up(driven);
    for _ in 0..steps {
        step_alone(driven);
        if done(driven) {
            return true;
        }
    }
    false
}

fn sanded(driven: &Driven) -> bool {
    state(driven).body.sand.dosing
}

fn slips(driven: &Driven) -> bool {
    state(driven).body.wheels.slipping
}

fn button(driven: &mut Driven, on: bool) {
    let scope = Scope::Consist;
    driven.cab(C::SandboxManual { on, scope });
}

/// The valve itself, which the AI drives.
fn valve(driven: &mut Driven, on: bool) {
    driven.train.turn(0, |turn| sand::sandbox(turn, on, Scope::Unit));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn slipping_wheels_get_sand_by_themselves_unless_the_vehicle_says_no() {
    let Some(mut plain) = locomotive(&[]) else { return };
    assert!(slip_until(&mut plain, 2000, sanded));

    let mut bare = locomotive(&[WITHOUT]).unwrap();
    assert!(slip_until(&mut bare, 2000, slips));
    assert!(!slip_until(&mut bare, 2000, sanded));
    // the button still works, slipping or not
    button(&mut bare, true);
    assert!(sanded(&bare));
    step_alone(&mut bare);
    assert!(sanded(&bare));
    button(&mut bare, false);
    assert!(!sanded(&bare));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_it_the_sand_of_the_ai_stays_until_the_ai_takes_it_off() {
    let Some(mut bare) = locomotive(&[WITHOUT]) else {
        return;
    };
    assert!(slip_until(&mut bare, 2000, slips) && !sanded(&bare));
    valve(&mut bare, true);
    for _ in 0..500 {
        step_alone(&mut bare);
        assert!(sanded(&bare));
    }
    valve(&mut bare, false);
    step_alone(&mut bare);
    assert!(!sanded(&bare));

    // with it the drive takes off the sand of wheels which grip, whoever asked for it
    let mut plain = locomotive(&[]).unwrap();
    valve(&mut plain, true);
    assert!(sanded(&plain));
    step_alone(&mut plain);
    assert!(!slips(&plain) && !sanded(&plain));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn without_it_the_button_takes_off_the_sand_a_saved_game_had_on_by_itself() {
    let Some(mut bare) = locomotive(&[WITHOUT]) else {
        return;
    };
    let sand = &mut bare.train.vehicle_mut(0).state.body.sand;
    (sand.automatic, sand.dosing) = (true, true);
    step_alone(&mut bare);
    button(&mut bare, true);
    assert!(sanded(&bare));
    button(&mut bare, false);
    assert!(!sanded(&bare));
    step_alone(&mut bare);
    assert!(!sanded(&bare));
}
