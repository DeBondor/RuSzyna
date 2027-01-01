// SPDX-License-Identifier: MPL-2.0
//! The windows beside that of the game, in the whole game and on a real card, but without any window: the test is the desktop. Without a card the
//! tests pass with a word. `RSZ_APP_PICTURES` names a folder which gets the pictures. What a window more costs:
//! `cargo test -p rsz-app --test apart -- --ignored --nocapture`.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rsz_app::apart::monitors::Monitor;
use rsz_app::apart::{Area, Happened, Panel, What};
use rsz_app::camera::Bookmark;
use rsz_app::content::Wish;
use rsz_app::content::files::{mount, own_world};
use rsz_app::game::{Begin, Game, Progress, Setup};
use rsz_app::world::Act;
use rsz_app::world::running::RunningMaker;
use rsz_core::glam::{DVec3, Vec2};
use rsz_input::{Command, InputConfig, InputEvent, Phase};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_texture::Image;

const STEP: f64 = 1.0 / 60.0;
const SIZE: (u32, u32) = (480, 270);

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Drive {
    gpu: Gpu,
    game: Game,
    target: Offscreen,
    /// The pictures of the other windows.
    others: Vec<(What, Offscreen)>,
    home: tempfile::TempDir,
}

fn area(x: i32, size: (u32, u32)) -> Area {
    Area {
        position: (x, 0),
        size,
    }
}

fn monitor(name: &str, x: i32, size: (u32, u32)) -> Monitor {
    Monitor {
        name: name.into(),
        area: area(x, size),
    }
}

impl Drive {
    fn begin(size: (u32, u32), change: impl FnOnce(&mut Settings)) -> Option<Self> {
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
        change(&mut settings);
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
        let world = own_world().expect("our own world");
        let begin = Begin {
            files: Box::new(move || mount(&world, None, None, false)),
            wish: Wish {
                scenery: "testowo_jazda.scn".into(),
                seed: 1,
                ..Wish::default()
            },
            maker: Box::new(RunningMaker {
                vehicle: Some("TEK4-007".into()),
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
            others: Vec::new(),
            home,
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
        drive.frames(30);
        Some(drive)
    }

    /// What the window of the game does with those beside it, but for the windows.
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            let target = self.target.target();
            let step = self.game.begin(target.size, STEP, &[]);
            self.others
                .retain(|(own, _)| self.game.apart().iter().any(|wanted| wanted.what == *own));
            for wanted in self.game.apart() {
                if !self.others.iter().any(|(own, _)| *own == wanted.what) {
                    let (wide, high) = match wanted.place {
                        rsz_app::apart::Place::Fills(area) => area.size,
                        rsz_app::apart::Place::Free { size, .. } => size,
                    };
                    self.others
                        .push((wanted.what.clone(), Offscreen::new(&self.gpu, wide, high)));
                }
            }
            let targets: Vec<_> = self
                .others
                .iter()
                .map(|(what, own)| (what, own.target()))
                .collect();
            self.game.end_with(step, &target, &targets);
        }
        self.game.renderer().settle();
    }

    /// Frames as long on the wall as in the world, for the scripts.
    fn live(&mut self, seconds: f64) {
        for _ in 0..(seconds / STEP) as u32 {
            let start = Instant::now();
            self.frames(1);
            std::thread::sleep(Duration::from_secs_f64(
                (STEP - start.elapsed().as_secs_f64()).max(0.0),
            ));
        }
    }

    fn of(&self, what: &What) -> Image {
        let (_, own) = self
            .others
            .iter()
            .find(|(own, _)| own == what)
            .unwrap_or_else(|| panic!("{what:?} has no window"));
        self.kept(own, &format!("{what:?}"))
    }

    fn main(&self, name: &str) -> Image {
        self.kept(&self.target, name)
    }

    fn kept(&self, target: &Offscreen, name: &str) -> Image {
        let image = target.read(&self.gpu).expect("a picture");
        if let Some(folder) = std::env::var_os("RSZ_APP_PICTURES") {
            let name: String = name.chars().filter(|letter| letter.is_alphanumeric()).collect();
            let path = Path::new(&folder).join(format!("apart-{name}.png"));
            std::fs::write(path, image.to_png().expect("a file")).expect("it can be written");
        }
        image
    }

    fn has(&self, what: &What) -> bool {
        self.game.apart().iter().any(|wanted| wanted.what == *what)
    }

    fn battery(&mut self) {
        for phase in [Phase::Press, Phase::Release] {
            let event = InputEvent::new(Command::BatteryEnable, phase);
            let play = self.game.play().expect("it is played");
            play.act(Act::Input(event));
            self.frames(if phase == Phase::Press { 90 } else { 10 });
        }
    }

    /// From over the train, over the land, where there is something everywhere in the picture.
    fn look_around(&mut self) {
        let play = self.game.play().expect("it is played");
        let scene = play.scene().clone();
        let player = scene.player.expect("somebody plays");
        let frame = scene.pose(player.frame).expect("their vehicle is there");
        let ahead = frame.rotation * player.eyes.rotation * DVec3::Z;
        play.look_from(Bookmark {
            position: frame.to_parent(player.eyes.position) + DVec3::Y * 6.0,
            yaw: ahead.x.atan2(ahead.z) + 0.5,
            pitch: -0.15,
        });
        self.frames(60);
    }
}

fn texel(image: &Image, x: u32, y: u32) -> [f64; 3] {
    let at = ((y * image.width + x) * 4) as usize;
    [0, 1, 2].map(|channel| f64::from(image.rgba[at + channel]))
}

/// How far two columns are from each other, 0 to 255.
fn apart(one: (&Image, u32), other: (&Image, u32)) -> f64 {
    let rows = one.0.height.min(other.0.height);
    let all: f64 = (0..rows)
        .flat_map(|y| {
            let (a, b) = (texel(one.0, one.1, y), texel(other.0, other.1, y));
            [0, 1, 2].map(|channel| (a[channel] - b[channel]).abs())
        })
        .sum();
    all / f64::from(rows * 3)
}

/// The share of texels which have this colour.
fn like(image: &Image, colour: [u8; 3]) -> f64 {
    let texels = image.rgba.as_chunks::<4>().0;
    let near = |texel: &&[u8; 4]| {
        texel
            .iter()
            .zip(colour)
            .all(|(own, wanted)| own.abs_diff(wanted) <= 2)
    };
    texels.iter().filter(near).count() as f64 / texels.len() as f64
}

#[test]
fn the_world_goes_on_over_the_edge_of_the_monitor_and_the_game_when_one_is_pulled_out() {
    let _turn = turn();
    let Some(mut drive) = Drive::begin(SIZE, |settings| settings.graphics.extra_monitors = true) else {
        return;
    };
    assert!(drive.game.has_apart() && drive.game.apart().is_empty());
    let wide = SIZE.0 as i32;
    let all = vec![
        monitor("left", -wide, SIZE),
        monitor("middle", 0, SIZE),
        monitor("right", wide, SIZE),
    ];
    drive.game.set_desktop(all.clone(), area(0, SIZE));
    drive.look_around();
    let (left, right) = (What::World(0), What::World(2));
    let (middle, left_one, right_one) = (drive.main("main"), drive.of(&left), drive.of(&right));
    let last = SIZE.0 - 1;
    for (name, seam, far) in [
        (
            "left",
            apart((&left_one, last), (&middle, 0)),
            apart((&left_one, 0), (&middle, 0)),
        ),
        (
            "right",
            apart((&middle, last), (&right_one, 0)),
            apart((&middle, last), (&right_one, last)),
        ),
    ] {
        println!("{name}: {seam:.1} over the edge, {far:.1} from one side to the other");
        assert!(far > 5.0, "{name}: there is nothing to see");
        assert!(seam < far * 0.5, "{name}: {seam} over the edge, {far} elsewhere");
    }

    drive.game.set_desktop(all[1..].to_vec(), area(0, SIZE));
    let before = drive.game.pictures();
    drive.frames(5);
    assert_eq!(drive.game.pictures(), before + 5);
    assert_eq!(drive.game.apart().len(), 1, "the right one goes on");
    assert_eq!(drive.game.progress(), Some(Progress::Playing));

    // the player closes one: that is the end of the setting
    let what = drive.game.apart()[0].what.clone();
    drive.game.of_apart(&what, Happened::Closed);
    drive.frames(2);
    assert!(drive.game.apart().is_empty() && !drive.game.has_apart());
    assert!(!drive.game.settings().graphics.extra_monitors);
}

/// The ground of the screen of our locomotive, and the same once it is dimmed.
const GROUND: [u8; 3] = [10, 16, 22];
const DIMMED: [u8; 3] = [2, 3, 4];

#[test]
fn a_screen_of_the_cab_in_a_window_shows_the_picture_of_the_cab_and_is_touched_there() {
    let _turn = turn();
    let change = |settings: &mut Settings| {
        settings.graphics.screen_windows = true;
        settings.graphics.screen_views = "ekran window 480 320 0 0 1 1".into();
    };
    let Some(mut drive) = Drive::begin(SIZE, change) else {
        return;
    };
    let screen = What::Screen("ekran".into());
    let main = monitor("middle", 0, (1920, 1080));
    drive.game.set_desktop(vec![main.clone()], main.area);
    drive.battery();
    drive.live(1.5);
    let lit = drive.of(&screen);
    let (ground, dimmed) = (like(&lit, GROUND), like(&lit, DIMMED));
    assert!(ground > 0.4 && dimmed < 0.1, "{ground}, {dimmed}");
    let click = |drive: &mut Drive, at: Vec2| {
        for happened in [
            Happened::Pointer(at),
            Happened::Button(true),
            Happened::Button(false),
        ] {
            drive.game.of_apart(&screen, happened);
        }
        drive.live(1.0);
        like(&drive.of(&screen), GROUND)
    };
    // the lower right corner means nothing to the script, the upper right one dims it
    assert!(click(&mut drive, Vec2::new(0.9, 0.9)) > 0.4);
    assert!(
        click(&mut drive, Vec2::new(0.9, 0.1)) < 0.1,
        "the script didn't get the touch"
    );

    // moved and closed: in the next game it is so again
    drive.game.of_apart(&screen, Happened::Moved((300, 200)));
    drive.game.of_apart(&screen, Happened::Closed);
    drive.frames(2);
    assert!(!drive.has(&screen));
    drive.game.keep_apart();
    let folders = Folders::at(drive.home.path()).expect("the folders of a player");
    let kept = folders
        .settings
        .read("windows.json", 1 << 16)
        .expect("the file of the windows");
    let kept = String::from_utf8(kept).expect("a text");
    assert!(kept.contains("screen ekran") && kept.contains("300"), "{kept}");
}

#[test]
fn a_panel_stands_in_a_window_and_the_game_has_none_when_all_is_off() {
    let _turn = turn();
    let Some(mut drive) = Drive::begin(SIZE, |_| {}) else {
        return;
    };
    let map = What::Panel(Panel::Map);
    let main = monitor("middle", 0, (1920, 1080));
    drive
        .game
        .set_desktop(vec![main.clone(), monitor("other", 1920, SIZE)], main.area);
    drive.game.set_entry("apart.panel.map", &true.into());
    drive.frames(3);
    assert!(!drive.game.has_apart() && drive.game.apart().is_empty());

    drive.game.set_entry("graphics.panel_windows", &true.into());
    drive.game.set_entry("apart.panel.map", &true.into());
    drive.frames(20);
    let wanted = drive.game.apart().to_vec();
    assert!(
        wanted.len() == 1 && wanted[0].what == map && wanted[0].title == "Map",
        "{wanted:?}"
    );
    // what it shows comes from the world, which is told that somebody looks at it, and is drawn beside the game
    let mut shown = 0.0;
    for _ in 0..20 {
        drive.live(0.5);
        let image = drive.of(&map);
        let ground = texel(&image, 2, 2).map(|channel| channel as u8);
        shown = 1.0 - like(&image, ground);
        if shown > 0.5 {
            break;
        }
    }
    assert!(shown > 0.5, "the map isn't there: {shown}");
    drive.game.of_apart(&map, Happened::Closed);
    drive.frames(2);
    assert!(!drive.has(&map));
}

/// Milliseconds of the processor and of the card for a picture, the middle of many.
fn cost(drive: &mut Drive) -> (f64, f64) {
    drive.frames(60);
    let (mut processor, mut card) = (Vec::new(), Vec::new());
    drive.game.renderer().measure(true);
    for _ in 0..240 {
        let start = Instant::now();
        let target = drive.target.target();
        let step = drive.game.begin(target.size, STEP, &[]);
        let targets: Vec<_> = drive
            .others
            .iter()
            .map(|(what, own)| (what, own.target()))
            .collect();
        drive.game.end_with(step, &target, &targets);
        processor.push(start.elapsed().as_secs_f64() * 1000.0);
        card.extend(drive.game.renderer().times().map(|times| f64::from(times.whole)));
    }
    drive.game.renderer().settle();
    let middle = |times: &mut Vec<f64>| {
        times.sort_by(f64::total_cmp);
        times[times.len() / 2]
    };
    (middle(&mut processor), middle(&mut card))
}

#[test]
#[ignore = "measures the times of the card, for which nothing else may run"]
fn what_a_window_more_costs() {
    let _turn = turn();
    let size = (1920, 1080);
    let Some(mut drive) = Drive::begin(size, |_| {}) else {
        return;
    };
    drive.battery();
    let main = monitor("middle", 0, size);
    let all = vec![main.clone(), monitor("right", 1920, size)];
    drive.game.set_desktop(all, main.area);
    for (name, settings) in [
        ("a screen", ["graphics.screen_windows", "apart.screen.ekran"]),
        ("the map", ["graphics.panel_windows", "apart.panel.map"]),
        ("a monitor", ["graphics.extra_monitors"; 2]),
    ] {
        // with and without it in turn, for the card works faster and slower as it likes
        let mut more = [Vec::new(), Vec::new()];
        for _ in 0..9 {
            let without = cost(&mut drive);
            for id in settings {
                drive.game.set_entry(id, &true.into());
            }
            let with = cost(&mut drive);
            assert_eq!(drive.others.len(), 1, "{name}");
            drive.game.set_entry(settings[0], &false.into());
            more[0].push(with.0 - without.0);
            more[1].push(with.1 - without.1);
        }
        let [processor, card] = more.map(|mut times| {
            times.sort_by(f64::total_cmp);
            (times[4], times[2], times[6])
        });
        println!(
            "{name} more, the middle and the middle half: processor {processor:.2?} ms, card {card:.2?} ms"
        );
    }
}
