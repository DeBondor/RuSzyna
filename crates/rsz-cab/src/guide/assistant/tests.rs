// SPDX-License-Identifier: MPL-2.0

use rsz_vehicle_def::cab::Lamp;

use super::*;
use crate::bench::{Bench, add};
use crate::guide::Condition;

pub(super) fn advise(bench: &mut Bench) -> Advice {
    bench.cab.advise(Goal::Moving, &mut bench.rig.fleet).unwrap()
}

/// Does what is advised until it is another step, a few seconds at most.
pub(super) fn do_step(bench: &mut Bench, step: Step) -> Step {
    for _ in 0..80 {
        let advice = advise(bench);
        if advice.step != step {
            return advice.step;
        }
        match advice.act {
            Act::Press(command) => bench.click(command),
            Act::Hold(command) => bench.hold(command, 1.5),
            Act::Wait => {}
        }
        bench.run(0.5);
    }
    panic!("{step:?} is never done: {:?}", advise(bench));
}

#[test]
fn the_battery_is_the_first_and_names_its_switch() {
    let mut bench = Bench::new();
    let advice = advise(&mut bench);
    assert_eq!(
        (advice.step, advice.control),
        (Step::SwitchBatteryOn, Some(Control::BatterySwitch))
    );
    let next = do_step(&mut bench, Step::SwitchBatteryOn);
    assert_ne!(next, Step::SwitchBatteryOn);
}

#[test]
fn it_tells_why_the_line_breaker_stays_open() {
    let mut bench = Bench::new();
    let why = |bench: &mut Bench| bench.cab.obstacles(Control::MainOnButton, &mut bench.rig.fleet);
    let cold = why(&mut bench);
    assert!(
        cold.contains(&Obstacle::NoBattery) && cold.contains(&Obstacle::NoHighVoltage),
        "{cold:?}"
    );
    let mut bench = Bench::new().powered();
    assert_eq!(why(&mut bench), []);
    bench.state_mut().traction.main.relays.ground_holds = false;
    assert_eq!(why(&mut bench), [Obstacle::GroundRelay]);
    // what isn't in the cab
    assert_eq!(
        bench.cab.obstacles(Control::MainSwitch, &mut bench.rig.fleet)[0],
        Obstacle::NotInThisCab
    );
}

#[test]
fn it_tells_why_the_train_does_not_go() {
    let mut bench = Bench::new().powered();
    bench.hold(Command::LineBreakerClose, 1.0);
    let why = |bench: &mut Bench| bench.cab.obstacles(Control::MainCtrl, &mut bench.rig.fleet);
    let found = why(&mut bench);
    assert!(
        found.contains(&Obstacle::NoDirection) && !found.contains(&Obstacle::LineBreakerOpen),
        "{found:?}"
    );
    bench.click(Command::ReverserIncrease);
    bench.state_mut().traction.fuse_blown = true;
    bench.state_mut().air.brakes.alarm_chain = true;
    let found = why(&mut bench);
    assert!(
        found.contains(&Obstacle::MotorRelay) && found.contains(&Obstacle::AlarmChain),
        "{found:?}"
    );
    assert!(!found.contains(&Obstacle::NoDirection));
}

#[test]
fn a_dead_wire_is_named() {
    let mut bench = Bench::new();
    bench.rig.voltage = 0.0;
    let mut bench = bench.powered();
    bench.run(5.0);
    let advice = advise(&mut bench);
    assert_eq!(
        (advice.step, advice.obstacles),
        (Step::WaitForVoltage, vec![Obstacle::DeadWire])
    );
}

#[test]
fn a_blown_relay_sends_the_controller_back_first() {
    let mut bench = Bench::new().powered();
    bench.hold(Command::LineBreakerClose, 1.0);
    bench.click(Command::ReverserIncrease);
    bench.click(Command::MasterControllerIncrease);
    bench.state_mut().traction.fuse_blown = true;
    let step = advise(&mut bench);
    assert_eq!(
        (step.step, step.act),
        (
            Step::PutControllersToZero,
            Act::Press(Command::MasterControllerDecrease)
        )
    );
    let next = do_step(&mut bench, Step::PutControllersToZero);
    assert_eq!(next, Step::ResetMotorRelays);
    let next = do_step(&mut bench, Step::ResetMotorRelays);
    assert_ne!(next, Step::PutControllersToZero);
    assert!(!bench.state().traction.fuse_blown);
}

#[test]
fn a_blinking_vigilance_lamp_comes_before_everything() {
    let mut bench = Bench::new().powered();
    bench.click(Command::ReverserIncrease);
    bench.state_mut().body.speed = 40.0;
    bench.state_mut().body.velocity = 11.0;
    for _ in 0..100 {
        bench.run(1.0);
        if bench.state().security.protection.security.is_vigilance_blinking() {
            break;
        }
        bench.state_mut().body.velocity = 11.0;
    }
    assert!(
        bench.cab.panel().is_lit(Lamp::SecurityAware)
            || !bench.state().security.protection.security.is_vigilance_blinking()
    );
    let advice = advise(&mut bench);
    assert_eq!(
        (advice.step, advice.control),
        (Step::AnswerVigilance, Some(Control::SecurityResetButton))
    );
}

#[test]
fn a_haul_prepared_vehicle_is_left_alone() {
    let mut bench = Bench::new();
    bench.state_mut().cab.pullee_mode = true;
    let advice = advise(&mut bench);
    assert_eq!(
        (advice.step, advice.act, advice.obstacles),
        (Step::Stuck, Act::Wait, vec![Obstacle::HauledDead])
    );
    let mut bench = Bench::new();
    bench.state_mut().body.damage.insert(Damage::DERAILED);
    assert_eq!(advise(&mut bench).obstacles, [Obstacle::Derailed]);
}

#[test]
fn conditions_are_told_from_the_state() {
    let mut bench = Bench::changed(|_, mmd| add(mmd, Control::Universal(2), None)).powered();
    let now = |bench: &Bench, control| bench.cab.condition(control, &bench.rig.fleet);
    assert_eq!(now(&bench, Control::BatterySwitch), Condition::On);
    assert_eq!(now(&bench, Control::DirKey), Condition::Neutral);
    bench.click(Command::ReverserIncrease);
    assert_eq!(now(&bench, Control::DirKey), Condition::Forward);
    bench.click(Command::MasterControllerIncrease);
    assert_eq!(now(&bench, Control::MainCtrl), Condition::Position(1, 25));
    assert_eq!(now(&bench, Control::MainSwitch), Condition::Missing);
}
