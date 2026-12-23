// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_cab.cpp, tests/unit/test_horn.cpp, tests/unit/test_radio.cpp, tests/unit/test_vigilance_standstill.cpp, tests/unit/test_atp.cpp, tests/unit/test_odometer.cpp
//! The cab: switched on by itself, its horns, its mirrors, its radio, the devices which watch the driver, the odometer. The
//! devices alone have their tests in `rsz_protection`.

use std::io;
use std::sync::Arc;

use rsz_physics::cab::driving::{HORN_MIN_PRESSURE, horns_supplied, mirrors_fold};
use rsz_physics::cab::state::{Odometer, OdometerSource};
use rsz_physics::types::{CabActions, Horns, Scope};
use rsz_physics::{VehicleCommand as C, VehicleDefinition};
use rsz_protection::{CellContent, SecuritySystem, Telegram};
use rsz_text::{Diagnostics, FileBytes, Files};
use rsz_vehicle_def::fiz::{Couplings, HornSupply, read_fiz};

use crate::common::start_diesel;
use crate::driven::Driven;
use crate::train::{FULL_COUPLING, Text, Train, assert_near, changed, real};

const ALL_HORNS: Horns = Horns(7);

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_cab_goes_on_by_itself_where_the_vehicle_allows_it() {
    for (word, allowed) in [("No", false), ("Yes", true)] {
        let changes = [("Cntrl.", "AutomaticCabActivation", word)];
        let Some(definition) = changed("pkp/4e_v1/4e", &changes) else {
            return;
        };
        let mut train = Train::new();
        train.add(definition, 1, Couplings::default(), 0.0);
        train.command(
            0,
            C::BatterySwitch {
                on: true,
                scope: Scope::Consist,
            },
        );
        assert_eq!(
            train.command(0, C::CabActivisationAuto { enforce: false }),
            allowed
        );
        assert_eq!(train.state(0).cab.active != 0, allowed);
        assert_eq!(
            train.command(0, C::CabDeactivisationAuto { enforce: false }),
            allowed
        );
        assert_eq!(train.state(0).cab.active, 0);
    }
}

#[test]
fn the_mirrors_fold_by_the_speed_the_switch_and_an_inactive_cab() {
    let train = Train::of(Text::wagon().read());
    let definition = train.vehicle(0).definition();
    let mut state = train.state(0).clone();
    assert_eq!(definition.fiz.mirrors.close_velocity, 5.0);
    let others = CabActions(0xff).without(CabActions::MIRRORS);
    for actions in [CabActions::NONE, CabActions::MIRRORS, others, CabActions(0xff)] {
        for cab in [0, 1, -1] {
            for (speed, forbidden) in [(5.0, false), (5.0, true), (5.1, false), (5.1, true)] {
                state.cab.inactive_actions = actions;
                state.cab.active = cab;
                state.body.speed = speed;
                state.cab.mirrors_forbidden = forbidden;
                let inactive = cab == 0 && actions.has(CabActions::MIRRORS);
                assert_eq!(
                    mirrors_fold(definition, &state),
                    speed > 5.0 || forbidden || inactive
                );
            }
        }
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_mirrors_of_a_deactivated_cab_fold_where_the_definition_says_so() {
    // the flags of the original's own copies of the two; those of an installation change with its releases
    for (path, flags, folds) in [("impuls_v1/31we-a_pr", 239, true), ("elf_v1/22wec-a", 9, false)] {
        let changes = [("Cntrl.", "InactiveCabFlag", &*flags.to_string())];
        let Some(definition) = changed(&format!("pkp/{path}"), &changes) else {
            return;
        };
        let mut train = Train::new();
        train.add(definition, 1, Couplings::default(), 0.0);
        let folded = |train: &Train| mirrors_fold(train.vehicle(0).definition(), train.state(0));
        assert!(train.command(0, C::CabActivisation { enforce: false }), "{path}");
        assert_eq!(train.state(0).cab.active, 1);
        assert!(!folded(&train));
        assert!(train.command(0, C::CabDeactivisation { enforce: false }));
        assert_eq!(train.state(0).cab.active, 0);
        assert_eq!(folded(&train), folds, "{path}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_command_works_in_the_vehicle_which_has_the_equipment() {
    // the cab is in the trailer and the motors are in the motor car
    let (Some(trailer), Some(motor)) = (real("ed72_v1/5bs-ra"), real("ed72_v1/6bs-sa")) else {
        return;
    };
    let mut unit = Train::new();
    unit.add(trailer, 1, Couplings::default(), 0.0);
    unit.add(motor, 0, FULL_COUPLING, 0.0);
    let state = &mut unit.vehicle_mut(1).state;
    state.cab.active = 1;
    state.controllers.direction = 1;
    assert!(unit.command(1, C::IncMainCtrl { speed: 1 }));
    assert!(unit.state(1).controllers.main > 0);
    assert_eq!(unit.state(0).controllers.main, 0);
    // a vehicle without a compressor doesn't take the command passed on to it
    unit.command(
        0,
        C::CompressorSwitch {
            on: true,
            scope: Scope::Consist,
        },
    );
    assert!(unit.air(0).supply.compressor.allowed);
    assert!(!unit.air(1).supply.compressor.allowed);
    // the alarm chain isn't passed on at all
    assert!(unit.command(0, C::AlarmChainSwitch { on: true }));
    assert!(unit.brakes(0).alarm_chain);
    assert!(!unit.brakes(1).alarm_chain);
}

/// The wagon with a main reservoir of its own.
fn horn_wagon() -> Text {
    Text::wagon()
        .set("Brake:", "Vv", 1.0)
        .set("Brake:", "MinCP", 6.5)
        .set("Brake:", "MaxCP", 8.0)
}

/// The horns which sound of a vehicle with this in its main reservoir and its main pipe \[bar\] and these voltages.
fn sounding(
    definition: &Arc<VehicleDefinition>,
    reservoir: f64,
    pipe: f64,
    v24: bool,
    v110: bool,
    asked: Horns,
) -> Horns {
    let mut state = Train::of(definition.clone()).state(0).clone();
    state.air.supply.main_reservoir_pressure = reservoir;
    state.air.main_pipe.pressure = pipe;
    state.electrics.low_voltage.power_24v = v24;
    state.electrics.low_voltage.power_110v = v110;
    horns_supplied(definition, &state, asked)
}

#[test]
fn a_pneumatic_horn_sounds_on_the_air_of_the_main_reservoir_only() {
    let wagon = horn_wagon().read();
    assert_eq!(wagon.fiz.control.horn, HornSupply::Pneumatic);
    assert_eq!(sounding(&wagon, 6.5, 0.0, false, false, ALL_HORNS), ALL_HORNS);
    assert_eq!(sounding(&wagon, 0.0, 5.0, true, true, ALL_HORNS), Horns::NONE);
    // from the threshold up
    assert_eq!(
        sounding(&wagon, HORN_MIN_PRESSURE, 0.0, false, false, Horns::LOW),
        Horns::LOW
    );
    assert_eq!(
        sounding(&wagon, HORN_MIN_PRESSURE - 0.01, 0.0, false, false, Horns::LOW),
        Horns::NONE
    );
}

#[test]
fn a_vehicle_without_a_main_reservoir_takes_the_air_from_the_main_pipe() {
    let wagon = Text::wagon().read();
    assert_eq!(wagon.fiz.air.main_reservoir_volume, 0.0);
    assert_eq!(sounding(&wagon, 0.0, 5.0, false, false, Horns::LOW), Horns::LOW);
    assert_eq!(sounding(&wagon, 0.0, 0.0, false, false, Horns::LOW), Horns::NONE);
    // one without any air, a road vehicle say, sounds as before
    let road = Text::wagon().set("BuffCoupl.", "AllowedFlag", 3).read();
    assert_eq!(sounding(&road, 0.0, 0.0, false, false, ALL_HORNS), ALL_HORNS);
}

#[test]
fn an_electric_horn_sounds_on_the_low_voltage() {
    let wagon = horn_wagon().set("Cntrl.", "HornType", "Electric").read();
    // the third horn follows the others unless told otherwise
    assert_eq!(wagon.fiz.control.horn3, HornSupply::Electric);
    assert_eq!(sounding(&wagon, 0.0, 0.0, true, false, ALL_HORNS), ALL_HORNS);
    assert_eq!(sounding(&wagon, 0.0, 0.0, false, true, Horns::HIGH), Horns::HIGH);
    assert_eq!(sounding(&wagon, 6.5, 5.0, false, false, ALL_HORNS), Horns::NONE);
}

#[test]
fn the_third_horn_can_have_a_supply_of_its_own() {
    let wagon = horn_wagon().set("Cntrl.", "Horn3Type", "Electric").read();
    assert_eq!(
        (wagon.fiz.control.horn, wagon.fiz.control.horn3),
        (HornSupply::Pneumatic, HornSupply::Electric)
    );
    assert_eq!(sounding(&wagon, 0.0, 0.0, true, false, ALL_HORNS), Horns::THIRD);
    assert_eq!(
        sounding(&wagon, 6.5, 0.0, false, false, ALL_HORNS),
        Horns::LOW.with(Horns::HIGH)
    );
}

fn devices(train: &Train) -> &SecuritySystem {
    &train.state(0).security.protection.security
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn opening_the_fuse_of_the_radio_at_a_standstill_resets_the_radio_stop() {
    let Some(definition) = real("4e_v1/4e") else {
        return;
    };
    let mut train = Train::of(definition);
    assert!(train.state(0).cab.radio_fuse);
    train.vehicle_mut(0).state.electrics.low_voltage.battery_on = true;
    train.command(0, C::SetRadio { on: true });
    assert!(train.command(0, C::RadiostopSwitch { on: true }));
    let called = |train: &Train| train.state(0).security.protection.radio_stop_state().is_braking();
    train.step();
    assert!(called(&train));
    train.command(0, C::SetRadioFuse { on: false });
    train.step();
    assert!(!called(&train));
}

/// The SM31 of its book, whose vigilance device resets itself while it stands or goes slowly in neutral, if asked to.
fn sm31(standing: bool, heavy: bool) -> Arc<VehicleDefinition> {
    struct One(String);
    impl Files for One {
        fn open(&self, _path: &str) -> io::Result<FileBytes> {
            Ok(FileBytes::new(self.0.clone().into_bytes()))
        }
    }
    let mut text = include_str!("../../src/diesel/fixtures/sm31_book.fiz").to_owned();
    if standing {
        text = text.replace("Security:", "Security: StandAwareDelay=15 StandMaxSpeed=30");
    }
    if heavy {
        text = text.replace("M=116400", "M=5000000");
    }
    let fiz = read_fiz(&One(text), "test/", "sm31.fiz", &Diagnostics::default()).unwrap();
    VehicleDefinition::new("sm31", fiz).unwrap()
}

/// Started up at a speed \[km/h\], the reverser in neutral or forward.
fn ready(definition: Arc<VehicleDefinition>, speed: f64, forward: bool) -> Driven {
    let mut driven = Driven::alone(definition.clone());
    driven.train = Train::new();
    driven.train.add(definition, 1, FULL_COUPLING, speed);
    start_diesel(&mut driven.train, 0);
    for _ in 0..3 {
        if driven.train.state(0).controllers.direction > 0 {
            driven.cab(C::DirectionBackward);
        }
    }
    for _ in 0..3 {
        if forward && driven.train.state(0).controllers.direction <= 0 {
            driven.cab(C::DirectionForward);
        }
    }
    assert_eq!(driven.train.state(0).controllers.direction, i32::from(forward));
    driven.cab(C::SecuritySystemReset);
    driven
}

/// Whether the vigilance device alarms in so many seconds, nobody answering it.
fn alarms(driven: &mut Driven, seconds: u32) -> bool {
    (0..seconds).any(|_| {
        driven.train.run(1.0);
        devices(&driven.train).is_vigilance_blinking()
    })
}

#[test]
fn in_neutral_rolling_slowly_the_vigilance_device_resets_itself() {
    assert!(!alarms(&mut ready(sm31(true, false), 10.0, false), 120));
    // but not going forward, nor fast, nor without the keys
    assert!(alarms(&mut ready(sm31(true, false), 10.0, true), 70));
    assert!(alarms(&mut ready(sm31(false, false), 10.0, false), 70));
    let mut fast = ready(sm31(true, true), 50.0, false);
    assert!(fast.train.speed(0) > 30.0);
    assert!(alarms(&mut fast, 70));
}

#[test]
fn standing_the_vigilance_device_doesnt_alarm() {
    // the time counts over the least speed only
    assert!(!alarms(&mut ready(sm31(true, false), 0.0, true), 70));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_train_with_nobody_answering_is_stopped() {
    let Some(mut driven) = Driven::ready(&["4e_v1/4e"], 0.0) else {
        return;
    };
    driven.full_power();
    driven.drive(10);
    assert!(!devices(&driven.train).is_beeping());
    let (mut blinked, mut beeped) = (false, false);
    for _ in 0..120 {
        driven.train.run(1.0);
        blinked |= devices(&driven.train).is_vigilance_blinking();
        beeped |= devices(&driven.train).is_beeping();
    }
    assert!(blinked && beeped);
    assert!(!devices(&driven.train).is_cab_signal_beeping());
    assert!(driven.train.pipe(0) < 1.0);
    assert!(devices(&driven.train).config().radio_stop);
}

/// The SM42 going in its shunting mode with its first notch, its vigilance device off in it or not.
fn shunting(off: &str) -> Option<Driven> {
    let definition = changed("pkp/sm42_v1/6d1", &[("Security:", "AwareOffInShuntMode", off)])?;
    let mut driven = Driven::alone(definition);
    start_diesel(&mut driven.train, 0);
    driven.release_brakes();
    driven.drive(60);
    driven.forward();
    assert!(driven.cab(C::CurrentSwitch { on: true }));
    assert!(driven.train.state(0).controllers.shunt_mode);
    driven.cab(C::SetAnPos { position: 0.3 });
    driven.cab(C::IncMainCtrl { speed: 1 });
    Some(driven)
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_shunting_mode_switches_the_vigilance_device_off_where_the_definition_says_so() {
    let Some(mut driven) = shunting("Yes") else { return };
    let mut blinked = false;
    for _ in 0..120 {
        driven.train.run(1.0);
        blinked |= devices(&driven.train).is_blinking();
    }
    assert!(driven.train.speed(0) > 1.0);
    assert!(!blinked);
    assert!(driven.train.pipe(0) > 3.5);
    // it alerts again once the mode is off
    for _ in 0..20 {
        driven.cab(C::DecMainCtrl { speed: 1 });
    }
    driven.cab(C::SetAnPos { position: 0.0 });
    assert!(driven.cab(C::CurrentSwitch { on: false }));
    driven.cab(C::IncMainCtrl { speed: 1 });
    assert!(alarms(&mut driven, 120));

    let Some(mut driven) = shunting("No") else { return };
    let alarmed = (0..120).fold(false, |alarmed, _| {
        driven.train.run(1.0);
        alarmed | devices(&driven.train).is_vigilance_blinking()
    });
    assert!(alarmed);
    assert!(driven.train.state(0).controllers.shunt_mode);
    assert!(driven.train.pipe(0) < 1.0);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_alarm_already_on_isnt_cleared_by_the_shunting_mode() {
    let changes = [("Security:", "AwareOffInShuntMode", "Yes")];
    let Some(definition) = changed("pkp/sm42_v1/6d1", &changes) else {
        return;
    };
    let mut driven = Driven::alone(definition);
    start_diesel(&mut driven.train, 0);
    driven.release_brakes();
    driven.forward();
    driven.drive(20);
    driven.cab(C::IncMainCtrl { speed: 1 });
    // the device counts only on the move, which takes a while on the first notch
    assert!(alarms(&mut driven, 300));
    assert!(!devices(&driven.train).is_braking());
    for _ in 0..20 {
        driven.cab(C::DecMainCtrl { speed: 1 });
    }
    assert!(driven.cab(C::CurrentSwitch { on: true }));
    assert!(driven.train.state(0).controllers.shunt_mode);
    // it goes on to the emergency braking until the driver answers it
    driven.train.run(15.0);
    let alarm = devices(&driven.train);
    assert!(alarm.is_vigilance_blinking() && alarm.is_beeping() && alarm.is_braking());
    assert!(driven.train.pipe(0) < 1.0);
    driven.cab(C::SecuritySystemReset);
    driven.train.run(1.0);
    assert!(!devices(&driven.train).is_blinking());
    assert!(!devices(&driven.train).is_braking());
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_point_on_the_track_sets_off_the_cab_signal_of_a_vehicle_with_one() {
    let Some(mut driven) = Driven::new(&["4e_v1/4e"], 0.0) else {
        return;
    };
    driven.start_up();
    let atp = &driven.train.state(0).security.protection.atp;
    assert!(atp.is_equipped());
    assert!(!atp.demand().emergency_brake);
    driven.cab(C::SecuritySystemReset);
    driven.train.run(1.0);
    assert!(!devices(&driven.train).is_cab_signal_lit());

    assert!(driven.cab(C::AtpRead(Box::new(Telegram::shp()))));
    driven.train.run(1.0);
    assert!(devices(&driven.train).is_cab_signal_lit());
    // answered as any cab signal
    driven.train.turn(0, |turn| {
        turn.state_mut().security.protection.security.reset_cab_signal()
    });
    driven.train.run(1.0);
    assert!(!devices(&driven.train).is_cab_signal_lit());
    // nothing of the train protection brakes by itself
    assert!(
        !driven
            .train
            .state(0)
            .security
            .protection
            .atp
            .demand()
            .emergency_brake
    );

    let changes = [("Security:", "AwareSystem", "Active")];
    let Some(alerter) = changed("pkp/4e_v1/4e", &changes) else {
        return;
    };
    let mut alerter = Train::of(alerter);
    assert!(!alerter.state(0).security.protection.atp.is_equipped());
    assert!(!alerter.command(0, C::AtpRead(Box::new(Telegram::shp()))));
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_point_switched_off_or_hidden_by_the_text_of_its_cell_isnt_read() {
    let Some(definition) = real("4e_v1/4e") else {
        return;
    };
    let mut train = Train::of(definition);
    for (text, read) in [("Off", false), ("none", true), ("hide", false)] {
        let mut telegram = Telegram::shp();
        telegram.cell = Some(CellContent {
            text: text.to_owned(),
            ..CellContent::default()
        });
        assert_eq!(train.command(0, C::AtpRead(Box::new(telegram))), read, "{text}");
    }
}

#[test]
fn the_odometer_counts_the_distance_either_way() {
    for speed in [40.0, -40.0] {
        let mut train = Train::running(Text::wagon().read(), speed);
        let odometer = Odometer {
            km: 123_456.0,
            start: 123_456.0,
            source: OdometerSource::Saved,
            ..Odometer::default()
        };
        train.command(0, C::SetOdometer(Box::new(odometer)));
        train.run(10.0);
        let state = train.state(0);
        assert!(state.body.distance > 0.05);
        assert_near(state.cab.odometer.km - 123_456.0, state.body.distance, 1.2e-5);
        assert_eq!(state.cab.odometer.start, 123_456.0);
        assert!(state.cab.odometer.moved());
    }
}
