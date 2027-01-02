// SPDX-License-Identifier: MPL-2.0
//! A steam locomotive made up here to the last file, with the figures of its engine: what is heard of it, how its rods go round with its
//! wheels, its smoke and the glow of its fire. No vehicle of an installation has such figures. `RSZ_APP_PICTURES` names a folder which
//! gets the pictures; without a graphics card the test of them passes with a word.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::ops::Range;
use std::path::Path;
use std::sync::Arc;

use rsz_app::camera::{Bookmark, Shot, View};
use rsz_app::content::files::mount;
use rsz_app::content::footing::{ModelGrid, build, cell_of, chunk_id};
use rsz_app::content::vehicle::VehicleKind;
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::game::{Begin, Game, Progress, Setup};
use rsz_app::sound::Sound;
use rsz_app::world::runner::{Order, Runner};
use rsz_app::world::running::RunningMaker;
use rsz_app::world::scene::{Scene, VehicleModel, VehicleScene};
use rsz_app::world::works::{ExhaustScene, Works};
use rsz_app::world::{Act, Made, Me, News, World, WorldMaker, WorldSound};
use rsz_core::glam::{DQuat, DVec3, Mat4, Vec3};
use rsz_input::{Command, InputConfig, InputEvent, Phase};
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_launcher_core::text::Message;
use rsz_model::Motion;
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_texture::Image;
use rsz_vehicle_def::fiz::Steam;

const LOCOMOTIVE: &str = include_str!("../../rsz-sim/tests/fixtures/steam/parowoz.fiz");
const CAB: &str = include_str!("../../rsz-sim/tests/fixtures/steam/parowoz.mmd");
const WALK: &str = include_str!("../../rsz-sim/tests/fixtures/steam/parowoz.walk.toml");
const TENDER: &str = include_str!("../../rsz-sim/tests/fixtures/steam/tender.fiz");

const PARTS: &str = "animations: 6 -1 animwheelprefix: wheel
  animpistonprefix: tlok animconrodprefix: korbowod animreturnprefix: mimosrod animexplinkprefix: jarzmo
  animcouplingrodprefix: wiazar steamfire: ogien";
const SOUNDS: &str = "
sounds:
  steambeat: wydech.wav 200 1 0 steamblast: dmucha.wav 200 1 0 steamsafetyvalves: zawory.wav 200 1 0
  steamblower: dmuchawka.wav 200 1 0 steamcocks: kurki.wav 200 1 0 steaminjectors: inzektor.wav 200 1 0
endsounds
";

/// The height of the coupled axles, and where the one the connecting rod drives is along the vehicle \[m\].
const AXLE: f32 = 0.925;
const DRIVING: f32 = 0.3;
/// How far the rods are from the middle \[m\].
const SIDE: f32 = 1.2;

/// The text of a model of boxes. All is in axes as those of a vehicle: to the left, up, ahead.
#[derive(Default)]
struct Boxes(String);

impl Boxes {
    /// A submodel which hangs on another one, with its pivot at a place in the frame of that.
    fn part(&mut self, parent: &str, name: &str, at: Vec3, colour: [u8; 3], corners: &[[Vec3; 8]]) {
        // the axes of a file are to the right, ahead, up; only the submodels at the top are turned to them
        let transform = if parent == "none" {
            format!("-1 0 0 0  0 0 1 0  0 1 0 0  {} {} {} 1", -at.x, at.z, at.y)
        } else {
            format!("1 0 0 0  0 1 0 0  0 0 1 0  {} {} {} 1", at.x, at.y, at.z)
        };
        let [red, green, blue] = colour;
        let _ = writeln!(
            self.0,
            "parent: {parent}\ntype: mesh\nname: {name}\nanim: false\nambient: 255 255 255\n\
             diffuse: {red} {green} {blue}\nspecular: 20 20 20\nselfillum: false\nwire: false\nwiresize: 1\n\
             opacity: 100\nmap: none\nmaxdistance: -1\nmindistance: 0\ntransform:\n{transform}\nnumverts: {}",
            corners.len() * 36
        );
        const FACES: [[usize; 4]; 6] = [
            [0, 1, 3, 2],
            [4, 6, 7, 5],
            [0, 4, 5, 1],
            [2, 3, 7, 6],
            [0, 2, 6, 4],
            [1, 5, 7, 3],
        ];
        for corners in corners {
            for [a, b, c, d] in FACES {
                for triangle in [[a, c, b], [a, d, c]] {
                    self.0.push_str("0\n");
                    for corner in triangle {
                        let Vec3 { x, y, z } = corners[corner];
                        let _ = writeln!(self.0, "{x} {y} {z} 0 0");
                    }
                }
            }
        }
    }
}

/// A box by its middle and its halves.
fn block(middle: [f32; 3], half: [f32; 3]) -> [Vec3; 8] {
    std::array::from_fn(|corner| {
        let side = |bit: usize| if corner & bit == 0 { -1.0 } else { 1.0 };
        Vec3::from(middle) + Vec3::from(half) * Vec3::new(side(1), side(2), side(4))
    })
}

/// A bar from one place to another one which is no farther to the left, so thick and so high.
fn bar(from: Vec3, to: Vec3, thick: f32, high: f32) -> [Vec3; 8] {
    let along = to - from;
    let up = Vec3::X.cross(along).normalize() * -high * 0.5;
    std::array::from_fn(|corner| {
        let side = |bit: usize| if corner & bit == 0 { -1.0 } else { 1.0 };
        let end = if corner & 4 == 0 { from } else { to };
        end + Vec3::X * side(1) * thick * 0.5 + up * side(2)
    })
}

/// A wheel with a rim and spokes.
fn wheel(radius: f32, x: f32) -> Vec<[Vec3; 8]> {
    let at = |number: f32, radius: f32| {
        let (up, ahead) = (number / 16.0 * std::f32::consts::TAU).sin_cos();
        Vec3::new(x, up * radius, ahead * radius)
    };
    let rim = (0..16).map(|number| {
        let radius = radius - 0.05;
        bar(
            at(number as f32, radius),
            at(number as f32 + 1.0, radius),
            0.12,
            0.1,
        )
    });
    let spokes = (0..8).map(|number| {
        bar(
            at(number as f32, radius - 0.05),
            at(number as f32 + 8.0, radius - 0.05),
            0.05,
            0.06,
        )
    });
    rim.chain(spokes).collect()
}

/// Where the pins of one side are with the right crank ahead, in the frame of the vehicle with the driving axle at its middle.
struct Pins {
    crank: Vec3,
    crosshead: Vec3,
    back: Vec3,
    foot: Vec3,
    link: Vec3,
}

/// By the drawing alone: the crank ahead on the right, up on the left, for that is a quarter of a turn behind.
fn pins(right: bool) -> Pins {
    let figures = Steam::default().parameters;
    let (gear, cylinders) = (&figures.valve_gear, &figures.cylinders);
    let crank = if right { 0.0 } else { -90.0_f64 };
    let on = |radius: f64, degrees: f64| {
        let (down, ahead) = degrees.to_radians().sin_cos();
        Vec3::new(0.0, (-radius * down) as f32, (radius * ahead) as f32)
    };
    let pin = on(cylinders.crank, crank);
    let rod = cylinders.connecting_rod as f32;
    let back = on(gear.return_crank, crank - gear.return_crank_angle);
    let link = Vec3::new(0.0, gear.link_y as f32, gear.link_x as f32);
    // where the circles of the rod and of the foot of the link meet, the lower one
    let (one, other) = (gear.eccentric_rod as f32, gear.link_foot as f32);
    let away = link - back;
    let along = (one * one - other * other + away.length_squared()) / (2.0 * away.length());
    let aside = Vec3::X.cross(away.normalize()) * (one * one - along * along).sqrt();
    let middle = back + away.normalize() * along;
    let foot = if aside.y < 0.0 {
        middle + aside
    } else {
        middle - aside
    };
    Pins {
        crank: pin,
        crosshead: Vec3::Z * (pin.z + (rod * rod - pin.y * pin.y).sqrt()),
        back,
        foot,
        link,
    }
}

/// The locomotive from outside: a boiler, a chimney which smokes, a frame, its wheels and its rods.
fn outside() -> String {
    const BLACK: [u8; 3] = [30, 32, 34];
    const RED: [u8; 3] = [170, 25, 20];
    const STEEL: [u8; 3] = [190, 195, 200];
    let mut model = Boxes::default();
    let body = [
        block([0.0, 2.75, 1.4], [0.85, 0.85, 5.4]),
        block([0.0, 4.0, 5.9], [0.28, 0.4, 0.28]),
        block([0.0, 3.8, 1.5], [0.35, 0.25, 0.6]),
        block([0.0, 1.15, 0.0], [0.45, 0.25, 7.2]),
        // the cylinders, and the slab of the cab with its roof
        block([SIDE, AXLE, 5.0], [0.32, 0.36, 0.5]),
        block([-SIDE, AXLE, 5.0], [0.32, 0.36, 0.5]),
        block([0.0, 1.5, -5.6], [1.45, 0.1, 1.5]),
        block([0.0, 4.15, -5.6], [1.45, 0.05, 1.5]),
    ];
    model.part("none", "kociol", Vec3::ZERO, BLACK, &body);
    model.0.push_str(
        "parent: none\ntype: dummy\nname: smokesource_parowoz\nanim: false\ndiffuse: 0 0 0\nselfillum: false\n\
         maxdistance: -1\nmindistance: 0\ntransform:\n-1 0 0 0  0 0 1 0  0 1 0 0  0 5.9 4.5 1\n",
    );
    // the ashpan, where the fire is seen from outside
    model.part(
        "none",
        "ogien",
        Vec3::new(0.0, 0.85, -3.0),
        [255, 120, 30],
        &[block([0.0; 3], [0.5, 0.06, 0.8])],
    );
    for (number, along, radius) in [
        (1, DRIVING + 4.1, 0.5),
        (2, DRIVING + 2.05, AXLE),
        (3, DRIVING, AXLE),
        (4, DRIVING - 2.05, AXLE),
        (5, DRIVING - 4.1, AXLE),
        (6, DRIVING - 6.1, 0.5),
    ] {
        let both = [wheel(radius, 0.75), wheel(radius, -0.75)].concat();
        model.part(
            "none",
            &format!("wheel{number}"),
            Vec3::new(0.0, radius, along),
            RED,
            &both,
        );
    }
    for (number, x) in [(1, SIDE), (2, -SIDE)] {
        let pins = pins(x < 0.0);
        let axle = Vec3::new(x, AXLE, DRIVING);
        let out = Vec3::X * x.signum();
        let crosshead = axle + pins.crosshead;
        let piston = [
            block([0.0; 3], [0.08, 0.14, 0.14]),
            bar(Vec3::ZERO, Vec3::Z * 1.0, 0.08, 0.08),
        ];
        model.part("none", &format!("tlok{number}"), crosshead, STEEL, &piston);
        let rod = [bar(pins.crank - pins.crosshead, Vec3::ZERO, 0.06, 0.16)];
        model.part(
            &format!("tlok{number}"),
            &format!("korbowod{number}"),
            out * 0.1,
            STEEL,
            &rod,
        );
        let coupling = [
            block([0.0; 3], [0.03, 0.06, 2.2]),
            block([0.0; 3], [0.07, 0.1, 0.1]),
        ];
        let pin = axle + pins.crank - out * 0.08;
        model.part("none", &format!("wiazar{number}"), pin, STEEL, &coupling);
        let link = pins.link - pins.foot;
        let link = [bar(-link, link, 0.06, 0.1)];
        model.part(
            "none",
            &format!("jarzmo{number}"),
            axle + pins.link + out * 0.2,
            STEEL,
            &link,
        );
        let rod = [bar(pins.back - pins.foot, Vec3::ZERO, 0.04, 0.08)];
        model.part(
            &format!("jarzmo{number}"),
            &format!("mimosrod{number}"),
            pins.foot - pins.link,
            STEEL,
            &rod,
        );
    }
    model.0
}

/// The cab from inside: a room without a back, with the fire behind a hole in the plate of the boiler.
fn inside() -> String {
    const GREY: [u8; 3] = [120, 125, 120];
    let mut model = Boxes::default();
    let room = [
        block([0.0, 1.55, -5.6], [1.4, 0.05, 1.4]),
        block([0.0, 4.05, -5.6], [1.4, 0.05, 1.4]),
        block([1.4, 2.3, -5.4], [0.04, 0.7, 1.2]),
        block([-1.4, 2.3, -5.4], [0.04, 0.7, 1.2]),
        // the plate around the hole
        block([0.65, 2.7, -4.2], [0.4, 1.1, 0.05]),
        block([-0.65, 2.7, -4.2], [0.4, 1.1, 0.05]),
        block([0.0, 3.2, -4.2], [0.25, 0.6, 0.05]),
        block([0.0, 1.85, -4.2], [0.25, 0.25, 0.05]),
    ];
    model.part("none", "budka", Vec3::ZERO, GREY, &room);
    model.part(
        "none",
        "ogien",
        Vec3::new(0.0, 2.35, -4.15),
        [255, 130, 40],
        &[block([0.0; 3], [0.25, 0.25, 0.02])],
    );
    model.0
}

/// An installation with nothing but the locomotive and its tender on a straight and level track.
fn files() -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    let write = |name: &str, bytes: &[u8]| {
        let path = folder.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("it");
        std::fs::write(path, bytes).expect("a file");
    };
    let mut scenery = String::from("time 10:00 6:00 19:30 endtime\n");
    for piece in 0..4 {
        let (from, to) = (1000 * piece, 1000 * (piece + 1));
        let _ = writeln!(
            scenery,
            "node -1 0 tor{piece} track normal 1000 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
             0 0 {from} 0  0 0 0  0 0 0  0 0 {to} 0  0 endtrack"
        );
    }
    // with a speed, however low, it is ready to go
    scenery.push_str(
        "FirstInit\ntrainset none tor0 400 0.1\n\
         node -1 0 PAROWOZ dynamic zmyslone none parowoz 0 headdriver 67 0 enddynamic\n\
         node -1 0 TENDER dynamic zmyslone none tender 0 nobody 0 0 enddynamic\nendtrainset\n",
    );
    write("scenery/parowoz.scn", scenery.as_bytes());
    let vehicle = |name: &str| format!("dynamic/zmyslone/{name}");
    write(&vehicle("parowoz.fiz"), LOCOMOTIVE.as_bytes());
    let cab = CAB
        .replace("animwheelprefix: wheel", PARTS)
        .replace("internaldata:", &format!("{SOUNDS}internaldata:"));
    assert_ne!(cab, CAB);
    write(&vehicle("parowoz.mmd"), cab.as_bytes());
    write(&vehicle("parowoz.walk.toml"), WALK.as_bytes());
    write(&vehicle("parowoz.t3d"), outside().as_bytes());
    write(&vehicle("parowoz_budka.t3d"), inside().as_bytes());
    write(&vehicle("tender.fiz"), TENDER.as_bytes());
    write(&vehicle("tender.mmd"), b"models: tender.t3d\nendmodels\n");
    let mut tender = Boxes::default();
    tender.part(
        "none",
        "skrzynia",
        Vec3::ZERO,
        [30, 32, 34],
        &[block([0.0, 2.0, 0.0], [1.4, 1.1, 3.6])],
    );
    write(&vehicle("tender.t3d"), tender.0.as_bytes());
    for name in ["wydech", "dmucha", "zawory", "dmuchawka", "kurki", "inzektor"] {
        let samples: Vec<i16> = (0..4000)
            .map(|index| ((index as f32 * 0.35).sin() * 12_000.0) as i16)
            .collect();
        write(
            &format!("sounds/{name}.wav"),
            &rsz_audio::encode_wav(&samples, 1, 8000),
        );
    }
    write(
        "data/smokesource_parowoz.txt",
        b"{ spawn_rate: 40 initializer: { min_inclination: 0 max_inclination: 15 min_velocity: 2.0 max_velocity: 4.0 \
          min_size: 0.3 max_size: 0.8 min_opacity: 0.6 max_opacity: 0.9 color: [ 97, 99, 92 ] } \
          size_change: { step: 0.8 min: 0.1 max: 10.0 } opacity_change: { step: -0.12 min: 0.0 max: 1.0 } }",
    );
    folder
}

fn wish() -> Wish {
    Wish {
        scenery: "parowoz.scn".into(),
        seed: 1,
        ..Wish::default()
    }
}

fn locomotive(scene: &Scene) -> &VehicleScene {
    let mut all = scene.vehicles.iter();
    all.find(|vehicle| vehicle.name.eq_ignore_ascii_case("parowoz"))
        .expect("the locomotive")
}

/// What the driver does before the train moves, and how they set off.
const AWAY: [(Command, f64); 6] = [
    (Command::ReverserIncrease, 0.0),
    (Command::TrainBrakeRelease, 0.0),
    (Command::IndependentBrakeSet, 0.0),
    (Command::SecondControllerSet, 20.0),
    (Command::SteamCocksEnable, 0.0),
    (Command::MasterControllerSet, 6.0),
];

/// Somebody at its levers, who listens beside the chimney.
struct Driven {
    _folder: tempfile::TempDir,
    runner: Runner,
    sound: Sound,
    world: Box<dyn WorldSound>,
    /// How often each sound of the locomotive began, and its greatest volume.
    heard: BTreeMap<String, (u32, f32)>,
    playing: Vec<String>,
}

impl Driven {
    fn new() -> Self {
        let folder = files();
        let files = mount(folder.path(), None, None, false).expect("its files");
        let content = Content::load(files.clone(), &wish(), &Watch::default()).expect("it can be read");
        let content = Arc::new(content);
        let maker = RunningMaker {
            vehicle: Some("PAROWOZ".into()),
            ..RunningMaker::default()
        };
        let made = Box::new(maker)
            .make(&content, &Watch::default())
            .expect("a world");
        let mut runner = Runner::new(made.world, made.start);
        // the player waits for the ground and for the vehicles they can walk in
        let scene = Arc::clone(runner.scene());
        let grid = ModelGrid::new(&content.places.models);
        let cell = cell_of(locomotive(&scene).motion.pose.position);
        runner.order(Order::Ground(chunk_id(cell), build(&content, &grid, cell).chunk));
        for vehicle in &scene.vehicles {
            let form = rsz_app::stage::trains::form(&content, &vehicle.kind, None);
            runner.order(Order::Form(Arc::clone(&vehicle.kind), Arc::new(form)));
        }
        Self {
            _folder: folder,
            runner,
            sound: Sound::new(Some(files)),
            world: made.sound.expect("it is heard"),
            heard: BTreeMap::new(),
            playing: Vec::new(),
        }
    }

    fn work(&mut self, command: Command, value: f64) {
        self.runner
            .order(Order::Act(Act::Input(InputEvent::value(command, [value, 0.0]))));
        self.go(0.1);
        self.runner
            .order(Order::Act(Act::Input(InputEvent::new(command, Phase::Release))));
        self.go(0.1);
    }

    fn go(&mut self, seconds: f64) {
        const PICTURE: f64 = 1.0 / 30.0;
        for _ in 0..(seconds / PICTURE).ceil() as u32 {
            self.runner.advance(PICTURE, &mut Vec::new());
            let scene = Arc::clone(self.runner.scene());
            let pose = locomotive(&scene).motion.pose;
            let shot = Shot {
                position: pose.to_parent(DVec3::new(6.0, 2.0, 3.0)),
                rotation: DQuat::IDENTITY,
                inside: None,
                view: View::Free,
                follows: None,
            };
            self.sound
                .update(&scene, &shot, None, Some(&mut self.world), PICTURE, PICTURE);
            self.sound.audio.bank().wait();
            self.sound
                .audio
                .render(&mut vec![0.0; (PICTURE * 96_000.0) as usize]);
            let own = format!("{} ", locomotive(&scene).id.0);
            let mut playing = Vec::new();
            for heard in self.world.heard(&self.sound.audio) {
                let Some(name) = heard.source.strip_prefix(&own) else {
                    continue;
                };
                let seen = self.heard.entry(name.to_owned()).or_default();
                seen.0 += u32::from(!self.playing.iter().any(|other| other == name));
                seen.1 = seen.1.max(heard.level[0]);
                playing.push(name.to_owned());
            }
            self.playing = playing;
        }
    }

    fn plays(&self, name: &str) -> bool {
        self.playing.iter().any(|other| other == name)
    }

    fn motion(&self, name: &str) -> Motion {
        let parts = &locomotive(self.runner.scene()).parts;
        let part = parts
            .iter()
            .find(|part| part.model == VehicleModel::Main && &*part.submodel == name);
        part.unwrap_or_else(|| panic!("nobody moves {name}")).motion
    }
}

#[test]
fn its_steam_is_heard_where_it_comes_out() {
    let mut driven = Driven::new();
    // until they sit at the levers
    driven.go(1.0);
    driven.work(Command::SteamFiremanDisable, 0.0);
    for lever in [
        Command::SteamBlowerSet,
        Command::SteamLiveInjectorSet,
        Command::SteamExhaustInjectorSet,
    ] {
        driven.work(lever, 0.0);
    }
    // the boiler begins with the pressure its valves open at, and they shut half a bar under it
    assert!(driven.plays("steamsafetyvalves:"), "{:?}", driven.heard);
    for _ in 0..60 {
        driven.go(5.0);
        if !driven.plays("steamsafetyvalves:") {
            break;
        }
    }
    for name in [
        "steambeat:",
        "steamblast:",
        "steamblower:",
        "steaminjectors:",
        "steamsafetyvalves:",
    ] {
        assert!(!driven.plays(name), "{name} {:?}", driven.heard);
    }
    for (lever, name) in [
        (Command::SteamBlowerSet, "steamblower:"),
        (Command::SteamLiveInjectorSet, "steaminjectors:"),
    ] {
        driven.work(lever, 1.0);
        driven.go(2.0);
        assert!(driven.plays(name), "{name} {:?}", driven.heard);
        driven.work(lever, 0.0);
        driven.go(5.0);
        assert!(!driven.plays(name), "{name} {:?}", driven.heard);
    }
    assert!(!driven.heard.contains_key("steambeat:"));
    for (command, value) in AWAY {
        driven.work(command, value);
    }
    driven.go(25.0);
    println!("{:?}", driven.heard);
    let (beats, loudest) = driven.heard["steambeat:"];
    assert!(beats > 3 && loudest > 0.1, "{beats} {loudest}");
    assert!(driven.heard.contains_key("steamblast:") && driven.plays("steamcocks:"));
    driven.work(Command::SteamCocksDisable, 0.0);
    driven.go(5.0);
    assert!(!driven.plays("steamcocks:"), "{:?}", driven.heard);
}

#[test]
fn its_rods_go_round_with_its_wheels() {
    let mut driven = Driven::new();
    for (command, value) in AWAY {
        driven.work(command, value);
    }
    let mut turned = Vec::new();
    for _ in 0..60 {
        driven.go(0.3);
        let wheel = driven.motion("wheel3").apply(Mat4::IDENTITY);
        for (number, right) in [(1, false), (2, true)] {
            let pins = pins(right);
            let put = |name: &str, place: Vec3| {
                let motion = driven.motion(&format!("{name}{number}"));
                motion.apply(Mat4::from_translation(place))
            };
            let near = |rod: Mat4, end: Vec3, pin: Vec3| {
                let (end, pin) = (rod.transform_point3(end), wheel.transform_point3(pin));
                assert!(end.distance(pin) < 3e-3, "{number}: {end} {pin}");
            };
            let rod = put("tlok", pins.crosshead) * put("korbowod", Vec3::ZERO);
            near(rod, pins.crank - pins.crosshead, pins.crank);
            near(put("wiazar", pins.crank), Vec3::ZERO, pins.crank);
            let rod = put("jarzmo", pins.link) * put("mimosrod", pins.foot - pins.link);
            near(rod, pins.back - pins.foot, pins.back);
        }
        turned.push(wheel.transform_vector3(Vec3::Z));
    }
    let farthest = turned
        .iter()
        .map(|way| way.distance(turned[0]))
        .fold(0.0, f32::max);
    assert!(farthest > 1.5, "the wheels turned: {farthest}");
}

type Change = fn(&mut Scene);

/// The running world, or what makes it, with something changed in what is seen of it.
struct Changed<W>(W, Change);

impl World for Changed<Box<dyn World>> {
    fn step(&mut self, dt: f64, me: &Me) {
        self.0.step(dt, me);
    }

    fn act(&mut self, act: Act) {
        self.0.act(act);
    }

    fn know_form(&mut self, kind: &Arc<VehicleKind>, form: &Arc<rsz_walk::VehicleWalk>) {
        self.0.know_form(kind, form);
    }

    fn show(&mut self, scene: &mut Scene) {
        self.0.show(scene);
        self.1(scene);
    }

    fn take_news(&mut self) -> Vec<News> {
        self.0.take_news()
    }
}

impl WorldMaker for Changed<RunningMaker> {
    fn make(self: Box<Self>, content: &Arc<Content>, watch: &Watch) -> Result<Made, Message> {
        let made = Box::new(self.0).make(content, watch)?;
        Ok(Made {
            world: Box::new(Changed(made.world, self.1)),
            ..made
        })
    }
}

struct Seen {
    gpu: Gpu,
    game: Game,
    target: Offscreen,
    _folders: [tempfile::TempDir; 2],
}

impl Seen {
    fn new(time: (u8, u8), change: Change) -> Option<Self> {
        let gpu = Gpu::headless(&GpuOptions::default())
            .inspect_err(|error| eprintln!("nothing is drawn: {error}"))
            .ok()?;
        let (folder, home) = (files(), tempfile::tempdir().expect("a folder"));
        let mut settings = Settings::default();
        settings.graphics.quality = Quality::High;
        let setup = Setup {
            settings,
            settings_dir: None,
            lent: Vec::new(),
            keys: InputConfig::default(),
            safe_mode: SafeMode::Off,
            cache: None,
            pictures: None,
            system_language: Some("en_GB".into()),
            sound: false,
            threaded: false,
        };
        let root = folder.path().to_owned();
        let begin = Begin {
            files: Box::new(move || mount(&root, None, None, false)),
            wish: Wish {
                time: Some(time),
                ..wish()
            },
            maker: Box::new(Changed(
                RunningMaker {
                    vehicle: Some("PAROWOZ".into()),
                    ..RunningMaker::default()
                },
                change,
            )),
            live_weather: false,
        };
        let game = Game::new(&gpu, setup, begin).expect("a game");
        let mut seen = Self {
            game,
            target: Offscreen::new(&gpu, 960, 540),
            gpu,
            _folders: [folder, home],
        };
        let start = std::time::Instant::now();
        while seen.game.progress() == Some(Progress::Loading) {
            seen.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(2));
            assert!(start.elapsed().as_secs() < 240, "the loading never ends");
        }
        let fault = seen.game.fault().cloned();
        assert_eq!(seen.game.progress(), Some(Progress::Playing), "{fault:?}");
        seen.frames(60);
        Some(seen)
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.target.target(), 1.0 / 30.0, &[]);
        }
    }

    fn work(&mut self, command: Command, value: f64) {
        let play = self.game.play().expect("somebody plays");
        play.act(Act::Input(InputEvent::value(command, [value, 0.0])));
        self.frames(3);
        let play = self.game.play().expect("somebody plays");
        play.act(Act::Input(InputEvent::new(command, Phase::Release)));
        self.frames(3);
    }

    /// The picture from a place of the locomotive to another one.
    fn picture(&mut self, name: &str, from: DVec3, at: DVec3) -> Image {
        let play = self.game.play().expect("somebody plays");
        let pose = locomotive(play.scene()).motion.pose;
        let (from, at) = (pose.to_parent(from), pose.to_parent(at));
        let way = at - from;
        play.look_from(Bookmark {
            position: from,
            yaw: way.x.atan2(way.z),
            pitch: way.y.atan2(way.x.hypot(way.z)),
        });
        self.frames(3);
        self.game.picture_into(&self.target, false);
        let image = self.target.read(&self.gpu).expect("the picture");
        if let Some(folder) = std::env::var_os("RSZ_APP_PICTURES") {
            let png = image.to_png().expect("a png");
            std::fs::write(Path::new(&folder).join(format!("steam {name}.png")), png).expect("a file");
        }
        image
    }
}

/// The mean of each colour over a part of the picture, given in shares of its sides.
fn mean(image: &Image, columns: Range<f32>, rows: Range<f32>) -> [f32; 3] {
    let places =
        |share: Range<f32>, side: u32| (share.start * side as f32) as u32..(share.end * side as f32) as u32;
    let (mut sum, mut count) = (Vec3::ZERO, 0.0);
    for row in places(rows, image.height) {
        for column in places(columns.clone(), image.width) {
            let at = ((row * image.width + column) * 4) as usize;
            sum += Vec3::from([0, 1, 2].map(|part| f32::from(image.rgba[at + part])));
            count += 1.0;
        }
    }
    (sum / count).to_array()
}

#[test]
fn its_smoke_its_rods_and_its_fire_are_seen() {
    let Some(mut seen) = Seen::new((11, 0), |_| {}) else {
        return;
    };
    for (command, value) in AWAY {
        seen.work(command, value);
    }
    seen.frames(420);
    let beside = (DVec3::new(-13.0, 3.2, 3.0), DVec3::new(0.0, 2.6, 0.5));
    let steamy = seen.picture("by day", beside.0, beside.1);
    seen.picture("rods", DVec3::new(-5.5, 1.4, 2.0), DVec3::new(0.0, 1.1, 2.0));
    let play = seen.game.play().expect("somebody plays");
    let exhaust = locomotive(play.scene()).works.exhaust;
    let darkness = exhaust.darkness.expect("a steam locomotive tells it");
    assert!(
        exhaust.rate > 0.0 && (0.0..=1.0).contains(&darkness),
        "{exhaust:?}"
    );
    let emitters = play.stage.effects().emitters();
    let colours: Vec<_> = emitters.iter().map(|emitter| emitter.colour).collect();
    assert!(
        !colours.is_empty() && colours.iter().all(Option::is_some),
        "{colours:?}"
    );

    let white = colours[0].expect("it has one");

    // a fire with more coal on it than there is air for
    let Some(mut seen) = Seen::new((11, 0), |scene| {
        for vehicle in &mut scene.vehicles {
            if vehicle.works.exhaust.darkness.is_some() {
                let mut works = Works::clone(&vehicle.works);
                works.exhaust = ExhaustScene {
                    rate: 1.5,
                    opacity: 1.0,
                    speed: 1.2,
                    darkness: Some(1.0),
                };
                vehicle.works = Arc::new(works);
            }
        }
    }) else {
        return;
    };
    seen.frames(300);
    let sooty = seen.picture("black smoke", beside.0, beside.1);
    let play = seen.game.play().expect("somebody plays");
    let black = play.stage.effects().emitters()[0].colour.expect("it has one");
    assert!(black.max_element() < 0.5 * white.min_element(), "{black} {white}");
    let sky = |image: &Image| mean(image, 0.3..0.8, 0.0..0.3).iter().sum::<f32>();
    println!(
        "the sky over it: {:.0}, with black smoke {:.0}",
        sky(&steamy),
        sky(&sooty)
    );
    assert!(sky(&sooty) < sky(&steamy) - 10.0, "it is seen");

    let Some(mut seen) = Seen::new((1, 0), |_| {}) else {
        return;
    };
    seen.work(Command::SteamFiremanDisable, 0.0);
    // a fire without a draught only smoulders
    seen.work(Command::SteamDampersSet, 1.0);
    seen.work(Command::SteamBlowerSet, 1.0);
    seen.frames(300);
    let cab = (DVec3::new(0.5, 3.1, -6.6), DVec3::new(0.0, 2.3, -4.2));
    let mut look = |door: f64, name: &str| {
        seen.work(Command::SteamFireDoorSet, door);
        seen.frames(60);
        let scene = Arc::clone(seen.game.play().expect("somebody plays").scene());
        println!("{name}: {:?}", locomotive(&scene).works.fire);
        mean(&seen.picture(name, cab.0, cab.1), 0.0..1.0, 0.0..1.0)
    };
    let (shut, open) = (look(0.0, "door shut"), look(1.0, "door open"));
    println!("the cab at night, the door shut {shut:.1?}, open {open:.1?}");
    assert!(open[0] > shut[0] + 5.0, "its light falls into the cab");
    assert!(open[0] - shut[0] > 2.0 * (open[2] - shut[2]), "and it is red");
    seen.picture("at night", beside.0, beside.1);
}
