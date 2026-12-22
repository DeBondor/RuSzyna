// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_etcs.cpp
//! The ETCS on board: the braking curves of SUBSET-026 3.13 from the data the driver entered, the supervision limits, and the
//! modes, levels and procedures of the onboard unit.

mod common;

use common::*;
use rsz_core::End;
use rsz_protection::etcs::*;
use rsz_protection::{Atp, AtpConfig, AtpInputs, AtpSystem, Telegram};

fn model() -> BrakeModel {
    BrakeModel {
        train: passenger_train(),
        ..BrakeModel::default()
    }
}

fn target(kind: TargetKind, location: f64, release: bool) -> Target {
    Target {
        kind,
        location,
        speed: 0.0,
        release,
    }
}

/// The test of the emergency brake with its two valves, standing.
fn pass_brake_test(run: &mut Run) {
    run.unit.request(DriverRequest::BrakeTest);
    for _ in 0..2 {
        run.run(0.5, 0.0);
        run.brake_pipe = 2.0;
        run.run(0.5, 0.0);
        run.brake_pipe = 5.0;
    }
    run.run(3.0, 0.0);
    assert_eq!(run.unit.display().brake_test, BrakeTest::Passed);
}

fn enter_train_data(unit: &mut EtcsOnboard) {
    unit.request(DriverRequest::BrakeRegime(BrakeRegime::P));
    unit.request(DriverRequest::BrakePercentage(120));
    unit.request(DriverRequest::TrainLength(300));
    unit.request(DriverRequest::MaxSpeed(160));
    unit.request(DriverRequest::ConfirmTrainData);
}

/// The mission up to Start: the driver id, level 1, the train data and the train running number.
fn enter_mission_data(unit: &mut EtcsOnboard) {
    unit.request(DriverRequest::DriverId(1234));
    unit.request(DriverRequest::Level(Some(EtcsLevel::Level1)));
    enter_train_data(unit);
    unit.request(DriverRequest::TrainRunningNumber(12345));
    assert_eq!(unit.display().start, StartStep::Start);
}

#[test]
fn the_basic_deceleration_of_the_brake_percentage_conversion_model() {
    // below V_lim = 16.85 * lambda^0.428, 121 km/h for 100 %: AD_0 = 0.0075 * lambda + 0.076
    assert_near(basic_deceleration(50.0, 100.0), 0.826);
    // 120 to 150 km/h: the third polynomial
    assert_near_within(basic_deceleration(150.0, 100.0), 0.6171, 0.001);
    // the service brake takes at most 135 %
    let mut model = model();
    model.train.brake_percentage = 180.0;
    assert_near(model.service_deceleration(50.0), basic_deceleration(50.0, 135.0));
    assert!(model.emergency_deceleration(50.0) > model.service_deceleration(50.0));
}

#[test]
fn the_margins_of_the_ceiling_supervision_and_the_build_up_times() {
    assert_near(ebi_margin(100.0), 7.5);
    assert_near(ebi_margin(160.0), 11.25);
    assert_near(ebi_margin(250.0), 15.0);
    assert_near(sbi_margin(210.0), 10.0);
    assert_near(warning_margin(140.0), 5.0);
    let model = model();
    // 300 m of a passenger train: 2.30 + 0.17 * 4^2 of the at least 400 m, times Kt_int
    assert_near(model.emergency_build_up(true), 1.1 * (2.30 + 0.17 * 16.0));
    assert_near(model.emergency_build_up(false), 1.2 * 1.1 * (2.30 + 0.17 * 16.0));
    assert_near(model.service_build_up(true), 3.0 + 1.5 * 3.0 + 0.1 * 9.0);
    // the gradient: uphill it helps the brake, downhill it takes from it
    assert!(gradient_deceleration(10.0) > 0.0);
    assert!(gradient_deceleration(-10.0) < -gradient_deceleration(10.0));
}

#[test]
fn a_braking_curve_on_the_level_of_the_safe_deceleration() {
    let model = model();
    let curve = BrakingCurve::build(&model, &[], 5000.0, 0.0, true, 200.0);
    // the safe deceleration below V_lim: Kv_int * Kr_int * AD_0
    let deceleration = 0.7 * 0.9 * 0.826;
    let from_100 = (100.0_f64 / 3.6).powi(2) / (2.0 * deceleration);
    assert_near_within(curve.location_of(100.0), 5000.0 - from_100, 0.002);
    assert_near_within(curve.speed_at(5000.0 - from_100), 100.0, 0.002);
    assert_eq!(curve.speed_at(6000.0), 0.0);
    // a gradient down lengthens it
    let gradients = [GradientStep {
        start: 0.0,
        gradient: -15.0,
    }];
    let down = BrakingCurve::build(&model, &gradients, 5000.0, 0.0, true, 200.0);
    assert!(down.location_of(100.0) < curve.location_of(100.0));
}

const PROFILE_120: [SpeedStep; 1] = [SpeedStep {
    start: 0.0,
    speed: 120.0,
}];

fn at(front: f64, speed: f64, release_speed: f64) -> SupervisionInput<'static> {
    SupervisionInput {
        front,
        speed,
        acceleration: 0.0,
        profile: &PROFILE_120,
        release_speed,
    }
}

#[test]
fn the_supervision_of_a_train_braking_to_the_end_of_its_authority() {
    let mut supervisor = Supervisor::default();
    let targets = [
        target(TargetKind::EndOfAuthority, 3000.0, true),
        target(TargetKind::SupervisedLocation, 3000.0, true),
    ];
    supervisor.prepare(model(), &targets, &[]);

    // far from it: the ceiling speed
    let far = supervisor.supervise(&at(0.0, 100.0, 0.0));
    assert_eq!(far.status, SupervisionStatus::Normal);
    assert_near(far.permitted, 120.0);
    assert!(!far.target_monitoring);
    assert_near(far.target_distance.unwrap(), 3000.0);

    // near it at speed: the indication, then the warning and the service brake
    let indication = supervisor.supervise(&at(1800.0, 100.0, 0.0));
    assert!(indication.target_monitoring);
    assert!(indication.permitted < 120.0);
    let late = supervisor.supervise(&at(2500.0, 100.0, 0.0));
    assert_eq!(late.status, SupervisionStatus::Intervention);
    assert!(late.service_brake);

    // at the release speed right before it: the release speed its EBI, no service brake (3.13.9.4.1), and it is the permitted
    // speed (3.13.9.4)
    let release = supervisor.supervise(&at(2990.0, 14.0, 15.0));
    assert_eq!(release.monitoring, Monitoring::Release);
    assert_near(release.release_speed, 15.0);
    assert_eq!(release.status, SupervisionStatus::Indication);
    assert!(!release.service_brake);
    assert!(!release.emergency_brake);
    assert_near(release.permitted, 15.0);
    assert!(supervisor.supervise(&at(2990.0, 16.0, 15.0)).emergency_brake);

    // the release speed shown all the way of the target speed monitoring
    let shown = supervisor.supervise(&at(1800.0, 100.0, 15.0));
    assert_eq!(shown.monitoring, Monitoring::Target);
    assert_near(shown.release_speed, 15.0);
}

#[test]
fn the_acceleration_the_train_still_gains_before_the_brake_acts_counts_up_to_0_4() {
    let mut supervisor = Supervisor::default();
    let model = BrakeModel {
        // slow enough that the train still gains speed under traction before the brake acts
        traction_cut_off: 10.0,
        ..model()
    };
    supervisor.prepare(
        model,
        &[target(TargetKind::SupervisedLocation, 3000.0, true)],
        &[],
    );
    let supervise = |acceleration| {
        supervisor.supervise(&SupervisionInput {
            acceleration,
            ..at(1800.0, 100.0, 0.0)
        })
    };
    let (capped, steep) = (supervise(0.4), supervise(2.0));
    assert_near(steep.ebi, capped.ebi);
    assert_near(steep.permitted, capped.permitted);
}

#[test]
fn the_time_to_indication_in_the_ceiling_speed_monitoring() {
    let mut supervisor = Supervisor::default();
    let decrease = Target {
        speed: 40.0,
        ..target(TargetKind::SpeedDecrease, 3000.0, false)
    };
    supervisor.prepare(model(), &[decrease], &[]);
    let distant = supervisor.supervise(&at(0.0, 100.0, 0.0));
    assert_eq!(distant.monitoring, Monitoring::Ceiling);
    assert_eq!(distant.time_to_indication, None);
    let indication = distant.indication_distance.unwrap();
    // 10 s at 100 km/h before the indication
    let front = indication - 10.0 * 100.0 / 3.6;
    let approaching = supervisor.supervise(&at(front, 100.0, 0.0));
    assert_eq!(approaching.monitoring, Monitoring::Ceiling);
    assert_near_within(approaching.time_to_indication.unwrap(), 10.0, 0.01);
    // slower than the target speed the train never reaches an indication of it
    assert_eq!(
        supervisor.supervise(&at(front, 35.0, 0.0)).time_to_indication,
        None
    );
    // past the indication: the target speed monitoring, without it
    let past = supervisor.supervise(&at(indication + 10.0, 100.0, 0.0));
    assert_eq!(past.monitoring, Monitoring::Target);
    assert_eq!(past.time_to_indication, None);
}

#[test]
fn the_time_to_indication_shown_sounds_the_information_once() {
    let mut run = Run::started(config(), EtcsLevel::Level1);
    run.person_driving = true;
    run.run(1.0, 0.0);
    assert!(run.unit.read(&balise(3000.0, 120.0)));
    run.run(1.0, 100.0);
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    assert_eq!(run.unit.supervision().time_to_indication, None);
    let sounds = run.unit.information_sound();
    let ceiling = |run: &Run| run.unit.supervision().monitoring == Monitoring::Ceiling;
    for _ in 0..1200 {
        if !ceiling(&run) || run.unit.supervision().time_to_indication.is_some() {
            break;
        }
        run.run(0.1, 100.0);
    }
    assert!(run.unit.supervision().time_to_indication.unwrap() > 13.0);
    assert_eq!(run.unit.information_sound(), sounds + 1);
    // shown up to the indication without another sound; the target speed monitoring then has its own
    for _ in 0..200 {
        if !ceiling(&run) {
            break;
        }
        run.run(0.1, 100.0);
    }
    assert!(!ceiling(&run));
    assert_eq!(run.unit.supervision().time_to_indication, None);
    assert_eq!(run.unit.information_sound(), sounds + 2);
}

#[test]
fn the_speed_of_a_train_shaking_on_its_couplers_does_not_throw_the_indication_about() {
    // two trains accelerating at 0.3 m/s2 from 60 km/h, the speed of one of them swinging 0.5 km/h at 2 Hz as on its couplers
    let mut units = [0.0, 0.5].map(|swing| {
        let mut run = Run::started(config(), EtcsLevel::Level1);
        assert!(run.unit.read(&balise(5000.0, 160.0)));
        (run.unit, swing)
    });
    let mut deviation: f64 = 0.0;
    let step = 0.02;
    for i in 0..steps_of(30.0, step) {
        let time = i as f64 * step;
        let speed = 60.0 + 3.6 * 0.3 * time;
        for (unit, swing) in &mut units {
            let inputs = AtpInputs {
                velocity: speed + *swing * (2.0 * std::f64::consts::PI * 2.0 * time).sin(),
                powered: true,
                cab: Some(End::Front),
                moved: speed / 3.6 * step,
                brake_pipe: 5.0,
                person_driving: true,
            };
            unit.update(&inputs, step);
        }
        // past the first seconds, in which the estimate of the acceleration settles
        if time < 10.0 {
            continue;
        }
        let [reference, shaking] =
            [0, 1].map(|unit| units[unit].0.supervision().indication_distance.unwrap());
        deviation = deviation.max((shaking - reference).abs());
    }
    // the swing of the speed itself moves it about 11 m; the one of the acceleration must not add tens of metres to that
    assert!(deviation < 15.0, "{deviation}");
}

#[test]
fn the_desk_closed_ends_the_mission_the_train_data_kept() {
    let mut run = Run::new(config());
    run.run(9.0, 0.0);
    assert_eq!(run.unit.mode(), EtcsMode::StandBy);
    enter_mission_data(&mut run.unit);
    pass_brake_test(&mut run);
    run.unit.request(DriverRequest::Start);
    run.unit.request(DriverRequest::Acknowledge);
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    run.run(1.0, 30.0);
    assert!(run.unit.read(&balise(800.0, 120.0)));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    run.run(1.0, 0.0);
    // from the other cab the odometer runs the other way: what the mission had along it no longer holds
    run.cab = None;
    run.run(1.0, 0.0);
    assert_eq!(run.unit.mode(), EtcsMode::StandBy);
    assert_eq!(run.unit.display().start, StartStep::DriverId);
    run.cab = Some(End::Rear);
    run.run(1.0, 0.0);
    assert_eq!(run.unit.mode(), EtcsMode::StandBy);
    assert!(!run.last.emergency_brake);
    assert!(run.unit.display().train_data_valid);
}

#[test]
fn the_train_data_entered_anew_at_a_standstill_does_not_change_the_ceiling_till_confirmed() {
    let mut run = Run::new(config());
    run.run(9.0, 0.0);
    enter_mission_data(&mut run.unit);
    run.unit.request(DriverRequest::MaxSpeed(100));
    run.unit.request(DriverRequest::ConfirmTrainData);
    pass_brake_test(&mut run);
    run.unit.request(DriverRequest::Start);
    run.unit.request(DriverRequest::Acknowledge);
    run.run(1.0, 30.0);
    assert!(run.unit.read(&balise(3000.0, 160.0)));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    run.run(1.0, 0.0);
    assert_near(run.unit.display().supervision.permitted, 100.0);
    run.unit.request(DriverRequest::MaxSpeed(140));
    run.run(1.0, 0.0);
    assert!(!run.unit.display().train_data_valid);
    assert_near(run.unit.display().supervision.permitted, 100.0);
}

#[test]
fn the_start_of_a_mission_in_level_1_the_full_supervision_and_the_trip() {
    let mut run = Run::new(config());
    run.run(1.0, 0.0);
    assert_eq!(run.unit.mode(), EtcsMode::NoPower); // the power up test
    run.run(8.0, 0.0);
    assert_eq!(run.unit.mode(), EtcsMode::StandBy);
    assert_eq!(run.unit.display().start, StartStep::DriverId);
    assert_eq!(run.unit.display().brake_test, BrakeTest::Due);
    run.unit.request(DriverRequest::DriverId(1234));
    run.unit.request(DriverRequest::Level(Some(EtcsLevel::Level1)));
    // the train data, then the train running number (SUBSET-026 5.4.3.2 S12, S13)
    assert_eq!(run.unit.display().start, StartStep::TrainData);
    enter_train_data(&mut run.unit);
    assert_eq!(run.unit.display().start, StartStep::TrainRunningNumber);
    run.unit.request(DriverRequest::TrainRunningNumber(12345));
    assert_eq!(run.unit.display().start, StartStep::Start);
    pass_brake_test(&mut run);
    run.unit.request(DriverRequest::Start);
    assert_eq!(
        run.unit.display().acknowledgement,
        Some(Acknowledgement::StaffResponsible)
    );
    run.unit.request(DriverRequest::Acknowledge);
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    assert!(!run.unit.national_system_active());
    // above the speed of the staff responsible mode the brakes
    run.run(1.0, 60.0);
    assert!(run.last.emergency_brake);
    run.run(1.0, 0.0);
    // a balise group of a signal gives the authority: full supervision
    run.run(1.0, 30.0);
    assert!(run.unit.read(&balise(800.0, 120.0)));
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    run.run(5.0, 30.0);
    assert!(!run.last.service_brake);
    assert!(run.unit.display().supervision.target_distance.unwrap() > 700.0);
    // past the end of the authority: the trip, the emergency brake till the train stands, then the acknowledgement
    run.run(100.0, 30.0);
    assert_eq!(run.unit.mode(), EtcsMode::Trip);
    assert!(run.last.emergency_brake);
    run.run(1.0, 0.0);
    assert_eq!(run.unit.display().acknowledgement, Some(Acknowledgement::Trip));
    run.unit.request(DriverRequest::Acknowledge);
    assert_eq!(run.unit.mode(), EtcsMode::PostTrip);
    run.run(1.0, 0.0);
    assert!(!run.last.emergency_brake);
    // Start offers the staff responsible mode (4.4.14.1.6)
    run.unit.request(DriverRequest::Start);
    assert_eq!(
        run.unit.display().acknowledgement,
        Some(Acknowledgement::StaffResponsible)
    );
    // the override takes it on in the staff responsible mode, past a signal at stop
    run.unit.request(DriverRequest::Override);
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    assert!(run.unit.display().override_active);
    run.unit.read(&EtcsMessage {
        stop_if_in_staff_responsible: true,
        ..EtcsMessage::default()
    });
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
}

#[test]
fn the_national_system_and_the_transitions_to_it_and_back_to_level_1() {
    let mut run = Run::started(config(), EtcsLevel::Ntc);
    run.person_driving = true;
    assert_eq!(run.unit.mode(), EtcsMode::NationalSystem);
    assert!(run.unit.national_system_active());
    // a level transition order to level 1, 300 m on: acknowledged out of SHP
    let mut order = balise(2000.0, 100.0);
    order.level_transition = Some(LevelTransition {
        level: EtcsLevel::Level1,
        at: 300.0,
        ..LevelTransition::default()
    });
    assert!(run.unit.read(&order));
    assert_eq!(run.unit.display().announced_level, Some(EtcsLevel::Level1));
    // out of the national system to level 1 not acknowledged (SUBSET-026 5.10.4.1)
    assert_eq!(run.unit.display().acknowledgement, None);
    run.run(15.0, 80.0);
    assert_eq!(run.unit.level(), Some(EtcsLevel::Level1));
    // the authority of level 1 read before the border
    assert_eq!(run.unit.mode(), EtcsMode::FullSupervision);
    // and back to SHP, not acknowledged: the service brake 5 s after the border
    order.level_transition = Some(LevelTransition {
        level: EtcsLevel::Ntc,
        at: 30.0,
        ..LevelTransition::default()
    });
    order.authority = None;
    run.unit.read(&order);
    run.run(5.0, 30.0);
    assert_eq!(run.unit.mode(), EtcsMode::NationalSystem);
    run.run(6.0, 30.0);
    assert!(run.last.service_brake);
    run.unit.request(DriverRequest::Acknowledge);
    run.run(0.5, 30.0);
    assert!(!run.last.service_brake);
}

#[test]
fn the_speed_profile_of_the_planning_in_steps_down_to_the_end_of_the_authority() {
    let mut run = Run::started(config(), EtcsLevel::Level1);
    run.run(1.0, 0.0);
    let mut message = balise(3000.0, 120.0);
    message.speed_profile.extend([
        SpeedStep {
            start: 1000.0,
            speed: 100.0,
        },
        SpeedStep {
            start: 2000.0,
            speed: 40.0,
        },
    ]);
    assert!(run.unit.read(&message));
    let speeds = run.unit.display().speeds;
    assert_eq!(speeds.len(), 4);
    assert_near(speeds[0].speed, 120.0);
    assert_near(speeds[1].start, 1000.0);
    assert_near(speeds[1].speed, 100.0);
    assert_near(speeds[2].start, 2000.0);
    assert_near(speeds[2].speed, 40.0);
    assert_near(speeds[3].start, 3000.0); // the end of the authority
    assert_eq!(speeds[3].speed, 0.0);
}

#[test]
fn the_test_of_the_emergency_brake_its_two_valves_venting_the_pipe() {
    let mut run = Run::new(config());
    run.run(9.0, 0.0);
    assert_eq!(run.unit.mode(), EtcsMode::StandBy);
    run.unit.request(DriverRequest::BrakeTest);
    run.run(0.5, 0.0);
    assert!(run.last.emergency_brake);
    run.brake_pipe = 2.0; // vented
    run.run(0.5, 0.0);
    assert!(!run.last.emergency_brake);
    run.brake_pipe = 5.0; // charged again by the driver
    run.run(0.5, 0.0);
    assert!(run.last.emergency_brake); // the second valve
    run.brake_pipe = 2.0;
    run.run(0.5, 0.0);
    run.brake_pipe = 5.0;
    run.run(3.0, 0.0);
    assert_eq!(run.unit.display().brake_test, BrakeTest::Passed);
    // moving, it's aborted
    run.unit.request(DriverRequest::BrakeTest);
    run.run(0.5, 5.0);
    assert_eq!(run.unit.display().brake_test, BrakeTest::Aborted);
}

#[test]
fn no_start_of_a_mission_before_the_test_of_the_emergency_brake_passed() {
    let mut run = Run::new(config());
    run.run(9.0, 0.0);
    enter_mission_data(&mut run.unit);
    run.unit.request(DriverRequest::Start);
    assert_eq!(run.unit.display().start, StartStep::Start);
    assert_eq!(run.unit.mode(), EtcsMode::StandBy);
    assert_eq!(run.unit.display().acknowledgement, None);
    pass_brake_test(&mut run);
    run.unit.request(DriverRequest::Start);
    assert_eq!(run.unit.display().start, StartStep::Running);
    assert_eq!(
        run.unit.display().acknowledgement,
        Some(Acknowledgement::StaffResponsible)
    );
}

#[test]
fn standing_by_a_train_moved_over_d_nvroll_gets_the_emergency_brake_till_acknowledged() {
    let mut run = Run::new(config());
    run.run(9.0, 0.0);
    assert_eq!(run.unit.mode(), EtcsMode::StandBy);
    // within D_NVROLL nothing
    run.run(1.0, 5.0);
    assert!(!run.last.emergency_brake);
    run.run(1.0, 5.0);
    assert!(run.last.emergency_brake);
    assert!(run.last.traction_cut_off);
    run.run(1.0, 0.0);
    assert!(run.last.emergency_brake);
    assert_eq!(run.unit.display().acknowledgement, Some(Acknowledgement::Runaway));
    run.unit.request(DriverRequest::Acknowledge);
    run.run(0.5, 0.0);
    assert!(!run.last.emergency_brake);
    // backwards as well
    run.run(2.0, -5.0);
    assert!(run.last.emergency_brake);
}

#[test]
fn standing_by_a_unit_no_person_drives_is_not_held() {
    // the AI drives it, or it's the far cab of the train
    let mut run = Run::new(config());
    run.person_driving = false;
    run.run(9.0, 0.0);
    assert_eq!(run.unit.mode(), EtcsMode::StandBy);
    run.run(10.0, 40.0);
    assert!(!run.last.emergency_brake);
}

#[test]
fn the_brake_test_in_a_started_mission_and_its_pipe_not_charged_again() {
    let mut run = Run::started(config(), EtcsLevel::Level1);
    run.person_driving = true;
    assert_eq!(run.unit.mode(), EtcsMode::StaffResponsible);
    // moving it's refused
    run.run(0.5, 10.0);
    run.unit.request(DriverRequest::BrakeTest);
    run.run(0.5, 10.0);
    assert!(!run.last.emergency_brake);
    // standing in the staff responsible mode it runs
    run.run(0.5, 0.0);
    run.unit.request(DriverRequest::BrakeTest);
    run.run(0.5, 0.0);
    assert!(run.last.emergency_brake);
    run.brake_pipe = 2.0;
    run.run(0.5, 0.0);
    assert!(!run.last.emergency_brake);
    // the driver doesn't charge the pipe: no second application on an empty pipe, the test stops
    run.run_by(125.0, 0.0, 0.5);
    assert!(!run.last.emergency_brake);
    assert_eq!(run.unit.display().brake_test, BrakeTest::Aborted);
}

fn fitted() -> AtpConfig {
    AtpConfig {
        shp: true,
        etcs_level1: true,
        etcs_level2: true,
        ..AtpConfig::default()
    }
}

#[test]
fn a_vehicle_with_the_etcs_leaves_shp_out_while_the_etcs_supervises_it() {
    let mut atp = Atp::new(fitted());
    assert!(atp.etcs().is_some());
    assert!(atp.has(AtpSystem::Etcs));
    assert!(atp.has(AtpSystem::Shp));
    // the ETCS standing by leaves the train to SHP
    assert!(atp.shp_active());
    assert!(atp.read(&Telegram::shp()));
    assert!(atp.take_cab_signal());
    // in level 1 a resonator is passed by
    atp.etcs_start_directly(EtcsLevel::Level1, passenger_train());
    assert_eq!(atp.etcs().unwrap().mode(), EtcsMode::StaffResponsible);
    assert!(!atp.shp_active());
    atp.read(&Telegram::shp());
    assert!(!atp.take_cab_signal());
    // a vehicle without the key has no ETCS
    let plain = Atp::new(AtpConfig {
        shp: true,
        ..AtpConfig::default()
    });
    assert!(plain.etcs().is_none());
    assert!(plain.shp_active());
}

#[test]
fn a_vehicle_in_level_0_has_shp_working() {
    // of tests/unit/test_etcs_compliance.cpp
    let mut atp = Atp::new(fitted());
    atp.etcs_start_directly(EtcsLevel::Level0, passenger_train());
    assert_eq!(atp.etcs().unwrap().mode(), EtcsMode::Unfitted);
    assert!(atp.shp_active());
}

#[test]
fn over_the_permitted_speed_the_overspeed_the_warning_the_service_brake_the_emergency_brake() {
    let mut run = Run::started(config(), EtcsLevel::Level1);
    run.person_driving = true;
    run.run(1.0, 0.0);
    assert!(run.unit.read(&balise(3000.0, 100.0)));
    // 100 km/h: the warning 4 km/h over, the service brake 5.5 km/h over, the emergency brake 7.5 km/h over
    run.run(1.0, 103.0);
    assert_eq!(run.unit.supervision().status, SupervisionStatus::Overspeed);
    assert!(!run.last.traction_cut_off);
    run.run(1.0, 105.0);
    assert_eq!(run.unit.supervision().status, SupervisionStatus::Warning);
    assert!(!run.last.service_brake);
    assert!(!run.last.traction_cut_off);
    // the warning lasts till the speed is back at the permitted one
    run.run(1.0, 102.0);
    assert_eq!(run.unit.supervision().status, SupervisionStatus::Warning);
    run.run(1.0, 100.0);
    assert_eq!(run.unit.supervision().status, SupervisionStatus::Normal);
    run.run(1.0, 106.0);
    assert!(run.last.service_brake);
    assert!(!run.last.emergency_brake);
    assert!(run.last.traction_cut_off);
    assert_eq!(run.unit.supervision().status, SupervisionStatus::Intervention);
    // the service brake till the speed is back at the permitted one, the intervention as long
    run.run(1.0, 101.0);
    assert!(run.last.service_brake);
    assert_eq!(run.unit.supervision().status, SupervisionStatus::Intervention);
    run.run(1.0, 99.0);
    assert!(!run.last.service_brake);
    assert_eq!(run.unit.supervision().status, SupervisionStatus::Normal);
    run.run(1.0, 108.0);
    assert!(run.last.emergency_brake);
}

#[test]
fn of_the_levels_of_a_transition_order_the_train_takes_the_first_one_it_is_fitted_for() {
    // level 2, else level 1, else SHP
    let message = EtcsMessage {
        level_transition: Some(LevelTransition {
            level: EtcsLevel::Level2,
            at: 300.0,
            rbc: Some(7),
            acknowledge_window: None,
            alternatives: vec![EtcsLevel::Level1, EtcsLevel::Ntc],
        }),
        ..EtcsMessage::default()
    };
    let announced = |level1, level2| {
        let config = EtcsConfig {
            level1,
            level2,
            ..config()
        };
        let mut run = Run::started(config, EtcsLevel::Ntc);
        run.unit.read(&message);
        run.unit.display().announced_level
    };
    assert_eq!(announced(true, true), Some(EtcsLevel::Level2));
    assert_eq!(announced(true, false), Some(EtcsLevel::Level1));
    // a train of SHP only stays in it: no transition to the level it is in
    assert_eq!(announced(false, false), None);
}
