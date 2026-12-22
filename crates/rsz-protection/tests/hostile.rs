// SPDX-License-Identifier: MPL-2.0
//! What comes from a scenery or the network: any numbers and texts, which must neither panic nor hang.

use std::collections::HashMap;

use proptest::prelude::*;
use rsz_core::End;
use rsz_protection::etcs::*;
use rsz_protection::*;

/// Any number: mostly a plausible one, else an infinity, NaN or a huge one.
fn number() -> impl Strategy<Value = f64> {
    prop_oneof![4 => -500.0..5000.0, 1 => proptest::num::f64::ANY]
}

fn level() -> impl Strategy<Value = EtcsLevel> {
    prop::sample::select(vec![
        EtcsLevel::Level0,
        EtcsLevel::Ntc,
        EtcsLevel::Level1,
        EtcsLevel::Level2,
    ])
}

fn conditions() -> impl Strategy<Value = Vec<TrackCondition>> {
    use TrackConditionKind::*;
    let kinds = vec![
        NonStoppingArea,
        SoundHorn,
        LowerPantograph,
        RadioHole,
        TractionSystem,
        CurrentLimit,
    ];
    let condition = (prop::sample::select(kinds), number(), number(), any::<i32>());
    let condition = condition.prop_map(|(kind, start, length, value)| TrackCondition {
        kind,
        start,
        length,
        value,
    });
    prop::collection::vec(condition, 0..4)
}

prop_compose! {
    fn authority()(end_of_authority in number(), target_speed in number(), release_speed in number(), danger_point in number())
        -> MovementAuthority {
        MovementAuthority { end_of_authority, target_speed, release_speed, danger_point }
    }
}

prop_compose! {
    fn transition()(level in level(), at in number(), rbc in any::<Option<i32>>(),
        acknowledge_window in prop::option::of(number()), alternatives in prop::collection::vec(level(), 0..3))
        -> LevelTransition {
        LevelTransition { level, at, rbc, acknowledge_window, alternatives }
    }
}

prop_compose! {
    fn mode_area()(mode in prop::sample::select(vec![AreaMode::OnSight, AreaMode::Shunting, AreaMode::LimitedSupervision]),
        start in number(), length in number(), speed in number()) -> ModeArea {
        ModeArea { mode, start, length, speed }
    }
}

prop_compose! {
    fn crossing()(id in 0..3, start in number(), length in number(), protected in any::<bool>(), speed in number(),
        stop_area in prop::option::of(number())) -> LevelCrossing {
        LevelCrossing { id, start, length, protected, speed, stop_area }
    }
}

prop_compose! {
    fn message()(authority in prop::option::of(authority()),
        speeds in prop::collection::vec((number(), number()), 0..5),
        gradients in prop::collection::vec((number(), number()), 0..5),
        mode_areas in prop::collection::vec(mode_area(), 0..3),
        conditions in conditions(),
        restrictions in prop::collection::vec((number(), number(), number(), 0..3), 0..3),
        level_crossings in prop::collection::vec(crossing(), 0..3),
        level_transition in prop::option::of(transition()),
        text in ("\\PC{0,5}", prop::option::of(number())),
        flags in any::<[bool; 3]>()) -> EtcsMessage {
        EtcsMessage {
            authority,
            speed_profile: speeds.into_iter().map(|(start, speed)| SpeedStep { start, speed }).collect(),
            gradients: gradients.into_iter().map(|(start, gradient)| GradientStep { start, gradient }).collect(),
            mode_areas,
            conditions,
            restrictions: restrictions
                .into_iter()
                .map(|(start, length, speed, id)| SpeedRestriction { start, length, speed, id })
                .collect(),
            level_crossings,
            level_transition,
            text: TrackText { text: text.0, important: flags[0], confirm: TextConfirm::ServiceBrake, length: text.1 },
            stop_if_in_staff_responsible: flags[1],
            stop_if_in_shunting: flags[1],
            emergency_stop: flags[2],
            ..EtcsMessage::default()
        }
    }
}

#[derive(Clone, Debug)]
enum Event {
    Balise(EtcsMessage),
    Radio(EtcsMessage),
    Request(i32, i32),
    Steps(ProtectionInputs, f64),
}

fn event() -> impl Strategy<Value = Event> {
    let steps = (
        number(),
        number(),
        any::<bool>(),
        number(),
        any::<bool>(),
        0..3_usize,
        number(),
    );
    let steps = steps.prop_map(
        |(speed, travel_speed, powered, brake_pipe, person_driving, cab, dt)| {
            let inputs = ProtectionInputs {
                speed,
                travel_speed,
                powered: powered || person_driving,
                cab: [None, Some(End::Front), Some(End::Rear)][cab],
                brake_pipe,
                person_driving,
                ..ProtectionInputs::default()
            };
            // mostly a step of the simulation
            Event::Steps(inputs, if dt > 0.0 && dt < 5000.0 { dt / 5000.0 } else { dt })
        },
    );
    prop_oneof![
        3 => message().prop_map(Event::Balise),
        2 => message().prop_map(Event::Radio),
        3 => (0..22, any::<i32>()).prop_map(|(request, value)| Event::Request(request, value)),
        2 => (0..22, 0..300).prop_map(|(request, value)| Event::Request(request, value)),
        6 => steps,
    ]
}

#[test]
fn what_the_track_told_does_not_grow_without_end() {
    let mut unit = EtcsOnboard::new(EtcsConfig {
        level1: true,
        ..EtcsConfig::default()
    });
    unit.start_directly(EtcsLevel::Level1, TrainData::default());
    let state = |unit: &EtcsOnboard| serde_json::to_string(unit).unwrap().len();
    let mut sizes = Vec::new();
    for round in 0..4000 {
        let place = f64::from(round) * 100.0;
        let mut message = EtcsMessage::default();
        message.restrictions.push(SpeedRestriction {
            start: place,
            length: 1.0,
            speed: 40.0,
            id: 0,
        });
        message.mode_areas.push(ModeArea {
            start: place,
            ..ModeArea::default()
        });
        message.level_crossings.push(LevelCrossing {
            id: round,
            start: place,
            ..LevelCrossing::default()
        });
        message.conditions.push(TrackCondition {
            kind: TrackConditionKind::MainSwitchOff,
            start: place,
            length: 1.0,
            value: 0,
        });
        message.text.text = format!("{round:08}");
        message.text.confirm = TextConfirm::Acknowledge;
        unit.read(&message);
        if round % 1000 == 999 {
            sizes.push(state(&unit));
        }
    }
    assert!(sizes[3] < sizes[1] * 21 / 20, "{sizes:?}");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn any_track_any_driver_any_step(
        events in prop::collection::vec(event(), 1..30),
        start in prop::option::of(level()),
        train in (number(), number(), number()),
    ) {
        let mut protection = TrainProtection::new(&ProtectionConfig {
            atp: AtpConfig { shp: true, etcs_level1: true, etcs_level2: true, ..AtpConfig::default() },
            ..ProtectionConfig::default()
        });
        if let Some(level) = start {
            let (length, brake_percentage, max_speed) = train;
            let train = TrainData { length, brake_percentage, max_speed, ..TrainData::default() };
            protection.atp.etcs_start_directly(level, train);
        }
        for event in events {
            match event {
                Event::Balise(message) => { protection.read(&Telegram::etcs(message)); }
                Event::Radio(message) => { protection.atp.etcs_radio(&message); }
                Event::Request(request, value) => {
                    if let Some(request) = DriverRequest::from_command(request, value) {
                        protection.atp.etcs_request(request);
                    }
                }
                Event::Steps(inputs, dt) => for _ in 0..5 {
                    protection.update(&inputs, dt);
                }
            }
            etcs_screen_values(&protection.atp);
        }
    }

    #[test]
    fn any_values_of_the_security_section(
        values in prop::collection::hash_map(
            prop::sample::select(vec!["AwareSystem", "AwareDelay", "AwareMinSpeed", "SoundSignalDelay", "MaxHoldTime",
                "RadioStop", "CabDependent", "StandAwareDelay", "MagnetLocation", "AtpSystems", "EtcsTractionCutOff"]),
            prop_oneof!["\\PC{0,8}", "[-+0-9.e]{0,8}", "Active,CabSignal", "ETCSL1", "Yes"], 0..11),
        max_speed in number(),
        length in number(),
    ) {
        let values: HashMap<&str, String> = values;
        let lookup = |key: &str| values.get(key).map(String::as_str);
        let (config, _) = ProtectionConfig::from_keys(lookup, max_speed, length, true);
        let mut protection = TrainProtection::new(&config);
        protection.security.set_enabled(true);
        protection.update(&ProtectionInputs { powered: true, ..ProtectionInputs::default() }, 0.1);
    }
}
