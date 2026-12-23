// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_sm31.cpp
//! The relays of `RelayType=3` on the SM31 of its book with a train uphill. Its other runs are with the tests of the diesels.

use super::approx;
use super::train::Train;
use crate::controllers::originals::Original;

/// The current of a motor at which the current relay picks up \[A\].
const BLOCK: f64 = 272.5;
/// How long the relays may take to give the full field back: their delay down and two steps \[s\].
const MOST_BLOCKED: f64 = 0.12;

/// What the relays did through a run at full power (`shunting_run`).
#[derive(Debug, Default)]
struct Shunting {
    /// The longest a motor took over the current of the block with the field shunted \[s\].
    longest_blocked: f64,
    last: i32,
    /// The speed the field went back to full at \[km/h\].
    full_field_at: Option<f64>,
}

fn run_at_full_power(train: &mut Train, seconds: u32) -> Shunting {
    let mut run = Shunting::default();
    let mut blocked = 0.0;
    train.wait_with(seconds, |train| {
        let state = train.engine();
        assert!(!state.traction.fuse_blown);
        let motor =
            state.traction.motor_current.abs() / f64::from(state.controllers.disconnector.powered_axles);
        let stage = state.controllers.second;
        blocked = if stage > 0 && motor >= BLOCK {
            blocked + 0.01
        } else {
            0.0
        };
        run.longest_blocked = f64::max(run.longest_blocked, blocked);
        if run.full_field_at.is_none() && run.last > 0 && stage == 0 {
            run.full_field_at = Some(state.body.speed);
        }
        run.last = stage;
    });
    run
}

#[test]
#[ignore = "needs the C++ sources"]
fn on_a_grade_of_10_per_mille_with_1000_t_the_field_goes_back_to_full() {
    let Some(book) = Original::load("sm31_book") else {
        return;
    };
    let relays =
        "RelayType=3 ShuntCurrentBlock=272.5 ShuntCurrentRelease=180 ShuntDelay=3 ShuntSpeedHysteresis=2";
    let wagon = Original::load("wagon")
        .expect("the wagon")
        .set("Param", "M", "50000")
        .definition();
    let mut vehicles = vec![book.keys("Engine", relays).definition()];
    vehicles.extend(std::iter::repeat_n(wagon, 20));
    let mut train = Train::new(&vehicles, 0.0);
    assert_eq!(train.definition().fiz.diesel_electric.current_relay.block, BLOCK);
    train.start_up();
    train.get_going();
    train.full_power(0);
    // up to speed on the level, shunted
    let level = run_at_full_power(&mut train, 600);
    assert_eq!(level.last, 2);
    assert!(level.longest_blocked <= MOST_BLOCKED, "{level:?}");
    train.rig.shape.slope = -0.01;
    let grade = run_at_full_power(&mut train, 300);
    assert_eq!(grade.last, 0);
    // at full power the current of a motor stays under that of the block here, so the contact of the speed takes the last
    // stage off at its 28 km/h
    approx(grade.full_field_at.expect("the full field"), 28.0, 0.03);
    assert!(grade.longest_blocked <= MOST_BLOCKED, "{grade:?}");
}
