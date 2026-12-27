// SPDX-License-Identifier: MPL-2.0
//! Whether the driver sees out of the cab while it rains and snows: with the wipers on what is ahead has to look as through dry glass, and
//! without them it hasn't.
//!
//! The dry picture is taken in the same rain with the glass in a shelter, so nothing but the glass differs.

use std::fmt::Write;
use std::path::{Path, PathBuf};

use rsz_app::camera::View;
use rsz_app::content::Wish;
use rsz_app::content::files::own_world;
use rsz_app::world::Act;
use rsz_app::world::scene::{Scene, WeatherScene};
use rsz_core::VehicleId;
use rsz_core::glam::{DVec3, Vec2};
use rsz_input::Command;
use rsz_launcher_core::settings::Quality;
use rsz_texture::Image;
use rsz_weather::Kind;

use crate::eye::{Area, Eye, Opening, changed_by, turn};

/// The tangent of the angle around the middle of what the driver looks at which has to be clear.
const AROUND: f64 = 0.16;

/// The mean difference of two pictures in an area, 0 to 255.
pub fn difference(a: &Image, b: &Image, [low, high]: Area) -> f64 {
    let (low, high) = (low.as_uvec2(), high.as_uvec2());
    let (mut sum, mut count) = (0.0, 0.0);
    for row in low.y..high.y.min(a.height) {
        for column in low.x..high.x.min(a.width) {
            let at = ((row * a.width + column) * 4) as usize;
            for part in at..at + 3 {
                sum += f64::from(a.rgba[part].abs_diff(b.rgba[part]));
                count += 1.0;
            }
        }
    }
    sum / f64::max(count, 1.0)
}

/// What the driver sees of it, against dry glass.
#[derive(Clone, Copy, Debug)]
pub struct Sight {
    /// The mean difference with the wipers off.
    pub off: f64,
    /// That with the wipers on: the best of four moments, for in the others the arm itself hides a part.
    pub on: f64,
}

impl Sight {
    /// Most of what the weather takes away is given back, or it took nothing. The wipers of some models end not far beside the view.
    pub fn is_clear(&self) -> bool {
        self.on < self.off * 0.65 || self.on < 5.0
    }
}

/// The part of the picture the driver looks at the track through, his head being straight.
fn ahead(eye: &mut Eye) -> Area {
    let shot = eye.play().shot();
    let way = shot.rotation * DVec3::NEG_Z;
    let level = DVec3::new(way.x, 0.0, way.z).normalize_or(DVec3::Z);
    let middle = shot.position + (level - DVec3::Y * 0.05) * 50.0;
    let side = level.cross(DVec3::Y) * AROUND * 50.0;
    let up = DVec3::Y * AROUND * 0.6 * 50.0;
    let corners = [
        middle - side - up,
        middle + side + up,
        middle - side + up,
        middle + side - up,
    ];
    let area = eye.area(&corners);
    area.unwrap_or([Vec2::ZERO, Vec2::ONE])
}

/// What is changed in the scene of a vehicle: its glass is in a shelter, or this weather stays, and how fast the air comes at it, m/s.
fn around(eye: &mut Eye, id: VehicleId, weather: Option<WeatherScene>, speed: f64) {
    let is_dry = weather.is_none();
    eye.change(Some(Box::new(move |scene: &mut Scene| {
        // the clouds go on, and the pictures are to differ by nothing but the glass
        if let Some(weather) = &weather {
            scene.weather = weather.clone();
        }
        for vehicle in scene.vehicles.iter_mut().filter(|vehicle| vehicle.id == id) {
            let mut works = (*vehicle.works).clone();
            works.in_tunnel = is_dry;
            if speed > 0.0 {
                // it stands and only the air passes it: no cloud of snow, which would hide what is ahead
                works.snow = f32::MIN_POSITIVE;
            }
            vehicle.works = works.into();
            if speed > 0.0 {
                let ahead = if vehicle.works.driven_from < 0 {
                    -DVec3::Z
                } else {
                    DVec3::Z
                };
                vehicle.motion.velocity = vehicle.motion.pose.rotation * ahead * speed;
            }
        }
    })));
}

/// Sits in the cab of the player's vehicle, lets it rain or snow, and looks out with the wipers off and on. `name` is for the pictures.
pub fn look_out(eye: &mut Eye, id: VehicleId, kind: Kind, speed: f64, name: &str) -> Sight {
    around(eye, id, None, 0.0);
    eye.play().act(Act::Weather(rsz_weather::Command::Preset {
        kind: Some(kind),
        seconds: 0.0,
    }));
    eye.play().camera.set_view(View::Eyes);
    // the clouds come, and the light goes with them
    eye.pass(30.0);
    eye.settle();
    // what is on the glass from before dries or melts
    eye.frames(120);
    let area = ahead(eye);
    let dry = eye.picture(&format!("{name}-dry"));
    let weather = eye.scene().weather.clone();
    around(eye, id, Some(weather), speed);
    let wet = |eye: &mut Eye, seconds: f64| {
        // the water is made by the card, picture by picture
        eye.frames((seconds * 60.0) as u32);
    };
    wet(eye, if kind == Kind::Blizzard { 45.0 } else { 20.0 });
    let without = difference(&dry, &eye.picture(&format!("{name}-off")), area);
    // the fastest is the last one, and off isn't the first one everywhere
    let scene = eye.scene();
    let own = scene.vehicles.iter().find(|vehicle| vehicle.id == id);
    let config = &own.expect("the vehicle").kind.def.fiz.wipers;
    let last = usize::try_from(config.positions).unwrap_or(0).saturating_sub(1);
    let off = config.schemes.iter().position(|row| row.mask == 0).unwrap_or(0);
    for _ in 0..last {
        eye.command(Command::WiperSwitchIncrease, 0.1);
    }
    wet(eye, 8.0);
    let scene = eye.scene();
    let own = scene.vehicles.iter().find(|vehicle| vehicle.id == id);
    let works = &own.expect("the vehicle").works;
    println!(
        "{name}: wipers {:?}, driven from {}",
        works.wipers, works.driven_from
    );
    let mut on = Vec::new();
    for moment in 0..4 {
        wet(eye, 0.37);
        on.push(difference(
            &dry,
            &eye.picture(&format!("{name}-on{moment}")),
            area,
        ));
    }
    on.sort_by(f64::total_cmp);
    let on = on[0];
    for _ in off..last {
        eye.command(Command::WiperSwitchDecrease, 0.1);
    }
    eye.change(None);
    Sight { off: without, on }
}

/// Our own locomotive has no wipers. Writes its model once more with one on each pane before a driver: a blade and two rods, which are a part of one
/// submodel, as in the models of others.
fn with_wipers(folder: &Path) {
    let place = "dynamic/testowo/tek4.t3d";
    let model = own_world().expect("our own world").join(place);
    let mut text = std::fs::read_to_string(model).expect("the model of the locomotive");
    // the glass leans back; the file has the length second and the height third
    let (up, out) = (DVec3::new(0.0, -0.252, 0.968), DVec3::new(0.0, 0.968, 0.252));
    let mut corners: Vec<DVec3> = Vec::new();
    for (side, ahead) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
        let at = |[x, y, before]: [f64; 3]| {
            let place = DVec3::new(side * 0.58 + x, 7.224, 2.811) + up * y + out * before;
            place * DVec3::new(1.0, ahead, 1.0)
        };
        let bars = [
            ([-0.03, -0.52, 0.05], [-0.39, -0.02, 0.03], 0.012),
            ([0.03, -0.52, 0.05], [-0.33, -0.02, 0.03], 0.012),
            ([-0.41, -0.02, 0.03], [-0.31, -0.02, 0.03], 0.012),
            ([-0.41, -0.32, 0.012], [-0.41, 0.2, 0.012], 0.02),
        ];
        for (from, to, width) in bars {
            let way = (DVec3::from(to) - DVec3::from(from)).normalize();
            let across = way.cross(DVec3::Z).normalize() * width * 0.5;
            let edge = |end: [f64; 3], number: usize| {
                let (x, z) = [(1.0, 0.005), (-1.0, 0.005), (-1.0, -0.005), (1.0, -0.005)][number % 4];
                at((DVec3::from(end) + across * x + DVec3::Z * z).into())
            };
            for side in 0..4 {
                let [a, b] = [side, side + 1].map(|number| edge(from, number));
                let [d, c] = [side, side + 1].map(|number| edge(to, number));
                corners.extend([a, b, c, a, c, d]);
            }
        }
    }
    let _ = write!(
        text,
        "\nparent: none\ntype: mesh\nname: detale\nanim: false\nambient: 255 255 255\ndiffuse: 20 20 20\nspecular: 20 20 20\n\
         selfillum: false\nwire: false\nwiresize: 1\nopacity: 100\nmap: none\nmaxdistance: -1\nmindistance: 0\ntransform:\n\
         1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\nnumverts: {}\n",
        corners.len()
    );
    for triangle in corners.as_chunks::<3>().0 {
        text += "0\n";
        for DVec3 { x, y, z } in triangle {
            let _ = writeln!(text, "{x:.4} {y:.4} {z:.4} 0 0");
        }
    }
    let place = folder.join(place);
    std::fs::create_dir_all(place.parent().expect("a folder")).expect("a folder");
    std::fs::write(place, text).expect("it can be written");
}

/// Rain and snow in the cab of our own locomotive, with wipers or as it is.
fn weathers(has_wipers: bool, mut check: impl FnMut(&mut Eye, Kind, Sight)) {
    let _turn = turn();
    let overlay = tempfile::tempdir().expect("a folder");
    if has_wipers {
        with_wipers(overlay.path());
    }
    let opening = Opening {
        overlay: has_wipers.then(|| overlay.path().to_owned()),
        // at the lowest one there is no water which runs
        quality: Quality::Medium,
        ..Opening::default()
    };
    let Some(mut eye) = Eye::open(opening) else {
        return;
    };
    for command in [Command::BatteryEnable, Command::CabActivationEnable] {
        eye.command(command, 1.0);
    }
    let id = eye.vehicle("TEK4-007").id;
    // snow hardly lies on the upright glass of a train which stands
    for (kind, speed) in [(Kind::Precipitation, 0.0), (Kind::Blizzard, 27.8)] {
        let name = if has_wipers { "wipers" } else { "bare" };
        let sight = look_out(&mut eye, id, kind, speed, &format!("{name}-{kind:?}"));
        println!("{name}, {kind:?}: {sight:?}");
        check(&mut eye, kind, sight);
    }
}

#[test]
fn the_wipers_clear_the_view_of_the_driver_in_rain_and_snow() {
    weathers(true, |eye, kind, sight| {
        assert!(eye.play().stage.effects().has_wipers());
        assert!(sight.off > 2.5, "{kind:?} takes nothing of the view: {sight:?}");
        // without the wipers both are the same, however little the snow takes of upright glass
        assert!(sight.on < sight.off * 0.45, "{kind:?}: {sight:?}");
    });
}

#[test]
fn a_cab_without_wipers_gets_none_and_its_glass_stays_clear() {
    weathers(false, |eye, kind, sight| {
        assert!(!eye.play().stage.effects().has_wipers());
        // only what falls outside differs; on the glass the rain would take 10 and the snow 50
        assert!(sight.off < 5.0 && sight.on < 5.0, "{kind:?}: {sight:?}");
    });
}

/// Pictures of real vehicles in a real scenery: `RSZ_SCENERY` is its file, `RSZ_VEHICLES` the names of the vehicles with commas between, each with `/2` after
/// it for its rear cab. With `RSZ_APP_PICTURES` they are kept.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn drivers_see_out_in_a_real_scenery() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let _turn = turn();
    let wanted = |name: &str, usual: &str| std::env::var(name).unwrap_or_else(|_| usual.to_owned());
    let names = wanted("RSZ_VEHICLES", "45WE-019A,45WE-019E/2");
    let split = |name: &str| {
        let (name, cab) = name.split_once('/').unwrap_or((name, "1"));
        (name.trim().to_owned(), cab.parse::<u8>().unwrap_or(1))
    };
    let names: Vec<(String, u8)> = names.split(',').map(split).collect();
    let opening = Opening {
        wish: Wish {
            scenery: wanted("RSZ_SCENERY", "wrzosy_rpj69110.scn"),
            seed: 1,
            time: Some((12, 0)),
            ..Wish::default()
        },
        installation: Some(game),
        vehicle: Some(names[0].0.clone()),
        quality: Quality::High,
        size: (960, 540),
        ..Opening::default()
    };
    let Some(mut eye) = Eye::open(opening) else { return };
    // the two in which one sees the least, and the other two with `RSZ_ALL`
    let mut cases = vec![(Kind::Precipitation, 0.0), (Kind::Blizzard, 27.8)];
    if std::env::var_os("RSZ_ALL").is_some() {
        cases.extend([(Kind::Precipitation, 27.8), (Kind::Blizzard, 0.0)]);
    }
    let mut faults = Vec::new();
    for (name, cab) in names {
        let id = eye.vehicle(&name).id;
        eye.play().sit(id, cab);
        eye.pass(1.0);
        eye.settle();
        for command in [Command::BatteryEnable, Command::CabActivationEnable] {
            eye.command(command, 1.0);
        }
        for (kind, speed) in cases.iter().copied() {
            let label = format!("{name}-{cab}-{kind:?}-{speed:.0}");
            let sight = look_out(&mut eye, id, kind, speed, &label);
            println!("{label}: {sight:.1?}");
            if !sight.is_clear() {
                faults.push(format!("{label}: {sight:.1?}"));
            }
        }
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}

/// The wipers which are in the models are seen to move from outside: those of the vehicle the player is in, and those of the first one while he is in
/// another. `RSZ_SCENERY` and `RSZ_VEHICLES` are the scenery and the two vehicles, `/2` for the rear cab.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn wipers_are_seen_to_work_from_outside() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let _turn = turn();
    let wanted = |name: &str, usual: &str| std::env::var(name).unwrap_or_else(|_| usual.to_owned());
    let names = wanted("RSZ_VEHICLES", "45WE-019A,45WE-019E/2");
    let names: Vec<&str> = names.split(',').map(str::trim).collect();
    let opening = Opening {
        wish: Wish {
            scenery: wanted("RSZ_SCENERY", "wrzosy_rpj69110.scn"),
            seed: 1,
            time: Some((12, 0)),
            ..Wish::default()
        },
        installation: Some(game),
        vehicle: Some(names[0].to_owned()),
        quality: Quality::Medium,
        size: (960, 540),
        ..Opening::default()
    };
    let Some(mut eye) = Eye::open(opening) else { return };
    let first = eye.vehicle(names[0]);
    eye.play().sit(first.id, 1);
    eye.pass(1.0);
    for command in [Command::BatteryEnable, Command::CabActivationEnable] {
        eye.command(command, 1.0);
    }
    for _ in 1..first.kind.def.fiz.wipers.positions {
        eye.command(Command::WiperSwitchIncrease, 0.1);
    }
    for (turn, rides_in) in names.iter().enumerate() {
        let (name, cab) = rides_in.split_once('/').unwrap_or((rides_in, "1"));
        let other = eye.vehicle(name).id;
        eye.play().sit(other, cab.parse().unwrap_or(1));
        let nose = first.kind.length() * 0.5;
        let place = |own: DVec3| first.motion.pose.to_parent(own);
        eye.look(
            place(DVec3::new(0.8, 3.0, nose + 3.5)),
            place(DVec3::new(0.0, 2.7, nose - 0.5)),
        );
        eye.pass(1.0);
        eye.settle();
        let corners = [(-1.2, 2.2), (1.2, 2.2), (1.2, 3.3), (-1.2, 3.3)];
        let area = eye.area(&corners.map(|(x, y)| place(DVec3::new(x, y, nose - 0.6))));
        let area = area.expect("the glass is in the picture");
        let mut pictures = Vec::new();
        for moment in 0..4 {
            if turn > 0 {
                // the wipers of a cab nobody works in stand, so somebody else has to work there
                let along = moment as f32 / 3.0;
                eye.change(Some(Box::new(move |scene: &mut Scene| {
                    for vehicle in scene.vehicles.iter_mut().filter(|vehicle| vehicle.id == first.id) {
                        let mut works = (*vehicle.works).clone();
                        works.wipers = vec![(along, false), (0.0, false)];
                        vehicle.works = works.into();
                    }
                })));
                eye.frames(2);
                eye.settle();
            } else {
                eye.pass(0.37);
            }
            pictures.push(eye.picture(&format!("{}-from-outside-{turn}-{moment}", names[0])));
        }
        let moved = pictures
            .windows(2)
            .map(|two| changed_by(&two[0], &two[1], area, 24));
        let moved: Vec<usize> = moved.collect();
        println!("{} seen by one in {rides_in}: {moved:?} texels change", names[0]);
        assert!(
            moved.iter().max() > Some(&200),
            "the wipers stand still: {moved:?}"
        );
    }
}
