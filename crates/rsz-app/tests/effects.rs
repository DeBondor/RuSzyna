// SPDX-License-Identifier: MPL-2.0
//! What the game tells the effects of the renderer, and what comes of it in the pictures of the whole game. `RSZ_APP_PICTURES` names a folder which
//! gets the pictures.
//!
//! `cargo test -p rsz-app --test effects -- --ignored --nocapture tour` looks round a scenery of the installation: `RSZ_SCENERY`, `RSZ_TIME` as
//! `22:30`, `RSZ_DATE` as `2026-01-20`, `RSZ_WEATHER` as `blizzard`, `RSZ_QUALITY`, `RSZ_ADVANCE` in seconds,
//! `RSZ_VEHICLE` to begin in, `RSZ_PARTS` as `engine,chimney,people,lamp,shelter,lake,tunnel,cab`, and `RSZ_SMOKE` to have every engine work.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rsz_app::camera::Bookmark;
use rsz_app::content::files::{OWN_SCENERY, mount, own_world};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::game::{Begin, Game, Progress, Setup};
use rsz_app::play::Play;
use rsz_app::world::running::RunningMaker;
use rsz_app::world::scene::{Scene, VehicleScene};
use rsz_app::world::works::{ExhaustScene, SectionScene, StripScene, Works};
use rsz_app::world::{Act, Made, Me, News, World, WorldMaker};
use rsz_core::glam::DVec3;
use rsz_input::InputConfig;
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_launcher_core::text::Message;
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_texture::Image;
use rsz_weather::Choice;

/// One game at a time, or they fight for the card.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

type Change = fn(&mut Scene);

/// The running world with something changed in what is seen of it.
struct Changed(Box<dyn World>, Change);

impl World for Changed {
    fn step(&mut self, dt: f64, me: &Me) {
        self.0.step(dt, me);
    }

    fn act(&mut self, act: Act) {
        self.0.act(act);
    }

    fn know_form(
        &mut self,
        kind: &Arc<rsz_app::content::vehicle::VehicleKind>,
        form: &Arc<rsz_walk::VehicleWalk>,
    ) {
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

struct Maker(RunningMaker, Change);

impl WorldMaker for Maker {
    fn make(self: Box<Self>, content: &Arc<Content>, watch: &Watch) -> Result<Made, Message> {
        let made = Box::new(self.0).make(content, watch)?;
        Ok(Made {
            world: Box::new(Changed(made.world, self.1)),
            ..made
        })
    }
}

struct Fixture {
    gpu: Gpu,
    game: Game,
    target: Offscreen,
    _home: tempfile::TempDir,
}

struct Begun {
    wish: Wish,
    vehicle: Option<String>,
    installation: bool,
    quality: Quality,
    size: (u32, u32),
    change: Change,
}

impl Default for Begun {
    fn default() -> Self {
        Self {
            wish: Wish {
                scenery: OWN_SCENERY.into(),
                time: Some((12, 0)),
                ..Wish::default()
            },
            vehicle: None,
            installation: false,
            quality: Quality::High,
            size: (640, 360),
            change: |_| {},
        }
    }
}

impl Begun {
    fn load(self) -> Option<Fixture> {
        let gpu = match Gpu::headless(&GpuOptions::default()) {
            Ok(gpu) => gpu,
            Err(error) => {
                eprintln!("nothing is drawn: {error}");
                return None;
            }
        };
        let home = tempfile::tempdir().expect("a folder");
        let folders = Folders::at(home.path()).expect("the folders of a player");
        let mut settings = Settings::default();
        settings.graphics.quality = self.quality;
        let setup = Setup {
            settings,
            settings_dir: Some(folders.settings.clone()),
            lent: Vec::new(),
            keys: InputConfig::default(),
            safe_mode: SafeMode::Off,
            cache: Some(folders.cache.clone()),
            pictures: Some(folders.data.clone()),
            system_language: Some("en_GB".into()),
            sound: false,
            threaded: false,
        };
        let root = if self.installation {
            PathBuf::from(std::env::var_os("RSZ_MASZYNA_DIR")?)
        } else {
            own_world().expect("our own world")
        };
        let maker = RunningMaker {
            vehicle: self.vehicle,
            ..RunningMaker::default()
        };
        let begin = Begin {
            files: Box::new(move || mount(&root, None, None, false)),
            wish: self.wish,
            maker: Box::new(Maker(maker, self.change)),
            live_weather: false,
        };
        let game = Game::new(&gpu, setup, begin).expect("a game");
        let target = Offscreen::new(&gpu, self.size.0, self.size.1);
        let mut fixture = Fixture {
            gpu,
            game,
            target,
            _home: home,
        };
        let start = std::time::Instant::now();
        while fixture.game.progress() == Some(Progress::Loading) {
            fixture.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(2));
            assert!(start.elapsed().as_secs() < 600, "the loading never ends");
        }
        let fault = fixture.game.fault().cloned();
        assert_eq!(fixture.game.progress(), Some(Progress::Playing), "{fault:?}");
        fixture.settle();
        Some(fixture)
    }
}

impl Fixture {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.target.target(), 1.0 / 60.0, &[]);
        }
    }

    fn settle(&mut self) {
        let mut calm = 0;
        for _ in 0..4000 {
            self.frames(1);
            let waiting = self.game.play().map_or(0, |play| play.stage.progress().1);
            let busy = self.game.renderer().resources.holdings().busy;
            calm = if waiting == 0 && !busy { calm + 1 } else { 0 };
            if calm > 20 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        println!("the surroundings weren't there in time");
    }

    fn play(&mut self) -> &mut Play {
        self.game.play().expect("somebody plays")
    }

    /// Looks at a place from another one and waits for what is there.
    fn look(&mut self, from: DVec3, at: DVec3) {
        let way = at - from;
        let place = Bookmark {
            position: from,
            yaw: way.x.atan2(way.z),
            pitch: way.y.atan2(way.x.hypot(way.z)),
        };
        self.play().look_from(place);
        self.settle();
    }

    fn picture(&mut self, name: &str) -> Image {
        self.game.picture_into(&self.target, false);
        let image = self.target.read(&self.gpu).expect("the picture");
        if let Ok(folder) = std::env::var("RSZ_APP_PICTURES") {
            let png = image.to_png().expect("a png");
            std::fs::write(std::path::Path::new(&folder).join(format!("{name}.png")), png).expect("a file");
        }
        image
    }
}

/// The mean colour of a part of a picture given in shares of its sides, each 0 to 255.
fn mean(image: &Image, columns: std::ops::Range<f32>, rows: std::ops::Range<f32>) -> [f32; 3] {
    let range = |range: std::ops::Range<f32>, side: u32| {
        (range.start * side as f32) as u32..(range.end * side as f32) as u32
    };
    let mut sum = [0.0; 3];
    let mut count = 0.0;
    for row in range(rows, image.height) {
        for column in range(columns.clone(), image.width) {
            let at = ((row * image.width + column) * 4) as usize;
            for (sum, part) in sum.iter_mut().zip(&image.rgba[at..at + 3]) {
                *sum += f32::from(*part);
            }
            count += 1.0;
        }
    }
    sum.map(|sum| sum / count)
}

fn brightness(colour: [f32; 3]) -> f32 {
    colour.iter().sum::<f32>() / 3.0
}

fn engine(scene: &Scene) -> VehicleScene {
    let engine = scene
        .vehicles
        .iter()
        .find(|vehicle| vehicle.name.starts_with("tek4-007"));
    engine.expect("the engine of the passenger train").clone()
}

fn weather(kind: rsz_weather::Kind) -> Wish {
    Wish {
        weather: Some(Choice::Preset(Some(kind))),
        ..Begun::default().wish
    }
}

#[test]
fn snow_leaves_the_rails_and_stays_off_the_floor_under_a_roof() {
    let _turn = turn();
    let begun = Begun {
        wish: Wish {
            date: Some(rsz_weather::Date {
                year: 2026,
                month: 1,
                day: 10,
            }),
            ..weather(rsz_weather::Kind::Blizzard)
        },
        ..Begun::default()
    };
    let Some(mut fixture) = begun.load() else { return };
    let scene = Arc::clone(fixture.play().scene());
    assert!(scene.weather.snow_depth > 0.1 && scene.weather.air.snow.depth > 0.1);
    // straight down on the track north of the train
    let network = &fixture.play().stage.content().network;
    let start = engine(&scene).motion.pose.position + DVec3::Z * 40.0;
    let spot = network.nearest(start, 6.0, |_| true).expect("a track");
    let track = network.track(spot.track).expect("this one");
    let place = track.paths[usize::from(spot.path)].point_at(spot.distance);
    fixture.look(place + DVec3::new(0.0, 2.6, -0.4), place);
    let picture = fixture.picture("snow on the track");
    let row: Vec<f32> = (0..64)
        .map(|column| {
            let from = column as f32 / 64.0;
            brightness(mean(&picture, from..from + 1.0 / 64.0, 0.45..0.55))
        })
        .collect();
    let bright = row.iter().copied().fold(0.0, f32::max);
    let dark = row.iter().filter(|value| **value < bright * 0.92).count();
    assert!((2..16).contains(&dark), "two dark rails in the white: {row:.0?}");

    // the shelter on the platform: bare slabs under its roof, snow before it
    let content = Arc::clone(fixture.play().stage.content());
    let shelter = content
        .places
        .models
        .iter()
        .find(|model| model.path.as_deref().is_some_and(|path| path.ends_with("/wiata")));
    let shelter = shelter.expect("a shelter").transform;
    // its back wall is at +y of its file, which is where nobody comes in
    let floor = shelter.transform_point3(DVec3::ZERO);
    let feet = |x: f64, z: f64| shelter.transform_point3(DVec3::new(x, 0.0, z));
    let mut seen = Vec::new();
    for (at, name) in [
        (feet(0.9, 0.2), "floor under a roof"),
        (feet(0.9, 6.0), "floor in the open"),
    ] {
        fixture.look(at + DVec3::new(0.0, 1.9, -0.6), at);
        let picture = fixture.picture(name);
        seen.push(brightness(mean(&picture, 0.4..0.6, 0.4..0.6)));
    }
    println!("the floor at {floor:.1}: {seen:.0?}");
    assert!(
        seen[0] < seen[1] * 0.93,
        "the floor under the roof and the one beside it: {seen:.0?}"
    );
}

#[test]
fn an_engine_smokes_and_an_arc_lights_the_night() {
    let _turn = turn();
    let begun = Begun {
        wish: Wish {
            time: Some((1, 0)),
            date: Some(rsz_weather::Date {
                year: 2026,
                month: 11,
                day: 20,
            }),
            ..weather(rsz_weather::Kind::Overcast)
        },
        change: |scene| {
            // drawn off the wire under load ten times a second
            let on = ((scene.time * 10.0) as u64).is_multiple_of(2);
            for vehicle in &mut scene.vehicles {
                if vehicle.name.starts_with("tek4-007") {
                    vehicle.works = Arc::new(Works {
                        strips: vec![StripScene {
                            place: DVec3::new(0.0, 5.6, 4.0),
                            touching: on,
                            current: 800.0,
                            wire: Some((1, None)),
                            arc: 0.0,
                        }],
                        exhaust: ExhaustScene {
                            rate: 1.0,
                            ..ExhaustScene::default()
                        },
                        ..Works::clone(&vehicle.works)
                    });
                }
            }
        },
        ..Begun::default()
    };
    let Some(mut fixture) = begun.load() else { return };
    let scene = Arc::clone(fixture.play().scene());
    let pose = engine(&scene).motion.pose;
    fixture.look(
        pose.to_parent(DVec3::new(-9.0, 4.0, 14.0)),
        pose.to_parent(DVec3::new(0.0, 4.5, 4.0)),
    );
    let mut arcs = 0;
    let mut brightest = 0.0_f32;
    for _ in 0..40 {
        fixture.frames(1);
        arcs += fixture.play().stage.effects().smoke().arcs().len();
        let picture = fixture.picture("an arc");
        brightest = brightest
            .max(picture.rgba.iter().copied().map(f32::from).sum::<f32>() / picture.rgba.len() as f32);
        if arcs > 0 {
            break;
        }
    }
    assert!(arcs > 0, "drawn off under load an arc burns");
    // none of our own models has a source of smoke
    assert!(fixture.play().stage.effects().emitters().is_empty());
}

/// A deer and a boar beside the track before the train, or before the player where there is no such train.
fn with_animals(scene: &mut Scene) {
    use rsz_wildlife::{Clip, Instance, Kind, Stance};
    let engine = scene
        .vehicles
        .iter()
        .find(|vehicle| vehicle.name.starts_with("tek4-007"));
    let Some(vehicle) = engine.or(scene.vehicles.first()) else {
        return;
    };
    let pose = vehicle.motion.pose;
    for (number, kind, clip) in [
        (0.0, Kind::Deer, Clip::DeerGrazing),
        (2.5, Kind::Boar, Clip::BoarRooting),
    ] {
        scene.animals.push(Instance {
            kind,
            position: pose.to_parent(DVec3::new(-3.0 - number, 1.5, 30.0)),
            yaw: 1.5,
            pitch: 0.0,
            roll: 0.0,
            scale: 1.0,
            stance: Stance::Clip {
                clip,
                variant: 0,
                seconds: 5.0,
            },
        });
    }
}

fn look_at_animals(fixture: &mut Fixture, name: &str) -> Image {
    let scene = Arc::clone(fixture.play().scene());
    let engine = scene
        .vehicles
        .iter()
        .find(|vehicle| vehicle.name.starts_with("tek4-007"));
    let pose = engine.or(scene.vehicles.first()).expect("a vehicle").motion.pose;
    let at = pose.to_parent(DVec3::new(-4.2, 2.2, 30.0));
    fixture.look(at + DVec3::new(0.0, 1.0, -7.0), at);
    // the figures are worked out on another thread
    std::thread::sleep(std::time::Duration::from_millis(500));
    fixture.settle();
    fixture.picture(name)
}

#[test]
fn animals_are_seen() {
    let _turn = turn();
    let bare = Begun::default().load();
    let Some(mut bare) = bare else { return };
    let without = look_at_animals(&mut bare, "nobody beside the track");
    drop(bare);
    let begun = Begun {
        change: with_animals,
        ..Begun::default()
    };
    let Some(mut fixture) = begun.load() else { return };
    let with = look_at_animals(&mut fixture, "a deer and a boar");
    let [without, with] = [&without, &with].map(|picture| mean(picture, 0.25..0.7, 0.3..0.65));
    let differs = without.iter().zip(with).map(|(a, b)| (a - b).abs()).sum::<f32>();
    assert!(differs > 12.0, "{without:?} without them, {with:?} with them");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_deer_of_the_installation_is_drawn() {
    let _turn = turn();
    let begun = Begun {
        wish: Wish {
            scenery: "zwierzyniec_sm42.scn".into(),
            time: Some((12, 0)),
            ..weather(rsz_weather::Kind::Fair)
        },
        installation: true,
        size: (1280, 720),
        change: with_animals,
        ..Begun::default()
    };
    let Some(mut fixture) = begun.load() else { return };
    look_at_animals(&mut fixture, "a deer of the installation");
}

#[test]
fn the_rain_lies_on_the_glass_of_the_cab() {
    let _turn = turn();
    let begun = Begun {
        wish: weather(rsz_weather::Kind::Storm),
        vehicle: Some("tek4-007".into()),
        ..Begun::default()
    };
    let Some(mut fixture) = begun.load() else { return };
    fixture.frames(600);
    let play = fixture.play();
    let glass = play.stage.glass();
    assert!(
        glass.values().any(|glass| glass.panes.list().len() >= 2),
        "the windows of both cabs are in the body"
    );
    let wet = fixture.picture("rain on the windscreen");
    let begun = Begun {
        wish: weather(rsz_weather::Kind::Storm),
        vehicle: Some("tek4-007".into()),
        quality: Quality::Low,
        ..Begun::default()
    };
    drop(fixture);
    let Some(mut fixture) = begun.load() else { return };
    fixture.frames(60);
    let low = fixture.picture("rain on the windscreen at Low");
    let both = [&wet, &low].map(|picture| brightness(mean(picture, 0.2..0.7, 0.1..0.6)));
    assert!(both.iter().all(|value| *value > 20.0), "{both:?}");
}

/// A world at night in which all lamps inside of the passenger train burn, or none.
fn night(vehicle: Option<&str>, change: Change) -> Begun {
    Begun {
        wish: Wish {
            time: Some((1, 0)),
            date: Some(rsz_weather::Date {
                year: 2026,
                month: 11,
                day: 20,
            }),
            ..weather(rsz_weather::Kind::Overcast)
        },
        vehicle: vehicle.map(str::to_owned),
        change,
        ..Begun::default()
    }
}

fn light_up(scene: &mut Scene, level: f32) {
    for vehicle in &mut scene.vehicles {
        let sections = vehicle.works.sections.iter().map(|section| SectionScene {
            level,
            ..section.clone()
        });
        let works = Works {
            sections: sections.collect(),
            cabs: [level; 3],
            ..Works::clone(&vehicle.works)
        };
        // only another `Arc` when something changed, as the running world does it
        if works != *vehicle.works {
            vehicle.works = Arc::new(works);
        }
    }
}

#[test]
fn lamps_light_the_cab_and_the_coaches() {
    let _turn = turn();
    let look = |vehicle: Option<&str>, change: Change, name: &str| -> Option<Image> {
        let mut fixture = night(vehicle, change).load()?;
        if vehicle.is_none() {
            let scene = Arc::clone(fixture.play().scene());
            let coach = scene
                .vehicles
                .iter()
                .find(|vehicle| vehicle.name.starts_with("twp2-011"));
            let coach = coach.expect("a coach");
            assert!(coach.works.sections.len() >= 3, "{:?}", coach.works.sections);
            let pose = coach.motion.pose;
            fixture.look(
                pose.to_parent(DVec3::new(6.5, 2.6, 4.0)),
                pose.to_parent(DVec3::new(0.0, 2.6, 4.0)),
            );
        }
        fixture.frames(60);
        Some(fixture.picture(name))
    };
    for (vehicle, what) in [(None, "a coach"), (Some("tek4-007"), "a cab")] {
        let dark = look(
            vehicle,
            |scene| light_up(scene, 0.0),
            &format!("{what} in the dark"),
        );
        let lit = look(vehicle, |scene| light_up(scene, 1.0), &format!("{what} lit"));
        let (Some(dark), Some(lit)) = (dark, lit) else {
            return;
        };
        let [dark, lit] = [dark, lit].map(|picture| brightness(mean(&picture, 0.05..0.95, 0.1..0.95)));
        assert!(lit > dark * 1.3 + 2.0, "{what}: {dark} dark, {lit} lit");
    }
}

/// The passenger train goes at 100 km/h, though only in what the picture is told.
fn at_speed(scene: &mut Scene) {
    for vehicle in &mut scene.vehicles {
        if vehicle.name.starts_with("tek4-007") || vehicle.name.starts_with("twp2") {
            vehicle.motion.velocity = vehicle.motion.pose.rotation * DVec3::Z * 28.0;
        }
    }
}

#[test]
#[ignore = "takes half a minute"]
fn insects_end_on_the_windscreen() {
    let _turn = turn();
    let begun = Begun {
        vehicle: Some("tek4-007".into()),
        change: at_speed,
        ..Begun::default()
    };
    let Some(mut fixture) = begun.load() else { return };
    assert!(fixture.play().stage.effects().marks_on_glass().is_none());
    let clean = dots(&fixture.picture("a clean windscreen"));
    // a quarter of an hour of driving, a second a picture
    fixture.game.set_speed(60.0);
    fixture.frames(900);
    fixture.game.set_speed(1.0);
    fixture.settle();
    fixture.frames(5);
    assert!(fixture.play().stage.effects().marks_on_glass().is_some());
    let dirty = dots(&fixture.picture("insects on the windscreen"));
    assert!(
        dirty > clean + 30,
        "{clean} dots before the drive, {dirty} after it"
    );
}

/// Dots in the sky which are much darker than what is to the left, to the right, over and under them.
fn dots(image: &Image) -> usize {
    let bright = |column: u32, row: u32| {
        let at = ((row * image.width + column) * 4) as usize;
        image.rgba[at..at + 3]
            .iter()
            .map(|part| i32::from(*part))
            .sum::<i32>()
    };
    let reach = 7;
    let columns = image.width / 4..image.width * 7 / 10;
    let sky =
        columns.flat_map(|column| (image.height / 20..image.height * 3 / 10).map(move |row| (column, row)));
    sky.filter(|&(column, row)| {
        let around = [
            bright(column - reach, row),
            bright(column + reach, row),
            bright(column, row - reach),
            bright(column, row + reach),
        ];
        around.iter().all(|other| other - bright(column, row) > 90)
    })
    .count()
}

#[test]
#[ignore = "takes half a minute"]
fn a_fast_train_lifts_the_snow() {
    let _turn = turn();
    let begun = Begun {
        wish: Wish {
            date: Some(rsz_weather::Date {
                year: 2026,
                month: 1,
                day: 10,
            }),
            ..weather(rsz_weather::Kind::Blizzard)
        },
        change: at_speed,
        ..Begun::default()
    };
    let Some(mut fixture) = begun.load() else { return };
    let scene = Arc::clone(fixture.play().scene());
    let pose = engine(&scene).motion.pose;
    fixture.look(
        pose.to_parent(DVec3::new(-14.0, 3.0, 16.0)),
        pose.to_parent(DVec3::new(0.0, 1.5, -6.0)),
    );
    fixture.frames(180);
    let passing = fixture.play().stage.effects().smoke().passing();
    let strongest = passing.iter().map(|passing| passing.snow).fold(0.0, f32::max);
    assert!(strongest > 0.3, "{strongest}");
    fixture.picture("snow behind a train");
}

/// A blizzard lets snow gather on a track, a train clears it, and an hour later it is gone from sight again. `RSZ_SCENERY` and
/// `RSZ_VEHICLE` name others of the installation.
#[test]
#[ignore = "takes some minutes"]
fn a_buried_track_before_and_after_a_train() {
    let _turn = turn();
    let scenery = std::env::var("RSZ_SCENERY").ok();
    let begun = Begun {
        installation: scenery.is_some(),
        vehicle: Some(std::env::var("RSZ_VEHICLE").unwrap_or_else(|_| "TEK4-007".into())),
        wish: Wish {
            scenery: scenery.clone().unwrap_or_else(|| "testowo_jazda.scn".into()),
            date: Some(rsz_weather::Date {
                year: 2026,
                month: 1,
                day: 10,
            }),
            ..weather(rsz_weather::Kind::Blizzard)
        },
        size: (1280, 720),
        ..Begun::default()
    };
    let Some(mut fixture) = begun.load() else { return };
    let pass = |fixture: &mut Fixture, seconds: u32| {
        for _ in 0..seconds * 5 {
            fixture.play().pass(0.2);
        }
    };
    let snow = rsz_weather::Command::Snow {
        depth: 0.3,
        drift: 0.6,
        fresh: 1.0,
        tracks: 1.0,
    };
    fixture.play().act(Act::Weather(snow));
    for phase in [rsz_input::Phase::Press, rsz_input::Phase::Release] {
        let enable = rsz_input::InputEvent::new(rsz_input::Command::AiDriverEnable, phase);
        fixture.play().act(Act::Input(enable));
    }
    // the first train which goes somewhere, and a place before it. The farther the better, but in a curve it is soon beside the track
    let content = Arc::clone(fixture.play().stage.content());
    let begin = Arc::clone(fixture.play().scene());
    let on_rails = |place: DVec3| {
        let rail = |track: &rsz_track::Track| track.way == rsz_scenery::Way::Rail;
        let spot = content.network.nearest(place, 1.5, rail)?;
        let track = content.network.track(spot.track)?;
        Some(track.paths[usize::from(spot.path)].point_at(spot.distance))
    };
    let mut found = None;
    for _ in 0..200 {
        pass(&mut fixture, 3);
        let scene = Arc::clone(fixture.play().scene());
        found = scene.vehicles.iter().find_map(|vehicle| {
            let at = vehicle.motion.pose.position;
            let gone = at - begin.vehicle(vehicle.id)?.motion.pose.position;
            on_rails(at)?;
            let leads =
                vehicle.coupled.iter().any(Option::is_none) && vehicle.motion.velocity.dot(gone) > 0.0;
            let way = vehicle
                .motion
                .velocity
                .try_normalize()
                .filter(|_| gone.length() > 15.0 && leads)?;
            // the first pictures take a while: a fast train is waited for until it has so much straight track before it
            let soon = vehicle.motion.velocity.length() * 20.0;
            let far = [130.0, 100.0, 70.0, 45.0].into_iter().filter(|far| *far >= soon);
            let place = far
                .chain([soon.max(130.0)])
                .find_map(|far| on_rails(at + way * far))?;
            Some((vehicle.id, way, place))
        });
        if found.is_some() {
            break;
        }
    }
    let (id, way, place) = found.expect("a train goes");
    println!(
        "{} goes to {place:.0}",
        fixture.play().scene().vehicle(id).expect("it").name
    );
    let aside = way.cross(DVec3::Y).normalize();
    let mut seen = Vec::new();
    let mut look = |fixture: &mut Fixture, name: &str| {
        fixture.look(
            place + aside * 2.6 + DVec3::Y * 2.0 - way * 5.0,
            place + way * 2.0,
        );
        fixture.frames(120);
        fixture.picture(&format!("track {name}"));
        // from above: how much of the row is as dark as a rail
        fixture.look(place + DVec3::Y * 2.6 - way * 0.4, place);
        fixture.frames(120);
        let picture = fixture.picture(&format!("track {name} from above"));
        // between the slopes the snow has beside the track
        let row: Vec<f32> = (13..51)
            .map(|column| {
                let from = column as f32 / 64.0;
                brightness(mean(&picture, from..from + 1.0 / 64.0, 0.45..0.55))
            })
            .collect();
        let bright = row.iter().copied().fold(0.0, f32::max);
        let dark = row.iter().filter(|value| **value < bright * 0.88).count();
        println!("{name}: {dark} dark of {row:.0?}");
        seen.push(dark);
    };
    look(&mut fixture, "before");
    let distance = |fixture: &mut Fixture| {
        let scene = fixture.play().scene();
        let vehicle = scene.vehicle(id).expect("it");
        (vehicle.motion.pose.position - place).dot(way)
    };
    for _ in 0..300 {
        pass(&mut fixture, 1);
        if distance(&mut fixture) > 0.0 {
            break;
        }
    }
    assert!(distance(&mut fixture) > 0.0, "it never came");
    fixture.look(place + aside * 6.0 + DVec3::Y * 2.5 - way * 22.0, place);
    fixture.frames(60);
    fixture.picture("track under the train");
    pass(&mut fixture, 25);
    look(&mut fixture, "after");
    pass(&mut fixture, 3600);
    look(&mut fixture, "an hour later");
    if scenery.is_none() {
        assert!(seen[0] == 0 && seen[1] >= 2 && seen[2] < seen[1], "{seen:?}");
    }
}

#[test]
fn butterflies_fly_over_the_grass() {
    let _turn = turn();
    let Some(mut fixture) = Begun::default().load() else {
        return;
    };
    let scene = Arc::clone(fixture.play().scene());
    let pose = engine(&scene).motion.pose;
    let grass = pose.to_parent(DVec3::new(-22.0, 0.0, 10.0));
    fixture.look(grass + DVec3::Y * 1.6, grass + DVec3::new(-10.0, 0.0, 3.0));
    fixture.frames(120);
    let count = fixture.play().stage.effects().beasts().count();
    println!("{count} animals");
    assert!(count > 0, "it is a fine day in June");
    fixture.picture("over the grass");
}

/// Where to look at something `size` large, from the south-west and above.
fn from_aside(at: DVec3, size: f64) -> DVec3 {
    at + DVec3::new(size * 0.8, size * 0.35, -size)
}

/// Goes round a scenery of the installation and takes pictures of what the effects have to do there.
#[test]
#[ignore = "needs a MaSzyna installation, and takes some minutes"]
fn tour() {
    let _turn = turn();
    let word = |name: &str, usual: &str| std::env::var(name).unwrap_or_else(|_| usual.to_owned());
    let scenery = word("RSZ_SCENERY", "zwierzyniec_sm42.scn");
    let stem = format!(
        "{} {}",
        scenery.trim_end_matches(".scn"),
        word("RSZ_WEATHER", "own")
    );
    let time = std::env::var("RSZ_TIME").ok().and_then(|time| {
        let (hour, minute) = time.split_once(':')?;
        Some((hour.parse().ok()?, minute.parse().ok()?))
    });
    let date = std::env::var("RSZ_DATE").ok().and_then(|date| {
        let mut parts = date.split('-');
        Some(rsz_weather::Date {
            year: parts.next()?.parse().ok()?,
            month: parts.next()?.parse().ok()?,
            day: parts.next()?.parse().ok()?,
        })
    });
    let kind = std::env::var("RSZ_WEATHER")
        .ok()
        .and_then(|name| rsz_weather::Kind::from_name(&name));
    let begun = Begun {
        wish: Wish {
            scenery,
            time,
            date,
            weather: kind.map(|kind| Choice::Preset(Some(kind))),
            ..Wish::default()
        },
        installation: true,
        quality: match word("RSZ_QUALITY", "high").as_str() {
            "low" => Quality::Low,
            "medium" => Quality::Medium,
            "ultra" => Quality::Ultra,
            _ => Quality::High,
        },
        size: (1280, 720),
        vehicle: std::env::var("RSZ_VEHICLE").ok(),
        change: if std::env::var_os("RSZ_SMOKE").is_some() {
            |scene| {
                for vehicle in &mut scene.vehicles {
                    let works = Works {
                        exhaust: ExhaustScene {
                            rate: 1.6,
                            opacity: 0.8,
                            speed: 1.0,
                            darkness: None,
                        },
                        ..Works::clone(&vehicle.works)
                    };
                    vehicle.works = Arc::new(works);
                }
            }
        } else {
            |_| {}
        },
    };
    let parts = word("RSZ_PARTS", "engine,chimney,people,lamp,shelter,tunnel,cab");
    let goes_to = |part: &str| parts.split(',').any(|own| own == part);
    let Some(mut fixture) = begun.load() else { return };
    let advance: f64 = word("RSZ_ADVANCE", "0").parse().unwrap_or(0.0);
    let mut left = advance;
    while left > 0.0 {
        fixture.play().pass(0.2);
        left -= 0.2;
    }
    fixture.settle();
    fixture.picture(&format!("{stem} begin"));
    let scene = Arc::clone(fixture.play().scene());
    let works: Vec<&VehicleScene> = scene
        .vehicles
        .iter()
        .filter(|vehicle| vehicle.works.exhaust.rate > 0.0 && vehicle.works.exhaust.opacity > 0.0)
        .collect();
    println!(
        "{} vehicles, {} with an engine at work",
        scene.vehicles.len(),
        works.len()
    );
    for vehicle in works.iter().take(12) {
        println!(
            "  {} {:?} at {:.0}",
            vehicle.name, vehicle.works.exhaust, vehicle.motion.pose.position
        );
    }
    for vehicle in works.iter().filter(|_| goes_to("engine")).take(2) {
        let at = vehicle.motion.pose.to_parent(DVec3::Y * 4.0);
        fixture.look(from_aside(at, 22.0), at);
        fixture.frames(240);
        println!(
            "  {}: {} sources",
            vehicle.name,
            fixture.play().stage.effects().emitters().len()
        );
        fixture.picture(&format!("{stem} engine {}", vehicle.name));
    }
    // chimneys, by the names of their models
    let content = Arc::clone(fixture.play().stage.content());
    let begun_at = fixture.play().shot().position;
    let wanted = [
        (
            "chimney",
            ["komin", "domek_70m2", "fabryka", "ognisko", "browar"].as_slice(),
            60.0,
        ),
        ("people", &["ludzie", "posers", "krowa", "kon_"], 9.0),
        ("lamp", &["lamp", "latarn", "oswietl"], 16.0),
        ("shelter", &["wiata", "hala"], 25.0),
    ];
    for (what, words, size) in wanted {
        if !goes_to(what) {
            continue;
        }
        let found: Vec<_> = content
            .places
            .models
            .iter()
            .filter(|model| {
                let path = model.path.as_deref().unwrap_or_default();
                words.iter().any(|word| path.contains(word))
            })
            .collect();
        println!("{what}: {}", found.len());
        // the nearest one: what is far away has to be loaded first
        let away = |model: &rsz_app::content::places::ModelPlace| {
            model.transform.w_axis.truncate().distance_squared(begun_at)
        };
        let nearest = found.into_iter().min_by(|a, b| away(a).total_cmp(&away(b)));
        let Some(model) = nearest else { continue };
        let at = model.transform.w_axis.truncate() + DVec3::Y * size * 0.15;
        println!("  {:?} at {at:.0}", model.path);
        fixture.look(from_aside(at, size), at);
        fixture.frames(120);
        println!(
            "  {} sources of smoke around",
            fixture.play().stage.effects().emitters().len()
        );
        fixture.picture(&format!("{stem} {what}"));
        let smokes = fixture
            .play()
            .stage
            .effects()
            .emitters()
            .first()
            .map(|source| source.position);
        if let Some(place) = smokes.filter(|_| what == "chimney") {
            fixture.look(from_aside(place, 40.0) - DVec3::Y * 10.0, place + DVec3::Y * 4.0);
            fixture.frames(300);
            fixture.picture(&format!("{stem} smoke"));
        }
    }
    if goes_to("cab")
        && scene
            .player
            .is_some_and(|player| player.frame != rsz_core::Frame::World)
    {
        fixture.play().camera.set_view(rsz_app::camera::View::Eyes);
        fixture.frames(900);
        fixture.picture(&format!("{stem} cab"));
        for (name, panes) in fixture.play().stage.glass().values().enumerate() {
            println!("  glass {name}: {} panes", panes.panes.list().len());
        }
        let scene = Arc::clone(fixture.play().scene());
        if let Some(rsz_core::Frame::Vehicle(id)) = scene.player.map(|player| player.frame) {
            let pose = scene.vehicle(id).expect("it is there").motion.pose;
            let end = scene
                .vehicle(id)
                .map_or(8.0, |vehicle| vehicle.kind.length() * 0.5);
            fixture.look(
                pose.to_parent(DVec3::new(-5.0, 3.2, end + 7.0)),
                pose.to_parent(DVec3::new(0.0, 2.2, end - 2.0)),
            );
            fixture.frames(120);
            fixture.picture(&format!("{stem} head"));
        }
    }
    if goes_to("lake") {
        let reach = DVec3::new(4000.0, 1000.0, 4000.0);
        let mut nearest: Option<(f64, DVec3)> = None;
        content
            .ground
            .near(begun_at - reach, begun_at + reach, |surface, corners| {
                let surface = content.ground.surfaces.get(surface as usize);
                let name = surface
                    .and_then(|surface| surface.material.as_deref())
                    .unwrap_or_default();
                if rsz_wildlife::insects::names::of_material(name)
                    != Some(rsz_wildlife::insects::names::Growth::Water)
                {
                    return;
                }
                let middle = corners.iter().sum::<DVec3>() / 3.0;
                let away = middle.distance(begun_at);
                if nearest.is_none_or(|(known, _)| away < known) {
                    nearest = Some((away, middle));
                }
            });
        println!("water: {nearest:.0?}");
        if let Some((_, at)) = nearest {
            fixture.look(at + DVec3::new(-14.0, 5.0, -18.0), at);
            fixture.frames(60);
            fixture.picture(&format!("{stem} lake"));
        }
    }
    // a tunnel, half way in
    let tunnel = content
        .network
        .tracks()
        .iter()
        .filter(|track| track.surroundings == rsz_scenery::Surroundings::Tunnel && track.length > 60.0)
        .min_by(|a, b| {
            let away = |track: &rsz_track::Track| track.middle.distance(begun_at);
            away(a).total_cmp(&away(b))
        });
    if let Some(track) = tunnel.filter(|_| goes_to("tunnel")) {
        let path = &track.paths[0];
        let at = path.point_at(track.length * 0.5) + DVec3::Y * 2.5;
        let ahead = path.point_at(track.length) + DVec3::Y * 2.5;
        println!("a tunnel at {at:.0}");
        fixture.look(at, ahead);
        fixture.frames(60);
        fixture.picture(&format!("{stem} tunnel"));
    }
}
