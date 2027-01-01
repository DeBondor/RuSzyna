// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_cab.cpp,
// tests/unit/test_vigilance_standstill.cpp, tests/unit/test_atp.cpp, tests/unit/test_radio.cpp
//! The security system, SHP and the radio-stop. The cases which drove a whole vehicle give its protection the speeds, the
//! power and the levers such a drive had.

mod common;

use std::collections::HashMap;

use common::assert_near;
use rsz_core::End;
use rsz_protection::*;

/// The configuration of a `Security:` line, for a vehicle of 90 km/h and 16 m.
fn configured(line: &str) -> ProtectionConfig {
    let keys: HashMap<_, _> = line
        .split_whitespace()
        .filter_map(|word| word.split_once('='))
        .collect();
    let (config, faults) = ProtectionConfig::from_keys(|key| keys.get(key).copied(), 90.0, 16.0, true);
    assert_eq!(faults, []);
    config
}

/// Of the 4E (EU07) of the installations: the vigilance device, SHP and the radio-stop.
const EU07: &str = "AwareSystem=Active,CabSignal AwareDelay=60 AwareMinSpeed=10 SoundSignalDelay=2.5 EmergencyBrakeDelay=2.5 \
                    RadioStop=Yes MagnetLocation=5";

fn driving(speed: f64) -> ProtectionInputs {
    ProtectionInputs {
        speed,
        travel_speed: speed / 3.6,
        powered: true,
        cab: Some(End::Front),
        brake_pipe: 5.0,
        radio_on: true,
        ..ProtectionInputs::default()
    }
}

/// Switched on, all of the start acknowledged.
fn ready(line: &str) -> TrainProtection {
    let mut protection = TrainProtection::new(&configured(line));
    protection.security.set_enabled(true);
    protection.update(&driving(0.0), 0.02);
    protection.security.reset();
    protection
}

/// Runs for the whole `seconds`; gives whether the vigilance alarm came.
fn unattended(protection: &mut TrainProtection, inputs: &ProtectionInputs, seconds: i32) -> bool {
    (0..seconds * 10).fold(false, |alarmed, _| {
        protection.update(inputs, 0.1).vigilance_lamp | alarmed
    })
}

#[test]
fn the_lamps_and_the_buzzer_of_the_security_system_left_unattended() {
    let mut protection = ready(EU07);
    let mut last = protection.update(&driving(40.0), 0.1);
    assert!(!last.buzzer);
    let mut buzzed = false;
    let mut lit = false;
    for _ in 0..1200 {
        last = protection.update(&driving(40.0), 0.1);
        lit |= last.vigilance_lamp;
        buzzed |= last.buzzer;
        assert!(!last.cab_signal_buzzer);
    }
    assert!(lit && buzzed);
    assert!(last.emergency_brake && last.security_braking);
    assert!(protection.security.config().radio_stop);
}

const SM42: &str = "AwareSystem=Active AwareMinSpeed=0.0 AwareDelay=60 SoundSignalDelay=2.5 MaxHoldTime=1.0 \
                    EmergencyBrakeDelay=2.5 AwareOffInShuntMode=";

fn sm42(off_in_shunt_mode: bool) -> SecuritySystem {
    let line = SM42.to_owned() + if off_in_shunt_mode { "Yes" } else { "No" };
    let mut security = SecuritySystem::new(configured(&line).security);
    security.set_enabled(true);
    run(&mut security, 0.1, false);
    security
}

/// At 20 km/h in steps of 0.1 s.
fn run(security: &mut SecuritySystem, seconds: f64, shunt_mode: bool) {
    let inputs = SecurityInputs {
        speed: 20.0,
        powered: true,
        cab: Some(End::Front),
        shunt_mode,
        ..SecurityInputs::default()
    };
    for _ in 0..(seconds / 0.1).round() as i32 {
        security.update(&inputs, 0.1);
    }
}

#[test]
fn the_alerter_in_the_shunt_mode_with_and_without_the_key() {
    for off in [false, true] {
        let mut security = sm42(off);
        run(&mut security, 120.0, true);
        // without the key the shunt mode changes nothing: the alerter alerts and brakes
        assert_eq!(security.is_vigilance_blinking(), !off);
        assert_eq!(security.is_braking(), !off);
    }
}

#[test]
fn the_alarm_of_the_alerter_on_is_not_cleared_by_the_shunt_mode() {
    let mut security = sm42(true);
    run(&mut security, 61.0, false);
    assert!(security.is_vigilance_blinking());
    assert!(!security.is_braking());
    run(&mut security, 10.0, true);
    assert!(security.is_vigilance_blinking());
    assert!(security.is_beeping());
    assert!(security.is_braking());
    security.acknowledge_press();
    security.acknowledge_release();
    run(&mut security, 0.1, true);
    assert!(!security.is_blinking());
    assert!(!security.is_braking());
    // then nothing more on the move in the shunt mode
    run(&mut security, 300.0, true);
    assert!(!security.is_blinking());
    // and back in the line mode the alerter counts again
    run(&mut security, 61.0, false);
    assert!(security.is_vigilance_blinking());
}

#[test]
fn the_vigilance_button_let_go_without_having_been_pressed_changes_nothing() {
    let mut security = sm42(false);
    run(&mut security, 61.0, false);
    assert!(security.is_vigilance_blinking());
    security.acknowledge_release();
    run(&mut security, 0.1, false);
    assert!(security.is_vigilance_blinking());
    run(&mut security, 10.0, false);
    assert!(security.is_braking());
}

#[test]
fn the_vigilance_button_held_too_long_its_alarm_not_cleared_by_the_shunt_mode() {
    let mut security = sm42(true);
    security.acknowledge_press();
    run(&mut security, 2.0, false);
    assert!(security.is_vigilance_blinking());
    run(&mut security, 6.0, true);
    assert!(security.is_vigilance_blinking());
    assert!(security.is_braking());
    security.acknowledge_release();
    run(&mut security, 0.1, true);
    assert!(!security.is_blinking());
    assert!(!security.is_braking());
    // held again in the shunt mode, no new alarm
    security.acknowledge_press();
    run(&mut security, 10.0, true);
    assert!(!security.is_blinking());
    security.acknowledge_release();
    // out of the shunt mode, held too long again
    security.acknowledge_press();
    run(&mut security, 2.0, false);
    assert!(security.is_vigilance_blinking());
}

/// The vigilance device of the SM31, which alarms over 9 km/h, after 60 s.
const SM31: &str = "AwareSystem=Active AwareDelay=60 SoundSignalDelay=2.5 EmergencyBrakeDelay=2.5";
const SM31_STANDING: &str = "AwareSystem=Active AwareDelay=60 SoundSignalDelay=2.5 EmergencyBrakeDelay=2.5 \
                             StandAwareDelay=15 StandMaxSpeed=30";

#[test]
fn standing_or_slow_in_neutral_the_vigilance_device_resets_itself() {
    let alarms = |line, speed, neutral, seconds| {
        let inputs = ProtectionInputs {
            neutral,
            ..driving(speed)
        };
        unattended(&mut ready(line), &inputs, seconds)
    };
    // in neutral, rolling slowly for two minutes, no alarm
    assert!(!alarms(SM31_STANDING, 10.0, true, 120));
    // in forward, the alarm after AwareDelay as before
    assert!(alarms(SM31_STANDING, 10.0, false, 70));
    // standing, no alarm in forward either: the time counts over AwareMinSpeed only
    assert!(!alarms(SM31_STANDING, 0.0, false, 70));
    // in neutral at speed, the alarm as before
    assert!(alarms(SM31_STANDING, 50.0, true, 70));
    // without the keys, in neutral rolling slowly, the alarm as before
    assert!(alarms(SM31, 10.0, true, 70));
}

#[test]
fn the_state_of_a_snapshot_of_the_builds_before_reads_the_cab_last() {
    let mut security = ready(SM31_STANDING).security;
    let state = security.snapshot();
    assert_eq!(state.len(), 13);
    let mut older = state[..10].to_vec();
    older.push(1.0); // the cab
    assert!(security.restore(&older));
    let read = security.snapshot();
    assert_eq!(read[12], 1.0);
    assert_eq!(read[10], 0.0); // no time standing
    // without the keys, the state of a snapshot is that of the builds before
    assert_eq!(ready(SM31).security.snapshot().len(), 11);
    // what isn't a state changes nothing
    let before = security;
    assert!(!security.restore(&[]));
    assert!(!security.restore(&[7.0; 12]));
    assert!(!security.restore(&[7.0; 13]));
    assert!(!security.restore(&[f64::NAN; 11]));
    assert_eq!(security, before);
}

#[test]
fn a_snapshot_goes_on_as_the_system_it_was_taken_of() {
    let mut security = sm42(false);
    run(&mut security, 61.5, false);
    let mut copy = SecuritySystem::new(*security.config());
    assert!(copy.restore(&security.snapshot()));
    assert_eq!(copy, security);
}

#[test]
fn an_shp_point_sets_off_the_cab_signal_the_vehicles_without_one_pass_it() {
    let mut protection = ready(EU07);
    assert!(protection.atp.is_equipped());
    assert_near(protection.atp.config().antenna_location, 5.0);
    assert!(!protection.update(&driving(40.0), 0.1).cab_signal_lamp);
    assert!(protection.read(&Telegram::shp()));
    let lit = protection.update(&driving(40.0), 0.1);
    assert!(lit.cab_signal_lamp);
    assert!(!lit.emergency_brake);
    // acknowledged as any cab signal
    protection.press_acknowledge(false, false);
    protection.release_acknowledge();
    assert!(!protection.update(&driving(40.0), 0.1).cab_signal_lamp);
    // nothing of the train protection brakes by itself
    assert!(!protection.atp.demand().emergency_brake);
    // the older way, by an event
    protection.shp_event();
    assert!(protection.update(&driving(40.0), 0.1).cab_signal_lamp);

    let mut alerter = ready("AwareSystem=Active");
    assert!(!alerter.atp.is_equipped());
    assert!(!alerter.read(&Telegram::shp()));
}

#[test]
fn the_cab_signal_not_acknowledged_buzzes_then_brakes() {
    let mut protection = ready(EU07);
    protection.read(&Telegram::shp());
    let after = |protection: &mut TrainProtection, steps| {
        (0..steps)
            .map(|_| protection.update(&driving(40.0), 0.1))
            .last()
            .unwrap()
    };
    let lit = after(&mut protection, 24);
    assert!(lit.cab_signal_lamp && !lit.buzzer && !lit.cab_signal_buzzer);
    let buzzing = after(&mut protection, 3);
    assert!(buzzing.buzzer && buzzing.cab_signal_buzzer && !buzzing.emergency_brake);
    assert!(after(&mut protection, 26).emergency_brake);
}

#[test]
fn a_separate_button_of_the_cab_signal() {
    let mut protection =
        ready("AwareSystem=Active,CabSignal,SeparateAcknowledge AwareDelay=60 AwareMinSpeed=10");
    protection.read(&Telegram::shp());
    // the vigilance button leaves the cab signal on
    protection.press_acknowledge(false, false);
    protection.release_acknowledge();
    let lit = (0..60)
        .map(|_| protection.update(&driving(40.0), 0.1))
        .last()
        .unwrap();
    assert!(lit.cab_signal_lamp);
    // the buzzer of SHP is its own
    assert!(lit.cab_signal_buzzer && !lit.buzzer);
    protection.press_cab_signal();
    assert!(!protection.update(&driving(40.0), 0.1).cab_signal_lamp);
    // without the key there is no such button
    let mut common = ready(EU07);
    common.read(&Telegram::shp());
    common.press_cab_signal();
    assert!(common.update(&driving(40.0), 0.1).cab_signal_lamp);
}

#[test]
fn the_cab_signal_locked_over_the_resonator() {
    let mut protection = ready(EU07);
    protection.read(&Telegram::shp());
    protection.security.set_cab_signal_lock(true);
    protection.security.reset();
    assert!(protection.update(&driving(40.0), 0.1).cab_signal_lamp);
    protection.security.set_cab_signal_lock(false);
    protection.security.reset();
    assert!(!protection.update(&driving(40.0), 0.1).cab_signal_lamp);
}

#[test]
fn the_vigilance_button_needs_the_direction_but_on_a_multiple_unit() {
    for (neutral, multiple_unit, works) in [(false, false, true), (true, false, false), (true, true, true)] {
        let mut protection = ready(EU07);
        assert!(unattended(&mut protection, &driving(40.0), 61));
        protection.press_acknowledge(neutral, multiple_unit);
        protection.release_acknowledge();
        assert_eq!(protection.update(&driving(40.0), 0.1).vigilance_lamp, !works);
    }
}

#[test]
fn the_cab_signal_goes_off_with_the_power_and_the_cab_and_the_power_lost_brakes() {
    let mut protection = TrainProtection::new(&configured(&format!("{EU07} CabDependent=Yes")));
    protection.security.set_enabled(true);
    let on = protection.update(&driving(0.0), 0.1);
    assert!(on.cab_signal_lamp && on.buzzer);
    protection.security.reset();
    assert!(!protection.update(&driving(0.0), 0.1).cab_signal_lamp);
    let rear = ProtectionInputs {
        cab: Some(End::Rear),
        ..driving(0.0)
    };
    assert!(protection.update(&rear, 0.1).cab_signal_lamp);
    let dead = ProtectionInputs {
        powered: false,
        ..rear
    };
    let lost = protection.update(&dead, 0.1);
    assert!(lost.emergency_brake && !lost.cab_signal_lamp && !lost.buzzer);
    // switched off it doesn't
    protection.security.set_enabled(false);
    assert!(!protection.update(&dead, 0.1).emergency_brake);
}

#[test]
fn the_pedal_of_a_sifa_blocks_the_engine_at_a_standstill() {
    // the input is inverted: the button let go is the pedal held
    let mut protection = ready("AwareSystem=Active,Sifa AwareMinSpeed=5 AwareDelay=30 MaxHoldTime=2.5");
    assert!(!protection.update(&driving(0.0), 0.1).engine_blocked);
    protection.press_acknowledge(false, false);
    assert!(protection.update(&driving(0.0), 0.1).engine_blocked);
    // standing it doesn't count
    assert!(!unattended(&mut protection, &driving(0.0), 10));
    assert!(unattended(&mut protection, &driving(20.0), 3));
    assert!(!protection.update(&driving(20.0), 0.1).engine_blocked);
}

#[test]
fn a_point_switched_off_or_hidden_by_the_text_of_its_cell_is_not_read() {
    let cell = |text: &str| CellContent {
        text: text.into(),
        ..CellContent::default()
    };
    for (text, off, hidden) in [
        ("off", true, false),
        ("OFF", true, false),
        ("Hide", true, true),
        ("HIDE", true, true),
        ("of", false, false),
        ("hidden", false, false),
        ("works", false, false),
        ("none", false, false),
    ] {
        assert_eq!(cell(text).switches_off(), off, "{text}");
        assert_eq!(cell(text).hides(), hidden, "{text}");
        let telegram = Telegram {
            cell: Some(cell(text)),
            ..Telegram::shp()
        };
        assert_eq!(ready(EU07).read(&telegram), !off, "{text}");
    }
}

#[test]
fn the_systems_named_in_the_scenery_files_in_any_case() {
    assert_eq!(AtpSystem::Shp.name(), "shp");
    assert_eq!(AtpSystem::named("SHP"), Some(AtpSystem::Shp));
    assert_eq!(AtpSystem::named("ETCS"), Some(AtpSystem::Etcs));
    assert_eq!(AtpSystem::named("lzb"), None);
    assert_eq!(Telegram::shp().system(), AtpSystem::Shp);
}

#[test]
fn a_radio_stop_brakes_until_the_radio_is_off_at_a_standstill() {
    let mut protection = ready(EU07);
    assert!(!protection.radio_stop(false));
    assert!(protection.radio_stop(true));
    let braking = protection.update(&driving(40.0), 0.1);
    assert!(braking.emergency_brake && braking.radio_stop_lamp && !braking.security_braking);
    let off = |speed| ProtectionInputs {
        radio_on: false,
        ..driving(speed)
    };
    let dark = protection.update(&off(40.0), 0.1);
    assert!(dark.emergency_brake && !dark.radio_stop_lamp);
    assert!(!protection.update(&off(0.0), 0.1).emergency_brake);
    // a vehicle without it, or without a train brake
    assert!(!ready("AwareSystem=Active").radio_stop(true));
    let mut railbus = TrainProtection::new(&ProtectionConfig {
        train_brake: false,
        ..configured(EU07)
    });
    assert!(!railbus.radio_stop(true));
}

#[test]
fn an_event_of_the_scenery_switches_the_radio_stop_whatever_the_vehicle_hears() {
    let mut deaf = ready("AwareSystem=Active");
    assert!(deaf.switch_radio_stop(true, 20.0));
    assert!(!deaf.switch_radio_stop(true, 20.0));
    assert!(deaf.radio_stop_state().is_braking());
    assert!(!deaf.switch_radio_stop(false, 20.0));
    assert!(deaf.switch_radio_stop(false, 0.0));
    // off already it is let go of again
    assert!(!deaf.radio_stop_state().is_braking() && deaf.switch_radio_stop(false, 0.0));
    let mut railbus = TrainProtection::new(&ProtectionConfig {
        train_brake: false,
        ..configured("AwareSystem=Active")
    });
    assert!(!railbus.switch_radio_stop(true, 20.0) && !railbus.switch_radio_stop(false, 0.0));
}

#[test]
fn the_lamp_of_the_vigilance_device_blinks() {
    let mut lamp = VigilanceLamp::default();
    assert!(!lamp.update(false, 0.1));
    let lit: Vec<_> = (0..8).map(|_| lamp.update(true, 0.1)).collect();
    assert_eq!(lit, [true, true, false, false, true, true, false, false]);
}

#[test]
fn the_state_of_the_whole_protection_saved_and_read_back_goes_on_the_same() {
    let line = format!("{EU07} AtpSystems=SHP,ETCSL1,ETCSL2 EtcsTrainInterface=Yes");
    let mut protection = ready(&line);
    for _ in 0..100 {
        protection.update(&driving(0.0), 0.1);
    }
    assert_eq!(protection.atp.etcs().unwrap().mode(), etcs::EtcsMode::StandBy);
    protection
        .atp
        .etcs_start_directly(etcs::EtcsLevel::Level1, common::passenger_train());
    protection.update(&driving(60.0), 0.1);
    let mut message = common::balise(1500.0, 100.0);
    message.conditions.push(etcs::TrackCondition {
        kind: etcs::TrackConditionKind::LowerPantograph,
        start: 400.0,
        length: 30.0,
        value: 0,
    });
    assert!(protection.read(&Telegram::etcs(message)));
    for _ in 0..200 {
        protection.update(&driving(36.0), 0.1);
    }
    let text = serde_json::to_string(&protection).unwrap();
    let mut copy: TrainProtection = serde_json::from_str(&text).unwrap();
    let mut pantographs = Vec::new();
    for step in 0..2000 {
        // slowing down as the display says, then standing
        let speed = (60.0 - f64::from(step) * 0.04).max(0.0);
        let outputs = protection.update(&driving(speed), 0.1);
        assert_eq!(copy.update(&driving(speed), 0.1), outputs, "step {step}");
        assert_eq!(
            etcs_screen_values(&copy.atp),
            etcs_screen_values(&protection.atp),
            "step {step}"
        );
        pantographs.extend(outputs.pantographs_down);
    }
    assert_eq!(pantographs, [true, false]);
    assert_eq!(
        serde_json::to_string(&copy).unwrap(),
        serde_json::to_string(&protection).unwrap()
    );
}

/// As that of the SM42 the newer original proposes (`tests/unit/test_sm42.cpp`).
#[test]
fn a_passive_vigilance_device_is_held_and_brakes_once_let_go_but_in_neutral() {
    let line = "AwareSystem=Passive AwareDelay=6.5 AwareMinSpeed=0 SoundSignalDelay=0 EmergencyBrakeDelay=0 \
                AwareOffInShuntMode=Yes";
    let config = configured(line).security;
    assert!(config.vigilance && config.passive);
    assert!(!configured("AwareSystem=Active").security.passive);
    let run = |security: &mut SecuritySystem, seconds: f64, speed: f64, neutral: bool| {
        let inputs = SecurityInputs {
            speed,
            powered: true,
            cab: Some(End::Front),
            neutral,
            ..SecurityInputs::default()
        };
        for _ in 0..(seconds / 0.1).round() as i32 {
            security.update(&inputs, 0.1);
        }
    };
    let mut security = SecuritySystem::new(config);
    security.set_enabled(true);
    // in neutral it needs no hand
    run(&mut security, 60.0, 0.0, true);
    assert!(!security.is_blinking() && !security.is_braking());
    // held it stays quiet however long
    security.acknowledge_press();
    run(&mut security, 300.0, 20.0, false);
    assert!(!security.is_blinking() && !security.is_braking());
    // let go it brakes after its time, standing as well
    for speed in [20.0, 0.0] {
        security.acknowledge_release();
        run(&mut security, 6.0, speed, false);
        assert!(!security.is_braking(), "{speed}");
        run(&mut security, 1.0, speed, false);
        assert!(security.is_braking(), "{speed}");
        security.acknowledge_press();
        run(&mut security, 0.1, speed, false);
        assert!(!security.is_braking(), "{speed}");
    }
    // the reverser put to neutral takes an alarm away
    security.acknowledge_release();
    run(&mut security, 7.0, 20.0, false);
    assert!(security.is_braking());
    run(&mut security, 0.1, 20.0, true);
    assert!(!security.is_blinking() && !security.is_braking());
}
