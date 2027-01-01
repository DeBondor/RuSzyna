// SPDX-License-Identifier: MPL-2.0
//! A game with a scenery written for a test, and somebody who looks at it.

use std::path::Path;
use std::time::{Duration, Instant};

use rsz_app::camera::Bookmark;
use rsz_app::content::files::mount;
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::game::{Begin, Game, Progress, Setup};
use rsz_app::play::Play;
use rsz_app::world::running::RunningMaker;
use rsz_core::glam::DVec3;
use rsz_input::InputConfig;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_texture::Image;

const SCENERY: &str = "line.scn";

/// A level ground of a grey which is no colour, and a track of 200 m along +z in the middle of it.
pub const GROUND: &str = "camera 0 1.7 -40 0 0 0 0 endcamera\nFirstInit\n\
    node -1 0 ground triangles material ambient: 90 90 90 diffuse: 90 90 90 specular: 0 0 0 endmaterial none\n\
    -300 -0.5 -300 0 1 0 0 0 end -300 -0.5 300 0 1 0 0 1 end 300 -0.5 -300 0 1 0 1 0 end\n\
    300 -0.5 -300 0 1 0 1 0 end -300 -0.5 300 0 1 0 0 1 end 300 -0.5 300 0 1 0 1 1 endtri\n\
    node -1 0 t1 track normal 200 1.435 0.15 25 20 0 flat vis\nrail 2.4 stones 0.35 0.75 0.6\n\
    0 0.2 -100 0\n0 0 0\n0 0 0\n0 0.2 100 0\n0\nendtrack\n";

/// Writes a file of the folder, with the folders above it.
pub fn write(folder: &Path, name: &str, text: &str) {
    let path = folder.join(name);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    std::fs::write(path, text).expect("a file");
}

/// Writes a scenery: [`GROUND`] and what comes after it.
pub fn scenery(folder: &Path, more: &str) {
    write(folder, &format!("scenery/{SCENERY}"), &format!("{GROUND}{more}"));
}

/// A box in the text of a model, `z` up, of one colour and without a texture, as a submodel of a name.
pub fn block(name: &str, colour: [u8; 3], low: [f64; 3], high: [f64; 3]) -> String {
    let [r, g, b] = colour;
    let corner = |n: usize| [0, 1, 2].map(|axis| if n >> axis & 1 == 1 { high[axis] } else { low[axis] });
    let sides = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let mut text = format!(
        "parent: none\ntype: mesh\nname: {name}\nanim: false\nambient: {r} {g} {b}\ndiffuse: {r} {g} {b}\n\
         specular: 0 0 0\nselfillum: false\nwire: false\nwiresize: 1\nopacity: 100\nmap: none\nmaxdistance: -1\n\
         mindistance: 0\ntransform:\n1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\nnumverts: 36\n"
    );
    for [a, b, c, d] in sides {
        for triangle in [[a, b, c], [a, c, d]] {
            text.push_str("0\n");
            for n in triangle {
                let [x, y, z] = corner(n);
                text.push_str(&format!("{x} {y} {z} 0 0\n"));
            }
        }
    }
    text
}

fn wish(month: u8, hour: u8) -> Wish {
    Wish {
        scenery: SCENERY.into(),
        time: Some((hour, 0)),
        date: Some(rsz_weather::Date {
            year: 2026,
            month,
            day: 21,
        }),
        weather: Some(rsz_weather::Choice::Preset(Some(rsz_weather::Kind::Fair))),
        ..Wish::default()
    }
}

/// The scenery read, without a game.
pub fn load(folder: &Path) -> Content {
    let files = mount(folder, None, None, false).expect("its files");
    Content::load(files, &wish(6, 12), &Watch::default()).expect("it can be read")
}

pub struct Seat {
    gpu: Gpu,
    pub game: Game,
    target: Offscreen,
}

/// Starts a game at noon. Nothing without a graphics card.
pub fn sit(folder: &Path, change: impl Fn(&mut Settings)) -> Option<Seat> {
    sit_at(folder, 12, change)
}

/// Starts a game at a full hour. Nothing without a graphics card.
pub fn sit_at(folder: &Path, hour: u8, change: impl Fn(&mut Settings)) -> Option<Seat> {
    sit_in(folder, 6, hour, change)
}

/// Starts a game on the 21st of a month at a full hour. Nothing without a graphics card.
pub fn sit_in(folder: &Path, month: u8, hour: u8, change: impl Fn(&mut Settings)) -> Option<Seat> {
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
        cache: None,
        pictures: None,
        system_language: Some("en_GB".into()),
        sound: false,
        threaded: false,
    };
    let root = folder.to_owned();
    let begin = Begin {
        files: Box::new(move || mount(&root, None, None, false)),
        wish: wish(month, hour),
        maker: Box::new(RunningMaker {
            on_foot: true,
            ..RunningMaker::default()
        }),
        live_weather: false,
    };
    let mut game = Game::new(&gpu, setup, begin).expect("a game");
    let target = Offscreen::new(&gpu, 640, 360);
    let start = Instant::now();
    while game.progress() == Some(Progress::Loading) {
        game.frame(&target.target(), 1.0 / 60.0, &[]);
        std::thread::sleep(Duration::from_millis(2));
        assert!(start.elapsed().as_secs() < 120, "the loading never ends");
    }
    assert_eq!(game.progress(), Some(Progress::Playing), "{:?}", game.fault());
    let play = game.play().expect("it is played");
    for told in play.stage.content().diagnostics.list() {
        // shown when the test fails
        println!("{told}");
    }
    Some(Seat { gpu, game, target })
}

impl Seat {
    pub fn play(&mut self) -> &mut Play {
        self.game.play().expect("it is played")
    }

    /// Draws a frame.
    pub fn frame(&mut self) {
        self.game.frame(&self.target.target(), 1.0 / 60.0, &[]);
    }

    /// Draws frames until something is so, and the work of the threads is done.
    pub fn until(&mut self, what: &str, is_it: impl Fn(&Play) -> bool) {
        let mut calm = 0;
        for _ in 0..4000 {
            self.game.frame(&self.target.target(), 1.0 / 60.0, &[]);
            let waiting = self.play().stage.progress().1;
            let busy = self.game.renderer().resources.holdings().busy;
            let done = waiting == 0 && !busy && is_it(self.play());
            calm = if done { calm + 1 } else { 0 };
            if calm > 8 {
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        panic!("it never came to this: {what}");
    }

    /// Looks from a place along +z, so many degrees up.
    pub fn look(&mut self, position: DVec3, up: f64) {
        self.play().look_from(Bookmark {
            position,
            yaw: 0.0,
            pitch: up.to_radians(),
        });
        self.until("the place", |_| true);
    }

    /// The picture of now.
    pub fn picture(&mut self, name: &str) -> Image {
        self.game.picture_into(&self.target, false);
        let image = self.target.read(&self.gpu).expect("the picture");
        if let Some(folder) = std::env::var_os("RSZ_APP_PICTURES") {
            let file = Path::new(&folder).join(format!("along-{name}.png"));
            std::fs::write(file, image.to_png().expect("a png")).expect("a file");
        }
        image
    }
}

/// How many pixels have one part of their colour (0 red, 1 green, 2 blue) far over the two others.
pub fn of_colour(image: &Image, part: usize) -> usize {
    let is_it = |texel: &&[u8; 4]| {
        let others = [0, 1, 2].into_iter().filter(|other| *other != part);
        others
            .map(|other| i32::from(texel[part]) - i32::from(texel[other]))
            .all(|over| over > 40)
    };
    image.rgba.as_chunks::<4>().0.iter().filter(is_it).count()
}
