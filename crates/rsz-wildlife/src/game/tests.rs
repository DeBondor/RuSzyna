// SPDX-License-Identifier: MPL-2.0
use proptest::prelude::*;

use super::state::{Curve, height_along};
use super::*;
use crate::input::{Bed, Ground, Land, NoWay, Points, Sky, Switches, Train, Way};
use crate::stance::LOOKS;

const DT: f64 = 1.0 / 50.0;

fn flat(_: DVec3, _: f64) -> Option<Ground> {
    Some(Ground {
        height: -0.3,
        water: false,
    })
}

fn line(points: usize) -> Vec<DVec3> {
    (0..points).map(|i| DVec3::Z * (i as f64 * 10.0)).collect()
}

/// The line as a train sees it from `at` on.
struct From<'a>(&'a dyn Way, f64);

impl Way for From<'_> {
    fn place(&self, distance: f64, switches: Switches) -> Option<crate::Place> {
        self.0.place(self.1 + distance, switches)
    }
}

fn keeper(seed: u64) -> Keeper {
    let settings = Settings {
        interval: 0.0,
        ..Settings::default()
    };
    Keeper::new(seed, settings)
}

/// A train goes along a line of 6 km from its start at `speed`, its horn sounding from `horn` seconds on, towards an animal 1000 m
/// ahead. Everybody who listens agrees at every step, and `watch` sees the animals.
fn drive(
    seed: u64,
    boars: bool,
    speed: f64,
    horn: f64,
    land: &dyn Land,
    mut watch: impl FnMut(f64, DVec3, &[Instance]),
) -> (Keeper, Vec<(f64, Change)>) {
    let points = line(600);
    let way = Points {
        points: &points,
        step: 10.0,
        plain: f64::INFINITY,
    };
    let sky = Sky::default();
    let mut keeper = keeper(seed);
    let mut other = Herds::new();
    let mut log = Vec::new();
    keeper
        .put(
            0.0,
            &Train::new(1, DVec3::ZERO, DVec3::Z, speed, &way),
            boars,
            1000.0,
            land,
        )
        .expect("there is room");
    let (mut here, mut there) = (Vec::new(), Vec::new());
    for step in 0..(1600.0 / speed / DT) as u32 {
        let now = f64::from(step) * DT;
        let front = DVec3::Z * (speed * now);
        let ahead = From(&way, front.z);
        let train = Train {
            horn: now >= horn,
            ..Train::new(1, front, DVec3::Z, speed, &ahead)
        };
        keeper.update(
            now,
            DT,
            &Around {
                trains: &[train],
                walkers: &[],
                land,
                sky: &sky,
            },
        );
        for change in keeper.take_changes() {
            // as it comes over the network
            let bytes = postcard::to_allocvec(&change).unwrap();
            assert!(other.apply(&postcard::from_bytes(&bytes).unwrap()), "{change:?}");
            log.push((now, change));
        }
        here.clear();
        there.clear();
        keeper.herds().show(now, &mut here);
        other.show(now, &mut there);
        assert_eq!(here, there);
        watch(now, front, &here);
    }
    (keeper, log)
}

#[test]
fn a_deer_flees_from_a_train_in_time() {
    for (seed, speed) in [(1, 10.0), (2, 20.0), (3, 30.0), (4, 44.0)] {
        let mut left_at = None;
        let mut nearest = f64::INFINITY;
        let (keeper, log) = drive(seed, false, speed, f64::INFINITY, &flat, |_, front, shown| {
            for deer in shown {
                let near = (deer.position - front).length();
                nearest = nearest.min(near);
                if deer.position.x.abs() > 2.0 && left_at.is_none() {
                    left_at = Some(near);
                }
            }
        });
        let alarm = log
            .iter()
            .find_map(|(now, change)| matches!(change, Change::DeerAlarm { .. }).then_some(*now))
            .expect("it takes fright");
        // so many seconds of the speed away
        let away = 1000.0 - speed * alarm;
        assert!(
            (away - (speed * 3.5).max(20.0)).abs() < speed * DT + 1e-6,
            "{away}"
        );
        assert_eq!(keeper.herds().count(), 0, "gone once the train is past");
        assert!(left_at.is_some());
        if speed < 40.0 {
            assert!(nearest > 1.0);
        }
    }
}

#[test]
fn the_horn_sends_it_away_from_farther_off() {
    let horn = |at| {
        let (_, log) = drive(5, false, 20.0, at, &flat, |_, _, _| ());
        log.iter()
            .find_map(|(now, change)| {
                matches!(change, Change::DeerAlarm { .. }).then_some(1000.0 - 20.0 * now)
            })
            .unwrap()
    };
    // out of its range at first, heard at 600 m
    assert!((horn(0.0) - 600.0).abs() < 0.5);
    assert!((horn(30.0) - 400.0).abs() < 0.5);
}

#[test]
fn the_lights_frighten_only_in_the_dark_and_ahead() {
    let points = line(600);
    let way = Points {
        points: &points,
        step: 10.0,
        plain: f64::INFINITY,
    };
    let alarmed = |sun: f64, lights: f64, forward: DVec3, on: bool| {
        let settings = Settings {
            lights: on,
            ..*keeper(1).settings()
        };
        let mut keeper = Keeper::new(3, settings);
        let train = Train {
            lights,
            ..Train::new(1, DVec3::ZERO, DVec3::Z, 0.0, &way)
        };
        keeper.put(0.0, &train, false, 250.0, &flat).unwrap();
        let train = Train { forward, ..train };
        let sky = Sky {
            sun,
            ..Sky::default()
        };
        keeper.update(
            DT,
            DT,
            &Around {
                trains: &[train],
                walkers: &[],
                land: &flat,
                sky: &sky,
            },
        );
        keeper
            .take_changes()
            .any(|change| matches!(change, Change::DeerAlarm { .. }))
    };
    assert!(alarmed(-10.0, 300.0, DVec3::Z, true));
    assert!(!alarmed(-10.0, 300.0, DVec3::Z, false));
    assert!(!alarmed(-10.0, 150.0, DVec3::Z, true));
    assert!(!alarmed(-10.0, 300.0, -DVec3::Z, true));
    assert!(!alarmed(20.0, 300.0, DVec3::Z, true));
}

#[test]
fn what_an_animal_shows_never_jumps() {
    for boars in [false, true] {
        for seed in 0..12 {
            let mut last: Vec<Instance> = Vec::new();
            let most = if boars { 8.0 } else { 7.0 } * DT * 1.35 + 0.01;
            drive(seed, boars, 30.0, f64::INFINITY, &flat, |now, _, shown| {
                if last.len() == shown.len() {
                    for (before, after) in last.iter().zip(shown) {
                        let moved = (after.position - before.position).length();
                        assert!(moved < most, "seed {seed}, {now}: {moved} m, {:?}", after.stance);
                        let turned = (after.yaw - before.yaw + std::f64::consts::PI)
                            .rem_euclid(std::f64::consts::TAU)
                            - std::f64::consts::PI;
                        assert!(turned.abs() < 0.3, "seed {seed}, {now}: {turned}");
                        assert!((after.pitch - before.pitch).abs() < 0.12);
                    }
                }
                last = shown.to_vec();
            });
        }
    }
}

#[test]
fn a_clip_begins_where_the_one_before_is() {
    // the startle begins at a multiple of the window of the grazing, to a millisecond
    for seed in 0..20 {
        let (_, log) = drive(seed, false, 25.0, f64::INFINITY, &flat, |_, _, _| ());
        let Change::Put {
            animals: Animals::Deer(deer),
            ..
        } = &log[0].1
        else {
            panic!()
        };
        let alarm = log
            .iter()
            .find_map(|(_, change)| match change {
                Change::DeerAlarm { alarm, .. } => Some(*alarm),
                _ => None,
            })
            .unwrap();
        let grazed = deer.grazing(alarm.time.seconds());
        let off = grazed - f64::from(alarm.startle) * 0.75;
        assert!(off.abs() < 0.0021 || (off.abs() - 12.0).abs() < 0.0021, "{off}");
        assert!(usize::from(alarm.look) < LOOKS.len());
    }
}

#[test]
fn the_flight_is_as_long_as_the_animation() {
    // the speed 7 m/s, up in 0.8 .. 1.2 s and down in 3.95 .. 4.85 s
    assert_eq!(deer::flight_way(0.8), 0.0);
    let length = deer::flight_length();
    assert!((length - 7.0 * (0.2 + 2.75 + 0.45)).abs() < 1e-9, "{length}");
    let top = (deer::flight_way(2.01) - deer::flight_way(2.0)) / 0.01;
    assert!((top - 7.0).abs() < 1e-9);
    assert_eq!(boar::gait(Clip::BoarStop, 0.0), (0.0, 1.0));
    assert_eq!(boar::gait(Clip::BoarStop, 0.85).1, 0.0);
}

#[test]
fn boars_run_along_the_line_and_turn_off_it() {
    let (mut longest, mut safe, mut all) = (0.0_f64, 0, 0);
    for seed in 0..10 {
        let mut hit = [false; BOARS];
        let mut along = [0.0_f64; BOARS];
        let (keeper, log) = drive(seed, true, 25.0, f64::INFINITY, &flat, |_, front, shown| {
            if shown.len() == BOARS {
                for (index, boar) in shown.iter().enumerate() {
                    if boar.position.x.abs() < 1.5 {
                        along[index] = along[index].max(boar.position.z - 1000.0);
                    }
                    let gap = boar.position.z - front.z;
                    hit[index] |= boar.position.x.abs() < 1.6 && gap.abs() < 1.0;
                }
            }
        });
        assert_eq!(keeper.herds().count(), 0);
        let veers = log
            .iter()
            .filter(|(_, change)| matches!(change, Change::Veer { .. }))
            .count();
        assert_eq!(veers, BOARS, "seed {seed}");
        longest = along.iter().fold(longest, |a, b| a.max(*b));
        safe += hit.iter().filter(|hit| !**hit).count();
        all += BOARS;
    }
    assert!((10.0..110.0).contains(&longest), "{longest}");
    assert_eq!(safe, all);
}

#[test]
fn boars_stand_apart_and_off_the_middle_by_so_much_at_most() {
    for seed in 0..50 {
        let points = line(300);
        let way = Points {
            points: &points,
            step: 10.0,
            plain: f64::INFINITY,
        };
        let train = Train::new(1, DVec3::ZERO, DVec3::Z, 0.0, &way);
        let mut keeper = keeper(seed);
        keeper.put(0.0, &train, true, 500.0, &flat).unwrap();
        let mut shown = Vec::new();
        keeper.herds().show(0.0, &mut shown);
        assert_eq!(shown.len(), BOARS);
        for (index, boar) in shown.iter().enumerate() {
            assert!((499.9..507.1).contains(&boar.position.z));
            assert!(boar.position.x.abs() < 1.31);
            let near = |other: &Instance| other.position.distance(boar.position) < 1.08;
            assert!(!shown[..index].iter().any(near), "seed {seed}");
        }
    }
}

/// An embankment 3 m high with a side of 1 : 2 on the left; a wall on the right.
fn embankment(point: DVec3, _: f64) -> Option<Ground> {
    let height = if point.x < -5.0 {
        5.0
    } else {
        -((point.x - 3.0).max(0.0) * 0.5).min(3.0)
    };
    Some(Ground { height, water: false })
}

#[test]
fn a_deer_runs_down_an_embankment_and_leans() {
    for seed in 0..8 {
        let mut steepest = 0.0_f64;
        let mut last = None;
        drive(seed, false, 25.0, f64::INFINITY, &embankment, |_, _, shown| {
            let Some(deer) = shown.first() else { return };
            steepest = steepest.min(deer.pitch);
            assert!(deer.position.x > -0.1, "not into the wall");
            last = Some(deer.position);
            let ground = embankment(deer.position, 0.0).unwrap().height;
            // straight between samples 1.5 m apart
            assert!(
                (deer.position.y - ground).abs() < 0.4,
                "{} {ground}",
                deer.position
            );
        });
        assert!(
            (-31.0..-18.0).contains(&steepest.to_degrees()),
            "{}",
            steepest.to_degrees()
        );
        assert!(last.unwrap().y < -2.8);
    }
}

#[test]
fn boars_go_down_the_embankment_over_the_bed() {
    let mut lowest = 0.0_f64;
    drive(3, true, 25.0, f64::INFINITY, &embankment, |_, _, shown| {
        for boar in shown {
            assert!(boar.position.x > -5.0);
            lowest = lowest.min(boar.position.y);
            // never under the bed: flat to 1.9 m, 0.3 m down in 0.9 m more
            let bed = Bed::default()
                .height_at(boar.position.x.abs(), 0.0)
                .unwrap_or(-9.0);
            assert!(boar.position.y > bed - 0.02, "{} {bed}", boar.position);
        }
    });
    assert!(lowest < -2.0);
}

fn refusal(land: &dyn Land, way: &dyn Way, boars: bool) -> Option<Refusal> {
    let train = Train::new(1, DVec3::ZERO, DVec3::Z, 0.0, way);
    keeper(1).put(0.0, &train, boars, 500.0, land).err()
}

#[test]
fn animals_are_put_only_where_they_can_run() {
    let points = line(300);
    let plain = |plain| Points {
        points: &points,
        step: 10.0,
        plain,
    };
    let good = plain(f64::INFINITY);
    let at = DVec3::Z * 500.0;
    let level = |height| move |_: DVec3, _: f64| Some(Ground { height, water: false });
    for boars in [false, true] {
        assert_eq!(refusal(&flat, &good, boars), None);
        assert_eq!(refusal(&flat, &NoWay, boars), Some(Refusal::Track));
        // plain track to 100 m past the place, for the boars and the 80 m they run as well
        assert_eq!(refusal(&flat, &plain(600.0), boars), Some(Refusal::Track));
        assert_eq!(refusal(&flat, &plain(601.0), boars).is_some(), boars);
        assert_eq!(refusal(&flat, &plain(681.0), boars), None);
        let nowhere = Some(Refusal::NoWayOff { at });
        assert_eq!(refusal(&|_: DVec3, _: f64| None, &good, boars), nowhere);
        let water = |_: DVec3, _: f64| {
            Some(Ground {
                height: -0.3,
                water: true,
            })
        };
        assert_eq!(refusal(&water, &good, boars), nowhere);
        assert_eq!(refusal(&level(-6.5), &good, boars), nowhere);
        assert!(matches!(
            refusal(&level(0.5), &good, boars),
            Some(Refusal::RaisedGround { height: 0.5, .. })
        ));
        assert_eq!(refusal(&level(0.4), &good, boars), None);
        // a cliff on both sides
        let cliff = |point: DVec3, _: f64| {
            let height = if point.x.abs() > 8.0 { -3.0 } else { -0.3 };
            Some(Ground { height, water: false })
        };
        assert_eq!(refusal(&cliff, &good, boars), nowhere);
    }
    struct Station;
    impl Land for Station {
        fn ground(&self, point: DVec3, ceiling: f64) -> Option<Ground> {
            flat(point, ceiling)
        }
        fn platform(&self, point: DVec3) -> bool {
            crate::platform_is_near(point, DVec3::Z * 700.0, 101.0)
        }
    }
    assert_eq!(refusal(&Station, &good, false), Some(Refusal::Platform { at }));
}

/// Goes 600 km and counts the animals.
fn travel(seed: u64, settings: Settings, walkers: &[DVec3]) -> (usize, usize) {
    let points = line(700);
    let way = Points {
        points: &points,
        step: 10.0,
        plain: f64::INFINITY,
    };
    let sky = Sky::default();
    let mut keeper = Keeper::new(seed, settings);
    let (mut deer, mut boars) = (0, 0);
    for step in 0..12_000 {
        let now = f64::from(step) * 2.0;
        // the line comes to the train: it is always at its start
        let train = Train::new(1, DVec3::ZERO, DVec3::Z, 25.0, &way);
        keeper.update(
            now,
            2.0,
            &Around {
                trains: &[train],
                walkers,
                land: &flat,
                sky: &sky,
            },
        );
        let mut gone = Vec::new();
        for change in keeper.take_changes() {
            match change.puts_boars() {
                Some(true) => boars += 1,
                Some(false) => deer += 1,
                None => {}
            }
            gone.push(change.id());
        }
        // out of the way of the next one
        if !gone.is_empty() {
            keeper.clear();
        }
    }
    (deer, boars)
}

#[test]
fn animals_come_as_often_as_set() {
    let usual = Settings {
        boars: 0.5,
        ..Settings::default()
    };
    let sum = (0..8)
        .map(|seed| travel(seed, usual, &[]))
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    // 8 x 600 km / 5 km x 0.3 = 288; clear() starts the way anew, which changes nothing here
    assert!((240..340).contains(&(sum.0 + sum.1)), "{sum:?}");
    assert!((100..190).contains(&sum.0), "{sum:?}");
    assert_eq!(travel(1, Settings { boars: 0.0, ..usual }, &[]).1, 0);
    assert_eq!(
        travel(
            1,
            Settings {
                interval: 0.0,
                ..usual
            },
            &[]
        ),
        (0, 0)
    );
    assert_eq!(travel(1, Settings { on: false, ..usual }, &[]), (0, 0));
    // somebody on foot stands at the place
    assert_eq!(travel(1, usual, &[DVec3::Z * 2100.0]), (0, 0));
}

#[test]
fn the_same_seed_gives_the_same_animals() {
    let changes = |seed| drive(seed, true, 25.0, 10.0, &flat, |_, _, _| ()).1;
    let (a, b, c) = (changes(9), changes(9), changes(10));
    assert_eq!(a, b);
    assert_ne!(a, c);
}

#[test]
fn who_joins_later_sees_the_same_and_a_save_goes_on() {
    let points = line(600);
    let way = Points {
        points: &points,
        step: 10.0,
        plain: f64::INFINITY,
    };
    let sky = Sky::default();
    let mut keeper = keeper(4);
    let mut now = 0.0;
    let train = |now: f64| Train::new(1, DVec3::Z * (25.0 * now), DVec3::Z, 25.0, &way);
    keeper.put(now, &train(0.0), true, 600.0, &flat).unwrap();
    keeper.put(now, &train(0.0), false, 1200.0, &flat).unwrap();
    // into the gallop, one of them turning off
    while !matches!(keeper.take_changes().last(), Some(Change::Veer { .. })) {
        now += DT;
        assert!(now < 60.0);
        let trains = [train(now)];
        keeper.update(
            now,
            DT,
            &Around {
                trains: &trains,
                walkers: &[],
                land: &flat,
                sky: &sky,
            },
        );
    }
    let bytes = postcard::to_allocvec(&keeper.herds().save()).unwrap();
    println!("a deer and a herd: {} bytes", bytes.len());
    assert!(bytes.len() < 700);
    let snapshot: Snapshot = postcard::from_bytes(&bytes).unwrap();
    let mut joined = Herds::new();
    assert_eq!(joined.restore(&snapshot), 0);
    let mut again = Keeper::restored(4, *keeper.settings(), &snapshot);
    for _ in 0..500 {
        now += DT;
        let trains = [train(now)];
        let around = Around {
            trains: &trains,
            walkers: &[],
            land: &flat,
            sky: &sky,
        };
        keeper.update(now, DT, &around);
        again.update(now, DT, &around);
        for change in keeper.take_changes() {
            assert!(joined.apply(&change));
        }
        let (mut a, mut b) = (Vec::new(), Vec::new());
        keeper.herds().show(now, &mut a);
        joined.show(now, &mut b);
        assert_eq!(a, b);
    }
    assert_eq!(again.herds().count(), keeper.herds().count());
    let id = again.put(now, &train(now), false, 1500.0, &flat).unwrap();
    assert!(id >= 2, "a new number");
}

#[test]
fn a_keeper_out_of_a_save_draws_the_same_chances() {
    let points = line(6000);
    let way = Points {
        points: &points,
        step: 10.0,
        plain: f64::INFINITY,
    };
    let sky = Sky::default();
    let settings = Settings {
        interval: 300.0,
        chance: 0.5,
        ..Settings::default()
    };
    let step = |keeper: &mut Keeper, now: f64| {
        let ahead = From(&way, 25.0 * now);
        let trains = [Train {
            leads: true,
            ..Train::new(1, DVec3::Z * (25.0 * now), DVec3::Z, 25.0, &ahead)
        }];
        keeper.update(
            now,
            DT,
            &Around {
                trains: &trains,
                walkers: &[],
                land: &flat,
                sky: &sky,
            },
        );
        keeper.take_changes().collect::<Vec<_>>()
    };
    let mut keeper = Keeper::new(4, settings);
    let mut now = 0.0;
    // into the middle of it: animals are there, and some metres to the next ones are gone
    while now < 400.0 {
        now += DT;
        step(&mut keeper, now);
    }
    assert!(keeper.herds().count() > 0);
    let bytes = postcard::to_allocvec(&keeper.save()).unwrap();
    let state: KeeperState = postcard::from_bytes(&bytes).unwrap();
    assert_eq!(state, keeper.save());
    let mut again = Keeper::from_state(&state);
    let mut put = 0;
    for _ in 0..(300.0 / DT) as u32 {
        now += DT;
        let (one, other) = (step(&mut keeper, now), step(&mut again, now));
        assert_eq!(one, other, "at {now}");
        put += one
            .iter()
            .filter(|change| matches!(change, Change::Put { .. }))
            .count();
    }
    assert!(put > 3, "chances were drawn: {put}");
    assert_eq!(again.save(), keeper.save());
}

#[test]
fn changes_are_small() {
    let (_, log) = drive(1, true, 25.0, f64::INFINITY, &flat, |_, _, _| ());
    let size = |change: &Change| postcard::to_allocvec(change).unwrap().len();
    let largest = log.iter().map(|(_, change)| size(change)).max().unwrap();
    let all: usize = log.iter().map(|(_, change)| size(change)).sum();
    println!(
        "a herd from its start to its end: {} changes, {all} bytes, the largest {largest}",
        log.len()
    );
    assert!(largest < 400 && all < 800);
    let (_, log) = drive(1, false, 25.0, f64::INFINITY, &flat, |_, _, _| ());
    let all: usize = log.iter().map(|(_, change)| size(change)).sum();
    println!("a deer: {} changes, {all} bytes", log.len());
    assert!(all < 100);
}

#[test]
fn changes_which_make_no_sense_are_left_out() {
    let (_, log) = drive(1, false, 25.0, f64::INFINITY, &flat, |_, _, _| ());
    let mut herds = Herds::new();
    let (put, alarm) = (&log[0].1, &log[1].1);
    assert!(!herds.apply(alarm), "nobody to frighten");
    assert!(herds.apply(put));
    assert!(!herds.apply(put), "the number is taken");
    assert!(herds.apply(alarm));
    assert!(!herds.apply(alarm), "frightened already");
    assert!(!herds.apply(&Change::BoarGone { id: 0, boar: 0 }), "it is a deer");
    assert!(herds.apply(&Change::Gone { id: 0 }));
    assert!(!herds.apply(&Change::Gone { id: 0 }));
    let Change::Put { animals, .. } = put else {
        panic!()
    };
    for id in 0..MOST_HERDS as u32 {
        assert!(herds.apply(&Change::Put {
            id,
            animals: animals.clone()
        }));
    }
    assert!(!herds.apply(&Change::Put {
        id: 1000,
        animals: animals.clone()
    }));
}

#[test]
fn a_route_is_followed_through_a_curve() {
    let radius = 300.0;
    let point = |metres: f64| {
        let angle = metres / radius;
        DVec3::new(radius * (1.0 - angle.cos()), metres * 0.02, radius * angle.sin())
    };
    let route = Route::of((0..=20).map(|i| point(f64::from(i) * 10.0))).unwrap();
    let curve = Curve::new(&route);
    assert_eq!(curve.length(), 200.0);
    for i in 0..=400 {
        let metres = f64::from(i) * 0.5;
        let (place, forward) = curve.place(metres).unwrap();
        // the ends are straight, so a little worse there
        assert!((place - point(metres)).length() < 0.05, "{metres}: {place}");
        let expected = DVec3::new((metres / radius).sin(), 0.0, (metres / radius).cos());
        assert!((forward - expected).length() < 0.03, "{metres}");
    }
    assert!(curve.place(200.1).is_none());
}

#[test]
fn heights_between_the_samples() {
    let mut ground = [0; super::state::GROUND];
    ground[0] = 100;
    ground[1] = 300;
    assert_eq!(height_along(&ground, -1.0), 0.0);
    assert_eq!(height_along(&ground, 0.5 / 16.0), 0.5);
    assert_eq!(height_along(&ground, 1.5 / 16.0), 2.0);
    assert_eq!(height_along(&ground, 2.0), 0.0);
}

#[test]
fn the_lean_follows_a_slope_as_step_by_step() {
    // the original adds a share of the difference in each frame
    let slope = |time: f64| {
        if time < 1.0 {
            0.0
        } else {
            20.0 * (time - 1.0).min(1.0)
        }
    };
    let mut stepped = 0.0;
    let dt = 1e-4;
    for i in 0..30_000 {
        let time = f64::from(i) * dt;
        stepped += (slope(time) - stepped) * dt * LEAN_RATE;
        if i % 1000 == 0 {
            assert!(
                (lean(time, slope) - stepped).abs() < 0.15,
                "{time}: {} {stepped}",
                lean(time, slope)
            );
        }
    }
}

fn hostile() -> impl Strategy<Value = Change> {
    let spot = any::<[i64; 3]>().prop_map(|mut spot| {
        spot.iter_mut().for_each(|value| *value >>= 20);
        Spot(spot)
    });
    let time = || any::<i64>().prop_map(|time| Moment(time >> 18));
    let alarm =
        move || (time(), 0..18_u8, 0..7_u8).prop_map(|(time, startle, look)| Alarm { time, startle, look });
    let veer = move || {
        (time(), any::<bool>(), prop::collection::vec(any::<i16>(), 0..18))
            .prop_map(|(time, left, ground)| VeerState { time, left, ground })
    };
    let boar = (
        any::<[i16; 2]>(),
        any::<[u16; 2]>(),
        prop::option::of(alarm()),
        prop::option::of(veer()),
        any::<bool>(),
    )
        .prop_map(
            |([along, aside], [heading, rooted], alarm, veer, gone)| BoarState {
                along,
                aside,
                heading: Heading(heading),
                rooted,
                alarm,
                veer,
                gone,
            },
        );
    let steps = prop::collection::vec(any::<[i16; 3]>(), 0..34);
    let herd = (
        spot.clone(),
        steps,
        any::<[u16; 3]>(),
        time(),
        prop::array::uniform5(boar),
    )
        .prop_map(|(start, steps, bed, born, boars)| {
            Animals::Boars(Box::new(HerdState {
                route: Route { start, steps },
                bed,
                born,
                boars,
            }))
        });
    let deer = (
        spot,
        any::<[u16; 2]>(),
        time(),
        any::<[i16; 16]>(),
        prop::option::of(alarm()),
    )
        .prop_map(|(start, [heading, grazed], born, ground, alarm)| {
            Animals::Deer(DeerState {
                start,
                heading: Heading(heading),
                born,
                grazed,
                ground,
                alarm,
            })
        });
    let id = 0..3_u32;
    prop_oneof![
        (id.clone(), prop_oneof![herd, deer]).prop_map(|(id, animals)| Change::Put { id, animals }),
        (id.clone(), alarm()).prop_map(|(id, alarm)| Change::DeerAlarm { id, alarm }),
        (id.clone(), prop::array::uniform5(alarm()))
            .prop_map(|(id, alarms)| Change::HerdAlarm { id, alarms }),
        (id.clone(), any::<u8>(), veer()).prop_map(|(id, boar, veer)| Change::Veer { id, boar, veer }),
        (id.clone(), 0..7_u8).prop_map(|(id, boar)| Change::BoarGone { id, boar }),
        id.prop_map(|id| Change::Gone { id }),
    ]
}

proptest! {
    #[test]
    fn anything_from_the_network_is_survived(changes in prop::collection::vec(hostile(), 1..12), now in -1e9..1e9_f64) {
        let mut herds = Herds::new();
        for change in &changes {
            herds.apply(change);
        }
        let mut shown = Vec::new();
        for now in [now, 0.0, f64::MAX, f64::NAN] {
            herds.show(now, &mut shown);
        }
        prop_assert!(shown.iter().take(herds.count() * 2).all(|animal| animal.position.is_finite()));
        // and a host which goes on from it
        let mut keeper = Keeper::restored(1, Settings::default(), &herds.save());
        let train = Train::new(0, DVec3::ZERO, DVec3::Z, 30.0, &NoWay);
        keeper.update(now, 0.02, &Around { trains: &[train], walkers: &[], land: &flat, sky: &Sky::default() });
    }

    #[test]
    fn garbage_bytes_are_survived(bytes in prop::collection::vec(any::<u8>(), 0..300)) {
        let mut herds = Herds::new();
        if let Ok(change) = postcard::from_bytes::<Change>(&bytes) {
            herds.apply(&change);
        }
        if let Ok(snapshot) = postcard::from_bytes::<Snapshot>(&bytes) {
            herds.restore(&snapshot);
        }
        herds.show(10.0, &mut Vec::new());
    }
}
