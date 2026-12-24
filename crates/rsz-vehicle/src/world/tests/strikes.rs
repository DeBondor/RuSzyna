// SPDX-License-Identifier: MPL-2.0
//! Trains of two machines which run into each other, with a host between them which decides as `rsz-net` does.

use std::collections::VecDeque;

use rsz_physics::settings::CollisionModel;
use rsz_physics::types::Damage;

use super::super::network::*;
use super::*;

/// How many frames a word takes from one machine to the other: 60 ms.
const DELAY: usize = 3;

/// Two machines on the same tracks. Each moves one of the two trains and is shown the other one.
struct Two {
    sides: [Scene; 2],
    trains: [Vec<VehicleId>; 2],
    /// What each has told of its train and the other hasn't heard yet.
    told: [VecDeque<TrainPlace>; 2],
    strikes: Vec<(usize, Strike)>,
}

impl Two {
    /// Two trains with so many wagons on a line, with a gap of 20 m between them.
    fn new(counts: [usize; 2], physics: &rsz_physics::Settings, settings: Settings) -> Self {
        let mut layout = Layout::default();
        layout.plain("line", at(0.0, 0.0), at(0.0, 3000.0));
        let mut trains = [Vec::new(), Vec::new()];
        let sides = [0, 1].map(|side| {
            let mut scene = Scene::with(&layout, physics.clone(), settings);
            let behind = 20.0 + counts[1] as f64 * length();
            trains = [
                scene.train("a", "line", 1000.0, counts[0]),
                scene.train("b", "line", 1000.0 + behind, counts[1]),
            ];
            for id in &trains[1 - side] {
                scene.world.set_replica(*id, true);
            }
            scene
        });
        Self {
            sides,
            trains,
            told: Default::default(),
            strikes: Vec::new(),
        }
    }

    fn push(&mut self, speeds: [f64; 2]) {
        for side in [0, 1] {
            self.sides[side].push(&self.trains[side], speeds[side]);
        }
    }

    /// A frame of both. What the first of them says of a hit is decided at once for both; each hears of it after the delay.
    fn run(&mut self, frames: usize) {
        let mut verdicts: Vec<(usize, usize, Strike, f64)> = Vec::new();
        for frame in 0..frames {
            for side in [0, 1] {
                let theirs = 1 - side;
                if self.told[theirs].len() > DELAY {
                    let anchor = self.told[theirs].pop_front().expect("there");
                    // reckoned on to now, as the session shows trains near each other
                    let shown = ShownPlace {
                        anchor,
                        travelled: anchor.travelled + anchor.speed * DELAY as f64 * 0.02,
                        speed: anchor.speed,
                        acceleration: 0.0,
                    };
                    let scene = &mut self.sides[side];
                    assert!(
                        scene
                            .world
                            .show_train(self.trains[theirs][0], &shown, &mut scene.network)
                    );
                }
                for (_, _, strike, left) in verdicts
                    .iter()
                    .filter(|(to, when, ..)| (*to, *when) == (side, frame))
                {
                    let world = &mut self.sides[side].world;
                    let own = world
                        .strike_between(
                            (strike.vehicle, strike.end),
                            (strike.other, strike.other_end),
                            strike.closing,
                        )
                        .expect("both are there");
                    assert!(world.take_strike(&own, *left));
                }
                let report = self.sides[side].frame();
                for strike in report.strikes {
                    self.strikes.push((side, strike));
                    if self.strikes.len() > 1 {
                        // the host knows it already
                        continue;
                    }
                    assert!(self.sides[side].world.take_strike(&strike, strike.impulse));
                    let turned = Strike {
                        vehicle: strike.other,
                        end: strike.other_end,
                        other: strike.vehicle,
                        other_end: strike.end,
                        ..strike
                    };
                    verdicts.push((theirs, frame + DELAY, turned, strike.impulse));
                }
                let scene = &self.sides[side];
                let place = scene.world.train_place(self.trains[side][0], &scene.network);
                self.told[side].push_back(place.expect("on the tracks"));
            }
        }
    }

    /// The momentum of both trains, each on its own machine \[kg m/s\], and their speeds.
    fn momentum(&self) -> (f64, [f64; 2]) {
        let of = |side: usize| {
            let states = self.trains[side].iter().map(|id| self.sides[side].state(*id));
            let (mut momentum, mut mass) = (0.0, 0.0);
            for state in states {
                momentum += state.body.mass.total * state.body.velocity;
                mass += state.body.mass.total;
            }
            (momentum, momentum / mass)
        };
        let (one, other) = (of(0), of(1));
        (one.0 + other.0, [one.1, other.1])
    }
}

fn old() -> rsz_physics::Settings {
    rsz_physics::Settings {
        crash_damage: false,
        ..Default::default()
    }
}

#[test]
fn two_machines_come_to_one_end_of_a_hit() {
    let mut two = Two::new([4, 2], &old(), Settings::default());
    two.push([10.0, 0.0]);
    let (before, _) = two.momentum();
    two.run(90);
    assert_eq!(two.strikes.len(), 0, "20 m take two seconds");
    two.run(110);
    let (after, speeds) = two.momentum();
    assert!(!two.strikes.is_empty());
    let (first, strike) = two.strikes[0];
    assert_eq!(strike.vehicle, two.trains[first][if first == 0 { 0 } else { 1 }]);
    assert!((strike.closing - 10.0).abs() < 0.3, "{}", strike.closing);
    assert!((strike.mass / strike.other_mass - if first == 0 { 2.0 } else { 0.5 }).abs() < 0.01);
    // none of it made and none lost, but by the rolling of two seconds
    assert!((after - before).abs() < 0.02 * before, "{before} {after}");
    // the one struck runs ahead of the other: nobody goes through anybody
    assert!(speeds[1] > speeds[0] && speeds[1] > 5.0, "{speeds:?}");
    // and each is seen to do on the other machine what it does at home
    two.push([0.0, 0.0]);
    two.run(20);
    for side in [0, 1] {
        let id = two.trains[side][0];
        let apart = two.sides[0].place(id).distance(two.sides[1].place(id));
        assert!(apart < 0.5, "{apart}");
    }
    assert!(two.sides[0].place(two.trains[1][1]).z > two.sides[0].place(two.trains[0][0]).z);
}

#[test]
fn a_hit_isn_t_felt_twice() {
    let mut two = Two::new([1, 1], &old(), Settings::default());
    two.push([8.0, 0.0]);
    two.run(400);
    // the first one with twice the way: by the impulse alone, and the springs of the buffers added nothing
    let (_, speeds) = two.momentum();
    let (_, strike) = two.strikes[0];
    let bounce = strike.impulse / (0.5 * strike.mass * strike.closing) - 1.0;
    let expected = 0.5 * 8.0 * (1.0 - bounce);
    assert!((speeds[0] - expected).abs() < 0.3, "{speeds:?} {expected}");
    assert!(two.strikes.len() <= 2, "{}", two.strikes.len());
}

#[test]
fn a_gentle_touch_is_left_to_the_buffers() {
    let mut two = Two::new([1, 1], &old(), Settings::default());
    two.push([0.4, 0.0]);
    two.sides[0].run(60.0);
    assert!(two.strikes.is_empty());
    let one = two.sides[0]
        .world
        .vehicle(two.trains[0][0])
        .expect("there")
        .end(End::Front);
    let other = two.sides[0]
        .world
        .vehicle(two.trains[1][0])
        .expect("there")
        .end(End::Rear);
    assert!(
        one.z < other.z + 0.1,
        "held by the buffers: {} {}",
        one.z,
        other.z
    );
    assert!(two.sides[0].state(two.trains[0][0]).body.velocity <= 0.01);
}

#[test]
fn where_trains_of_two_machines_don_t_collide_they_pass() {
    let settings = Settings {
        replicas_collide: false,
        ..Settings::default()
    };
    let mut two = Two::new([1, 1], &old(), settings);
    two.push([10.0, 0.0]);
    two.sides[0].run(6.0);
    assert!(two.strikes.is_empty());
    let [one, other] = [&two.trains[0], &two.trains[1]].map(|train| two.sides[0].place(train[0]).z);
    assert!(one > other + 10.0, "{one} {other}");
}

#[test]
fn a_hard_hit_damages_both_ends_once() {
    let physics = rsz_physics::Settings {
        collisions: CollisionModel::Physical,
        ..Default::default()
    };
    let mut two = Two::new([3, 3], &physics, Settings::default());
    two.push([25.0, 0.0]);
    two.run(150);
    let crush = |side: usize, place: usize, end: End| {
        let id = two.trains[side][place];
        two.sides[side].state(id).couplers[end].crush
    };
    let (front, rear) = (crush(0, 0, End::Front), crush(1, 2, End::Rear));
    assert!(front > 0.15 && rear > 0.15, "{front} {rear}");
    assert!((front - rear).abs() < 0.05, "both alike: {front} {rear}");
    assert_eq!(crush(0, 2, End::Rear), 0.0);
    assert!(two.sides[0].state(two.trains[0][0]).couplers[End::Front].broken);
}

#[test]
fn an_impulse_which_makes_no_sense_does_nothing() {
    let mut two = Two::new([1, 1], &old(), Settings::default());
    let world = &mut two.sides[0].world;
    let ends = ((two.trains[0][0], End::Front), (two.trains[1][0], End::Rear));
    assert!(world.strike_between(ends.0, ends.1, f64::NAN).is_none());
    assert!(world.strike_between(ends.0, ends.1, -1.0).is_none());
    assert!(world.strike_between(ends.0, ends.0, 1.0).is_none());
    let strike = world.strike_between(ends.0, ends.1, 5.0).expect("both are there");
    assert!(!world.take_strike(&strike, f64::NAN));
    // the train of the other machine isn't pushed here
    let turned = world.strike_between(ends.1, ends.0, 5.0).expect("both are there");
    assert!((turned.impulse - strike.impulse).abs() < 1e-6 * strike.impulse);
    assert!(!world.take_strike(&turned, 1.0));
    assert!(
        !two.sides[0]
            .state(two.trains[0][0])
            .body
            .damage
            .has(Damage::DERAILED)
    );
}
