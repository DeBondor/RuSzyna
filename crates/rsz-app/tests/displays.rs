// SPDX-License-Identifier: MPL-2.0
//! The screens of cabs, signs and boards in the whole game, drawn on a real card. Without one the tests pass with a word.
//! `RSZ_APP_PICTURES` names a folder which gets the pictures. The tour through the cabs of an installation:
//! `cargo test -p rsz-app --test displays -- --ignored --nocapture`, with `RSZ_CABS=<scenery>:<vehicle>[,...]` for others.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rsz_app::camera::Bookmark;
use rsz_app::content::Wish;
use rsz_app::content::files::{mount, own_world};
use rsz_app::game::{Begin, Game, Progress, Setup};
use rsz_app::play::Play;
use rsz_app::world::Act;
use rsz_app::world::running::RunningMaker;
use rsz_core::glam::{DVec3, Vec2};
use rsz_input::{Command, InputConfig, InputEvent, Phase};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_pyhost::Value;
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_texture::Image;

const STEP: f64 = 1.0 / 60.0;

/// One game at a time, or they fight for the card.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Drive {
    gpu: Gpu,
    game: Game,
    target: Offscreen,
    _home: tempfile::TempDir,
}

impl Drive {
    fn begin(
        world: PathBuf,
        overlay: Option<PathBuf>,
        scenery: &str,
        vehicle: &str,
        size: (u32, u32),
    ) -> Option<Self> {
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
        settings.graphics.quality = Quality::Medium;
        let setup = Setup {
            settings,
            settings_dir: Some(folders.settings.clone()),
            keys: InputConfig::default(),
            safe_mode: SafeMode::Off,
            cache: Some(folders.cache.clone()),
            pictures: None,
            system_language: Some("en_GB".into()),
            sound: false,
            threaded: false,
        };
        let begin = Begin {
            files: Box::new(move || mount(&world, overlay.as_deref(), None, false)),
            wish: Wish {
                scenery: scenery.into(),
                seed: 1,
                ..Wish::default()
            },
            maker: Box::new(RunningMaker {
                vehicle: Some(vehicle.to_owned()),
                ..RunningMaker::default()
            }),
            live_weather: false,
        };
        let game = Game::new(&gpu, setup, begin).expect("a game");
        let target = Offscreen::new(&gpu, size.0, size.1);
        let mut drive = Self {
            gpu,
            game,
            target,
            _home: home,
        };
        let start = Instant::now();
        while drive.game.progress() == Some(Progress::Loading) {
            drive.frames(1);
            std::thread::sleep(Duration::from_millis(2));
            assert!(start.elapsed().as_secs() < 400, "the loading never ends");
        }
        assert_eq!(
            drive.game.progress(),
            Some(Progress::Playing),
            "{:?}",
            drive.game.fault()
        );
        drive.frames(60);
        Some(drive)
    }

    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.target.target(), STEP, &[]);
        }
    }

    fn play(&mut self) -> &mut Play {
        self.game.play().expect("it is played")
    }

    fn key(&mut self, command: Command) {
        for phase in [Phase::Press, Phase::Release] {
            self.play().act(Act::Input(InputEvent::new(command, phase)));
            // some have to be held for a while
            self.frames(if phase == Phase::Press { 90 } else { 10 });
        }
    }

    /// Frames as long on the wall as in the world, so that the scripts have the time they have in a window.
    fn live(&mut self, seconds: f64) -> Vec<f64> {
        let mut times = Vec::new();
        for _ in 0..(seconds / STEP) as u32 {
            let start = Instant::now();
            self.frames(1);
            let took = start.elapsed().as_secs_f64();
            times.push(took * 1000.0);
            std::thread::sleep(Duration::from_secs_f64((STEP - took).max(0.0)));
        }
        times.sort_by(f64::total_cmp);
        times
    }

    fn told(&mut self, name: &str) -> Option<Value> {
        let scene = self.play().scene().clone();
        scene.displays.cab.as_ref()?.values.get(name).cloned()
    }

    /// From the eyes of the driver, turned down by so many degrees.
    fn look_down(&mut self, degrees: f64, aside: f64) {
        let scene = self.play().scene().clone();
        let player = scene.player.expect("somebody plays");
        let frame = scene.pose(player.frame).expect("their vehicle is there");
        let ahead = frame.rotation * player.eyes.rotation * DVec3::Z;
        self.play().look_from(Bookmark {
            position: frame.to_parent(player.eyes.position),
            yaw: ahead.x.atan2(ahead.z) + aside.to_radians(),
            pitch: -degrees.to_radians(),
        });
        self.frames(30);
    }

    fn picture(&mut self, name: &str) -> Image {
        self.game.picture_into(&self.target, false);
        let image = self.target.read(&self.gpu).expect("a picture");
        if let Some(folder) = std::env::var_os("RSZ_APP_PICTURES") {
            let path = Path::new(&folder).join(format!("{name}.png"));
            std::fs::write(&path, image.to_png().expect("a file")).expect("it can be written");
        }
        image
    }
}

/// A flat screen on the desk of the TEK-4, whose model has none yet, and the script which draws on it.
fn testowo_with_a_screen(folder: &Path) {
    let own = own_world().expect("our own world").join("dynamic/testowo");
    let to = folder.join("dynamic/testowo");
    std::fs::create_dir_all(&to).expect("a folder");
    let model = std::fs::read_to_string(own.join("tek4_kabina1.t3d")).expect("the cab");
    let screen = "\nparent: none\ntype: mesh\nname: ekran\nanim: false\nambient: 255 255 255\ndiffuse: 255 255 255\nspecular: 0 0 0
selfillum: 2\nwire: false\nwiresize: 1\nopacity: 100\nmap: kabina\nmaxdistance: -1\nmindistance: 0
transform:\n1 0 0 0\n0 1 0 0\n0 0 1 0\n0 0 0 1\nnumverts: 6
0\n0.20 6.80 2.42 0 0\n0.62 6.80 2.42 1 0\n0.62 6.86 2.69 1 1
0\n0.20 6.80 2.42 0 0\n0.62 6.86 2.69 1 1\n0.20 6.86 2.69 0 1\n";
    std::fs::write(to.join("tek4_kabina1.t3d"), model + screen).expect("it can be written");
    let mmd = std::fs::read_to_string(own.join("tek4.mmd")).expect("the locomotive");
    let entry = "clock: analog\n  luascreen: { ekran.lua target: ekran }\n\ncab2definition:";
    let changed = mmd.replacen("clock: analog\n\ncab2definition:", entry, 1);
    assert_ne!(mmd, changed, "the definition looks otherwise");
    std::fs::write(to.join("tek4.mmd"), changed).expect("it can be written");
    std::fs::write(to.join("ekran.lua"), include_str!("data/ekran.lua")).expect("it can be written");
}

/// How many texels have the colour of the ground of the screen: `{ 10, 16, 22 }` of the script, or `{ 2, 3, 4 }` once it is dimmed.
fn like(image: &Image, colour: [u8; 3]) -> usize {
    let texels = image.rgba.as_chunks::<4>().0.iter();
    let near = |texel: &&[u8; 4]| {
        texel
            .iter()
            .zip(colour)
            .all(|(own, wanted)| own.abs_diff(wanted) <= 2)
    };
    texels.filter(near).count()
}

const GROUND: [u8; 3] = [10, 16, 22];
const DIMMED: [u8; 3] = [2, 3, 4];

#[test]
fn our_locomotive_has_a_screen_in_lua_which_is_dark_without_voltage_and_answers_to_a_touch() {
    let _turn = turn();
    let overlay = tempfile::tempdir().expect("a folder");
    testowo_with_a_screen(overlay.path());
    let world = own_world().expect("our own world");
    let overlay = Some(overlay.path().to_owned());
    let Some(mut drive) = Drive::begin(world, overlay, "testowo_jazda.scn", "TEK4-007", (960, 540)) else {
        return;
    };
    let shown = |drive: &mut Drive| drive.play().displays().work().pictures;
    let powered = |drive: &mut Drive| {
        let scene = drive.play().scene().clone();
        scene.displays.cab.as_ref().is_some_and(|cab| cab.has_power)
    };
    if powered(&mut drive) {
        drive.key(Command::BatteryDisable);
    }
    assert!(!powered(&mut drive), "the battery is off");
    drive.look_down(24.0, 0.0);
    let dark = drive.picture("testowo-screen-off");
    drive.key(Command::BatteryEnable);
    assert!(powered(&mut drive), "the battery is on");
    drive.live(1.5);
    let lit = drive.picture("testowo-screen");
    assert!(shown(&mut drive) > 2, "the script draws");
    let (before, after) = (like(&dark, GROUND), like(&lit, GROUND));
    assert!(
        after > before + 20_000,
        "the picture of the script is seen: {before}, {after}"
    );
    let voltage = drive.told("battery");
    assert_eq!(voltage, Some(Value::Bool(true)));

    // the pointer goes over the picture until it is over the corner which dims the screen
    let mut touched = false;
    'search: for row in 0..40 {
        for column in 0..40 {
            // from the top row down and from the right: the first met is the upper right corner
            let at = Vec2::new(1.0 - column as f32 / 20.0, 1.0 - row as f32 / 20.0);
            drive.play().set_pointer(Some(at), 960.0 / 540.0);
            if drive.play().touch() {
                touched = true;
                break 'search;
            }
        }
    }
    assert!(touched, "the screen is somewhere before the driver");
    drive.live(1.0);
    let dimmed = drive.picture("testowo-screen-touched");
    let (before, after) = (like(&dimmed, GROUND), like(&dimmed, DIMMED));
    assert!(
        after > before + 20_000,
        "the script was told of the touch: {before}, {after}"
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_tour_through_the_cabs_of_an_installation() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let _turn = turn();
    let list = std::env::var("RSZ_CABS").unwrap_or_else(|_| "baltyk_skm1.scn:EN57AL-1230ra".to_owned());
    let seconds = std::env::var("RSZ_SECONDS")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(10.0);
    for cab in list.split(',') {
        let (scenery, vehicle) = cab.split_once(':').expect("scenery:vehicle");
        let Some(mut drive) = Drive::begin(PathBuf::from(&game), None, scenery, vehicle, (1600, 900)) else {
            return;
        };
        let without = drive.live(3.0);
        for command in [Command::BatteryEnable, Command::CabActivationEnable] {
            drive.key(command);
        }
        for command in [
            Command::PantographRaiseRear,
            Command::PantographRaiseFront,
            Command::PantographRaiseSelected,
        ] {
            drive.key(command);
        }
        drive.live(4.0);
        let battery = drive.told("battery");
        let before = drive.play().displays().work();
        let times = drive.live(seconds);
        let after = drive.play().displays().work();
        let frames = (after.frames - before.frames).max(1) as f64;
        println!("{cab}: battery {battery:?}");
        println!(
            "  {:.1} pictures of scripts a second; the displays take {:.3} ms of a frame, at worst {:.3} ms",
            (after.pictures - before.pictures) as f64 / seconds,
            (after.sum - before.sum) / frames * 1000.0,
            after.worst * 1000.0,
        );
        let middle = |times: &[f64]| times[times.len() / 2];
        let late = |times: &[f64]| times[times.len() * 99 / 100];
        println!(
            "  a frame: {:.1} ms (99 % within {:.1}), with the screens dark {:.1} ({:.1}); hosts {:?}",
            middle(&times),
            late(&times),
            middle(&without),
            late(&without),
            drive.play().displays().hosts()
        );
        let name = vehicle.replace(['/', ' '], "_");
        for (view, down, aside) in [
            ("ahead", 14.0, 0.0),
            ("desk", 34.0, 0.0),
            ("left", 26.0, 50.0),
            ("right", 26.0, -50.0),
        ] {
            drive.look_down(down, aside);
            drive.live(0.6);
            drive.picture(&format!("{name}-{view}"));
        }
        println!(
            "  {} MB of textures on the card",
            drive.game.renderer().resources.holdings().texture_bytes >> 20
        );
    }
}
