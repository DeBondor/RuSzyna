// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_etcs_compliance.cpp
//! The ETCS on board as UNISIG SUBSET-026, the DMI of ERA_ERTMS_015560 and the instructions of the PKP PLK (Ir-1a, Ir-1b,
//! Ie-4, Ie-30) have it. The cases of the track side alone aren't of this crate.

mod common;

use common::*;
use rsz_protection::etcs::*;

fn started() -> Run {
    let mut run = Run::started(config(), EtcsLevel::Level1);
    run.run(1.0, 0.0);
    run
}

fn trip_to_post_trip(run: &mut Run) {
    run.run(1.0, 0.0);
    run.unit.request(DriverRequest::Acknowledge);
    assert_eq!(run.unit.mode(), EtcsMode::PostTrip);
}

#[test]
fn an_authority_past_a_signal_from_an_infill_group_the_signal_back_at_stop_its_group_trips_the_train() {
    let antenna = EtcsConfig {
        antenna: 5.0,
        ..config()
    };
    let mut run = Run::started(antenna, EtcsLevel::Level1);
    run.run(1.0, 0.0);
    // the infill group while the signal showed proceed: the authority on past it
    assert!(run.unit.read(&balise(2000.0, 100.0)));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    run.run(5.0, 60.0);
    // the signal went back to stop; its group, 3.5 m before it, read by the antenna 5 m behind the head
    assert!(run.unit.read(&signal_at_stop(-1.5)));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    // the antenna past the signal: the trip
    run.run(1.0, 60.0);
    assert_eq!(run.unit.mode(), EtcsMode::Trip);
    assert!(run.last.emergency_brake);
    assert!(run.says("trip_end_of_authority"));
}

#[test]
fn in_shunting_a_balise_group_telling_stop_if_in_shunting_trips_the_train() {
    let mut run = Run::new(config());
    run.person_driving = false;
    run.run(9.0, 0.0);
    // shunting selected at a standstill, before any mission
    run.unit.request(DriverRequest::Shunting(true));
    assert_eq!(run.unit.mode(), EtcsMode::Shunting);
    run.run(1.0, 10.0);
    assert!(run.unit.read(&EtcsMessage::default()));
    assert_eq!(run.unit.mode(), EtcsMode::Shunting);
    let stop = EtcsMessage {
        stop_if_in_shunting: true,
        ..EtcsMessage::default()
    };
    assert!(run.unit.read(&stop));
    assert_eq!(run.unit.mode(), EtcsMode::Trip);
    run.run(0.5, 10.0);
    assert!(run.last.emergency_brake);
    assert!(run.says("trip_stop_in_shunting"));
    // a train in full supervision passes it
    let mut other = Run::started(config(), EtcsLevel::Level1);
    other.run(1.0, 30.0);
    assert!(other.unit.read(&balise(2000.0, 100.0)));
    assert_eq!(other.unit.mode(), EtcsMode::FullSupervision);
    other.unit.read(&stop);
    assert_eq!(other.unit.mode(), EtcsMode::FullSupervision);
}

#[test]
fn the_override_past_a_signal_at_stop_runs_on_in_staff_responsible() {
    let mut run = started();
    run.unit.request(DriverRequest::Override);
    assert!(run.unit.display().override_active);
    run.run(1.0, 20.0);
    // the authority of its group isn't taken
    assert!(run.unit.read(&signal_at_stop(10.0)));
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    // past the 200 m of the override the train runs on in staff responsible, nothing brakes it
    run.run(50.0, 20.0);
    assert!(!run.unit.display().override_active);
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    assert!(!run.last.emergency_brake);
    assert!(!run.last.service_brake);
}

#[test]
fn the_post_trip_lets_the_train_neither_back_nor_forward() {
    let mut run = started();
    assert!(run.unit.read(&balise(100.0, 60.0)));
    run.run(30.0, 20.0);
    assert_eq!(run.unit.mode(), EtcsMode::Trip);
    trip_to_post_trip(&mut run);
    assert!(run.says("trip_end_of_authority")); // the reason told in the post trip
    // back: the service brake while it goes on back
    run.run(1.0, -5.0);
    assert!(run.last.service_brake);
    assert!(!run.last.emergency_brake);
    run.run(1.0, 0.0);
    assert!(!run.last.service_brake);
    // forward over D_NVROLL: the emergency brake, released at a standstill by the acknowledgement
    run.run(2.0, 10.0);
    assert!(run.last.emergency_brake);
    run.run(1.0, 0.0);
    assert!(run.last.emergency_brake);
    assert_eq!(run.unit.display().acknowledgement, Some(Acknowledgement::Runaway));
    run.unit.request(DriverRequest::Acknowledge);
    run.run(0.5, 0.0);
    assert!(!run.last.emergency_brake);
    // Start in level 1: staff responsible, the reason of the trip goes with the post trip
    run.unit.request(DriverRequest::Start);
    assert_eq!(
        run.unit.display().acknowledgement,
        Some(Acknowledgement::StaffResponsible)
    );
    run.unit.request(DriverRequest::Acknowledge);
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    assert!(!run.says("trip_end_of_authority"));
}

#[test]
fn in_level_1_the_train_trips_once_its_antenna_is_past_the_end_of_the_authority() {
    let antenna = EtcsConfig {
        antenna: 9.0,
        ..config()
    };
    let mut run = Run::started(antenna, EtcsLevel::Level1);
    run.run(1.0, 0.0);
    assert!(run.unit.read(&balise(100.0, 60.0)));
    // at 10 km/h, below the release speed: the head 105 m on, 5 m past the end, the antenna 4 m before it
    run.run(37.8, 10.0);
    assert_ne!(run.unit.mode(), EtcsMode::Trip);
    // the antenna past the end by more than the tolerance
    run.run(5.0, 10.0);
    assert_eq!(run.unit.mode(), EtcsMode::Trip);
}

#[test]
fn a_movement_back_in_full_supervision_over_d_nvroll_the_emergency_brake_till_acknowledged() {
    let mut run = started();
    assert!(run.unit.read(&balise(2000.0, 100.0)));
    run.run(5.0, 20.0);
    run.run(1.0, 0.0);
    run.run(0.5, -10.0); // 1.4 m back
    assert!(!run.last.emergency_brake);
    run.run(0.5, -10.0);
    assert!(run.last.emergency_brake);
    assert!(run.says("runaway_movement"));
    run.run(1.0, 0.0);
    run.unit.request(DriverRequest::Acknowledge);
    run.run(0.5, 0.0);
    assert!(!run.last.emergency_brake);
}

#[test]
fn the_staff_responsible_mode_at_the_speed_and_over_the_distance_the_driver_entered() {
    let mut run = started();
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    // raised at a standstill, as the PKP PLK does it (Ir-1b 16.5)
    run.unit.request(DriverRequest::StaffResponsibleSpeed(100));
    run.unit.request(DriverRequest::StaffResponsibleDistance(2000));
    assert_near(run.unit.display().staff_responsible_speed, 100.0);
    run.run(10.0, 80.0);
    assert!(!run.last.service_brake);
    assert!(!run.last.emergency_brake);
    assert!(run.unit.display().staff_responsible_distance.unwrap() < 1800.0);
    // not while running, nor over 160 km/h
    run.unit.request(DriverRequest::StaffResponsibleSpeed(60));
    assert_near(run.unit.display().staff_responsible_speed, 100.0);
    // past the end of the distance the trip
    run.run(240.0, 30.0);
    assert_eq!(run.unit.mode(), EtcsMode::Trip);
    assert!(run.says("trip_staff_responsible_distance"));
    // the override starts the staff responsible mode at the national values again
    run.run(1.0, 0.0);
    run.unit.request(DriverRequest::Acknowledge);
    run.unit.request(DriverRequest::Override);
    assert_near(run.unit.display().staff_responsible_speed, values::OVERRIDE_SPEED);
    assert_eq!(run.unit.display().staff_responsible_distance, None);
}

#[test]
fn level_2_out_of_staff_responsible_in_full_supervision_only_once_start_asked_for_the_authority() {
    let mut run = Run::started(config(), EtcsLevel::Level2);
    run.run(1.0, 0.0);
    // the start of the mission asked for the authority
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    assert!(run.unit.radio(&balise(3000.0, 100.0)));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    // the override past a signal the dispatcher let the train past: the radio block centre doesn't take it back to it
    run.unit.request(DriverRequest::Override);
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    assert!(run.unit.radio(&balise(20.0, 100.0)));
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    run.unit.request(DriverRequest::Start);
    assert!(run.unit.radio(&balise(3000.0, 100.0)));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
}

#[test]
fn no_message_of_the_radio_block_centre_reaches_a_train_in_a_radio_hole() {
    let mut run = Run::started(config(), EtcsLevel::Level2);
    run.run(1.0, 0.0);
    assert!(run.unit.radio_session());
    let hole = EtcsMessage {
        conditions: vec![TrackCondition {
            kind: TrackConditionKind::RadioHole,
            start: 10.0,
            length: 200.0,
            value: 0,
        }],
        ..EtcsMessage::default()
    };
    assert!(run.unit.radio(&hole));
    run.run(2.0, 36.0);
    assert!(!run.unit.radio_session());
    // the whole train out of it
    run.run(60.0, 36.0);
    assert!(run.unit.radio_session());
}

#[test]
fn a_level_selected_at_a_standstill_in_a_started_mission_its_mode_acknowledged() {
    let mut run = started();
    run.unit.request(DriverRequest::Level(Some(EtcsLevel::Level0)));
    assert_eq!(run.unit.level(), Some(EtcsLevel::Level0));
    assert_eq!(
        run.unit.display().acknowledgement,
        Some(Acknowledgement::Unfitted)
    );
    run.unit.request(DriverRequest::Acknowledge);
    assert_eq!(run.unit.mode(), EtcsMode::Unfitted);
    // level 0 of the PKP PLK: 160 km/h (Ir-1b 7.3), SHP works beside the ETCS (2.24)
    assert!(run.unit.national_system_active());
    run.run(5.0, 150.0);
    assert!(!run.last.service_brake);
    assert!(!run.last.emergency_brake);
}

#[test]
fn the_acknowledgements_asked_for_in_their_order_each_with_the_information_sound() {
    let mut run = started();
    let mut message = balise(3000.0, 100.0);
    message.mode_areas.push(ModeArea {
        mode: AreaMode::OnSight,
        start: 5.0,
        length: 300.0,
        ..ModeArea::default()
    });
    message.text.text = "Uwaga".into();
    message.text.confirm = TextConfirm::Acknowledge;
    let sound = run.unit.information_sound();
    assert!(run.unit.read(&message));
    assert_eq!(run.unit.display().acknowledgement, Some(Acknowledgement::Text));
    run.run(1.0, 20.0);
    assert_eq!(run.unit.mode(), EtcsMode::OnSight);
    assert!(run.unit.information_sound() > sound + 1);
    // the text first, then the mode
    run.unit.request(DriverRequest::Acknowledge);
    assert_eq!(run.unit.display().acknowledgement, Some(Acknowledgement::OnSight));
    run.unit.request(DriverRequest::Acknowledge);
    assert_eq!(run.unit.display().acknowledgement, None);
}

#[test]
fn a_text_to_be_acknowledged_with_the_service_brake_at_its_end_an_auxiliary_one_gone_after_30_s() {
    let mut run = started();
    let mut message = balise(3000.0, 100.0);
    message.text = TrackText {
        text: "Roboty".into(),
        important: true,
        confirm: TextConfirm::ServiceBrake,
        length: Some(100.0),
    };
    assert!(run.unit.read(&message));
    assert_eq!(run.unit.display().acknowledgement, Some(Acknowledgement::Text));
    assert!(run.unit.display().messages[0].acknowledge);
    run.run(9.0, 36.0);
    assert!(!run.last.service_brake);
    run.run(2.0, 36.0);
    assert!(run.last.service_brake);
    run.unit.request(DriverRequest::Acknowledge);
    run.run(0.5, 36.0);
    assert!(!run.last.service_brake);
    assert!(!run.says("text:Roboty"));
    // an auxiliary text, no sound, 30 s
    let sound = run.unit.information_sound();
    let mut plain = EtcsMessage::default();
    plain.text.text = "Info".into();
    assert!(run.unit.read(&plain));
    assert_eq!(run.unit.information_sound(), sound);
    assert!(run.says("text:Info"));
    run.run(31.0, 0.0);
    assert!(!run.says("text:Info"));
}

#[test]
fn the_modes_leave_no_messages_a_system_status_message_goes_after_30_s() {
    let mut run = started();
    assert!(run.unit.read(&balise(3000.0, 100.0)));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    let display = run.unit.display();
    assert!(
        !display
            .messages
            .iter()
            .any(|message| message.code.starts_with("mode_"))
    );
    assert!(run.says("entering_fs"));
    run.run(31.0, 0.0);
    assert!(!run.says("entering_fs"));
}

#[test]
fn the_target_speed_monitoring_lasts_while_its_target_is_ahead_braked_to_harder_than_the_curve() {
    let mut run = started();
    assert!(run.unit.read(&balise(4000.0, 120.0)));
    run.run(85.0, 120.0);
    assert_eq!(run.unit.supervision().monitoring, Monitoring::Target);
    run.run(10.0, 40.0);
    assert_ne!(run.unit.supervision().monitoring, Monitoring::Ceiling);
}

fn model() -> BrakeModel {
    BrakeModel {
        train: passenger_train(),
        ..BrakeModel::default()
    }
}

#[test]
fn the_release_speed_worked_out_on_board_from_the_danger_point() {
    let release = |danger_point| {
        let mut supervisor = Supervisor::default();
        let target = |kind, location| Target {
            kind,
            location,
            speed: 0.0,
            release: true,
        };
        let targets = [
            target(TargetKind::EndOfAuthority, 3000.0),
            target(TargetKind::SupervisedLocation, danger_point),
        ];
        supervisor.prepare(model(), &targets, &[]);
        supervisor.release_speed()
    };
    assert!(release(3200.0) > 15.0);
    assert!(release(3200.0) < 80.0);
    // a longer overlap allows more
    assert!(release(3500.0) > release(3200.0));
}

#[test]
fn the_gradient_under_the_whole_train_brakes_it() {
    let step = |start, gradient| GradientStep { start, gradient };
    let gradients = [step(0.0, -20.0), step(4800.0, 0.0)];
    assert_near(lowest_gradient(&gradients, 4700.0, 5000.0), -20.0);
    assert_near(lowest_gradient(&gradients, 4900.0, 5000.0), 0.0);
    // the train of 300 m still on the gradient down 200 m before the foot: the curve longer than of the head alone
    let curve = BrakingCurve::build(&model(), &gradients, 5000.0, 0.0, true, 200.0);
    let level = BrakingCurve::build(&model(), &[step(0.0, 0.0)], 5000.0, 0.0, true, 200.0);
    assert!(curve.location_of(40.0) < level.location_of(40.0));
}

#[test]
fn an_area_of_limited_supervision_acknowledged_at_its_speed() {
    let mut run = started();
    let mut message = balise(5000.0, 160.0);
    message.mode_areas.push(ModeArea {
        mode: AreaMode::LimitedSupervision,
        start: 10.0,
        length: 3000.0,
        speed: values::LIMITED_SUPERVISION_SPEED,
    });
    assert!(run.unit.read(&message));
    run.run(2.0, 36.0);
    assert_eq!(run.unit.mode(), EtcsMode::LimitedSupervision);
    assert_eq!(
        run.unit.display().acknowledgement,
        Some(Acknowledgement::LimitedSupervision)
    );
    assert!(!run.unit.display().planning);
    run.unit.request(DriverRequest::Acknowledge);
    run.run(5.0, 100.0);
    assert!(!run.last.service_brake);
    run.run(2.0, 110.0);
    assert!(run.last.service_brake);
}

#[test]
fn temporary_restrictions_replaced_and_revoked_by_their_numbers() {
    let mut run = started();
    let mut message = balise(3000.0, 120.0);
    let restriction = |start, speed, id| SpeedRestriction {
        start,
        length: 200.0,
        speed,
        id,
    };
    message.restrictions = vec![restriction(500.0, 40.0, 7), restriction(1500.0, 60.0, 0)];
    assert!(run.unit.read(&message));
    let lowest = |run: &Run| {
        let speeds = run.unit.display().speeds;
        speeds
            .iter()
            .map(|step| step.speed)
            .filter(|&speed| speed > 0.0)
            .fold(1000.0, f64::min)
    };
    assert_near(lowest(&run), 40.0);
    let revoke = EtcsMessage {
        revoked_restrictions: vec![7],
        ..EtcsMessage::default()
    };
    assert!(run.unit.read(&revoke));
    assert_near(lowest(&run), 60.0);
}

#[test]
fn the_train_data_entered_is_taken_once_confirmed() {
    let mut run = Run::started(config(), EtcsLevel::Level1);
    assert!(run.unit.display().train_data_valid);
    run.unit.request(DriverRequest::MaxSpeed(100));
    assert!(!run.unit.display().train_data_valid);
    run.unit.request(DriverRequest::ConfirmTrainData);
    assert!(run.unit.display().train_data_valid);
    assert_near(run.unit.display().train_data.max_speed, 100.0);
}

#[test]
fn a_level_crossing_not_protected_its_start_an_end_till_the_train_stopped_before_it_then_its_speed() {
    let mut run = started();
    let mut message = balise(3000.0, 100.0);
    message.level_crossings.push(LevelCrossing {
        id: 3,
        start: 600.0,
        length: 20.0,
        protected: false,
        speed: 20.0,
        stop_area: Some(100.0),
    });
    assert!(run.unit.read(&message));
    // braked to its start, no release speed
    run.run(0.1, 0.0);
    assert_near_within(
        run.unit.display().supervision.target_distance.unwrap(),
        600.0,
        0.01,
    );
    run.run(52.0, 40.0); // 578 m on
    assert!(run.unit.display().level_crossing_not_protected);
    assert!(run.last.emergency_brake);
    // stopped in the area before it: on at its speed
    run.run(1.0, 0.0);
    run.run(1.0, 0.0);
    // the end of the authority again
    assert!(run.unit.display().supervision.target_distance.unwrap() > 2000.0);
    run.run(6.0, 18.0);
    assert!(!run.last.service_brake);
    assert!(!run.last.emergency_brake);
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    run.run(2.0, 30.0);
    assert!(run.last.service_brake);
    // a crossing protected again: its information taken back
    run.run(1.0, 0.0);
    let again = EtcsMessage {
        level_crossings: vec![LevelCrossing {
            id: 3,
            protected: true,
            ..LevelCrossing::default()
        }],
        ..EtcsMessage::default()
    };
    assert!(run.unit.read(&again));
    assert!(!run.unit.display().level_crossing_not_protected);
}

#[test]
fn no_message_of_the_radio_block_centre_for_t_nvcontact_the_service_brake_till_one_comes() {
    let mut run = Run::started(config(), EtcsLevel::Level2);
    let authority = balise(20000.0, 100.0);
    assert!(run.unit.radio(&authority));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    run.run_by(values::CONTACT_TIME - 1.0, 80.0, 0.5);
    assert!(!run.last.service_brake);
    run.run(2.0, 80.0);
    assert!(run.last.service_brake);
    assert!(run.says("communication_error"));
    assert!(run.unit.radio(&authority));
    run.run(0.5, 80.0);
    assert!(!run.last.service_brake);
    assert!(!run.says("communication_error"));
}

#[test]
fn the_emergency_stop_of_the_radio_block_centre_trips_the_train_its_next_message_revokes_it() {
    let mut run = Run::started(config(), EtcsLevel::Level2);
    let authority = balise(5000.0, 100.0);
    assert!(run.unit.radio(&authority));
    run.run(2.0, 60.0);
    let stop = EtcsMessage {
        emergency_stop: true,
        ..EtcsMessage::default()
    };
    run.unit.radio(&stop);
    assert_eq!(run.unit.mode(), EtcsMode::Trip);
    run.run(0.5, 60.0);
    assert!(run.last.emergency_brake);
    trip_to_post_trip(&mut run);
    // still stopped: Start asks for an authority, none comes
    run.unit.request(DriverRequest::Start);
    run.unit.radio(&stop);
    assert_eq!(run.unit.mode(), EtcsMode::PostTrip);
    // revoked: the authority asked for comes
    run.unit.radio(&authority);
    assert!(run.says("emergency_stop_revoked"));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
}
