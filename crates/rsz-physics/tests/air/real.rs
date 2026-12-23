// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_brake_cycle.cpp
//! The brakes of the vehicles the original has in its tests, taken from a real installation: the pipe driven through a whole
//! cycle, as the locomotive of a train would drive it.

use rsz_brakes::{BrakeDelays, DistributorBase, DistributorKind, UniversalButtons};

use crate::train::{Train, assert_near, changed, real};

/// The vehicles whose definitions the original has converted for its tests (tests/unit/data/fiz), but for the road vehicle and
/// the draisine and the like, which have no brake worked by the pipe.
pub const VEHICLES: [&str; 56] = [
    "cd/754_v1/754",
    "cd/810_v2/810",
    "pkp/11xa_v2/93a",
    "pkp/14xa_v1/173a",
    "pkp/168a_v1/168a",
    "pkp/21xm_v1/214ma",
    "pkp/21xm_v1/218ma_a_kd",
    "pkp/3wl_v2/3wl",
    "pkp/430w_v2/430w",
    "pkp/4e_v1/4e",
    "pkp/6dg_v1/6dg",
    "pkp/bdhpumn_v3/bdhpumn",
    "pkp/bhp_v1/bhp-b",
    "pkp/br285_v1/br285",
    "pkp/dr2_v1/dr2",
    "pkp/e186_v2/eu47",
    "pkp/e6act_v2/e6acta",
    "pkp/ed72_v1/5bs-ra",
    "pkp/ed72_v1/5bs-rb",
    "pkp/ed72_v1/6bs-sa",
    "pkp/ed72_v1/6bs-sb",
    "pkp/elf_v1/21we-a",
    "pkp/elf_v1/21we-b",
    "pkp/elf_v1/21we-c",
    "pkp/elf_v1/22wec-a",
    "pkp/en57_v1/5bgaiii_led_spot",
    "pkp/en57_v1/5bgb",
    "pkp/en57_v1/6ba_840",
    "pkp/en57_v1/6bai",
    "pkp/en57akl_v1/akl_ra",
    "pkp/ep05_v2/ep05",
    "pkp/ep09_v2/104e",
    "pkp/et22_v3/201e-rn",
    "pkp/et22_v3/201e-w",
    "pkp/et42_v2/112e-a",
    "pkp/et42_v2/112e-b",
    "pkp/eu04_v1/eu04-01",
    "pkp/ew58_v1/ew58-d",
    "pkp/ew58_v1/ew58-sa",
    "pkp/ew58_v1/ew58-sb",
    "pkp/impuls_v1/31we-a_pr",
    "pkp/impuls_v1/31we-b_pr",
    "pkp/impuls_v1/31we-c_pr",
    "pkp/impuls_v1/31we-d_pr",
    "pkp/sa134_v1/218mc_a",
    "pkp/sm03_v1/sm03",
    "pkp/sm31_v1/411d",
    "pkp/sm40_v1/sm40",
    "pkp/sm42_v1/6d1",
    "pkp/sn61_v2/sn61",
    "pkp/st44_v2/m62-1151",
    "pkp/st45_v2/301dd",
    "pkp/su45_v2/301d",
    "pkp/su46_v2/303d",
    "pkp/tem2_v2/tem2a",
    "pkp/z1_v2/152a",
];

/// Holds the pipe at a pressure for a time. Returns the pressure in the cylinders then.
fn stage(vehicle: &mut Train, pressure: f64, seconds: f64) -> f64 {
    vehicle.hold_pipe(0, pressure);
    vehicle.run(seconds);
    vehicle.cylinder(0)
}

/// Charging, service braking in steps, release, the overcharge which releases quicker, the emergency brake and the charging
/// after it.
fn assert_cycle(name: &str, vehicle: &mut Train) {
    let charge = stage(vehicle, 5.0, 90.0);
    let light = stage(vehicle, 4.6, 20.0);
    let medium = stage(vehicle, 4.2, 20.0);
    let full = stage(vehicle, 3.5, 20.0);
    stage(vehicle, 5.0, 40.0);
    stage(vehicle, 5.4, 15.0);
    stage(vehicle, 5.0, 45.0);
    let emergency = stage(vehicle, 0.0, 15.0);
    stage(vehicle, 5.0, 90.0);
    let told = format!("{name}: {charge} {light} {medium} {full} {emergency}");
    if full <= 0.0 {
        // the draisine, the road vehicle and the catenary car, which have no brake worked by the pipe
        assert_eq!(emergency, 0.0, "{told}");
        return;
    }
    assert!(full > 1.0, "{told}");
    assert!(charge < 0.1, "{told}");
    assert!(light <= medium, "{told}");
    assert!(medium <= full + 0.01, "{told}");
    assert!(emergency > 0.5, "{told}");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_vehicle_goes_through_the_cycle_of_its_brakes() {
    for path in VEHICLES {
        let Some(definition) = changed(path, &[]) else {
            return;
        };
        assert_cycle(path, &mut Train::of(definition));
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_delay_of_a_vehicle_brakes_in_half_a_minute_and_releases_in_one() {
    let settings = [
        BrakeDelays::G,
        BrakeDelays::P,
        BrakeDelays::R,
        BrakeDelays::R | BrakeDelays::M,
        BrakeDelays::G | BrakeDelays::M,
    ];
    let mut tried = 0;
    for path in VEHICLES {
        for setting in settings {
            let Some(definition) = changed(path, &[]) else {
                return;
            };
            let available = definition.brakes.available_delays.contains(setting);
            let mut vehicle = Train::of(definition);
            if !available || vehicle.brakes(0).delay_setting == setting {
                continue;
            }
            vehicle.delay(0, setting);
            stage(&mut vehicle, 5.0, 90.0);
            let full = stage(&mut vehicle, 3.5, 30.0);
            let released = stage(&mut vehicle, 5.0, 60.0);
            assert!(
                full > 1.0 && released < 0.3,
                "{path} {setting:?}: {full} {released}"
            );
            tried += 1;
        }
    }
    println!("{tried} settings");
    assert!(tried > 20);
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_valves_no_vehicle_of_the_game_has_brake_a_wagon() {
    for name in [
        "W_Lu_L",
        "W_Lu_XR",
        "W_Lu_VI",
        "Kg",
        "Kp",
        "Kss",
        "Kkg",
        "Kkp",
        "Kks",
        "Hikp1",
        "Hikss",
        "Hikg1",
        "SW",
        "NESt3",
        "M483",
        "CV1",
        "CV1_L_TR",
        "CV1_R",
        "ESt4-ED",
        "ESt4AL2",
        "no_such_valve",
    ] {
        let changes = [("Brake:", "BrakeValve", name)];
        let Some(definition) = changed("pkp/3wl_v2/3wl", &changes) else {
            return;
        };
        let kind = definition.brakes.distributor;
        let mut wagon = Train::of(definition);
        // some of these names have no model: such a valve does nothing, and the original only records that
        if matches!(kind, DistributorKind::Other | DistributorKind::NoValve) {
            stage(&mut wagon, 5.0, 90.0);
            stage(&mut wagon, 3.5, 20.0);
            assert!(wagon.cylinder(0).is_finite(), "{name}");
            continue;
        }
        stage(&mut wagon, 5.0, 90.0);
        println!("{name} ({kind:?}): {:.3} bar", stage(&mut wagon, 3.5, 20.0));
        assert!(
            (0.0..4.5).contains(&wagon.cylinder(0)),
            "{name}: {}",
            wagon.cylinder(0)
        );
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_rapid_setting_gives_more_at_speed_and_the_releaser_lets_it_out() {
    // the pressure of a full service application over 100 km/h, and whether the button of the releaser lets it out
    let cases = [
        ("z1_v2/152a", BrakeDelays::R, 3.78, false),
        ("z1_v2/152a", BrakeDelays::P, 2.70, false),
        ("4e_v1/4e", BrakeDelays::R, 5.79, true),
        ("4e_v1/4e", BrakeDelays::P, 3.68, true),
    ];
    for (path, setting, service, releases) in cases {
        let Some(definition) = real(path) else { return };
        let mut vehicle = Train::running(definition, 160.0);
        vehicle.release_hand_brake(0);
        vehicle.delay(0, setting);
        stage(&mut vehicle, 5.0, 60.0);
        stage(&mut vehicle, 3.5, 10.0);
        assert!(vehicle.speed(0) > 100.0);
        assert_near(vehicle.cylinder(0), service, 0.01);

        let set = |vehicle: &mut Train, change: &dyn Fn(&mut DistributorBase)| {
            change(vehicle.vehicle_mut(0).state.air.brakes.distributor.base_mut());
        };
        set(&mut vehicle, &|base| base.set_anti_slip(true, true));
        vehicle.run(2.0);
        set(&mut vehicle, &|base| base.set_anti_slip(false, false));
        vehicle.run(3.0);
        set(&mut vehicle, &|base| base.buttons = UniversalButtons::RELEASE);
        vehicle.run(3.0);
        set(&mut vehicle, &|base| base.buttons = UniversalButtons::NONE);
        assert_eq!(vehicle.cylinder(0) < 1.0, releases, "{path} {setting:?}");
        // for good, with the pipe still at the full service application
        vehicle.run(40.0);
        assert_eq!(vehicle.cylinder(0) < 0.1, releases, "{path} {setting:?}");
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_material_of_the_shoes_slows_a_wagon_down() {
    for material in [
        "P10-Bg",
        "P10-Bgu",
        "FR513",
        "FR510",
        "Cosid",
        "P10yBg",
        "P10yBgu",
        "Disk1",
        "Disk1+Mg",
        "Disk2",
        "no_such_material",
    ] {
        let changes = [("Brake:", "BM", material)];
        let Some(definition) = changed("pkp/3wl_v2/3wl", &changes) else {
            return;
        };
        let mut wagon = Train::running(definition, 100.0);
        wagon.release_hand_brake(0);
        stage(&mut wagon, 5.0, 30.0);
        let speed = wagon.speed(0);
        stage(&mut wagon, 3.5, 20.0);
        assert!(
            wagon.speed(0) < speed - 10.0,
            "{material}: {speed}, then {}",
            wagon.speed(0)
        );
        assert!(wagon.force(0) > 0.0);
        stage(&mut wagon, 0.0, 60.0);
        assert!(wagon.speed(0) < 1.0, "{material}: {}", wagon.speed(0));
    }
}
