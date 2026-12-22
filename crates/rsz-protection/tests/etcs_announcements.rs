// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_etcs_announcements.cpp
//! What a balise group announces beside the authority, on board: the track conditions, the temporary speed restrictions, the
//! mode profile, the text messages and the level transitions. The content of a group in the scenery isn't of this crate.

mod common;

use common::*;
use rsz_protection::etcs::*;

fn condition(kind: TrackConditionKind, start: f64, length: f64) -> TrackCondition {
    TrackCondition {
        kind,
        start,
        length,
        value: 0,
    }
}

#[test]
fn the_train_interface_lowers_the_pantographs_over_a_powerless_section_a_neutral_section_is_the_drivers() {
    let interface = EtcsConfig {
        train_interface: true,
        ..config()
    };
    let mut run = Run::started(interface, EtcsLevel::Level1);
    run.run(1.0, 0.0);
    let mut message = balise(3000.0, 100.0);
    message.conditions = vec![
        condition(TrackConditionKind::LowerPantograph, 300.0, 50.0),
        condition(TrackConditionKind::MainSwitchOff, 1200.0, 50.0),
    ];
    assert!(run.unit.read(&message));
    // 72 km/h: lowering the pantographs announced 170 m before the start
    run.run(6.0, 72.0);
    assert!(!run.last.lower_pantographs);
    assert!(run.unit.display().conditions_automatic);
    run.run(1.0, 72.0);
    assert!(run.last.lower_pantographs);
    // until the rear of the 300 m train leaves it, 650 m on
    run.run(25.0, 72.0);
    assert!(run.last.lower_pantographs);
    run.run(3.0, 72.0);
    assert!(!run.last.lower_pantographs);
    // the neutral section is announced to the driver, the vehicle does nothing by itself
    run.run(20.0, 72.0);
    assert!(!run.last.lower_pantographs);
    assert!(run.unit.display().conditions.iter().any(|state| {
        state.condition.kind == TrackConditionKind::MainSwitchOff && state.phase == ConditionPhase::Announced
    }));

    // without the interface the driver acts on both: the DMI shows them, the unit orders nothing
    let mut driven = Run::started(config(), EtcsLevel::Level1);
    driven.run(1.0, 0.0);
    assert!(driven.unit.read(&message));
    driven.run(7.0, 72.0);
    assert!(!driven.last.lower_pantographs);
    let display = driven.unit.display();
    assert_eq!(display.conditions[0].phase, ConditionPhase::Announced);
    assert!(!display.conditions_automatic);
}

#[test]
fn a_temporary_speed_restriction_in_the_profile_until_the_whole_train_is_past_it_and_a_text() {
    let mut run = Run::started(config(), EtcsLevel::Level1);
    run.run(1.0, 0.0);
    let mut message = balise(3000.0, 120.0);
    message.restrictions.push(SpeedRestriction {
        start: 500.0,
        length: 200.0,
        speed: 40.0,
        id: 0,
    });
    message.text.text = "Roboty na torze".into();
    assert!(run.unit.read(&message));
    let speeds = run.unit.display().speeds;
    assert_eq!(speeds.len(), 4);
    assert_near(speeds[0].speed, 120.0);
    assert_near(speeds[1].start, 500.0);
    assert_near(speeds[1].speed, 40.0);
    assert_near(speeds[2].start, 1000.0); // 200 m and the 300 m of the train
    assert_near(speeds[2].speed, 120.0);
    assert!(run.says("text:Roboty na torze"));
}

#[test]
fn an_area_of_on_sight_its_acknowledgement_and_full_supervision_after_it() {
    let mut run = Run::started(config(), EtcsLevel::Level1);
    run.run(1.0, 0.0);
    let mut message = balise(3000.0, 100.0);
    message.mode_areas.push(ModeArea {
        mode: AreaMode::OnSight,
        start: 200.0,
        length: 300.0,
        speed: 30.0,
    });
    assert!(run.unit.read(&message));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    run.run(37.0, 20.0);
    assert_eq!(run.unit.mode(), EtcsMode::OnSight);
    assert_eq!(run.unit.display().acknowledgement, Some(Acknowledgement::OnSight));
    assert!(!run.last.service_brake);
    // not acknowledged within 5 s: the service brake until it is
    run.run(6.0, 20.0);
    assert!(run.last.service_brake);
    run.unit.request(DriverRequest::Acknowledge);
    run.run(0.5, 20.0);
    assert!(!run.last.service_brake);
    assert_eq!(run.unit.mode(), EtcsMode::OnSight);
    // the whole train past the area: full supervision again
    run.run(110.0, 20.0);
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    assert_eq!(run.unit.display().acknowledgement, None);
}

#[test]
fn a_level_transition_announced_at_once_its_acknowledgement_asked_for_in_the_window_before_the_border() {
    let mut run = Run::started(config(), EtcsLevel::Level1);
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    run.run(1.0, 0.0);
    let order = EtcsMessage {
        level_transition: Some(LevelTransition {
            level: EtcsLevel::Ntc,
            at: 300.0,
            acknowledge_window: Some(100.0),
            ..LevelTransition::default()
        }),
        ..EtcsMessage::default()
    };
    assert!(run.unit.read(&order));
    // the announcement shown, the acknowledgement not asked for until 200 m on
    assert_eq!(run.unit.display().announced_level, Some(EtcsLevel::Ntc));
    assert_eq!(run.unit.display().acknowledgement, None);
    run.run(15.0, 36.0);
    assert_eq!(run.unit.display().acknowledgement, None);
    run.run(6.0, 36.0);
    assert_eq!(
        run.unit.display().acknowledgement,
        Some(Acknowledgement::LevelTransition)
    );
    run.unit.request(DriverRequest::Acknowledge);
    run.run(12.0, 36.0);
    assert_eq!(run.unit.level(), Some(EtcsLevel::Ntc));
    assert!(!run.last.service_brake);
}
