// SPDX-License-Identifier: MPL-2.0
//! The line, the locomotive and the game on it.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rsz_app::content::Wish;
use rsz_app::content::files::mount;
use rsz_app::game::{Begin, Event, Game, Progress, Setup};
use rsz_app::world::running::RunningMaker;
use rsz_app::world::scene::VehicleScene;
use rsz_core::glam::{DVec3, Vec2};
use rsz_input::{InputConfig, Key};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{AntiAliasing, Quality, Settings};
use rsz_render::capture::Offscreen;
use rsz_render::{Camera, Gpu, GpuOptions};
use rsz_texture::Image;
use rsz_xr::{ControllerSpec, Eye, FovSpec, HiddenAreaMesh, MockHeadset, PoseScript, PoseSpec, ScriptFrame};

pub const FRAME: f64 = 1.0 / 60.0;
/// The side of the picture of an eye.
pub const SIDE: u32 = 384;
/// The window.
pub const WINDOW: (u32, u32) = (320, 180);

const LINE: &str = "\
time 12:00 5:00 20:00 endtime\n\
node -1 0 main_track track normal 1000 1.435 0.25 25 20 0 flat unvis \
0 0 0 0  0 0 0  0 0 0  0 0 1000 0  0 endtrack\n\
FirstInit\n\
trainset none main_track 300 0\n\
node -1 0 ENGINE dynamic made none engine 0 headdriver 0 0 enddynamic\n\
endtrainset\n";

const CAB: &str = "\
models: engine.t3d\n\
endmodels\n\
internaldata:\n\
  buzzer: none\n\
\n\
cab1definition:\n\
  -1.4 1.6 4.6 1.4 1.6 6.9\n\
  driver1angle: 0 0\n\
  driver1pos: 0.8 3.2 5.6\n\
  driver1sitpos: 0.8 2.8 5.6\n\
  cab1model: engine_cab.t3d\n\
  horn_bt: button mov 0 0 0.02\n";

/// Where the eyes of the driver are by the seat of `engine.walk.toml`, as the vehicle has it.
pub const EYES: DVec3 = DVec3::new(0.8, 2.87, 5.6);
/// The middle of the button for the horn, which looks at the driver, and half of its side.
pub const BUTTON: DVec3 = DVec3::new(0.8, 2.77, 6.4);
const HALF: f64 = 0.04;

/// A submodel of plain colour: two sides of a square across the vehicle.
fn square(name: &str, colour: &str, middle: DVec3, half: (f64, f64)) -> String {
    let corner = |x: f64, y: f64| {
        let at = middle + DVec3::new(x * half.0, y * half.1, 0.0);
        // the file counts to the other side
        format!("{} {} {} 0 0\n", -at.x, at.z, at.y)
    };
    let [a, b, c, d] = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(x, y)| corner(x, y));
    let faces = [[&a, &b, &c], [&a, &c, &d], [&c, &b, &a], [&d, &c, &a]];
    let faces: String = faces
        .iter()
        .map(|corners| format!("0\n{}{}{}", corners[0], corners[1], corners[2]))
        .collect();
    format!(
        "parent: none\ntype: mesh\nname: {name}\nanim: false\nambient: 255 255 255\ndiffuse: {colour}\nspecular: 0 0 0\n\
         selfillum: true\nwire: false\nwiresize: 1\nopacity: 100\nmap: none\nmaxdistance: -1\nmindistance: 0\ntransform:\n\
         1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\nnumverts: 12\n{faces}"
    )
}

/// The folder of a game with nothing but this.
fn made_up(home: &Path) -> PathBuf {
    let root = home.join("game");
    let cab = [
        // the wall behind it is 1.6 m wide
        square(
            "wall",
            "40 60 40",
            BUTTON + DVec3::new(0.0, -0.1, 0.1),
            (0.8, 0.5),
        ),
        square("button", "255 0 0", BUTTON, (HALF, HALF)),
    ]
    .concat();
    for (file, text) in [
        ("scenery/line.scn", LINE),
        (
            "dynamic/made/engine.fiz",
            include_str!("../../../rsz-sim/tests/fixtures/script/engine.fiz"),
        ),
        (
            "dynamic/made/engine.t3d",
            include_str!("../../../rsz-sim/tests/fixtures/script/engine.t3d"),
        ),
        (
            "dynamic/made/engine.walk.toml",
            include_str!("../../../rsz-sim/tests/fixtures/script/engine.walk.toml"),
        ),
        ("dynamic/made/engine.mmd", CAB),
        ("dynamic/made/engine_cab.t3d", &cab),
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    }
    root
}

/// One game at a time, or they fight for the card.
pub fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A head 1.2 m over the floor of the room which looks to where it was told that the front is.
pub const HEAD: PoseSpec = PoseSpec {
    position: [0.0, 1.2, 0.0],
    yaw_deg: 0.0,
    pitch_deg: 0.0,
    roll_deg: 0.0,
    quaternion: None,
};

/// A right hand 0.25 m below the eyes which points at a place, told from the head.
pub fn hand_at(place: DVec3) -> ControllerSpec {
    let from = DVec3::new(0.1, -0.25, -0.1);
    let way = (place - from).normalize();
    ControllerSpec {
        connected: true,
        aim: PoseSpec {
            position: (from + DVec3::Y * HEAD.position[1]).to_array(),
            yaw_deg: (-way.x).atan2(-way.z).to_degrees(),
            pitch_deg: way.y.asin().to_degrees(),
            ..PoseSpec::default()
        },
        ..ControllerSpec::default()
    }
}

/// The button as seen from the head: the vehicle looks along `+z` with the left at `+x`, the head along `-z`.
pub fn button() -> DVec3 {
    let off = BUTTON - EYES;
    DVec3::new(-off.x, off.y, -off.z)
}

/// Each eye sees farther to its own side, and the lens hides a corner at the top outside.
pub fn script() -> PoseScript {
    let corner = |side: f32| HiddenAreaMesh {
        vertices: vec![[side, 1.0], [side * 0.5, 1.0], [side, 0.5]],
        indices: vec![0, 1, 2],
    };
    PoseScript {
        system_name: "made up".into(),
        eye_sizes: [(SIDE, SIDE); 2],
        fov: [(-50.0, 40.0), (-40.0, 50.0)].map(|(left_deg, right_deg)| FovSpec {
            left_deg,
            right_deg,
            down_deg: -48.0,
            up_deg: 42.0,
        }),
        hidden_area: [Some(corner(-1.0)), Some(corner(1.0))],
        period_ns: 11_111_111,
        hold_last: true,
        frames: vec![ScriptFrame {
            head: HEAD,
            ..ScriptFrame::default()
        }],
    }
}

pub struct Fixture {
    pub gpu: Gpu,
    pub game: Game,
    pub window: Offscreen,
    pub folders: Folders,
    _home: tempfile::TempDir,
}

/// The driver sits in the cab, and there is no headset yet. `None` without a graphics card.
pub fn begin(wish: impl FnOnce(&mut Settings)) -> Option<Fixture> {
    let mut fixture = load(wish)?;
    fixture.wait();
    fixture.frames(30);
    Some(fixture)
}

/// The same before anything is loaded.
pub fn load(wish: impl FnOnce(&mut Settings)) -> Option<Fixture> {
    let gpu = Gpu::headless(&GpuOptions::default())
        .inspect_err(|error| eprintln!("nothing is drawn: {error}"))
        .ok()?;
    let home = tempfile::tempdir().expect("a folder");
    let world = made_up(home.path());
    let folders = Folders::at(&home.path().join("player")).expect("the folders of a player");
    let mut settings = Settings::default();
    settings.graphics.quality = Quality::Low;
    settings.graphics.anti_aliasing = Some(AntiAliasing::None);
    settings.graphics.render_scale = Some(1.0);
    wish(&mut settings);
    let setup = Setup {
        settings,
        settings_dir: Some(folders.settings.clone()),
        lent: Vec::new(),
        keys: InputConfig::default(),
        safe_mode: SafeMode::Off,
        cache: Some(folders.cache.clone()),
        pictures: Some(folders.cache.clone()),
        system_language: Some("en_GB".into()),
        sound: false,
        threaded: false,
    };
    let begin = Begin {
        files: Box::new(move || mount(&world, None, None, false)),
        wish: Wish {
            scenery: "line.scn".into(),
            seed: 1,
            ..Wish::default()
        },
        maker: Box::new(RunningMaker {
            vehicle: Some("ENGINE".into()),
            ..RunningMaker::default()
        }),
        live_weather: false,
    };
    let game = Game::new(&gpu, setup, begin).expect("a game");
    let window = Offscreen::new(&gpu, WINDOW.0, WINDOW.1);
    Some(Fixture {
        gpu,
        game,
        window,
        folders,
        _home: home,
    })
}

impl Fixture {
    pub fn wait(&mut self) {
        let start = Instant::now();
        while self.game.progress() == Some(Progress::Loading) {
            self.frames(1);
            std::thread::sleep(Duration::from_millis(2));
            assert!(start.elapsed().as_secs() < 120, "the loading never ends");
        }
        let fault = self.game.fault().cloned();
        assert_eq!(self.game.progress(), Some(Progress::Playing), "{fault:?}");
    }

    pub fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.window.target(), FRAME, &[]);
        }
    }

    pub fn put_on(&mut self, script: PoseScript) {
        let headset = MockHeadset::with_gpu(script, &self.gpu);
        self.game.put_on(Box::new(headset));
    }

    pub fn mock(&mut self) -> &mut MockHeadset {
        let any: &mut dyn std::any::Any = self.game.headset().expect("there is a headset");
        any.downcast_mut().expect("the stand-in")
    }

    /// The head and the right hand are so from now on, and it is played on for some frames.
    pub fn hold(&mut self, head: PoseSpec, right: ControllerSpec, frames: u32) {
        let frame = ScriptFrame {
            head,
            controllers: [ControllerSpec::default(), right],
            ..ScriptFrame::default()
        };
        self.mock().show_frame(frame).expect("a frame");
        self.frames(frames);
    }

    /// What an eye was given last.
    pub fn eye(&mut self, eye: Eye, name: &str) -> Image {
        let texture = self.mock().eye_texture(eye).expect("its picture").clone();
        let view = texture.create_view(&Default::default());
        let copy = Offscreen::new(&self.gpu, texture.width(), texture.height());
        let size = (texture.width(), texture.height());
        self.game.renderer().show_in(&view, size, &copy.target());
        let image = self.game.renderer().read(&copy).expect("a picture");
        keep(&image, &format!("headset {name} {eye:?}"));
        image
    }

    pub fn shown(&mut self, name: &str) -> Image {
        let image = self.game.renderer().read(&self.window).expect("a picture");
        keep(&image, &format!("headset {name} window"));
        image
    }

    pub fn vehicle(&mut self) -> VehicleScene {
        let scene = self.game.play().expect("it is played").scene().clone();
        scene.vehicles[0].clone()
    }

    pub fn horn(&mut self) -> bool {
        self.vehicle().works.horn
    }

    pub fn time(&mut self) -> f64 {
        self.game.play().expect("it is played").scene().time
    }

    pub fn press(&mut self, key: Key) {
        for pressed in [true, false] {
            self.game.event(Event::Key(key, pressed));
            self.frames(1);
        }
    }
}

fn keep(image: &Image, name: &str) {
    if let Some(folder) = std::env::var_os("RSZ_APP_PICTURES") {
        let path = Path::new(&folder).join(format!("{name}.png"));
        std::fs::write(&path, image.to_png().expect("a file")).expect("it can be written");
    }
}

pub fn pixel(image: &Image, x: usize, y: usize) -> [u8; 3] {
    let at = (y * image.width as usize + x) * 4;
    [image.rgba[at], image.rgba[at + 1], image.rgba[at + 2]]
}

/// The middle of all which is as red as the button, pixels, and how many there are.
pub fn red(image: &Image) -> (Vec2, usize) {
    let (mut sum, mut count) = (Vec2::ZERO, 0);
    for y in 0..image.height as usize {
        for x in 0..image.width as usize {
            let [red, green, blue] = pixel(image, x, y);
            if red > 90 && green < red / 3 && blue < red / 3 {
                sum += Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                count += 1;
            }
        }
    }
    (sum / count.max(1) as f32, count)
}

/// Where a camera has a place of the world in its picture, pixels.
pub fn place_in(camera: &Camera, place: DVec3) -> Vec2 {
    let view = rsz_render::camera::View::new(camera, camera.aspect.unwrap_or(1.0), Vec2::ZERO);
    let clip = view.clip * (place - camera.position).as_vec3().extend(1.0);
    let at = Vec2::new(clip.x, -clip.y) / clip.w;
    (at + 1.0) * 0.5 * SIDE as f32
}
