// SPDX-License-Identifier: MPL-2.0

use std::sync::Arc;

use rsz_input::Command as C;
use rsz_vehicle::world::network::Calls;
use rsz_vehicle_def::cab::{CabSound, Lamp};
use rsz_vehicle_def::fiz::{Couplings, EngineKind};
use rsz_vehicle_def::sound::SoundDef;

use super::*;
use crate::bench::{Bench, add};
use crate::gauge::Movement;
use crate::{CabSettings, Crew};

fn shown(bench: &Bench, control: Control) -> f64 {
    bench
        .cab
        .panel()
        .gauge(control)
        .expect("the cab has it")
        .value()
        .into()
}

#[test]
fn the_needles_follow_the_vehicle() {
    let mut bench = Bench::new().powered();
    bench.hold(C::LineBreakerClose, 1.0);
    bench.state_mut().air.brakes.cylinder_pressure = 2.0;
    bench.run(0.5);
    let state = bench.state();
    let near = |control, wanted: f64| {
        let shown = shown(&bench, control);
        assert!(
            (shown - wanted).abs() < 0.05 * wanted.abs().max(1.0),
            "{control:?}: {shown} for {wanted}"
        );
    };
    near(Control::HighVoltage, bench.cab.meters().high_voltage.into());
    near(Control::BrakePipePressure, state.air.brake_pipe.pressure);
    near(Control::LowVoltage, state.electrics.low_voltage.battery_voltage);
    assert!(bench.cab.meters().high_voltage > 3000.0);
}

#[test]
fn the_needles_point_to_what_the_dials_say() {
    let mut bench = Bench::new().powered();
    let air = &mut bench.state_mut().air;
    air.brakes.cylinder_pressure = 3.0;
    air.supply.main_reservoir_pressure = 8.0;
    bench.run(0.1);
    // the dials of our locomotive go to these in three quarters of a turn
    for (submodel, control, full) in [
        ("wsk_cylinder", Control::BrakeCylinderPressure, 6.0),
        ("wsk_zbiornik", Control::MainReservoirPressure, 12.0),
        ("wsk_bateria", Control::LowVoltage, 160.0),
        ("wsk_napiecie", Control::HighVoltage, 4000.0),
    ] {
        let value = shown(&bench, control);
        assert!(value > 1.0, "{submodel} shows nothing");
        let pose = bench.cab.poses().find(|pose| pose.submodel == submodel);
        let Some(Movement::Turn(turns)) = pose.map(|pose| pose.movement) else {
            panic!("{submodel} doesn't turn");
        };
        let wanted = value / full * 0.75;
        assert!(
            (f64::from(turns) - wanted).abs() < 1e-3,
            "{submodel}: {turns} turns for {value}, not {wanted}"
        );
    }
}

#[test]
fn the_speedometer_shows_the_speed() {
    let mut bench = Bench::new().powered();
    for _ in 0..30 {
        bench.state_mut().body.velocity = 20.0;
        bench.state_mut().body.wheels.revolutions = 20.0 / (std::f64::consts::PI * 1.25);
        bench.run(0.1);
    }
    let speed = f64::from(bench.cab.tachometer().speed);
    assert!((speed - 72.0).abs() < 3.0, "{speed}");
    assert!((shown(&bench, Control::Tachometer) - speed).abs() < 3.0);
}

#[test]
fn lamps_are_dark_without_the_battery() {
    let mut bench = Bench::new();
    bench.run(0.1);
    // these two go by their switches in the original, not by the voltage
    let is_unfed = |lamp: &Lamp| matches!(lamp, Lamp::CabActivated | Lamp::EdEnabled);
    let lit = |bench: &Bench| {
        let lamps = bench.cab.panel().lamps().iter().filter(|lamp| lamp.is_lit());
        let lamps = lamps.map(|lamp| lamp.shows).filter(|lamp| !is_unfed(lamp));
        lamps.collect::<Vec<_>>()
    };
    assert_eq!(lit(&bench), []);
    bench.click(C::BatteryEnable);
    bench.run(0.1);
    // the breaker is open, and the signal of the cab waits for its button
    assert!(!lit(&bench).is_empty());
    assert!(bench.cab.panel().is_lit(Lamp::SecurityCabSignal));
    bench.click(C::BatteryDisable);
    bench.run(0.1);
    assert_eq!(lit(&bench), []);
}

#[test]
fn the_lights_of_the_instruments_of_their_kind_are_lit_in_the_cab_it_is_driven_from() {
    let mut bench = Bench::changed(|_, mmd| {
        for cab in [&mut mmd.cabs.front, &mut mmd.cabs.rear].into_iter().flatten() {
            for lamp in &mut cab.lamps {
                if lamp.lamp == Lamp::InstrumentLight {
                    lamp.lamp = Lamp::InstrumentLightA;
                }
            }
        }
    })
    .powered();
    bench.run(0.1);
    assert!(rsz_physics::cab::driving::is_cab_master(bench.state()));
    assert!(bench.cab.panel().is_lit(Lamp::InstrumentLight));
    // the low voltage is still there, but the train is driven from elsewhere
    bench.state_mut().cab.master = false;
    bench.run(0.1);
    assert!(!rsz_physics::cab::driving::is_cab_master(bench.state()));
    assert!(bench.state().electrics.low_voltage.is_available());
    assert!(!bench.cab.panel().is_lit(Lamp::InstrumentLight));
}

#[test]
fn the_ignition_key_turned_by_itself_follows_the_engine_and_never_holds_the_starter() {
    let mut bench = Bench::changed(|fiz, mmd| {
        fiz.engine.kind = EngineKind::DieselEngine;
        add(mmd, Control::IgnitionKey, None);
    });
    // only the cab goes on: the engine is told to run here
    let look = |bench: &mut Bench, runs: bool| {
        bench.state_mut().traction.main.line_breaker.closed = runs;
        for _ in 0..5 {
            let around = Surroundings::default();
            bench.cab.update(&mut bench.rig.fleet, &around, 0.02);
        }
        let held = bench.cab.helpers.main_relay_time > 0.0;
        (bench.target(Control::IgnitionKey), held)
    };
    assert_eq!(look(&mut bench, false), (0.0, false));
    assert_eq!(look(&mut bench, true), (1.0, false));
    // the engine stopped by something else than the button
    assert_eq!(look(&mut bench, false), (0.0, false));
    // turned by the player it stays, whatever the engine does
    assert!(!bench.cab.helpers.key_by_itself);
    let key = bench.cab.panel.place_of(Control::IgnitionKey);
    bench.cab.panel.gauges_mut()[key.expect("the cab has it")].put(1.0);
    for runs in [false, true, false] {
        assert!(look(&mut bench, runs).0 > 0.5 && !bench.cab.helpers.key_by_itself);
    }
}

#[test]
fn a_compressor_started_too_soon_trips_the_converter() {
    let mut bench =
        Bench::changed(|fiz, _| fiz.air.compressor.supply = CompressorSupply::ConverterManual).powered();
    bench.hold(C::LineBreakerClose, 1.0);
    bench.click(C::ConverterEnable);
    bench.click(C::CompressorEnable);
    bench.run(1.0);
    let state = bench.state();
    assert!(
        state.electrics.converter.overloaded,
        "{:?}",
        state.electrics.converter
    );
    assert!(!state.traction.main.line_breaker.closed);
    // with some patience it works
    let mut bench =
        Bench::changed(|fiz, _| fiz.air.compressor.supply = CompressorSupply::ConverterManual).powered();
    bench.hold(C::LineBreakerClose, 1.0);
    bench.click(C::ConverterEnable);
    bench.run(2.0);
    bench.click(C::CompressorEnable);
    bench.run(1.0);
    let state = bench.state();
    assert!(!state.electrics.converter.overloaded && state.traction.main.line_breaker.closed);
    assert!(state.air.supply.compressor.running);
}

#[test]
fn a_locomotive_joined_later_gets_the_switch_of_the_compressor() {
    let mut bench = Bench::train(2, Couplings(255), |fiz, _| {
        fiz.air.compressor.supply = CompressorSupply::ConverterManual;
    })
    .powered();
    bench.hold(C::LineBreakerClose, 1.0);
    bench.click(C::ConverterEnable);
    bench.run(2.0);
    bench.click(C::CompressorEnable);
    bench.run(1.0);
    let other = bench.vehicles[1];
    let is_allowed = |bench: &Bench| bench.rig.state(other).air.supply.compressor.allowed;
    assert!(bench.state().air.supply.compressor.running && is_allowed(&bench));
    // as one which comes to the train now has it
    let state = &mut bench.rig.vehicle_mut(other).state;
    state.air.supply.compressor.allowed = false;
    bench.run(0.1);
    assert!(is_allowed(&bench));
}

#[test]
fn the_receiver_is_tuned_finely_then_quicker() {
    let mut bench = Bench::changed(|_, mmd| {
        for control in [
            Control::FmRadioSwitch,
            Control::FmRadioTuneSwitch,
            Control::FmRadioVolumeSwitch,
        ] {
            add(mmd, control, None);
        }
    });
    let around = Surroundings {
        first_station: Some(100.0),
        ..Surroundings::default()
    };
    bench.cab.update(&mut bench.rig.fleet, &around, 0.01);
    let frequency = |bench: &Bench| bench.cab.receiver().frequency();
    assert!((frequency(&bench) - 100.0).abs() < 0.01);
    bench.hold(C::FmRadioTuneIncrease, 0.2);
    let fine = frequency(&bench) - 100.0;
    assert!(fine > 0.02 && fine < 0.12, "{fine}");
    bench.hold(C::FmRadioTuneIncrease, 10.0);
    assert!(
        (frequency(&bench) - 108.0).abs() < 0.01,
        "it stops at the end of the band"
    );
    bench.click(C::FmRadioToggle);
    assert!(bench.cab.receiver().is_on);
}

#[test]
fn the_distance_counter_runs_with_the_train() {
    let mut bench = Bench::changed(|_, mmd| add(mmd, Control::DistanceCounterSwitch, None));
    bench.click(C::BatteryEnable);
    bench.run(0.1);
    assert_eq!(bench.cab.counted_distance(), None);
    bench.click(C::DistanceCounterActivate);
    bench.cab.add_distance(12.0, &bench.rig.fleet);
    bench.cab.add_distance(3.5, &bench.rig.fleet);
    let counted = bench.cab.counted_distance().unwrap();
    assert!((counted - 15.5).abs() < 1e-3, "{counted}");
}

#[test]
fn hostile_times_are_no_harm() {
    let mut bench = Bench::new().powered();
    for dt in [f64::NAN, f64::INFINITY, -5.0, 0.0, 1e30] {
        bench
            .cab
            .update(&mut bench.rig.fleet, &Surroundings::default(), dt);
    }
    assert!(
        bench
            .cab
            .panel()
            .gauges()
            .iter()
            .all(|gauge| gauge.value().is_finite())
    );
}

#[test]
fn a_cab_which_is_only_listened_to_changes_nothing() {
    let mut bench = Bench::changed(|_, mmd| {
        mmd.cab_sounds
            .insert(CabSound::Buzzer, SoundDef::single("buzzer.wav"));
    })
    .powered();
    let kit = Arc::clone(bench.cab.kit());
    let vehicle = bench.vehicles[0];
    let before = bench.rig.fleet.snapshot();
    let mut heard = Cab::enter(
        &mut bench.rig.fleet,
        vehicle,
        kit,
        Crew::Listener,
        CabSettings::default(),
    )
    .expect("the vehicle is there");
    let calls = |vigilance| Surroundings {
        heard: Some(Heard {
            calls: Calls {
                vigilance,
                ..Calls::default()
            },
            ..Heard::default()
        }),
        ..Surroundings::default()
    };
    for _ in 0..100 {
        heard.update(&mut bench.rig.fleet, &calls(true), 0.02);
    }
    assert!(
        bench.rig.fleet.snapshot() == before,
        "the vehicles are as they were"
    );
    assert!(heard.take_orders().is_empty() && heard.take_requests().is_empty());
    // the devices of the vehicle say nothing here: another machine tells of them
    assert!(heard.noise().loops().contains_key(&CabSound::Buzzer));
    heard.update(&mut bench.rig.fleet, &calls(false), 0.02);
    assert!(!heard.noise().loops().contains_key(&CabSound::Buzzer));
}

#[test]
fn the_etcs_of_a_vehicle_moved_elsewhere_is_heard_by_what_is_told() {
    use rsz_protection::etcs::EtcsCalls;

    let sounds = [CabSound::EtcsInfo, CabSound::EtcsOverspeed, CabSound::EtcsWarning];
    let mut bench = Bench::changed(|fiz, mmd| {
        fiz.control.security.etcs_level2 = true;
        for sound in sounds {
            mmd.cab_sounds.insert(sound, SoundDef::single("etcs.wav"));
        }
    })
    .powered();
    let kit = Arc::clone(bench.cab.kit());
    let mut listener = Cab::enter(
        &mut bench.rig.fleet,
        bench.vehicles[0],
        kit,
        Crew::Listener,
        CabSettings::default(),
    )
    .expect("the vehicle is there");
    let mut hear = |information, overspeed, warning| {
        let around = Surroundings {
            heard: Some(Heard {
                etcs: EtcsCalls {
                    information,
                    overspeed,
                    warning,
                },
                ..Heard::default()
            }),
            ..Surroundings::default()
        };
        let before = listener.noise().cues().count();
        listener.update(&mut bench.rig.fleet, &around, 0.02);
        let cues: Vec<_> = listener
            .noise()
            .cues()
            .since(before)
            .map(|cue| cue.source)
            .collect();
        let goes_on = listener.noise().loops().contains_key(&CabSound::EtcsWarning);
        (cues, goes_on)
    };
    use SoundSource::Cab as Of;
    assert_eq!(hear(7, false, false), (vec![], false), "what was before");
    assert_eq!(hear(8, false, false), (vec![Of(CabSound::EtcsInfo)], false));
    assert_eq!(hear(8, true, false), (vec![Of(CabSound::EtcsOverspeed)], false));
    assert_eq!(hear(8, true, true), (vec![], true));
    assert_eq!(hear(8, false, false), (vec![], false));
}

#[test]
fn the_switch_of_each_wiper_shows_the_one_they_share() {
    use rsz_vehicle_def::fiz::WiperControl;
    for (control, expected) in [
        (WiperControl::Common, [2.0, 2.0]),
        (WiperControl::Single, [0.0, 1.0]),
    ] {
        let mut bench = Bench::changed(|fiz, mmd| {
            fiz.wipers.control = control;
            fiz.wipers.positions = 3;
            for wiper in 0..2 {
                add(mmd, Control::WiperSwitch(wiper), None);
            }
        });
        let wipers = &mut bench.state_mut().cab.wipers;
        wipers.selector = 2;
        wipers.selectors[1] = 1;
        let targets = |bench: &Bench| [0, 1].map(|wiper| bench.target(Control::WiperSwitch(wiper)));
        bench.run(0.1);
        assert_eq!(targets(&bench), expected, "{control:?}");
        // and set up anew, before anything goes on
        let place = bench.cab.place();
        bench.cab.reload(&mut bench.rig.fleet, place);
        assert_eq!(targets(&bench), expected, "{control:?}");
    }
}

#[test]
fn the_air_of_the_drivers_valve_dies_away_unless_it_has_an_end_of_its_own() {
    use rsz_vehicle_def::fiz::HandleKind;
    use rsz_vehicle_def::sound::Choice;

    let air = CabSound::BrakeValveEmergency;
    let with_end = SoundDef {
        end: Some(Choice::One("end.wav".into())),
        ..SoundDef::single("air.wav")
    };
    let of_a_set = SoundDef {
        set: Some(Choice::One("begin.wav|air.wav|end.wav".into())),
        ..SoundDef::default()
    };
    for (definition, fades) in [
        (SoundDef::single("air.wav"), true),
        (with_end, false),
        (of_a_set, false),
    ] {
        let mut bench = Bench::changed(|fiz, mmd| {
            fiz.brakes.handle = HandleKind::FV4a;
            mmd.cab_sounds.insert(air, definition.clone());
        });
        let mut hear = |flow: f64| {
            let around = Surroundings {
                heard: Some(Heard {
                    valve: [0.0, 0.0, flow, 0.0, 0.0],
                    ..Heard::default()
                }),
                ..Surroundings::default()
            };
            bench.cab.update(&mut bench.rig.fleet, &around, 0.05);
            bench.cab.noise().loops().get(&air).map(|own| own.gain)
        };
        assert_eq!(hear(0.0), None, "it doesn't begin by itself");
        assert_eq!(hear(1.0), Some(0.5));
        if !fades {
            assert_eq!(hear(0.0), None);
            continue;
        }
        // to a third or so in a tenth of a second, and then it is gone
        let faded: Vec<f32> = std::iter::from_fn(|| hear(0.0)).take(100).collect();
        assert!((faded[1] - 0.5 * (-1.0_f32).exp()).abs() < 1e-4, "{faded:?}");
        assert_eq!(faded.len(), 7, "{faded:?}");
    }
}
