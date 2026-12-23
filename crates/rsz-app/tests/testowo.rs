// SPDX-License-Identifier: MPL-2.0
//! The small world of our own, from its files to somebody who walks in it.

use std::sync::{Arc, OnceLock};

use rsz_app::content::files::{OWN_SCENERY, mount, own_world};
use rsz_app::content::footing::{Floor, ModelGrid, build, cell_of, chunk_id};
use rsz_app::content::{Content, LoadFailure, Watch, Wish};
use rsz_app::world::runner::{Order, Runner};
use rsz_app::world::scene::Scene;
use rsz_app::world::still::{StillMaker, StillWorld};
use rsz_app::world::walking::Controls;
use rsz_app::world::{Act, Start, Thing, World, WorldMaker};
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{End, Frame, VehicleId};
use rsz_scenery::Item;

fn wish(scenery: &str) -> Wish {
    Wish {
        scenery: scenery.into(),
        ..Wish::default()
    }
}

/// The walk, loaded once for all tests.
fn content() -> &'static Arc<Content> {
    static CONTENT: OnceLock<Arc<Content>> = OnceLock::new();
    CONTENT.get_or_init(|| {
        let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
        let watch = Watch::default();
        Arc::new(Content::load(files, &wish(OWN_SCENERY), &watch).expect("it can be read"))
    })
}

#[test]
fn everything_of_it_is_found() {
    let content = content();
    assert_eq!(content.report.missing, Vec::<String>::new());
    assert_eq!(content.report.faults.0, 0, "no error in our own files");
    assert!(content.ground.triangles() > 3000);
    assert!(content.ground_materials.iter().all(Option::is_some));
    assert!(content.track_materials.values().all(Option::is_some));
    assert!(!content.wires.is_empty());
    let trains: Vec<usize> = content.trains.iter().map(|train| train.vehicles.len()).collect();
    assert_eq!(trains, [3, 3, 4]);
    assert!(
        content
            .trains
            .iter()
            .flat_map(|train| &train.vehicles)
            .all(|vehicle| vehicle.kind.is_some())
    );
}

#[test]
fn a_loading_can_be_stopped_and_a_missing_scenery_is_told() {
    let watch = Watch::default();
    watch.stop();
    let load = |name: &str, watch: &Watch| Content::load(content().files.clone(), &wish(name), watch).err();
    assert_eq!(load(OWN_SCENERY, &watch), Some(LoadFailure::Stopped));
    let Some(LoadFailure::Failed(message)) = load("nowhere.scn", &Watch::default()) else {
        panic!("there is no such scenery")
    };
    assert!(message.pl.contains("nowhere.scn"), "{message:?}");
}

fn world() -> StillWorld {
    StillWorld::new(content(), &Watch::default())
}

fn show(world: &mut StillWorld) -> Scene {
    let mut scene = Scene::default();
    world.show(&mut scene);
    scene
}

#[test]
fn the_trains_stand_on_their_tracks() {
    let content = content();
    let scene = show(&mut world());
    assert_eq!(scene.vehicles.len(), 10);
    for vehicle in &scene.vehicles {
        let pose = vehicle.motion.pose;
        let spot = content
            .network
            .nearest(pose.position, 3.0, |_| true)
            .expect("a track under it");
        assert!(
            spot.away < 0.12,
            "{} is {} m off its track",
            vehicle.name,
            spot.away
        );
        let up = pose.rotation * DVec3::Y;
        assert!(up.y > 0.98, "{}", vehicle.name);
    }
    // the coupled ones touch and know each other
    let by_name = |name: &str| {
        let found = scene
            .vehicles
            .iter()
            .find(|vehicle| vehicle.name.eq_ignore_ascii_case(name));
        found.unwrap_or_else(|| panic!("{name}"))
    };
    let (loco, coach) = (by_name("TEK4-007"), by_name("TWP2-011"));
    let apart = loco.motion.pose.position.distance(coach.motion.pose.position);
    let lengths = (loco.kind.length() + coach.kind.length()) * 0.5;
    assert!(
        (apart - lengths).abs() < 0.3,
        "{apart} between two vehicles of {lengths}"
    );
    assert_eq!(loco.coupled, [None, Some((coach.id, End::Front))]);
    assert_eq!(coach.coupled[0], Some((loco.id, End::Rear)));
}

/// A runner with the ground and the vehicles around the start, as the stage brings them.
fn runner() -> Runner {
    let content = content();
    let made = Box::new(StillMaker::default())
        .make(content, &Watch::default())
        .expect("a world");
    let Start::OnFoot { position, .. } = made.start else {
        panic!("one begins on the platform")
    };
    let mut runner = Runner::new(made.world, made.start);
    let grid = ModelGrid::new(&content.places.models);
    let middle = cell_of(position);
    for x in -1..=1 {
        for z in -2..=2 {
            let cell = (middle.0 + x, middle.1 + z);
            let piece = build(content, &grid, cell);
            runner.order(Order::Ground(chunk_id(cell), piece.chunk));
        }
    }
    for train in content.trains.iter().take(1) {
        for vehicle in &train.vehicles {
            let kind = vehicle.kind.as_ref().expect("its files");
            let (form, _) = kind.build_form(
                &content.files,
                &content.materials,
                &content.shelf,
                &content.diagnostics,
            );
            runner.order(Order::Form(Arc::clone(kind), Arc::new(form)));
        }
    }
    runner
}

fn go(runner: &mut Runner, seconds: f64, controls: Controls) {
    runner.order(Order::Controls(controls));
    let mut scenes = Vec::new();
    for _ in 0..(seconds * 20.0) as u32 {
        runner.advance(0.05, &mut scenes);
        scenes.clear();
    }
}

fn feet(runner: &Runner) -> (Frame, DVec3) {
    let player = runner.scene().player.expect("the player");
    (player.frame, player.feet)
}

#[test]
fn one_walks_from_the_platform_into_the_coach() {
    let mut runner = runner();
    go(&mut runner, 1.0, Controls::default());
    let (frame, start) = feet(&runner);
    assert_eq!(frame, Frame::World);
    assert!((start.y - 0.95).abs() < 0.2, "on the platform: {start}");

    // beside the door of the first coach which stands open towards the platform, looking at it
    let scene = Arc::clone(runner.scene());
    let coach = scene
        .vehicles
        .iter()
        .find(|vehicle| vehicle.name.eq_ignore_ascii_case("TWP2-011"))
        .expect("the coach");
    let form = {
        let content = content();
        let (form, _) = coach.kind.build_form(
            &content.files,
            &content.materials,
            &content.shelf,
            &content.diagnostics,
        );
        form
    };
    let (number, door) = form
        .openings
        .iter()
        .enumerate()
        .find(|(number, _)| coach.doors.get(*number).is_some_and(|open| *open > 0.9))
        .expect("the doors at the platform are open");
    let pose = coach.motion.pose;
    let outward = pose.rotation * DVec3::new(door.outward.x, 0.0, door.outward.y);
    let place = pose.to_parent(door.center) + outward * 1.4;
    let inward = -outward;
    let yaw = inward.x.atan2(inward.z);
    runner.order(Order::Place {
        frame: Frame::World,
        position: DVec3::new(place.x, place.y + 0.3, place.z),
        yaw,
    });
    go(&mut runner, 0.5, Controls::default());
    let ahead = Controls {
        forward: 1.0,
        ..Controls::default()
    };
    go(&mut runner, 2.0, ahead);
    let (frame, inside) = feet(&runner);
    assert_eq!(frame, Frame::Vehicle(coach.id), "in the coach, at {inside}");
    assert!(inside.x.abs() < 1.4 && inside.y > 0.7, "{inside}");
    assert!(number < form.openings.len());
}

#[test]
fn a_door_opens_and_closes_by_hand() {
    let mut runner = runner();
    let me = |runner: &Runner| Arc::clone(runner.scene());
    // the world shows its doors once it knows the forms
    go(&mut runner, 0.1, Controls::default());
    let scene = me(&runner);
    let coach = scene
        .vehicles
        .iter()
        .find(|vehicle| vehicle.doors.contains(&1.0))
        .expect("a train at the platform with its doors open");
    let opening = coach
        .doors
        .iter()
        .position(|open| *open == 1.0)
        .expect("one of them");
    let id = coach.id;
    runner.order(Order::Act(Act::Use(Thing::Door(id, opening))));
    go(&mut runner, 0.5, Controls::default());
    let open = me(&runner).vehicle(id).expect("it stays").doors[opening];
    assert!(open > 0.1 && open < 0.95, "on its way: {open}");
    go(&mut runner, 2.0, Controls::default());
    let scene = me(&runner);
    let coach = scene.vehicle(id).expect("it stays");
    assert_eq!(coach.doors[opening], 0.0);
    assert!(!coach.parts.is_empty());
}

#[test]
fn the_platform_sounds_like_stone_and_the_track_like_gravel() {
    let content = content();
    let grid = ModelGrid::new(&content.places.models);
    let Start::OnFoot { position, .. } = world().start(None, false) else {
        panic!("on foot")
    };
    let footing = build(content, &grid, cell_of(position)).footing;
    assert_eq!(footing.floor(position), Some(Floor::Stone));
    // between the rails, a little beside the sleepers' middle
    let spot = content
        .network
        .nearest(position, 30.0, |_| true)
        .expect("a track");
    let place = content
        .network
        .placement(spot.track, spot.path, spot.distance)
        .position;
    let footing = build(content, &grid, cell_of(place)).footing;
    assert_eq!(footing.floor(place + DVec3::Y * 0.2), Some(Floor::Gravel));
}

#[test]
fn a_blizzard_can_be_asked_for() {
    let mut world = world();
    let scene = show(&mut world);
    assert_eq!(scene.weather.snow, 0.0);
    world.act(Act::Weather(rsz_weather::Command::Preset {
        kind: Some(rsz_weather::Kind::Blizzard),
        seconds: 0.0,
    }));
    let me = rsz_app::world::walking::Walking::new(DVec3::ZERO, 0.0).me();
    for _ in 0..100 {
        world.step(0.01, &me);
    }
    let scene = show(&mut world);
    assert!(scene.weather.snow > 0.3, "{:?}", scene.weather);
}

#[test]
fn things_tell_their_names() {
    let mut world = world();
    world.act(Act::Look(Some(Thing::Vehicle(VehicleId(0)))));
    let looked = show(&mut world).looked.expect("an answer");
    assert!(
        looked.name.en.eq_ignore_ascii_case("TEK4-007"),
        "{:?}",
        looked.name
    );
    assert!(looked.facts.len() >= 3);
    world.act(Act::Look(None));
    assert!(show(&mut world).looked.is_none());
}

#[test]
fn a_cab_can_be_begun_in() {
    let world = world();
    assert_eq!(world.start(Some("tek4-007"), false), Start::Cab(VehicleId(0), 1));
    assert!(matches!(world.start(Some("nobody"), false), Start::OnFoot { .. }));
    let mut runner = Runner::new(Box::new(world), Start::Cab(VehicleId(0), 1));
    assert!(runner.is_waiting());
    let content = content();
    let kind = content.trains[0].vehicles[0].kind.as_ref().expect("its files");
    let (form, _) = kind.build_form(
        &content.files,
        &content.materials,
        &content.shelf,
        &content.diagnostics,
    );
    assert!(form.driver_seat(1).is_some());
    runner.order(Order::Form(Arc::clone(kind), Arc::new(form)));
    assert!(!runner.is_waiting());
    go(
        &mut runner,
        0.5,
        Controls {
            turned: DVec2::new(0.2, 0.0),
            ..Controls::default()
        },
    );
    let (frame, place) = feet(&runner);
    assert_eq!(frame, Frame::Vehicle(VehicleId(0)));
    assert!(place.z > 3.0, "in the front cab: {place}");
}

#[test]
fn both_scenarios_can_be_read() {
    let files = content().files.clone();
    let drive = Content::load(files, &wish("testowo_jazda.scn"), &Watch::default()).expect("the drive");
    assert!(
        drive
            .entries
            .iter()
            .any(|entry| matches!(entry.item, Item::Event(_)))
    );
    assert_eq!(drive.report.faults.0, 0);
}
