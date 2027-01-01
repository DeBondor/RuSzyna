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
use rsz_input::{Command, InputConfig, InputEvent, Phase, PlayerAction};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_pyhost::{HostState, HostStatus, Value};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_sim::Action;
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
    /// What the displays took of each frame of `live`, milliseconds.
    own: Vec<f64>,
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
            lent: Vec::new(),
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
            own: Vec::new(),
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
            let own = self.play().displays().work().last;
            self.own.push(own * 1000.0);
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

/// Our TEK-4 with other scripts on the screens of its cabs.
fn testowo_with_a_screen(folder: &Path, screens: &str) {
    let own = own_world().expect("our own world").join("dynamic/testowo");
    let to = folder.join("dynamic/testowo");
    std::fs::create_dir_all(&to).expect("a folder");
    let mmd = std::fs::read_to_string(own.join("tek4.mmd")).expect("the locomotive");
    assert!(mmd.contains(LUA), "the definition looks otherwise");
    std::fs::write(to.join("tek4.mmd"), mmd.replace(LUA, screens)).expect("it can be written");
}

const LUA: &str = "luascreen: { ekran.lua target: ekran }";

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
    testowo_with_a_screen(overlay.path(), LUA);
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
    // the screen is on the left of the gauges
    drive.look_down(24.0, 24.0);
    let dark = drive.picture("testowo-screen-off");
    drive.key(Command::BatteryEnable);
    assert!(powered(&mut drive), "the battery is on");
    drive.live(1.5);
    let lit = drive.picture("testowo-screen");
    assert!(shown(&mut drive) > 2, "the script draws");
    let (before, after) = (like(&dark, GROUND), like(&lit, GROUND));
    assert!(
        after > before + 3_000,
        "the picture of the script is seen: {before}, {after}"
    );
    let voltage = drive.told("battery");
    assert_eq!(voltage, Some(Value::Bool(true)));

    // the pointer goes all over the picture, to find where the screen is; the script gets all these touches as well
    const ASPECT: f32 = 960.0 / 540.0;
    let point = |drive: &mut Drive, at: Vec2| {
        drive.play().set_pointer(Some(at), ASPECT);
        drive.play().touch()
    };
    let mut met = Vec::new();
    for place in 0..80 * 80 {
        let at = Vec2::new((place % 80) as f32, (place / 80) as f32) / 40.0 - 1.0;
        if point(&mut drive, at) {
            met.push(at);
        }
    }
    drive.live(1.0);
    let before = drive.picture("testowo-screen-touched-all-over");
    // the upper right corner, which dims it or lights it again
    let far = |at: &Vec2| at.x * ASPECT + at.y;
    let corner = met
        .into_iter()
        .max_by(|one, other| far(one).total_cmp(&far(other)))
        .expect("the screen is somewhere before the driver");
    assert!(point(&mut drive, corner));
    drive.live(1.0);
    let after = drive.picture("testowo-screen-touched");
    let light = |image: &Image| like(image, GROUND) as i64 - like(image, DIMMED) as i64;
    let (before, after) = (light(&before), light(&after));
    assert!(
        (before - after).abs() > 6_000 && before.signum() != after.signum(),
        "the script was told of the touch: {before}, {after}"
    );

    // to the other cab and back: the screen wasn't switched off meanwhile, so it is as it was left
    let engine = drive
        .play()
        .scene()
        .displays
        .cab
        .as_ref()
        .expect("its cab")
        .vehicle;
    for cab in [2, 1] {
        let action = Box::new(Action::TakeCab { vehicle: engine, cab });
        drive.play().act(Act::Do { action, afar: true });
        drive.live(1.0);
        let shown = drive
            .play()
            .scene()
            .displays
            .cab
            .as_ref()
            .map(|cab| cab.place.number());
        assert_eq!(shown, Some(if cab == 2 { -1 } else { 1 }));
    }
    drive.look_down(24.0, 24.0);
    drive.live(0.5);
    let back = light(&drive.picture("testowo-screen-come-back-to"));
    assert!(
        (back - after).abs() < 3_000 && back.signum() == after.signum(),
        "the script began anew: {after}, {back}"
    );
}

#[test]
fn who_got_up_works_the_screens_and_who_only_stands_there_sees_them() {
    let _turn = turn();
    let overlay = tempfile::tempdir().expect("a folder");
    testowo_with_a_screen(overlay.path(), LUA);
    let world = own_world().expect("our own world");
    let overlay = Some(overlay.path().to_owned());
    let Some(mut drive) = Drive::begin(world, overlay, "testowo_jazda.scn", "TEK4-007", (640, 360)) else {
        return;
    };
    drive.key(Command::BatteryEnable);
    // up from the seat
    for phase in [Phase::Press, Phase::Release] {
        drive.play().input(&InputEvent::new(PlayerAction::Use, phase));
        drive.frames(30);
    }
    drive.frames(60);
    let scene = drive.play().scene().clone();
    assert!(!scene.drives && scene.stands, "nobody sits at the desk");
    let cab = scene.displays.cab.as_ref().expect("the cab they stand in");
    assert!(cab.has_power && cab.is_own, "the train is theirs still");
    // somebody who stands there and has nothing to do with the train
    drive.play().act(Act::Do {
        action: Box::new(Action::LeaveCab(rsz_sim::Leaving::Braked)),
        afar: false,
    });
    drive.frames(60);
    let scene = drive.play().scene().clone();
    assert!(!scene.stands);
    assert!(!drive.play().touch_standing());
    let cab = scene.displays.cab.as_ref().expect("the cab they stand in");
    assert!(cab.has_power && !cab.is_own);
    assert_eq!(cab.values.get("cab"), Some(&Value::Integer(1)));
    let before = drive.play().displays().work().pictures;
    drive.live(1.0);
    assert!(drive.play().displays().work().pictures > before + 2);
    let away = drive.play().shot().ahead();
    let eye = drive.play().shot().position;
    assert_eq!(drive.play().displays().touchable(eye, away), None);
}

#[test]
fn without_python_its_screens_stay_dark_and_the_others_go_on() {
    let _turn = turn();
    let overlay = tempfile::tempdir().expect("a folder");
    // of two on one submodel only one would run
    let screens = format!("pyscreen: {{ ekran target: none }}\n  {LUA}");
    testowo_with_a_screen(overlay.path(), &screens);
    let world = own_world().expect("our own world");
    let overlay = Some(overlay.path().to_owned());
    let Some(mut drive) = Drive::begin(world, overlay, "testowo_jazda.scn", "TEK4-007", (640, 360)) else {
        return;
    };
    drive.key(Command::BatteryEnable);
    drive.live(2.0);
    assert!(drive.play().displays().work().pictures > 2, "that in Lua draws");
    let hosts = drive.play().displays().hosts();
    let given_up = |host: &HostStatus| matches!(host.state, HostState::GivenUp(_));
    assert!(hosts.iter().any(given_up), "{hosts:?}");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_script_which_hangs_is_stopped_and_the_game_never_waits() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let _turn = turn();
    let overlay = tempfile::tempdir().expect("a folder");
    testowo_with_a_screen(overlay.path(), "pyscreen: { rsz_hangs target: ekran }");
    let own = own_world().expect("our own world");
    let to = overlay.path().join("dynamic/testowo");
    for file in std::fs::read_dir(own.join("dynamic/testowo")).expect("our vehicles") {
        let file = file.expect("a file");
        let copy = to.join(file.file_name());
        if !copy.exists() {
            std::fs::copy(file.path(), copy).expect("it can be written");
        }
    }
    let script = "from PIL import Image
class rsz_hangs(abstractscreenrenderer):
\tdef __init__(self, lookup_path):
\t\tself.count = 0
\tdef _render(self, state):
\t\tself.count += 1
\t\twhile self.count > 3:
\t\t\tpass
\t\treturn Image.new('RGBA', (64, 64), (10, 16, 22, 255))
";
    std::fs::write(to.join("rsz_hangs.py"), script).expect("it can be written");
    a_track_with(overlay.path(), "testowo", &["TEK4-007 none tek4"], "");
    let overlay = Some(overlay.path().to_owned());
    let Some(mut drive) = Drive::begin(game.into(), overlay, "rsz_displays.scn", "TEK4-007", (640, 360))
    else {
        return;
    };
    drive.key(Command::BatteryEnable);
    drive.own.clear();
    let start = Instant::now();
    while start.elapsed().as_secs() < 90 {
        drive.live(1.0);
        // twice, and it is off for good
        let losses: u32 = drive
            .play()
            .displays()
            .hosts()
            .iter()
            .map(|host| host.losses)
            .sum();
        if losses >= 2 {
            break;
        }
    }
    drive.live(2.0);
    let hosts = drive.play().displays().hosts();
    assert!(hosts.iter().any(|host| host.losses >= 2), "{hosts:?}");
    let worst = drive.own.iter().copied().fold(0.0, f64::max);
    println!("the displays took at most {worst:.3} ms of a frame while a script hung; {hosts:?}");
    assert!(worst < 5.0, "{worst} ms");
}

/// Trains of the installation whose cabs have screens: the folder, then the name, the skin and the type of each vehicle.
const TRAINS: [(&str, &[&str]); 7] = [
    (
        "en57al_v1",
        &[
            "EN57AL-1230ra EN57AL-1230ra AL-zachpom_I_RA",
            "EN57AL-1230s EN57AL-1230s AL-zachpom_I_S",
            "EN57AL-1230rb EN57AL-1230rb AL-zachpom_I_RB",
        ],
    ),
    (
        "en57_v2",
        &[
            "EN57-935ra EN57-935ra EN57RA_GSO_WKM1_KM_NS_N",
            "EN57-935s EN57-935s EN57S_KE",
            "EN57-935rb EN57-935rb EN57RB_GSO_KE",
        ],
    ),
    ("vectron_v1", &["EU46-511 EU46-511 wariant_2n"]),
    (
        "impuls_v1",
        &[
            "36WEa-014A 36WEa-014A 36WEa-A_KD",
            "36WEa-014B 36WEa-014B 36WEa-B_KD",
            "36WEa-014C 36WEa-014C 36WEa-C_KD",
        ],
    ),
    (
        "elf_v1",
        &[
            "EN76-018a en76-018_a 22wee-a",
            "EN76-018b en76-018_b 22wee-b",
            "EN76-018c en76-018_c 22wee-c",
            "EN76-018d en76-018_d 22wee-d",
        ],
    ),
    (
        "sa134_v1",
        &["SA133-018a sa133-018a 218mc_a", "SA133-018b sa133-018b 218mc_b"],
    ),
    ("e186_v2", &["186-943 186-943 f140ms_2_2010plus_2011plus"]),
];

/// A scenery of one track with a train on it, a timetable, and two boards beside the track: one which has its texture from the scenery, one
/// which gets it from an event.
fn a_track_with(folder: &Path, stock: &str, vehicles: &[&str], above: &str) {
    let scenery = folder.join("scenery");
    std::fs::create_dir_all(&scenery).expect("a folder");
    let mut text = String::from(
        "FirstInit
node -1 0 long track normal 1000 1.435 0.15 25 20 0 flat unvis
0 0.2 0 0\n0 0 0\n0 0 0\n0 0.2 1000 0\n0\nendtrack
node 500 0 board model 4 0.2 330 180 peronowe/tablica_kierunek.t3d \
make:scripts/tablica_kierunek?kierunek_lewy=\"Testowo\"&kierunek_prawy=\"Probowice\" endmodel
node 500 0 monitor model -4 0.2 330 180 peronowe/tablica_kierunek.t3d none endmodel
event keyctrl01 texture 0 monitor 1 \
make:scripts/tablica_kierunek?kierunek_lewy=\"Tam\"&kierunek_prawy=\"Sam\" none endevent
trainset te101 long 300 0.1\n",
    );
    for (number, vehicle) in vehicles.iter().enumerate() {
        let [name, skin, kind] = vehicle.split(' ').collect::<Vec<_>>()[..] else {
            panic!("three names: {vehicle}");
        };
        let driver = if number == 0 { "headdriver" } else { "nobody" };
        let coupling = if number + 1 == vehicles.len() { 0 } else { 255 };
        text += &format!(
            "node -1 0 {name} dynamic {above}{stock} {skin} {kind} 0 {driver} {coupling} 0 enddynamic\n"
        );
    }
    text += "endtrainset\ntime 12:00 4:30 20:00 endtime\n";
    std::fs::write(scenery.join("rsz_displays.scn"), text).expect("it can be written");
    let own = own_world().expect("our own world").join("scenery/te101.txt");
    std::fs::copy(own, scenery.join("te101.txt")).expect("the timetable");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn a_tour_through_the_cabs_of_an_installation() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    let _turn = turn();
    let _ = tracing_subscriber::fmt()
        .with_env_filter("rsz_app::displays=debug")
        .try_init();
    let wanted = std::env::var("RSZ_CABS").unwrap_or_default();
    let seconds = std::env::var("RSZ_SECONDS")
        .ok()
        .and_then(|text| text.parse().ok());
    let seconds: f64 = seconds.unwrap_or(10.0);
    for (stock, vehicles) in TRAINS {
        if !wanted.is_empty() && !wanted.split(',').any(|wanted| wanted == stock) {
            continue;
        }
        let overlay = tempfile::tempdir().expect("a folder");
        a_track_with(overlay.path(), stock, vehicles, "pkp/");
        let overlay = Some(overlay.path().to_owned());
        let vehicle = vehicles[0].split(' ').next().expect("a name");
        let game = PathBuf::from(&game);
        let Some(mut drive) = Drive::begin(game, overlay, "rsz_displays.scn", vehicle, (1280, 720)) else {
            return;
        };
        let without = drive.live(2.0);
        for command in [Command::BatteryEnable, Command::CabActivationEnable] {
            drive.key(command);
        }
        drive.play().act(Act::SceneryEvent(1));
        drive.live(5.0);
        let battery = drive.told("battery");
        let scene = drive.play().scene().clone();
        let cab = scene.displays.cab.as_ref();
        println!(
            "{stock}: at the controls: {}, the cab: {:?}, signs: {:?}",
            scene.drives,
            cab.map(|cab| (cab.place, cab.is_own, cab.has_power)),
            scene.displays.signs.values().next()
        );
        drive.own.clear();
        let before = drive.play().displays().work();
        let times = drive.live(seconds);
        let after = drive.play().displays().work();
        let frames = (after.frames - before.frames).max(1) as f64;
        let middle = |times: &[f64]| times[times.len() / 2];
        let late = |times: &[f64]| times[times.len() * 99 / 100];
        let mut own = std::mem::take(&mut drive.own);
        own.sort_by(f64::total_cmp);
        println!(
            "{stock}: battery {battery:?}, {:.1} pictures of scripts a second; the displays take {:.3} ms of a frame, 99 % within {:.3}",
            (after.pictures - before.pictures) as f64 / seconds,
            (after.sum - before.sum) / frames * 1000.0,
            late(&own),
        );
        println!(
            "  a frame: {:.2} ms (99 % within {:.2}), with the screens dark {:.2} ({:.2})",
            middle(&times),
            late(&times),
            middle(&without),
            late(&without),
        );
        for host in drive.play().displays().hosts() {
            println!("  {host:?}");
        }
        for (view, down, aside) in [("desk", 30.0, 0.0), ("left", 26.0, 50.0), ("right", 26.0, -50.0)] {
            drive.look_down(down, aside);
            drive.live(0.6);
            drive.picture(&format!("{stock}-{view}"));
        }
        for (view, x, z, yaw) in [
            ("front", 3.0, 316.0, 190.0),
            ("side", 7.0, 296.0, 250.0),
            ("boards", 0.0, 322.0, 0.0),
        ] {
            drive.play().look_from(Bookmark {
                position: DVec3::new(x, 2.6, z),
                yaw: f64::to_radians(yaw),
                pitch: 0.0,
            });
            drive.live(1.5);
            drive.picture(&format!("{stock}-{view}"));
        }
    }
}
