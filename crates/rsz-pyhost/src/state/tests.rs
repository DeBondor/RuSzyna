// SPDX-License-Identifier: MPL-2.0

use rsz_scenery::timetable::{Clock, StationName, Stop};

use super::*;

fn number(values: &Values, name: &str) -> f64 {
    match values.get(name) {
        Some(Value::Float(value)) => *value,
        Some(Value::Integer(value)) => *value as f64,
        other => panic!("{name}: {other:?}"),
    }
}

fn is(values: &Values, name: &str) -> bool {
    match values.get(name) {
        Some(Value::Bool(value)) => *value,
        other => panic!("{name}: {other:?}"),
    }
}

fn text(values: &Values, name: &str) -> String {
    match values.get(name) {
        Some(Value::Text(value)) => value.clone(),
        other => panic!("{name}: {other:?}"),
    }
}

fn motor_car(name: &str, force: f64) -> Car {
    Car {
        name: name.to_owned(),
        type_name: "4ea".to_owned(),
        is_joined_to_next: true,
        brake_pipe: 5.0,
        pantographs: Some([true, false]),
        has_compressor: true,
        compressor: Compressor {
            is_allowed: true,
            is_running: false,
        },
        drive: Drive {
            line_breaker: true,
            current: 100.0,
            voltage: 3300.0,
            battery_voltage: 110.0,
            ..Drive::default()
        },
        induction: Some(InductionState {
            force,
            full_force: 200.0,
            inverters: vec![
                Inverter {
                    is_active: true,
                    ..Inverter::default()
                };
                2
            ],
            ..InductionState::default()
        }),
        ..Car::default()
    }
}

#[test]
fn an_empty_state_has_every_name_a_script_may_ask_for() {
    let values = CabState::default().values();
    for name in [
        "velocity",
        "universal0",
        "universal29",
        "eimp_t_3",
        "train_stationcount",
        "light_level",
        "etcs",
    ] {
        assert!(values.get(name).is_some(), "{name}");
    }
    for number in 1..=20 {
        for name in [
            "eimp_pnN_spring",
            "brakes_N_spring_shutoff",
            "doors_N",
            "doorstep_r_N",
            "doors_no_N",
            "car_nameN",
            "slip_N",
        ] {
            assert!(
                values.get(&name.replace('N', &number.to_string())).is_some(),
                "{name} {number}"
            );
        }
        assert_eq!(text(&values, &format!("code_{number}")), "0");
    }
    for number in 1..=8 {
        for name in [
            "eimp_cN_uhv",
            "eimp_cN_heat",
            "diesel_param_N_retarder_fill",
            "eimp_uN_comp_w",
        ] {
            assert!(
                values.get(&name.replace('N', &number.to_string())).is_some(),
                "{name} {number}"
            );
        }
    }
    assert_eq!(number(&values, "unit_no"), 1.0);
    assert_eq!(values.get("eimp_c1_invno"), None);
    // no name is given twice
    let mut names: Vec<_> = values.iter().map(|(name, _)| name).collect();
    let count = names.len();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), count);
}

/// Every name written out in `GetTrainState` of the C++ and in what it calls, read from the sources themselves.
#[test]
#[ignore = "needs the sources of MaSzyna"]
fn every_name_of_the_original_is_there() {
    let Some(sources) = std::env::var_os("RSZ_CPP_DIR").map(std::path::PathBuf::from) else {
        return;
    };
    let mut state = CabState::default();
    state.journey.timetable.stops.push(Stop::default());
    state.etcs = rsz_protection::etcs_screen_values(&rsz_protection::Atp::default());
    let values = state.values();
    let mut found = 0;
    for file in ["vehicle/cab/train.cpp", "world/mtable.cpp"] {
        let source = std::fs::read(sources.join(file)).unwrap();
        let source = String::from_utf8_lossy(&source);
        for part in source.split("insert(").skip(1) {
            let Some((name, rest)) = part
                .trim_start()
                .strip_prefix('"')
                .and_then(|part| part.split_once('"'))
            else {
                continue;
            };
            // one which is put together ends otherwise, and is in the test above
            if rest.starts_with(',') {
                found += 1;
                assert!(values.get(name).is_some(), "{file}: {name}");
            }
        }
    }
    println!("{found} names");
    assert!(found > 100, "{found}");
}

#[test]
fn units_and_motors_are_counted_apart() {
    let trailer = Car {
        type_name: "4eb".to_owned(),
        is_joined_to_next: false,
        ..Car::default()
    };
    let mut second = motor_car("second", -50.0);
    second.is_joined_to_next = false;
    second.pantographs = Some([false, true]);
    second.compressor = Compressor {
        is_allowed: false,
        is_running: true,
    };
    let diesel = Car {
        type_name: "d".to_owned(),
        diesel: Some(DieselState {
            engine_revolutions: 750.0,
            retarder_fill: 0.5,
            ..DieselState::default()
        }),
        ..Car::default()
    };
    let state = CabState {
        cars: vec![motor_car("first", 100.0), trailer, second, diesel],
        controllers: Controllers {
            demand: -0.5,
            full_force: 300.0,
            ..Controllers::default()
        },
        ..CabState::default()
    };
    let values = state.values();
    let get = |name: &str| number(&values, name);
    assert_eq!((get("car_no"), get("power_no"), get("unit_no")), (4.0, 3.0, 3.0));
    let codes: Vec<_> = (1..=5).map(|car| text(&values, &format!("code_{car}"))).collect();
    assert_eq!(codes, ["1a", "1b", "2a", "3d", "0"]);
    assert_eq!(
        (
            get("eimp_c1_fr"),
            get("eimp_c1_frt"),
            get("eimp_c1_frb"),
            get("eimp_c1_pr")
        ),
        (100.0, 100.0, 0.0, 0.5)
    );
    assert_eq!(
        (
            get("eimp_c2_fr"),
            get("eimp_c2_frt"),
            get("eimp_c2_frb"),
            get("eimp_c2_prb")
        ),
        (-50.0, 0.0, 50.0, 0.25)
    );
    assert_eq!(
        (get("diesel_param_3_enrot"), get("diesel_param_3_retarder_fill")),
        (750.0, 0.5)
    );
    assert_eq!(
        (get("eimp_t_itothv"), get("eimp_c1_ihv"), get("eimp_c1_uhv")),
        (200.0, 100.0, 3300.0)
    );
    assert_eq!(
        (get("eimp_t_fd"), get("eimp_t_fdb"), get("eimp_t_pdb")),
        (-150.0, 150.0, 0.5)
    );
    assert!(is(&values, "dir_brake"));
    assert_eq!((get("eimp_pn1_bp"), get("eimp_pn4_bp")), (5.0, 0.0));
    let pantographs = [
        "eimp_u1_pf",
        "eimp_u1_pr",
        "eimp_u2_pf",
        "eimp_u2_pr",
        "eimp_u3_pf",
    ]
    .map(|name| is(&values, name));
    assert_eq!(pantographs, [true, false, false, true, false]);
    assert!(is(&values, "eimp_u1_comp_a") && !is(&values, "eimp_u1_comp_w") && is(&values, "eimp_u2_comp_w"));
    assert_eq!(
        (
            get("compressors_no"),
            get("compressors_1_car_no"),
            get("compressors_2_car_no")
        ),
        (2.0, 0.0, 2.0)
    );
    assert_eq!((get("eimp_c1_invno"), get("eimp_c2_invno")), (2.0, 2.0));
    assert!(is(&values, "eimp_c2_inv2_act") && values.get("eimp_c3_invno").is_none());
}

#[test]
fn a_long_train_is_cut_and_not_an_error() {
    let mut cars = vec![motor_car("car", 10.0); 30];
    cars.iter_mut().for_each(|car| car.is_joined_to_next = false);
    let values = CabState {
        cars,
        ..CabState::default()
    }
    .values();
    assert_eq!(
        (number(&values, "car_no"), number(&values, "power_no")),
        (20.0, 8.0)
    );
    assert_eq!(values.get("eimp_pn21_bp"), None);
    assert_eq!(text(&values, "code_20"), "20a");
}

#[test]
fn what_is_derived_is_derived_as_in_the_original() {
    let mut state = CabState::default();
    state.power.line_breaker = LineBreaker {
        is_closed: false,
        is_initialised: true,
        time_left: 1.0,
        time: 3.0,
    };
    state.power.high_voltage = 3000.0;
    state.motion.speed = -12.0;
    state.devices.universal[3] = true;
    state.devices.universal[4] = true;
    state.world = World {
        luminance: 0.75,
        overcast: 1.25,
        hour: 23,
        ..World::default()
    };
    let values = state.values();
    assert!(is(&values, "main_init") && is(&values, "main_ready"));
    assert_eq!(
        (
            number(&values, "velocity"),
            number(&values, "light_level"),
            number(&values, "hours")
        ),
        (12.0, 0.5, 23.0)
    );
    // the fourth of the buttons is the light of the instruments
    assert!(!is(&values, "universal3") && is(&values, "universal4"));
    state.power.line_breaker.time_left = 0.0;
    state.power.line_breaker.is_closed = true;
    let values = state.values();
    assert!(!is(&values, "main_init") && !is(&values, "main_ready"));
}

#[test]
fn a_timetable_is_told_stop_by_stop() {
    let station = StationName {
        ascii: "Lodz_Kaliska".to_owned(),
        written: "Łódź_Kaliska".to_owned(),
    };
    let stop = Stop {
        station: station.clone(),
        km: 12.5,
        arrival: None,
        departure: Some(Clock {
            hour: 7,
            minute: 30.5,
        }),
        tracks: 2,
        ware: "po,R3".to_owned(),
        ..Stop::default()
    };
    let journey = Journey {
        timetable: Timetable {
            train: "1234".to_owned(),
            to: station,
            stops: vec![stop],
            ..Timetable::default()
        },
        stop: 1,
        first_shown: 1,
    };
    let mut values = Values::default();
    set_timetable(&mut values, &journey);
    assert_eq!(text(&values, "trainnumber"), "1234");
    assert_eq!(text(&values, "train_stationto"), "Lodz_Kaliska");
    assert_eq!(text(&values, "train_station1_name"), "Lodz_Kaliska");
    assert_eq!(text(&values, "train_station1_fclt"), "po,R3");
    let times = ["ah", "am", "dh", "dm", "vmax", "tracks", "lctn"]
        .map(|name| number(&values, &format!("train_station1_{name}")));
    assert_eq!(times, [-1.0, -1.0, 7.0, 30.5, -1.0, 2.0, 12.5]);
    assert!(matches!(values.get("train_station1_dh"), Some(Value::Integer(_))));
}

#[test]
fn values_of_the_etcs_keep_their_kinds() {
    let state = CabState {
        etcs: vec![
            ("etcs", ScreenValue::Flag(true)),
            ("etcs_mode", ScreenValue::Text("FS".to_owned())),
            ("etcs_v_sbi", ScreenValue::Number(5.0)),
        ],
        ..CabState::default()
    };
    let values = state.values();
    assert!(is(&values, "etcs"));
    assert_eq!(
        (text(&values, "etcs_mode"), number(&values, "etcs_v_sbi")),
        ("FS".to_owned(), 5.0)
    );
}
