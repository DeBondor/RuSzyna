// SPDX-License-Identifier: MPL-2.0
//! A car hit by a train at a level crossing: thrown aside, tipped over in the field, and in the way of the next one.

use std::collections::VecDeque;
use std::f64::consts::FRAC_PI_2;

use rsz_core::Pose;
use rsz_physics::collisions::derail::is_road_wreck;
use rsz_physics::types::Damage;
use rsz_vehicle_def::fiz::Category;

use super::super::network::ShownPlace;
use super::*;

/// How high the field is beside the road.
const FIELD: f64 = -0.2;
/// The train has hit the car by then, and stops \[s\].
const HITS: f64 = 2.5;

/// A road along x over a line along z in a field, and a car on the rails.
fn crossing() -> (Scene, VehicleId) {
    let mut layout = Layout::default();
    layout.plain("line", at(0.0, -400.0), at(0.0, 400.0));
    layout.road("road", at(-200.0, 0.0), at(200.0, 0.0), 6.0);
    let mut scene = Scene::new(&layout);
    scene.ground = Field::level(FIELD);
    let car = stock_with(|fiz| {
        fiz.body.category = Category::Road;
        fiz.body.empty_mass = 1000.0;
        fiz.body.rotating_mass = 50.0;
        (fiz.body.length, fiz.body.width, fiz.body.height) = (4.0, 1.7, 1.4);
        (fiz.wheels.axles, fiz.wheels.bogie_distance) = (2, 2.5);
        (fiz.wheels.diameter, fiz.wheels.inertia) = (0.6, 10.0);
    });
    let car = scene.put_with("car", "road", 202.0, |placing| placing.stock = car);
    (scene, car)
}

/// A train of three comes at so many km/h, its head 20 m before the middle of the road.
fn send(scene: &mut Scene, speed: f64) -> Vec<VehicleId> {
    let train = scene.train("wagon", "line", 380.0, 3);
    scene.push(&train, speed / 3.6);
    train
}

/// The train goes on for a while and stops then, as with its brakes on. Returns how much slower it was before that \[m/s\].
fn hit_and_stop(scene: &mut Scene, speed: f64) -> (Vec<VehicleId>, f64) {
    let train = send(scene, speed);
    scene.run(HITS);
    let lost = speed / 3.6 - scene.state(train[0]).body.velocity.abs();
    scene.push(&train, 0.0);
    (train, lost)
}

/// The lowest corner of the box of a car, as it is drawn.
fn lowest(scene: &Scene, id: VehicleId) -> f64 {
    let vehicle = scene.world.vehicle(id).expect("there");
    let (frame, made) = (vehicle.state.frame, &vehicle.stock.definition.fiz.body);
    let mut lowest = f64::INFINITY;
    for (along, across, up) in [0, 1, 2, 3, 4, 5, 6, 7].map(|n| (n & 1, n >> 1 & 1, n >> 2)) {
        let corner = frame.position
            + frame.front * (made.length * (f64::from(along) - 0.5))
            + frame.left * (made.width * (f64::from(across) - 0.5))
            + frame.up * (made.height * f64::from(up));
        lowest = lowest.min(corner.y);
    }
    lowest
}

#[test]
fn a_car_hit_by_a_train_ends_on_its_side_in_the_field() {
    let (mut scene, car) = crossing();
    let (train, lost) = hit_and_stop(&mut scene, 60.0);
    let mut turned = 0.0_f64;
    for _ in 0..1000 {
        scene.frame();
        let motion = &scene.state(car).off_track;
        turned = turned.max(motion.yaw().abs());
        assert!(scene.place(car).is_finite());
    }
    let state = scene.state(car);
    let motion = &state.off_track;
    assert!(
        is_road_wreck(state) && motion.is_lying() && motion.is_at_rest(),
        "{motion:?}"
    );
    assert!(turned > 0.01, "{turned}");
    // on its side, on the ground of the field, past the edge of the road
    let frame = scene.world.vehicle(car).expect("there").state.frame;
    assert!(
        (frame.up.angle_between(DVec3::Y) - FRAC_PI_2).abs() < 0.2,
        "{frame:?}"
    );
    assert!(frame.position.z > 4.0, "{frame:?}");
    let low = lowest(&scene, car);
    assert!((FIELD - 0.02..0.02).contains(&low), "{low}");
    // of 180 t of the train the car took a little: its own mass at the speed it left with
    assert!((0.05..1.0).contains(&lost), "{lost}");
    assert!(!scene.state(train[0]).body.damage.has(Damage::DERAILED));
}

#[test]
fn without_a_field_it_stays_on_its_tyres() {
    // as in a run of the original without the ground: nothing but asphalt, which the tyres slide over
    let (mut scene, car) = crossing();
    scene.ground = Field::default();
    hit_and_stop(&mut scene, 60.0);
    scene.run(20.0);
    let motion = &scene.state(car).off_track;
    assert!(motion.is_at_rest() && motion.tipping == 0.0, "{motion:?}");
}

/// Two machines at the same crossing: one has the train, the other one the car. Each hears of the other a moment late.
struct Apart {
    with_train: Scene,
    with_car: Scene,
    train: Vec<VehicleId>,
    car: VehicleId,
    /// What is under way to the one with the car, and to the one with the train.
    places: VecDeque<ShownPlace>,
    poses: VecDeque<Option<(Pose, bool)>>,
}

impl Apart {
    /// The frames news take, some 100 ms.
    const LATE: usize = 5;

    fn new(speed: f64) -> Self {
        let (mut with_train, car) = crossing();
        let (mut with_car, _) = crossing();
        let train = send(&mut with_train, speed);
        assert_eq!(send(&mut with_car, speed), train);
        with_train.world.set_replica(car, true);
        for id in &train {
            with_car.world.set_replica(*id, true);
        }
        Self {
            with_train,
            with_car,
            train,
            car,
            places: VecDeque::new(),
            poses: VecDeque::new(),
        }
    }

    fn frame(&mut self) {
        self.with_train.frame();
        self.with_car.frame();
        let head = self.train[0];
        let world = &self.with_train.world;
        let anchor = world
            .train_place(head, &self.with_train.network)
            .expect("on its track");
        self.places.push_back(ShownPlace {
            anchor,
            travelled: anchor.travelled,
            speed: anchor.speed,
            acceleration: anchor.acceleration,
        });
        let motion = &self.with_car.state(self.car).off_track;
        let vehicle = self.with_car.world.vehicle(self.car).expect("there");
        self.poses.push_back(
            motion
                .active
                .then(|| (vehicle.state.frame.pose(), motion.is_at_rest())),
        );
        if self.places.len() > Self::LATE {
            let place = self.places.pop_front().expect("some");
            let network = &mut self.with_car.network;
            assert!(self.with_car.world.show_train(head, &place, network));
        }
        if self.poses.len() > Self::LATE
            && let Some((pose, rests)) = self.poses.pop_front().expect("some")
        {
            let laid = Some((&pose, rests));
            let network = &self.with_train.network;
            assert!(self.with_train.world.show_off_track(self.car, laid, network));
        }
    }
}

#[test]
fn two_machines_see_the_same_wreck_and_the_train_is_hit_once() {
    let (mut alone, _) = crossing();
    let lost_alone = hit_and_stop(&mut alone, 60.0).1;

    let mut apart = Apart::new(60.0);
    for _ in 0..(HITS / 0.02) as usize {
        apart.frame();
    }
    let lost = 60.0 / 3.6 - apart.with_train.state(apart.train[0]).body.velocity.abs();
    let train = apart.train.clone();
    apart.with_train.push(&train, 0.0);
    for _ in 0..1000 {
        apart.frame();
    }
    let car = apart.car;
    let [there, here] = [&apart.with_car, &apart.with_train].map(|scene| {
        let motion = &scene.state(car).off_track;
        assert!(motion.is_at_rest() && motion.is_lying(), "{motion:?}");
        scene.world.vehicle(car).expect("there").state.frame
    });
    assert!(
        there.position.distance(here.position) < 1e-9,
        "{there:?}, {here:?}"
    );
    assert!(there.pose().rotation.angle_between(here.pose().rotation) < 1e-6);
    // the size of the car, not that of a wagon
    let print = |scene: &Scene| {
        let vehicle = scene.world.vehicle(car).expect("there");
        vehicle.body_print(scene.state(car))
    };
    let (true_one, shown) = (print(&apart.with_car), print(&apart.with_train));
    assert!(
        (true_one.half_length - shown.half_length).abs() < 1e-6,
        "{shown:?}"
    );
    // braked as by the hit with both on one machine, not again in every frame the news took. What it takes to push the wreck on
    // over the ground is missing: only the machine with the car knows of it
    assert!(
        (0.6 * lost_alone..1.05 * lost_alone).contains(&lost),
        "{lost} against {lost_alone}"
    );
    assert!(
        !apart
            .with_train
            .state(apart.train[0])
            .body
            .damage
            .has(Damage::DERAILED)
    );
}

#[test]
fn the_next_train_meets_the_wreck() {
    let (mut scene, car) = crossing();
    let first = hit_and_stop(&mut scene, 60.0).0;
    scene.run(20.0);
    for id in first {
        assert!(scene.world.remove(&mut scene.network, id));
    }
    let place = scene.place(car);
    // it lies by the line or on it; the next train finds it in the middle of the rails
    scene.world.nudge(car, DVec3::new(-place.x, 0.0, 0.0));
    scene.run(1.0);
    let place = scene.place(car);
    let next = scene.train("next", "line", 380.0, 3);
    scene.push(&next, 40.0 / 3.6);
    let before = scene.state(next[0]).body.velocity.abs();
    scene.run(8.0);
    assert!(
        scene.place(car).distance(place) > 3.0,
        "{} from {place}",
        scene.place(car)
    );
    let lost = before - scene.state(next[0]).body.velocity.abs();
    assert!((0.01..1.5).contains(&lost), "{lost}");
}

#[test]
fn a_car_saved_as_it_tips_over_goes_on_the_same() {
    let (mut scene, car) = crossing();
    let train = send(&mut scene, 60.0);
    let is_tipping = |scene: &Scene| scene.state(car).off_track.tipping > 1.0;
    while !is_tipping(&scene) {
        assert!(scene.world.time() < 20.0, "it never tips");
        scene.frame();
    }
    scene.push(&train, 0.0);
    let sent = postcard::to_allocvec(&scene.world.snapshot()).expect("it can be written");
    let saved: WorldSnapshot = postcard::from_bytes(&sent).expect("it can be read");
    let (tracks, wires) = (scene.network.save(), scene.wires.save());
    scene.run(10.0);
    let after = (
        scene.state(car).clone(),
        scene.world.vehicle(car).expect("there").state.frame,
    );
    assert!(after.0.off_track.is_lying());
    scene.network.restore(&tracks);
    scene.wires.restore(&wires);
    scene
        .world
        .restore(&saved, &scene.network, &mut |_| None)
        .expect("it fits");
    let tipped = scene.state(car).off_track.tipping;
    assert!((1.0..1.5).contains(&tipped), "{tipped}");
    scene.run(10.0);
    // to the bit, though its ground was gathered anew
    assert_eq!(*scene.state(car), after.0);
    assert_eq!(scene.world.vehicle(car).expect("there").state.frame, after.1);
}
