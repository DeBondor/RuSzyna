// SPDX-License-Identifier: MPL-2.0
//! How far the speed of a signal written as a statement holds: past its switches, or to the next signal.

use rsz_core::VehicleId;
use rsz_events::signalling::{Authority, Head, Indication, Scope, SignalCell, SignalKind, SpeedLimit};

use crate::orders::Orders;
use crate::signal_scope::SpeedEnd;
use crate::testing::{Yard, onward, sign, signal, track};

/// A switch 30 m long, set straight on.
fn switch(name: &str, from: f64) -> String {
    let to = from + 30.0;
    format!(
        "node -1 0 {name} track switch 30 1.435 0.15 25 20 0 flat unvis
         0 0 {from} 0 0 0 0 0 0 0 0 0 {to} 0 0
         0 0 {from} 0 0 0 10 1.5 0 -10 3 0 {to} 0 190 endtrack\n"
    )
}

/// A train before the signal at 300 m, which lets it go at 40 km/h; the next one, 1100 m on, is in sight all the time.
fn station(line: &str, count: usize, scope: Scope, train: Authority) -> (Yard, VehicleId) {
    let text = signal("exit_sem_mem", 300.0, "SetVelocity 40 0")
        + &signal("block_sem_mem", 1400.0, "SetVelocity 100 0")
        + &sign("w5", 620.0, "OutsideStation 0 0")
        + line;
    let mut yard = Yard::new(&text);
    let told = Indication {
        train,
        speed: Some(SpeedLimit::Kmh(40)),
        scope,
        ..Indication::default()
    };
    let head = Head {
        entry: true,
        ..Head::new(SignalKind::Main, "zpcpb")
    };
    let cell = SignalCell::new("SetVelocity", 40.0, 0.0);
    yard.written
        .0
        .insert("exit_sem_mem".to_owned(), (cell, told, head));
    let id = yard.train("t", "a", 190.0, count, false);
    yard.with(id, |driver, _| {
        driver.assignment.list.go_to(1);
        driver.assignment.list.set_current(Orders::OBEY_TRAIN);
        driver.flags.stop_here = false;
        driver.speeds.signal = -1.0;
    });
    (yard, id)
}

/// The line with a switch past the signal, from 500 to 530 m.
fn past_it(more: &str) -> String {
    track("a", 0.0, 500.0, "event2 exit_sem_mem_read")
        + &switch("sw", 500.0)
        + &onward("b", 530.0, &format!("event2 block_sem_mem_read {more}"))
}

fn think_on(yard: &mut Yard, id: VehicleId, metres: f64) -> f64 {
    yard.go_with(id, metres, |yard| yard.think(id));
    yard.driver(id).speeds.signal_last
}

#[test]
fn it_ends_once_the_train_has_left_the_switches() {
    let (mut yard, id) = station(&past_it(""), 2, Scope::UntilSwitchesCleared, Authority::Proceed);
    yard.think(id);
    // the head 10 m past the signal
    assert_eq!(think_on(&mut yard, id, 120.0), 40.0);
    assert_eq!(yard.driver(id).speeds.signal_speed_end, SpeedEnd::Switches);
    // on the switch, and then its rear
    assert_eq!(think_on(&mut yard, id, 210.0), 40.0);
    assert_eq!(think_on(&mut yard, id, 30.0), 40.0);
    assert_eq!(yard.driver(id).speeds.desired, 40.0);
    assert_eq!(
        think_on(&mut yard, id, 15.0),
        -1.0,
        "all of it is past the switch"
    );
    assert!(yard.driver(id).speeds.desired > 40.0);
}

#[test]
fn by_the_rule_for_other_signals_it_holds_while_one_is_in_sight() {
    for turned_off in [true, false] {
        let (mut yard, id) = station(&past_it(""), 2, Scope::UntilSwitchesCleared, Authority::Proceed);
        if turned_off {
            yard.settings.signal_scope = false;
        } else {
            // an event of the scenery wrote something else into the cell
            yard.write("exit_sem_mem", "SetVelocity", [40.0, 1.0]);
        }
        yard.think(id);
        assert_eq!(think_on(&mut yard, id, 500.0), 40.0);
        assert_eq!(yard.driver(id).speeds.signal_speed_end, SpeedEnd::Unknown);
    }
}

#[test]
fn a_switch_before_the_signal_isnt_one_of_its_own() {
    let line = track("a", 0.0, 230.0, "")
        + &switch("before", 230.0)
        + &track("b", 260.0, 500.0, "event2 exit_sem_mem_read")
        + &track("c", 500.0, 1300.0, "")
        + &switch("sw", 1300.0)
        + &onward("d", 1330.0, "event2 block_sem_mem_read");
    // 84 m long, it still stands on the switch as its head passes the signal
    let (mut yard, id) = station(&line, 6, Scope::UntilSwitchesCleared, Authority::Proceed);
    yard.think(id);
    assert_eq!(think_on(&mut yard, id, 120.0), 40.0);
    assert_eq!(
        think_on(&mut yard, id, 200.0),
        40.0,
        "its own switch is yet to come"
    );
}

#[test]
fn the_speed_of_the_substitute_signal_of_an_entry_holds_past_the_board() {
    let board = past_it("event2 w5");
    // both events are read on the same track, so the block signal is left out here
    let line = board.replace("event2 block_sem_mem_read ", "");
    let (mut yard, id) = station(&line, 2, Scope::UntilSwitchesCleared, Authority::Proceed);
    yard.think(id);
    assert_eq!(think_on(&mut yard, id, 460.0), -1.0);
    let (mut yard, id) = station(&line, 2, Scope::UntilNextSignal, Authority::OnSight);
    yard.think(id);
    assert_eq!(think_on(&mut yard, id, 460.0), 40.0);
    assert_eq!(yard.driver(id).speeds.signal_speed_end, SpeedEnd::NextSignal);
    assert_eq!(think_on(&mut yard, id, 300.0), 40.0, "with nothing in sight too");
}
