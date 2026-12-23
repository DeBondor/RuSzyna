// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_brake_setting.cpp, tests/unit/test_brake_setting_choose_characterisation.cpp
//! The cases of the original, but for the one of R+Mg, which is of the valves.

use rsz_brakes::BrakeDelays;
use rsz_vehicle_def::fiz;

use super::*;
use crate::testing::{Yard, track};

const G: BrakeDelays = BrakeDelays::G;
const P: BrakeDelays = BrakeDelays::P;
const R: BrakeDelays = BrakeDelays::R;
const M: BrakeDelays = BrakeDelays::M;

fn vehicle(delays: BrakeDelays, powered: bool, length: f64, tonnes: f64) -> Vehicle {
    Vehicle {
        delays,
        powered,
        length,
        mass: tonnes * 1000.0,
        cut_out: false,
        driven: false,
        hauled: false,
    }
}

fn locomotive(delays: BrakeDelays) -> Vehicle {
    vehicle(delays, true, 17.0, 80.0)
}

fn dead(delays: BrakeDelays) -> Vehicle {
    Vehicle {
        hauled: true,
        ..locomotive(delays)
    }
}

fn wagon(length: f64, tonnes: f64) -> Vehicle {
    vehicle(G | P, false, length, tonnes)
}

fn car(delays: BrakeDelays) -> Vehicle {
    vehicle(delays, false, 24.5, 45.0)
}

fn train(first: Vehicle, count: usize, wagon: Vehicle) -> Vec<Vehicle> {
    let mut train = vec![first];
    train.extend(std::iter::repeat_n(wagon, count));
    train
}

fn usual() -> Vehicle {
    locomotive(G | P | R)
}

/// The settings chosen, 0 for one left as it is and -1 for a brake cut out, as the original counts them.
fn numbers(choices: &[Choice]) -> Vec<i32> {
    let number = |choice: &Choice| match choice {
        Choice::Keep => 0,
        Choice::Set(setting) => i32::from(setting.bits()),
        Choice::CutOut => -1,
    };
    choices.iter().map(number).collect()
}

fn chosen(train: &[Vehicle]) -> Vec<Choice> {
    choose(train, true)
}

const ON_G: Choice = Choice::Set(G);
const ON_P: Choice = Choice::Set(P);
const ON_R: Choice = Choice::Set(R);

#[test]
fn a_goods_train_runs_on_p_up_to_500_m_and_1300_t() {
    for (length, tonnes, setting) in [
        (20.0, 52.0, TrainSetting::FreightGp),
        (20.04, 52.0, TrainSetting::FreightG),
        (20.0, 52.04, TrainSetting::FreightG),
    ] {
        let train = train(usual(), 25, wagon(length, tonnes));
        assert_eq!(TrainSetting::by_rules(&train), setting);
    }
}

#[test]
fn the_locomotives_dont_count_into_the_length_and_the_mass() {
    let mut train = train(usual(), 20, wagon(15.0, 30.0));
    train.insert(0, usual());
    assert_eq!(TrainSetting::by_rules(&train), TrainSetting::FreightP);
    let choices = chosen(&train);
    assert_eq!(choices[..2], [ON_G, ON_G]);
    assert!(choices[2..].iter().all(|choice| *choice == ON_P));
    train.push(wagon(15.0, 30.0));
    assert_eq!(TrainSetting::by_rules(&train), TrainSetting::FreightGp);
}

#[test]
fn the_locomotive_and_the_first_five_wagons_are_on_g() {
    let mut train = train(usual(), 12, wagon(15.0, 60.0));
    for (place, choice) in chosen(&train).into_iter().enumerate() {
        assert_eq!(choice, if place <= 5 { ON_G } else { ON_P }, "{place}");
    }
    // a locomotive in the middle doesn't put five more there, as it did before
    train.insert(9, usual());
    train.extend([wagon(15.0, 60.0); 4]);
    let choices = chosen(&train);
    assert_eq!(
        [choices[1], choices[5], choices[6], choices[9], choices[10]],
        [ON_G, ON_G, ON_P, ON_G, ON_P]
    );
    let before = choose_as_before(&train);
    assert_eq!([before[10], before[14], before[15]], [ON_G, ON_G, ON_P]);
}

#[test]
fn a_car_without_g_is_cut_out_in_a_train_on_g_and_not_in_shunting() {
    let mut train = train(usual(), 30, wagon(15.0, 80.0));
    train.extend([car(P), car(P | R)]);
    let last_two = |choices: Vec<Choice>| {
        assert!(choices[..31].iter().all(|choice| *choice == ON_G));
        [choices[31], choices[32]]
    };
    assert_eq!(last_two(chosen(&train)), [Choice::CutOut; 2]);
    assert_eq!(last_two(choose(&train, false)), [ON_P; 2]);
    assert_eq!(last_two(choose_as_before(&train)), [ON_P; 2]);
}

#[test]
fn a_locomotive_and_the_vehicle_driven_from_keep_a_brake() {
    let mut train = train(locomotive(P | R), 30, wagon(15.0, 80.0));
    train.push(dead(P | R));
    train.push(vehicle(BrakeDelays::NONE, false, 20.0, 40.0));
    let choices = chosen(&train);
    assert_eq!([choices[0], choices[31], choices[32]], [ON_P, ON_P, Choice::Keep]);
    train[0] = Vehicle {
        driven: true,
        ..car(P | R)
    };
    train[32] = usual();
    let choices = chosen(&train);
    assert_eq!([choices[0], choices[32]], [ON_P, ON_G]);
}

#[test]
fn a_vehicle_without_g_among_the_first_five_brakes_on_p() {
    let mut train = train(usual(), 2, wagon(15.0, 60.0));
    train.push(car(P | R));
    train.extend([wagon(15.0, 60.0); 8]);
    train.push(car(P | R));
    assert_eq!(TrainSetting::by_rules(&train), TrainSetting::FreightGp);
    let choices = chosen(&train);
    assert_eq!(
        [choices[2], choices[3], choices[4], choices[6], choices[11]],
        [ON_G, ON_P, ON_G, ON_P, ON_P]
    );
}

#[test]
fn a_car_with_its_brake_cut_out_counts_as_one_on_p() {
    let mut passengers = train(usual(), 5, car(P | R));
    passengers.extend([car(P); 3]);
    assert_eq!(TrainSetting::by_rules(&passengers), TrainSetting::PassengerR);
    passengers[1].cut_out = true;
    assert_eq!(TrainSetting::by_rules(&passengers), TrainSetting::PassengerP);
    passengers.pop();
    assert_eq!(TrainSetting::by_rules(&passengers), TrainSetting::PassengerR);
    let mut goods = train(usual(), 4, wagon(15.0, 80.0));
    goods.push(Vehicle {
        cut_out: true,
        ..car(P | R)
    });
    assert_eq!(TrainSetting::by_rules(&goods), TrainSetting::FreightP);
}

#[test]
fn a_vehicle_without_the_setting_gets_the_other_one() {
    let mut train = train(usual(), 4, wagon(15.0, 20.0));
    train.push(vehicle(G, false, 15.0, 20.0));
    assert_eq!(chosen(&train)[5], ON_G);
    train.push(vehicle(R, false, 15.0, 20.0));
    assert_eq!(chosen(&train)[6], Choice::Keep);
}

#[test]
fn a_train_on_r_has_at_most_three_cars_on_p() {
    let mut train = train(usual(), 4, car(P | R));
    train.extend([car(P); 3]);
    let choices = chosen(&train);
    assert_eq!([choices[0], choices[1], choices[7]], [ON_R, ON_R, ON_P]);
    train.push(car(P));
    assert!(chosen(&train).iter().all(|choice| *choice == ON_P));
    assert_eq!(choose_as_before(&train)[1], ON_R);
    train.extend([car(P | R); 6]);
    assert_eq!(TrainSetting::by_rules(&train), TrainSetting::PassengerP);
    let mut train = self::train(usual(), 6, car(P | R));
    train.push(wagon(15.0, 80.0));
    assert_eq!(TrainSetting::by_rules(&train), TrainSetting::PassengerR);
    assert_eq!(chosen(&train)[7], ON_P);
}

#[test]
fn the_magnetic_brake_and_light_engines() {
    let mut train = train(locomotive(G | P | R | M), 3, car(P | R | M));
    train.push(car(P | R));
    let choices = chosen(&train);
    assert_eq!(
        [choices[0], choices[1], choices[4]],
        [ON_R, Choice::Set(R | M), ON_R]
    );
    for second in [locomotive(G | P), dead(G | P)] {
        let light = [usual(), second];
        assert_eq!(TrainSetting::by_rules(&light), TrainSetting::LightEngine);
        assert_eq!(chosen(&light), [ON_R, ON_P]);
    }
}

#[test]
fn the_releases_before_counted_the_locomotives_in() {
    let mut working = train(usual(), 20, wagon(15.0, 30.0));
    assert_eq!(chosen(&working)[1], ON_P);
    let before = choose_as_before(&working);
    assert_eq!([before[1], before[6]], [ON_G, ON_P]);
    // and didn't tell a dead one from a working one
    working.insert(1, usual());
    let mut hauled = working.clone();
    hauled[1] = dead(G | P | R);
    assert_eq!(choose_as_before(&working), choose_as_before(&hauled));
}

#[test]
fn a_locomotive_hauled_dead_counts_but_is_no_wagon() {
    let mut heavy = train(usual(), 24, wagon(20.0, 52.0));
    assert_eq!(TrainSetting::by_rules(&heavy), TrainSetting::FreightGp);
    heavy.push(dead(G | P | R));
    assert_eq!(TrainSetting::by_rules(&heavy), TrainSetting::FreightG);
    let choices = chosen(&heavy);
    assert_eq!([choices[0], choices[25]], [ON_G, ON_G]);
    heavy[25] = usual();
    assert_eq!(TrainSetting::by_rules(&heavy), TrainSetting::FreightGp);
    // not one of the first five
    let mut light = train(usual(), 20, wagon(15.0, 30.0));
    light.insert(1, dead(G | P | R));
    for (place, choice) in chosen(&light).into_iter().enumerate() {
        assert_eq!(choice, if place <= 6 { ON_G } else { ON_P }, "{place}");
    }
    light[1] = usual();
    assert_eq!(TrainSetting::by_rules(&light), TrainSetting::FreightP);
}

#[test]
fn every_short_train_of_eleven_kinds_of_vehicles_as_the_original_sets_it() {
    let of = |delays, powered, cut_out, driven, hauled| Vehicle {
        delays,
        powered,
        length: 0.0,
        mass: 0.0,
        cut_out,
        driven,
        hauled,
    };
    let kinds = [
        of(G | P | R, true, false, false, false),
        of(G | P, true, false, true, false),
        of(G | P, true, false, false, true),
        of(G, false, false, false, false),
        of(P, false, false, false, false),
        of(G | P, false, false, false, false),
        of(P | R, false, false, false, false),
        of(P | R | M, false, false, false, false),
        of(P | R, false, true, false, false),
        of(BrakeDelays::NONE, false, false, false, false),
        of(P, false, false, true, false),
    ];
    let (mut hash, mut cases) = (14_695_981_039_346_656_037_u64, 0);
    let mut run = |picks: &[usize]| {
        for (length, mass) in [
            (14.0, 20_000.0),
            (22.0, 40_000.0),
            (26.0, 95_000.0),
            (90.0, 160_000.0),
            (160.0, 330_000.0),
        ] {
            let sized = |pick: &usize| Vehicle {
                length,
                mass,
                ..kinds[*pick]
            };
            let train: Vec<Vehicle> = picks.iter().map(sized).collect();
            for as_train in [true, false] {
                let mut all = numbers(&choose(&train, as_train));
                all.push(TrainSetting::by_rules(&train) as i32);
                for number in all {
                    hash = (hash ^ i64::from(number) as u64).wrapping_mul(1_099_511_628_211);
                }
                cases += 1;
            }
        }
    };
    let count = kinds.len();
    run(&[]);
    for first in 0..count {
        for second in 0..=count {
            for third in 0..=count {
                for fourth in 0..=count {
                    let mut picks = vec![first];
                    picks.extend([second, third, fourth].into_iter().filter(|more| *more < count));
                    run(&picks);
                }
            }
        }
    }
    assert_eq!((cases, hash), (190_090, 0x86a8_7fe9_472c_b251));
}

/// Cars with P and R, and a goods wagon with G and P, at the end of a heavy train on G.
struct Bench {
    yard: Yard,
    driver: VehicleId,
}

fn bench(kinds: &[fiz::BrakeDelays]) -> (Bench, Vec<VehicleId>) {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let driver = yard.put("d", "line", 900.0, |_| {});
    yard.man(driver, false);
    let put = |(number, delays): (usize, &fiz::BrakeDelays)| {
        yard.put(
            &format!("c{number}"),
            "line",
            800.0 - 30.0 * number as f64,
            |fiz| {
                let brakes = &mut fiz.brakes;
                brakes.system = fiz::BrakeSystem::Pneumatic;
                brakes.distributor = fiz::DistributorKind::KE;
                brakes.subsystem = fiz::BrakeSubsystem::KE;
                brakes.available_delays = *delays;
            },
        )
    };
    let ids = kinds.iter().enumerate().map(put).collect();
    (Bench { yard, driver }, ids)
}

impl Bench {
    /// The inspector looks at the train. Whether he left something for later.
    fn inspect(&mut self, ids: &[VehicleId], as_train: bool, standstill: bool) -> (Vec<Choice>, bool) {
        self.look(train(usual(), 30, wagon(15.0, 80.0)), ids, as_train, standstill)
    }

    fn look(
        &mut self,
        mut train: Vec<Vehicle>,
        ids: &[VehicleId],
        as_train: bool,
        standstill: bool,
    ) -> (Vec<Choice>, bool) {
        self.yard.with(self.driver, |_, scene| {
            let ours = ids.iter().map(|id| {
                let body = scene.body(*id).expect("there");
                describe(&body, false, true)
            });
            train.extend(ours);
            let mut choices = choose(&train, as_train);
            let choices = choices.split_off(choices.len() - ids.len());
            let mut left = false;
            for (id, choice) in ids.iter().zip(&choices) {
                left |= apply(scene, *id, *choice, standstill);
            }
            (choices, left)
        })
    }

    fn state(&self, id: VehicleId) -> (bool, bool, BrakeDelays) {
        let vehicle = self.yard.vehicles.fleet().vehicle(id).expect("there");
        let brakes = &vehicle.state.air.brakes;
        (
            is_cut_out(&Body::from(vehicle)),
            brakes.cut_out_by_inspector,
            brakes.delay_setting,
        )
    }

    fn cut_out(&mut self, id: VehicleId, on: bool) {
        let command = C::CutOutBrake {
            on,
            by_inspector: false,
        };
        self.yard.command(id, command);
    }
}

#[test]
fn the_inspector_cuts_a_brake_out_and_puts_it_back() {
    let (mut bench, ids) = bench(&[fiz::BrakeDelays::Pr]);
    let car = ids[0];
    assert_eq!(bench.inspect(&ids, true, true), (vec![Choice::CutOut], false));
    assert_eq!((bench.state(car).0, bench.state(car).1), (true, true));
    // looking again it is a car like any other for him
    assert_eq!(bench.inspect(&ids, true, true).0, [Choice::CutOut]);
    assert!(bench.state(car).1);
    let light = train(usual(), 4, wagon(15.0, 80.0));
    assert_eq!(bench.look(light, &ids, true, true).0, [ON_P]);
    assert_eq!(bench.state(car), (false, false, P));
    // shunting puts it back too
    bench.inspect(&ids, true, true);
    assert_eq!(bench.inspect(&ids, false, true).0, [ON_P]);
    assert_eq!(bench.state(car), (false, false, P));
}

#[test]
fn a_brake_cut_out_by_somebody_else_stays_so() {
    let (mut bench, ids) = bench(&[fiz::BrakeDelays::Pr]);
    let car = ids[0];
    bench.cut_out(car, true);
    assert_eq!(bench.inspect(&ids, true, true).0, [Choice::CutOut]);
    assert_eq!((bench.state(car).0, bench.state(car).1), (true, false));
    assert_eq!(bench.inspect(&ids, false, true).0, [ON_P]);
    assert!(bench.state(car).0);
    // one the inspector cut out, put back and cut out again by another, is that one's
    bench.cut_out(car, false);
    bench.inspect(&ids, true, true);
    assert!(bench.state(car).1);
    let vehicle = bench.yard.vehicles.fleet_mut().vehicle_mut(car).expect("there");
    let distributor = &mut vehicle.state.air.brakes.distributor;
    distributor.base_mut().status.remove(BrakeStatus::CUT_OUT);
    bench.inspect(&ids, false, true);
    assert_eq!((bench.state(car).0, bench.state(car).1), (false, false));
}

#[test]
fn on_the_run_nothing_is_cut_out_but_left_for_later() {
    use fiz::BrakeDelays::{Gp, Pr};
    let (mut bench, ids) = bench(&[Pr, Pr, Gp]);
    let setting = bench.state(ids[0]).2;
    assert!(bench.inspect(&ids, true, at_standstill(3.0)).1);
    for id in &ids {
        assert!(!bench.state(*id).0 && !bench.state(*id).1);
    }
    assert_eq!((bench.state(ids[0]).2, bench.state(ids[2]).2), (setting, G));
    assert!(bench.inspect(&ids, true, false).1);
    assert!(!bench.inspect(&ids, true, at_standstill(0.0)).1);
    assert_eq!(
        [0, 1, 2].map(|place| bench.state(ids[place]).0),
        [true, true, false]
    );
    assert!(!bench.inspect(&ids, true, false).1);
    assert!(bench.state(ids[0]).0);
    // put back on the run in shunting
    assert!(!bench.inspect(&ids, false, false).1);
    assert!(!bench.state(ids[0]).0);
}

#[test]
fn a_train_creeping_to_its_stop_stands() {
    for (speed, stands) in [
        (0.0, true),
        (0.04, true),
        (0.9, true),
        (-0.9, true),
        (MOVEMENT, false),
        (30.0, false),
    ] {
        assert_eq!(at_standstill(speed), stands, "{speed}");
    }
}

#[test]
fn which_orders_run_a_train_and_which_are_looked_at() {
    let connect = Orders::CONNECT;
    for (orders, as_train) in [
        (Orders::OBEY_TRAIN, true),
        (Orders::BANK, true),
        (Orders::OBEY_TRAIN.with(connect), true),
        (Orders::SHUNT, false),
        (Orders::LOOSE_SHUNT, false),
        (connect, false),
        (Orders::WAIT, false),
    ] {
        assert_eq!(runs_as_train(orders), as_train, "{orders:?}");
    }
    let turning = connect.with(Orders::CHANGE_DIRECTION);
    for (orders, couples, looks) in [
        (Orders::SHUNT, false, true),
        (Orders::LOOSE_SHUNT, false, true),
        (Orders::OBEY_TRAIN, false, true),
        (Orders::BANK, false, true),
        (connect, false, true),
        (turning, false, true),
        (connect, true, false),
        (turning, true, false),
        (Orders::OBEY_TRAIN.with(connect), true, true),
        (Orders::SHUNT, true, true),
        (Orders::WAIT, false, false),
        (Orders::PREPARE_ENGINE, false, false),
        (Orders::RELEASE_ENGINE, false, false),
        (Orders::CHANGE_DIRECTION, false, false),
        (Orders::DISCONNECT, false, false),
        (Orders::JUMP_TO_FIRST, false, false),
    ] {
        assert_eq!(inspects_train(orders, couples), looks, "{orders:?} {couples}");
    }
}

#[test]
fn a_powered_vehicle_nobody_works_is_hauled_dead() {
    let mut yard = Yard::new(&track("line", 0.0, 1000.0, ""));
    let shunter = yard.put("shunter", "line", 200.0, |fiz| fiz.body.power = 590.0);
    let wagon = yard.put("wagon", "line", 100.0, |_| {});
    let look = |id, working| {
        let vehicle = yard.vehicles.fleet().vehicle(id).expect("there");
        let found = describe(&Body::from(vehicle), false, working);
        (found.powered, found.hauled)
    };
    assert_eq!(look(shunter, works(true, false, false)), (true, false));
    assert_eq!(look(shunter, works(false, true, false)), (true, false));
    assert_eq!(look(shunter, works(false, false, true)), (true, false));
    assert_eq!(look(shunter, works(false, false, false)), (true, true));
    assert_eq!(look(wagon, false), (false, false));
}

/// The bits of R and of the magnetic brake together: the valves go by that of R, not by the whole setting, so the high stage of R
/// stays on.
#[test]
fn the_magnetic_brake_keeps_the_high_stage_of_r() {
    use rsz_brakes::{
        AnyDistributor, BrakeDelays as D, DistributorConfig, DistributorInput, DistributorKind,
        DistributorSetup, FrictionPair, InitialState,
    };
    let service = |delay| {
        let setup = DistributorSetup {
            config: DistributorConfig {
                max_pressure: 4.0,
                cylinder_radius: 0.1143,
                cylinder_stroke: 0.05,
                auxiliary_volume: 125.0,
                cylinder_count: 8,
                delays: D::G | D::P | D::R | D::M,
                friction: FrictionPair::P10,
            },
            size: 16,
            parameters: "LSt".to_owned(),
            rapid_ratio: 0.635,
            rapid_speed: 55.0,
            ..DistributorSetup::default()
        };
        let mut valve = AnyDistributor::new(DistributorKind::from_fiz("LSt"), &setup);
        valve.init(&InitialState {
            pipe: 5.0,
            pipe_high: 5.0,
            pipe_low: 3.5,
            cylinder: 0.0,
            delay,
        });
        for (pipe, steps) in [(5.0, 6000), (3.5, 1000)] {
            for _ in 0..steps {
                valve.step(&DistributorInput {
                    pipe,
                    dt: 0.01,
                    speed: 120.0,
                });
            }
        }
        valve.base().cylinder_pressure()
    };
    let rapid = service(D::R);
    assert!(
        (service(D::R | D::M) - rapid).abs() < 0.01 * (1.0 + rapid),
        "{rapid}"
    );
    assert!(service(D::P) < rapid - 1.0, "{} {rapid}", service(D::P));
}
