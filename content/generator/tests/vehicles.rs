// SPDX-License-Identifier: MPL-2.0
//! The vehicles are read back, and somebody walks through them.

mod common;

use std::collections::BTreeSet;
use std::sync::Arc;

use common::{FILES, WORLD, count, model, named, silent, text};
use rsz_core::glam::{DVec2, DVec3};
use rsz_core::{End, Frame, Pose, VehicleId, WalkerId};
use rsz_model::Submodel;
use rsz_text::Diagnostics;
use rsz_vehicle_def::cab::{CabDef, CabModel, CabPlace, CabSound, Control, Shows};
use rsz_vehicle_def::fiz::{FizDef, read_fiz};
use rsz_vehicle_def::mmd::{Mmd, SoundSlot, Vehicle, read_mmd};
use rsz_walk::ground::GroundChunk;
use rsz_walk::mesh::Surface;
use rsz_walk::vehicle::{OpeningKind, Side};
use rsz_walk::{
    Body, BuildReport, CabHint, Crowd, DriverHint, PartRole, RawPart, VehicleHints, VehicleMotion,
    VehicleWalk, WalkConfig, WalkInput, WalkWorld, Walker, build_vehicle, step,
};

const FOLDER: &str = "dynamic/testowo";
const TYPES: [&str; 5] = ["tek4", "twp2a", "twp2b", "twe1", "twk1"];

fn fiz(kind: &str) -> FizDef {
    let log = Diagnostics::default();
    let def = read_fiz(&*WORLD, &format!("{FOLDER}/"), &format!("{kind}.fiz"), &log)
        .unwrap_or_else(|e| panic!("{kind}: {e}"));
    silent(kind, &log);
    def
}

fn mmd(kind: &str) -> Mmd {
    let log = Diagnostics::default();
    let fiz = fiz(kind);
    let vehicle = Vehicle {
        name: "TEST-001",
        type_name: kind,
        skin: "none",
        fiz: &fiz,
    };
    let mmd = read_mmd(&*WORLD, &format!("{FOLDER}/"), &vehicle, None, &log)
        .unwrap_or_else(|e| panic!("{kind}: {e}"));
    silent(kind, &log);
    mmd
}

fn place(number: u8) -> CabPlace {
    if number == 1 {
        CabPlace::Front
    } else {
        CabPlace::Rear
    }
}

fn cab(mmd: &Mmd, number: u8) -> &CabDef {
    mmd.cabs
        .get(place(number))
        .unwrap_or_else(|| panic!("no cab {number}"))
}

/// The path of a model the `.mmd` names, without its ending.
fn path(name: &str) -> String {
    format!("{FOLDER}/{}", name.trim_end_matches(".t3d"))
}

fn cab_path(cab: &CabDef) -> String {
    match &cab.model {
        CabModel::File(name) => path(name),
        other => panic!("the cab has the model {other:?}"),
    }
}

fn point(p: [f32; 3]) -> DVec3 {
    DVec3::from_array(p.map(f64::from))
}

/// The names of all submodels of a model, in lower case.
fn parts(path: &str) -> Vec<String> {
    model(path, true)
        .iter()
        .map(|(_, s)| s.name.to_lowercase())
        .collect()
}

#[test]
fn every_definition_is_read_without_complaint() {
    let found: BTreeSet<&str> = named("dynamic/", ".fiz").collect();
    assert_eq!(found.len(), TYPES.len());
    for kind in TYPES {
        let def = fiz(kind);
        assert!(
            def.body.empty_mass > 10_000.0 && def.body.max_speed >= 100.0,
            "{kind}"
        );
        // as long over the buffers as the model
        let bounds = model(&path(&mmd(kind).models.main), true).bounds().unwrap();
        let long = f64::from(bounds.max.z - bounds.min.z);
        assert!(
            (long - def.body.length).abs() < 0.06,
            "{kind}: {long} m, not {}",
            def.body.length
        );
        let wide = f64::from(bounds.max.x - bounds.min.x);
        assert!(
            (wide - def.body.width).abs() < 0.4,
            "{kind}: {wide} m wide, not {}",
            def.body.width
        );
    }
}

#[test]
fn the_locomotive_can_pull() {
    let def = fiz("tek4");
    assert_eq!(def.wheels.powered_axles, 4);
    assert_eq!(def.control.main_positions, def.series.resistor_positions);
    assert_eq!(
        usize::try_from(def.control.main_positions).unwrap() + 1,
        def.series.resistors.len()
    );
    // positions -2 (cut off) and -1 to 6
    assert_eq!(def.brakes.pressure_table.len(), 9);
    assert!(def.power.engine.collector().is_some_and(|c| c.count == 2));
}

#[test]
fn everything_the_mmd_moves_is_in_the_models() {
    for kind in TYPES {
        let (mmd, fiz) = (mmd(kind), fiz(kind));
        let models = &mmd.models;
        let outside = parts(&path(&models.main));
        let has = |name: String| {
            assert_eq!(
                outside.iter().filter(|n| **n == name).count(),
                1,
                "{kind}: {name}"
            )
        };
        let each = |prefix: &Option<String>, n: i32| {
            let prefix = prefix
                .as_ref()
                .unwrap_or_else(|| panic!("{kind}: a prefix is missing"));
            (1..=n).for_each(|i| has(format!("{prefix}{i}")));
        };
        let moves = &models.animations;
        assert_eq!(moves.wheels, fiz.wheels.axles, "{kind}");
        each(&models.wheels, moves.wheels);
        if moves.doors > 0 {
            each(&models.doors, moves.doors);
        }
        (1..=moves.bogies).for_each(|i| has(format!("bogie{i}")));
        if moves.pantographs > 0 {
            let pantographs = &models.pantographs;
            let arms = pantographs.lower_arms.iter().chain(&pantographs.upper_arms);
            arms.chain([&pantographs.shoes])
                .for_each(|prefix| each(prefix, moves.pantographs));
        }
        for name in [
            "buffer_left01",
            "buffer_right01",
            "buffer_left02",
            "buffer_right02",
        ] {
            has(name.into());
        }
        for name in [
            "coupler1_on",
            "coupler2_off",
            "cpneumatic1_on",
            "endsignal12_on",
            "endtab2_on",
        ] {
            has(name.into());
        }
        for (load, choice) in &models.loads {
            assert!(
                fiz.load.accepted.iter().any(|l| l.name == *load),
                "{kind} takes no {load}"
            );
            for name in choice.names() {
                let path = format!("{}.t3d", path(name));
                assert!(FILES.contains_key(&path), "{kind}: there is no {path}");
            }
        }
        assert_eq!(
            models.interior.is_some(),
            !kind.starts_with("tw") || kind.starts_with("twp2"),
            "{kind}"
        );
        if let Some(interior) = &models.interior {
            assert!(!parts(&path(interior)).is_empty());
        }
    }
}

#[test]
fn the_vehicles_have_names_for_their_sounds() {
    for kind in TYPES {
        let mmd = mmd(kind);
        let sounds = &mmd.sounds;
        assert!(sounds.devices.len() >= 2, "{kind}");
        assert_eq!(
            sounds.wheel_clatter.len(),
            usize::try_from(mmd.models.animations.wheels).unwrap(),
            "{kind}"
        );
        let all = sounds
            .devices
            .values()
            .map(|s| &s.sound)
            .chain(sounds.wheel_clatter.iter().map(|w| &w.sound));
        for file in all.flat_map(|s| s.files()) {
            // what the file does not give has the names of the original
            assert!(
                file.starts_with("testowo/") || !file.contains('/'),
                "{kind}: {file}"
            );
        }
    }
}

#[test]
fn the_locomotive_has_the_sounds_of_its_cab() {
    let mmd = mmd("tek4");
    for (sound, file) in [
        (CabSound::Buzzer, "testowo/brzeczyk"),
        (CabSound::Switch, "testowo/przelacznik"),
        (CabSound::MainController, "testowo/przelacznik"),
        (CabSound::BrakeValveAir, "testowo/luzowanie"),
        (CabSound::BrakeValveFilling, "testowo/luzowanie"),
    ] {
        assert_eq!(mmd.cab_sounds[&sound].files(), [file], "{sound:?}");
    }
    let device = |slot| {
        let found = mmd.sounds.devices.get(&slot);
        &found.unwrap_or_else(|| panic!("{slot:?} is missing")).sound
    };
    assert_eq!(device(SoundSlot::MotorRelay).files(), ["testowo/stycznik"]);
    // by the turns of a motor in a second, 34 at the top speed: there the recording sounds as it was made
    let motor = &device(SoundSlot::TractionMotor).frequency;
    assert!(
        (motor.offset + motor.factor * 34.0 - 1.0).abs() < 0.05,
        "{motor:?}"
    );
}

#[test]
fn every_device_of_the_cab_is_in_its_model() {
    let mmd = mmd("tek4");
    for number in [1, 2] {
        let cab = cab(&mmd, number);
        let path = cab_path(cab);
        let there = parts(&path);
        assert!(
            cab.controls.len() > 25 && cab.lamps.len() > 5,
            "{} and {}",
            cab.controls.len(),
            cab.lamps.len()
        );
        for gauge in cab.controls.iter().map(|c| &c.gauge) {
            assert!(
                there.contains(&gauge.submodel.to_lowercase()),
                "{path}: there is no {}",
                gauge.submodel
            );
        }
        for lamp in &cab.lamps {
            let name = lamp.button.submodel.to_lowercase();
            // a lamp is a pair of submodels
            for state in ["on", "off"] {
                assert!(
                    there.contains(&format!("{name}_{state}")),
                    "{path}: there is no {name}_{state}"
                );
            }
        }
        // a cab is read to the end of the file, with the other one in it
        let own = cab.controls.iter().filter(|c| c.cab == place(number));
        for (shows, n) in count(own.map(|c| format!("{:?}", c.shows))) {
            assert_eq!(n, 1, "{shows} comes {n} times");
        }
        for control in [
            Control::MainCtrl,
            Control::ScndCtrl,
            Control::DirKey,
            Control::BrakeCtrl,
            Control::LocalBrake,
            Control::Tachometer,
            Control::MainOnButton,
        ] {
            let own = cab.controls.iter().filter(|c| c.cab == place(number));
            assert_eq!(
                own.filter(|c| c.shows == Shows::Control(control)).count(),
                1,
                "{control:?}"
            );
        }
        // the eyes are in the cab
        let [low, high] = cab.room.map(point);
        assert!(low.x < high.x && low.y <= high.y && low.z < high.z);
        for eyes in [cab.standing, cab.sitting] {
            let eyes = point(eyes.expect("the driver has a place"));
            assert!(
                (low.x..high.x).contains(&eyes.x) && (low.z..high.z).contains(&eyes.z),
                "{eyes}"
            );
            assert!((low.y + 0.5..=high.y + 1.8).contains(&eyes.y), "{eyes}");
        }
    }
}

type Loaded = Vec<(String, PartRole, Vec<[f32; 3]>, Vec<u32>)>;

fn load(path: &str, role: PartRole, out: &mut Loaded) {
    let model = model(path, true);
    let mut names: Vec<String> = Vec::new();
    for (_, s) in model.iter() {
        let own = s.name.to_lowercase();
        names.push(match s.parent() {
            Some(p) => format!("{}/{own}", names[p.index()]),
            None => own,
        });
    }
    for part in model.parts(|s: &Submodel| s.visible) {
        out.push((
            names[part.id.index()].clone(),
            role,
            part.positions().iter().map(|p| p.to_array()).collect(),
            part.geometry.indices().to_vec(),
        ));
    }
}

/// Everything there is to walk on in a vehicle, with its `.walk.toml`.
fn walk(kind: &str) -> (VehicleWalk, BuildReport) {
    let (mmd, def) = (mmd(kind), fiz(kind));
    let mut all = Loaded::new();
    load(&path(&mmd.models.main), PartRole::Exterior, &mut all);
    if let Some(interior) = &mmd.models.interior {
        load(&path(interior), PartRole::Interior, &mut all);
    }
    let mut hints = VehicleHints {
        size: Some(DVec3::new(def.body.width, def.body.height, def.body.length)),
        door_prefix: mmd.models.doors.clone(),
        ..VehicleHints::default()
    };
    if kind == "tek4" {
        for number in [1, 2] {
            let cab = cab(&mmd, number);
            load(&cab_path(cab), PartRole::Cab(number), &mut all);
            let [min, max] = cab.room.map(point);
            hints.cabs.push(CabHint {
                cab: number,
                min,
                max,
            });
            hints.drivers.push(DriverHint {
                cab: number,
                eyes: point(cab.sitting.expect("the driver has a seat")),
            });
        }
    }
    let file = format!("{FOLDER}/{kind}.walk.toml");
    let config = WalkConfig::parse(&file, text(&file)).unwrap_or_else(|e| panic!("{e}"));
    let parts: Vec<RawPart> = all
        .iter()
        .map(|(name, role, points, indices)| RawPart {
            name,
            role: *role,
            points,
            indices,
        })
        .collect();
    build_vehicle(&parts, &hints, &config)
}

/// Goes from place to place on foot. The way is given in the world, in which the vehicles stand unturned.
fn go(world: &WalkWorld, from: Frame, way: &[DVec3]) {
    let body = Body::default();
    let (crowd, dt) = (Crowd::default(), 1.0 / 60.0);
    let place = |who: &Walker| world.pose(who.frame).unwrap().to_parent(who.position);
    let start = world.pose(from).unwrap().to_local(way[0]);
    let mut who = Walker::new(from, start, 0.0, &body);
    let input = WalkInput {
        forward: 1.0,
        ..WalkInput::default()
    };
    for goal in &way[1..] {
        let mut left = 20.0;
        loop {
            let at = place(&who);
            let to = DVec2::new(goal.x - at.x, goal.z - at.z);
            if to.length() < 0.12 {
                break;
            }
            left -= dt;
            assert!(left > 0.0, "stuck at {at:.2} on the way to {goal:.2}");
            who.yaw = to.x.atan2(to.y);
            who = step(&who, &input, dt, world, &crowd, WalkerId(1), &body).walker;
        }
        // down from the edge of a step
        for _ in 0..30 {
            who = step(&who, &WalkInput::default(), dt, world, &crowd, WalkerId(1), &body).walker;
        }
        let at = place(&who);
        assert!((at.y - goal.y).abs() < 0.12, "at {at:.2} instead of {goal:.2}");
    }
}

fn standing(at: DVec3) -> VehicleMotion {
    VehicleMotion::at(Pose {
        position: at,
        ..Pose::IDENTITY
    })
}

fn openings(walk: &VehicleWalk, kind: OpeningKind) -> usize {
    walk.openings.iter().filter(|o| o.kind == kind).count()
}

#[test]
fn coaches_can_be_walked_through() {
    for (kind, seats) in [("twp2a", 64), ("twp2b", 48)] {
        let (walk, report) = walk(kind);
        assert_eq!(openings(&walk, OpeningKind::Side(Side::Left)), 2, "{kind}");
        assert_eq!(openings(&walk, OpeningKind::Side(Side::Right)), 2, "{kind}");
        for end in [End::Front, End::Rear] {
            assert!(
                walk.gangway(end).is_some(),
                "{kind} has no gangway at its {end:?}"
            );
        }
        assert_eq!(walk.seats.len(), seats, "{kind}");
        assert!(
            report.reachable > 0.97,
            "{kind}: only {:.2} can be reached; {:?}",
            report.reachable,
            report.notes
        );
        assert!(report.room_area > 15.0, "{kind}: {:.1} m2", report.room_area);
    }
}

/// From a platform through both the coaches onto the platform at the other side.
#[test]
fn passengers_get_in_and_out_and_pass_between_the_coaches() {
    let rail = DVec3::new(100.0, 5.0, -300.0);
    let length = fiz("twp2a").body.length;
    let (open, compartments) = (VehicleId(1), VehicleId(2));
    let mut world = WalkWorld::new();
    world.add_vehicle(open, Arc::new(walk("twp2a").0), standing(rail));
    world.add_vehicle(
        compartments,
        Arc::new(walk("twp2b").0),
        standing(rail - DVec3::Z * length),
    );
    assert!(world.couple((open, End::Rear), (compartments, End::Front)));
    world.set_side_doors(open, Side::Left, 1.0);
    world.set_side_doors(compartments, Side::Right, 1.0);
    // the platforms of our line, 0.55 m over the rail and 1.68 m from the middle of the track
    for (id, side) in [(0, 1.0), (1, -1.0)] {
        let (near, far) = (side * 1.68, side * 5.0);
        let points = [
            [near, 0.55, -40.0],
            [near, 0.55, 20.0],
            [far, 0.55, 20.0],
            [far, 0.55, -40.0],
        ];
        let up = if side > 0.0 {
            [0, 1, 2, 0, 2, 3]
        } else {
            [0, 2, 1, 0, 3, 2]
        };
        let chunk = GroundChunk::from_indexed(rail, &points, &up, Surface::Floor);
        world.add_chunk(id, Arc::new(chunk));
    }
    let (door, floor, corridor) = (7.9, 1.15, 0.88);
    let second = |x: f64, y: f64, z: f64| DVec3::new(x, y, z - length);
    let way = [
        DVec3::new(3.0, 0.55, door),
        DVec3::new(0.6, floor, door),
        DVec3::new(0.0, floor, 7.4),
        DVec3::new(0.0, floor, -7.4),
        DVec3::new(0.0, floor, -8.9),
        second(0.0, floor, 8.9),
        second(corridor, floor, 7.4),
        second(corridor, floor, -0.8),
        second(-0.6, floor, -0.8),
        second(corridor, floor, -0.8),
        second(corridor, floor, -7.2),
        second(0.0, floor, -door),
        second(-0.6, floor, -door),
        second(-3.0, 0.55, -door),
    ];
    go(&world, Frame::World, &way.map(|p| p + rail));
}

#[test]
fn the_locomotive_can_be_walked_through() {
    let (walk, report) = walk("tek4");
    assert_eq!(openings(&walk, OpeningKind::Manual), 4);
    assert_eq!(openings(&walk, OpeningKind::Interior), 2);
    assert_eq!(walk.ladders.len(), 4);
    assert!(walk.driver_seat(1).is_some() && walk.driver_seat(2).is_some());
    let floor = 1.45;
    // one place all through, but for the hollows in the cabinets
    for (x, z) in [
        (0.0, -6.2),
        (0.84, -5.3),
        (0.84, -4.8),
        (0.84, 0.0),
        (0.84, 4.8),
        (0.84, 5.3),
        (0.0, 6.2),
    ] {
        let node = walk.grid.node_near(DVec3::new(x, floor, z), 0.5);
        assert_eq!(
            node.map(|n| n.area),
            Some(0),
            "{z} m from the middle; {:?}",
            report.notes
        );
    }
    // from the right door of the front cab through the machine room to the right door of the rear one
    let mut world = WalkWorld::new();
    world.add_vehicle(VehicleId(1), Arc::new(walk), standing(DVec3::ZERO));
    go(
        &world,
        Frame::Vehicle(VehicleId(1)),
        &[
            DVec3::new(-1.1, floor, 5.45),
            DVec3::new(0.84, floor, 5.4),
            DVec3::new(0.84, floor, 4.6),
            DVec3::new(0.84, floor, 0.0),
            DVec3::new(0.84, floor, -4.6),
            DVec3::new(0.84, floor, -5.4),
            DVec3::new(-1.1, floor, -5.45),
        ],
    );
}
