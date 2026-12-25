// SPDX-License-Identifier: MPL-2.0

use super::*;
use rsz_core::glam::{DQuat, DVec2, DVec3};
use rsz_core::{Frame, Pose, VehicleId};
use rsz_walk::VehicleMotion;
use rsz_walk::ground::GroundChunk;
use rsz_walk::mesh::Surface;

use crate::world::scene::Scene;
use crate::world::walking::Controls;
use crate::world::{Act, Me, News, Start, World};

/// A world in which nothing is but the time.
#[derive(Default)]
struct Empty {
    steps: u32,
    acts: Vec<Act>,
    breaks_at: Option<u32>,
}

impl World for Empty {
    fn step(&mut self, _: f64, _: &Me) {
        self.steps += 1;
        assert!(self.breaks_at != Some(self.steps), "it was told to break");
    }

    fn act(&mut self, act: Act) {
        self.acts.push(act);
    }

    fn show(&mut self, scene: &mut Scene) {
        scene.weather.seconds = f64::from(self.steps) * 0.01;
    }

    fn take_news(&mut self) -> Vec<News> {
        if self.steps == 3 {
            vec![News::Caption("three".into())]
        } else {
            Vec::new()
        }
    }
}

const START: Start = Start::OnFoot {
    position: DVec3::new(0.0, 1.0, 0.0),
    yaw: 0.0,
};

fn floor() -> Order {
    let points = [
        [-40.0, 0.0, -40.0],
        [40.0, 0.0, -40.0],
        [40.0, 0.0, 40.0],
        [-40.0, 0.0, 40.0],
    ];
    let chunk = GroundChunk::from_indexed(DVec3::ZERO, &points, &[0, 1, 2, 0, 2, 3], Surface::Floor);
    Order::Ground(1, Arc::new(chunk))
}

fn runner() -> Runner {
    let mut runner = Runner::new(Box::<Empty>::default(), START);
    runner.order(floor());
    runner
}

#[test]
fn steps_come_as_the_time_goes() {
    let mut runner = runner();
    let mut scenes = Vec::new();
    for _ in 0..60 {
        runner.advance(1.0 / 60.0, &mut scenes);
    }
    assert_eq!(scenes.len(), 100);
    assert!((scenes.last().expect("a scene").time - 1.0).abs() < 1e-9);
    // a halt isn't made up for as a whole
    scenes.clear();
    runner.advance(30.0, &mut scenes);
    assert_eq!(scenes.len(), 25);
}

#[test]
fn a_pause_stands_still_but_shows_changes() {
    let mut runner = runner();
    let mut scenes = Vec::new();
    runner.order(Order::Pace(Pace {
        paused: true,
        speed: 1.0,
    }));
    runner.advance(5.0, &mut scenes);
    assert_eq!((scenes.len(), scenes[0].time), (1, 0.0));
    runner.order(Order::Pace(Pace {
        paused: false,
        speed: 10.0,
    }));
    scenes.clear();
    runner.advance(0.1, &mut scenes);
    assert_eq!(scenes.len(), 100);
}

#[test]
fn news_come_once() {
    let mut runner = runner();
    runner.advance(0.05, &mut Vec::new());
    let news = Happened::News(News::Caption("three".into()));
    let count = runner
        .take_happened()
        .iter()
        .filter(|happened| **happened == news)
        .count();
    assert_eq!(count, 1);
    assert!(runner.take_happened().is_empty());
}

#[test]
fn the_player_falls_to_the_floor_walks_and_turns() {
    let mut runner = Runner::new(Box::<Empty>::default(), START);
    let mut scenes = Vec::new();
    let feet = |runner: &Runner| runner.scene().player.expect("the player").feet;
    runner.advance(0.2, &mut scenes);
    assert_eq!(feet(&runner).y, 1.0, "nobody falls while there is no ground");
    runner.order(floor());
    for _ in 0..10 {
        runner.advance(0.1, &mut scenes);
    }
    assert!(feet(&runner).y.abs() < 1e-3, "{}", feet(&runner));
    let ahead = Controls {
        forward: 1.0,
        // a quarter turn to the left: from +z to +x
        turned: DVec2::new(std::f64::consts::FRAC_PI_2, 0.0),
        ..Controls::default()
    };
    runner.order(Order::Controls(ahead));
    for _ in 0..20 {
        runner.advance(0.1, &mut scenes);
    }
    let went = feet(&runner);
    assert!(went.x > 2.5 && went.z.abs() < 0.2, "{went}");
    let player = runner.scene().player.expect("the player");
    assert_eq!(player.turned, ahead.turned);
}

#[test]
fn the_scene_of_a_moment_lies_between_two() {
    let at = |time: f64| {
        Arc::new(Scene {
            time,
            ..Scene::default()
        })
    };
    let scenes: VecDeque<_> = [0.0, 0.01, 0.02, 0.03].map(at).into();
    let time = |since: f64| pick(&scenes, since).time;
    assert!((time(0.0) - (0.03 - BEHIND)).abs() < 1e-9);
    assert!((time(0.005) - (0.035 - BEHIND)).abs() < 1e-9);
    // the thread is late: the last one is held
    assert_eq!(time(1.0), 0.03);
    let paused: VecDeque<_> = [Arc::new(Scene {
        time: 5.0,
        pace: Pace {
            paused: true,
            speed: 1.0,
        },
        ..Scene::default()
    })]
    .into();
    assert_eq!(pick(&paused, 0.0).time, 5.0);
}

#[test]
fn the_thread_keeps_the_time_of_the_clock() {
    let thread = WorldThread::start(runner()).expect("a thread");
    std::thread::sleep(Duration::from_millis(500));
    let start = Instant::now();
    let first = thread.scene(start).time;
    std::thread::sleep(Duration::from_millis(500));
    let now = Instant::now();
    let went = thread.scene(now).time - first;
    let passed = (now - start).as_secs_f64();
    // the machine may be busy with other work
    assert!((went - passed).abs() < 0.1, "{went} s in {passed} s");
    assert!(thread.is_running());
}

#[test]
fn a_world_which_breaks_is_told_of() {
    let world = Empty {
        breaks_at: Some(5),
        ..Empty::default()
    };
    let thread = WorldThread::start(Runner::new(Box::new(world), START)).expect("a thread");
    let start = Instant::now();
    while thread.is_running() && start.elapsed().as_secs() < 5 {
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(!thread.is_running());
    // the last scene is still there to be drawn
    assert!(thread.scene(Instant::now()).player.is_some());
}

#[test]
fn a_moving_frame_is_drawn_between_its_places() {
    let pose = |x: f64| Pose {
        position: DVec3::new(x, 0.0, 0.0),
        rotation: DQuat::IDENTITY,
    };
    let kind = Arc::new(crate::content::vehicle::VehicleKind {
        folder: "dynamic/made/".into(),
        type_name: "box".into(),
        skin: None,
        load: None,
        def: rsz_vehicle_def::VehicleDef::default(),
        loads: Default::default(),
        marks: 0,
        models: Vec::new(),
    });
    let at = |time: f64, x: f64| {
        Arc::new(Scene {
            time,
            vehicles: vec![crate::world::scene::VehicleScene {
                id: VehicleId(3),
                name: "box".into(),
                kind: Arc::clone(&kind),
                motion: VehicleMotion::at(pose(x)),
                shake: crate::world::scene::VehicleShake::default(),
                parts: Arc::from([]),
                doors: Arc::from([]),
                coupled: [None; 2],
                lamps: Arc::from([]),
                works: Arc::default(),
            }],
            ..Scene::default()
        })
    };
    let scene = blend::scene(&at(0.0, 10.0), &at(0.01, 10.4), 0.25);
    let place = scene.pose(Frame::Vehicle(VehicleId(3))).expect("it is there");
    assert!((place.position.x - 10.1).abs() < 1e-9);
    assert!(scene.pose(Frame::Vehicle(VehicleId(4))).is_none());
}
