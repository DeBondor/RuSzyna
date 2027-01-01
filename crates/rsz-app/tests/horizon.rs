// SPDX-License-Identifier: MPL-2.0
//! Ground to the horizon and a scenery on a globe, seen through the game in a wide scenery made here. They need a graphics card; without
//! one they pass with a word.

use std::fmt::Write;
use std::path::Path;
use std::time::{Duration, Instant};

use rsz_app::camera::Bookmark;
use rsz_app::content::files::mount;
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::game::{Begin, Game, Progress, Setup};
use rsz_app::play::Play;
use rsz_app::stage::globe;
use rsz_app::world::running::RunningMaker;
use rsz_core::glam::DVec3;
use rsz_input::InputConfig;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_texture::Image;
use rsz_vfs::UserDir;

const SCENERY: &str = "dal.scn";

/// Half of the side of the ground, and the side of its cells, metres.
const WIDE: i32 = 10_000;
const CELL: usize = 250;

/// Writes the file of the scenery: a camera, a track, and what comes after them.
fn scenery(folder: &Path, more: &str) {
    let text = format!(
        "camera 0 1.7 -40 0 0 0 0 endcamera\nFirstInit\n\
         node -1 0 t1 track normal 200 1.435 0.15 25 20 0 flat vis\nrail 2.4 stones 0.35 0.75 0.6\n\
         0 0.2 -100 0\n0 0 0\n0 0 0\n0 0.2 100 0\n0\nendtrack\n{more}"
    );
    std::fs::create_dir_all(folder.join("scenery")).expect("a folder");
    std::fs::write(folder.join("scenery").join(SCENERY), text).expect("a file");
}

/// Ground of 20 km in a file of terrain, with a hill every 2.5 km, all of a red which the haze of some kilometres leaves red.
fn wide(folder: &Path) {
    let texture = Image {
        width: 4,
        height: 4,
        rgba: [210, 30, 30, 255].repeat(16),
    };
    std::fs::create_dir_all(folder.join("textures")).expect("a folder");
    std::fs::write(
        folder.join("textures/glina.png"),
        texture.to_png().expect("a PNG"),
    )
    .expect("a file");
    let height = |x: i32, z: i32| 20.0 * (f64::from(x) / 400.0).sin() * (f64::from(z) / 400.0).cos() - 30.0;
    let corner = |text: &mut String, x: i32, z: i32, end: &str| {
        let _ = writeln!(text, "{x} {:.2} {z} 0 1 0 0 0 {end}", height(x, z));
    };
    let mut text = String::new();
    for x in (-WIDE..WIDE).step_by(CELL) {
        text.push_str("node -1 0 none triangles glina\n");
        for z in (-WIDE..WIDE).step_by(CELL) {
            let (far, high) = (x + CELL as i32, z + CELL as i32);
            let last = if high >= WIDE { "endtri" } else { "end" };
            corner(&mut text, x, z, "end");
            corner(&mut text, x, high, "end");
            corner(&mut text, far, z, "end");
            corner(&mut text, far, z, "end");
            corner(&mut text, x, high, "end");
            corner(&mut text, far, high, last);
        }
    }
    scenery(folder, "include dal_ter.scm end\n");
    std::fs::write(folder.join("scenery/dal_ter.scm"), text).expect("a file");
}

fn home() -> (tempfile::TempDir, UserDir) {
    let folder = tempfile::tempdir().expect("a folder");
    let home = UserDir::open(folder.path(), &[]).expect("a folder of the player");
    (folder, home)
}

struct Seat {
    gpu: Gpu,
    game: Game,
    target: Offscreen,
}

/// Starts a game at noon, with a folder where it keeps what it makes of sceneries. Nothing without a graphics card.
fn sit(folder: &Path, cache: &UserDir, change: impl Fn(&mut Settings)) -> Option<Seat> {
    let gpu = Gpu::headless(&GpuOptions::default())
        .inspect_err(|error| eprintln!("nothing is drawn: {error}"))
        .ok()?;
    let mut settings = Settings::default();
    settings.graphics.quality = Quality::Low;
    change(&mut settings);
    let setup = Setup {
        settings,
        settings_dir: None,
        lent: Vec::new(),
        keys: InputConfig::default(),
        safe_mode: SafeMode::Off,
        cache: Some(cache.clone()),
        pictures: None,
        system_language: Some("en_GB".into()),
        sound: false,
        threaded: false,
    };
    let root = folder.to_owned();
    let begin = Begin {
        files: Box::new(move || mount(&root, None, None, false)),
        wish: Wish {
            scenery: SCENERY.into(),
            time: Some((12, 0)),
            date: Some(rsz_weather::Date {
                year: 2026,
                month: 6,
                day: 21,
            }),
            weather: Some(rsz_weather::Choice::Preset(Some(rsz_weather::Kind::Fair))),
            ..Wish::default()
        },
        maker: Box::new(RunningMaker {
            on_foot: true,
            ..RunningMaker::default()
        }),
        live_weather: false,
    };
    let mut game = Game::new(&gpu, setup, begin).expect("a game");
    let target = Offscreen::new(&gpu, 320, 180);
    let start = Instant::now();
    while game.progress() == Some(Progress::Loading) {
        game.frame(&target.target(), 1.0 / 60.0, &[]);
        std::thread::sleep(Duration::from_millis(2));
        assert!(start.elapsed().as_secs() < 120, "the loading never ends");
    }
    assert_eq!(game.progress(), Some(Progress::Playing), "{:?}", game.fault());
    Some(Seat { gpu, game, target })
}

impl Seat {
    fn play(&mut self) -> &mut Play {
        self.game.play().expect("it is played")
    }

    fn frame(&mut self) {
        self.game.frame(&self.target.target(), 1.0 / 60.0, &[]);
    }

    /// Draws until all there is around the camera is on the card.
    fn settle(&mut self) {
        let mut calm = 0;
        for _ in 0..6000 {
            self.frame();
            let busy = self.game.renderer().resources.holdings().busy;
            let stage = &mut self.play().stage;
            let waits = stage.progress().1 > 0 || stage.waits_for_far_ground();
            calm = if busy || waits { 0 } else { calm + 1 };
            if calm > 12 {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("it never settles");
    }

    /// Over the ground, looking north and down so far that the farthest thing seen is about 5 km away.
    fn at(&mut self, z: f64) {
        self.play().look_from(Bookmark {
            position: DVec3::new(40.0, 320.0, z),
            yaw: 0.0,
            pitch: -26_f64.to_radians(),
        });
    }

    fn over(&mut self, z: f64) {
        self.at(z);
        self.settle();
    }

    /// The picture of now.
    fn picture(&mut self, name: &str) -> Image {
        self.game.picture_into(&self.target, false);
        let image = self.target.read(&self.gpu).expect("the picture");
        if let Some(folder) = std::env::var_os("RSZ_APP_PICTURES") {
            let file = Path::new(&folder).join(format!("{name}.png"));
            std::fs::write(file, image.to_png().expect("a png")).expect("a file");
        }
        image
    }
}

/// How many pixels aren't the red of the ground.
fn bare(image: &Image) -> usize {
    let is_ground = |[r, g, b, _]: [u8; 4]| i32::from(r) > i32::from(g.max(b)) + 5;
    image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|texel| !is_ground(**texel))
        .count()
}

#[test]
fn far_ground_goes_on_from_the_near_one_without_a_gap() {
    let folder = tempfile::tempdir().expect("a folder");
    wide(folder.path());
    let (own, home) = home();
    let kept = own.path().join("far");
    // near ground ends 2.5 km away
    let Some(mut plain) = sit(folder.path(), &home, |_| ()) else {
        return;
    };
    plain.over(1000.0);
    let without = bare(&plain.picture("far-ground-off"));
    assert!(without > 3_000, "the ground ends in the picture: {without}");
    assert!(!kept.exists(), "nothing is made for who doesn't want it");
    drop(plain);

    let on = |settings: &mut Settings| settings.graphics.far_terrain = true;
    let mut seat = sit(folder.path(), &home, on).expect("there was a card");
    seat.over(1000.0);
    assert_eq!(bare(&seat.picture("far-ground-on")), 0);
    // a long way over squares which come and go: at no moment is there a hole between what is near and what is far
    for step in 0..240 {
        seat.at(1000.0 + f64::from(step) * 6.0);
        seat.frame();
        if step % 6 == 0 {
            let missing = bare(&seat.picture(&format!("far-ground-way-{step}")));
            assert_eq!(missing, 0, "after {step} pictures");
        }
    }
    drop(seat);

    // what was made is used the next time
    let files = || -> Vec<_> {
        let entries = std::fs::read_dir(&kept).expect("the heights are kept");
        let mut files: Vec<_> = entries
            .map(|entry| entry.expect("a file"))
            .map(|entry| {
                (
                    entry.path(),
                    entry.metadata().and_then(|data| data.modified()).ok(),
                )
            })
            .collect();
        files.sort();
        files
    };
    let before = files();
    assert!(!before.is_empty());
    let mut again = sit(folder.path(), &home, on).expect("there was a card");
    again.over(1000.0);
    assert_eq!(bare(&again.picture("far-ground-kept")), 0);
    assert_eq!(files(), before);
}

#[test]
fn a_scenery_lies_on_a_globe_when_the_player_wants_it() {
    let folder = tempfile::tempdir().expect("a folder");
    wide(folder.path());
    let (_own, home) = home();
    let shoot = |name: &str, far: bool, globe: bool| {
        let mut seat = sit(folder.path(), &home, |settings| {
            settings.graphics.far_terrain = far;
            settings.graphics.globe = globe;
        })?;
        seat.over(1000.0);
        let picture = seat.picture(name);
        let planet = seat.play().stage.content().planet;
        let simulated = seat.play().stage.content().simulated_wish.planet.enabled;
        Some((picture, planet, simulated))
    };
    let Some((flat, planet, simulated)) = shoot("globe-off", true, false) else {
        return;
    };
    assert!(planet.is_none() && !simulated);
    let (round, planet, simulated) = shoot("globe-on", true, true).expect("there was a card");
    let planet = planet.expect("a globe");
    assert!(simulated, "the simulation has the same");
    assert!((6.3e6..6.4e6).contains(&globe::radius(&planet, DVec3::ZERO)));
    // the ground is whole, and nearly where it was: the Earth hides a metre 4 km away
    assert_eq!(bare(&round), 0);
    assert!(round.rgba != flat.rgba);
}

/// A scenery without a file of terrain has nothing to make far ground of, and nobody waits for it.
#[test]
fn a_scenery_without_terrain_has_none() {
    let folder = tempfile::tempdir().expect("a folder");
    scenery(folder.path(), "");
    let (_own, home) = home();
    let on = |settings: &mut Settings| settings.graphics.far_terrain = true;
    let Some(mut seat) = sit(folder.path(), &home, on) else {
        return;
    };
    seat.settle();
}

/// A guest has the globe of the own wish: it is in the content, which each player reads for themselves.
#[test]
fn the_wish_of_the_player_makes_the_globe() {
    let folder = tempfile::tempdir().expect("a folder");
    scenery(folder.path(), "");
    let planet = |on: bool| {
        let settings = {
            let mut settings = Settings::default();
            settings.graphics.globe = on;
            settings
        };
        let wish = Wish {
            scenery: SCENERY.into(),
            ..Wish::default()
        };
        let wish = rsz_app::settings::loading(wish, &settings);
        let files = mount(folder.path(), None, None, false).expect("its files");
        let content = Content::load(files, &wish, &Watch::default()).expect("it can be read");
        assert_eq!(rsz_app::settings::of_renderer(&settings).globe, on);
        (content.planet.is_some(), content.simulated_wish.planet.enabled)
    };
    assert_eq!(planet(false), (false, false));
    assert_eq!(planet(true), (true, true));
}
