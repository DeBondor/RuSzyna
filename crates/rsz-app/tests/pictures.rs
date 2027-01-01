// SPDX-License-Identifier: MPL-2.0
//! The whole game without its window, drawn on a real card. Without one the tests pass with a word. `RSZ_APP_PICTURES` names a folder
//! which gets the pictures.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rsz_app::camera::View;
use rsz_app::content::files::{OWN_SCENERY, mount, own_world};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::game::{Begin, Event, Game, Progress, Setup};
use rsz_app::screens::Menu;
use rsz_app::world::running::RunningMaker;
use rsz_app::world::scene::Scene;
use rsz_app::world::still::StillMaker;
use rsz_app::world::{Act, Made, Me, Thing, World, WorldMaker};
use rsz_core::Frame;
use rsz_core::glam::Vec2;
use rsz_input::{Action, Command, Context, InputConfig, InputEvent, Key, Phase};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_launcher_core::text::Message;
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use rsz_texture::Image;

const SIZE: (u32, u32) = (640, 360);

/// One game at a time, or they fight for the card.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Fixture {
    gpu: Gpu,
    game: Game,
    target: Offscreen,
    _home: tempfile::TempDir,
}

fn wish() -> Wish {
    Wish {
        scenery: OWN_SCENERY.into(),
        time: Some((10, 5)),
        ..Wish::default()
    }
}

fn begin(wish: Wish) -> Option<Fixture> {
    begin_in(
        wish,
        tempfile::tempdir().expect("a folder"),
        StillMaker::default(),
    )
}

fn begin_in(wish: Wish, home: tempfile::TempDir, maker: impl WorldMaker + 'static) -> Option<Fixture> {
    let gpu = match Gpu::headless(&GpuOptions::default()) {
        Ok(gpu) => gpu,
        Err(error) => {
            eprintln!("nothing is drawn: {error}");
            return None;
        }
    };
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
        pictures: Some(folders.data.clone()),
        system_language: Some("en_GB".into()),
        sound: false,
        threaded: false,
    };
    let world = own_world().expect("our own world");
    let begin = Begin {
        files: Box::new(move || mount(&world, None, None, false)),
        wish,
        maker: Box::new(maker),
        live_weather: false,
    };
    let game = Game::new(&gpu, setup, begin).expect("a game");
    let target = Offscreen::new(&gpu, SIZE.0, SIZE.1);
    Some(Fixture {
        gpu,
        game,
        target,
        _home: home,
    })
}

impl Fixture {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.target.target(), 1.0 / 60.0, &[]);
        }
    }

    fn load(mut self) -> Self {
        let start = std::time::Instant::now();
        while self.game.progress() == Some(Progress::Loading) {
            self.frames(1);
            std::thread::sleep(std::time::Duration::from_millis(2));
            assert!(start.elapsed().as_secs() < 240, "the loading never ends");
        }
        assert_eq!(
            self.game.progress(),
            Some(Progress::Playing),
            "{:?}",
            self.game.fault()
        );
        // the textures go to the card over some frames
        self.settle();
        self
    }

    fn settle(&mut self) {
        let mut calm = 0;
        for _ in 0..2000 {
            self.frames(1);
            let waiting = self.game.play().map_or(0, |play| play.stage.progress().1);
            let busy = self.game.renderer().resources.holdings().busy;
            calm = if waiting == 0 && !busy { calm + 1 } else { 0 };
            if calm > 20 {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("the surroundings never come");
    }

    fn press(&mut self, key: Key) {
        self.game.event(Event::Key(key, true));
        self.frames(1);
        self.game.event(Event::Key(key, false));
        self.frames(1);
    }

    fn picture(&mut self, name: &str, interface: bool) -> Image {
        self.frames(1);
        self.game.picture_into(&self.target, interface);
        let image = self.target.read(&self.gpu).expect("the picture");
        if let Ok(folder) = std::env::var("RSZ_APP_PICTURES") {
            let png = image.to_png().expect("a png");
            std::fs::write(std::path::Path::new(&folder).join(format!("{name}.png")), png).expect("a file");
        }
        image
    }
}

/// Mean brightness, 0 to 255, and how far the pixels are from it.
fn brightness(image: &Image) -> (f64, f64) {
    let texels = image.rgba.as_chunks::<4>().0;
    let bright = |texel: &[u8; 4]| (f64::from(texel[0]) + f64::from(texel[1]) + f64::from(texel[2])) / 3.0;
    let mean = texels.iter().map(bright).sum::<f64>() / texels.len() as f64;
    let spread = texels
        .iter()
        .map(|texel| (bright(texel) - mean).powi(2))
        .sum::<f64>()
        / texels.len() as f64;
    (mean, spread.sqrt())
}

/// The share of pixels which differ clearly.
fn difference(a: &Image, b: &Image) -> f64 {
    let pairs = a.rgba.as_chunks::<4>().0.iter().zip(b.rgba.as_chunks::<4>().0);
    let changed = pairs
        .filter(|(a, b)| (0..3).any(|part| a[part].abs_diff(b[part]) > 24))
        .count();
    changed as f64 / f64::from(a.width * a.height)
}

#[test]
fn a_day_a_night_and_the_views() {
    let _turn = turn();
    let Some(fixture) = begin(wish()) else { return };
    let mut fixture = fixture.load();
    let day = fixture.picture("day", false);
    let (mean, spread) = brightness(&day);
    assert!(
        (60.0..220.0).contains(&mean) && spread > 20.0,
        "a day: {mean} {spread}"
    );
    assert!(fixture.game.stats().counts.triangles > 5000);

    // the interface lies over it, and the menu opens and closes
    let plain = fixture.picture("interface", true);
    fixture.press(Key::Escape);
    let menu = fixture.picture("pause", true);
    assert!(difference(&plain, &menu) > 0.1);
    fixture.press(Key::Escape);
    let after = fixture.picture("after", true);
    assert!(difference(&plain, &after) < 0.1, "{}", difference(&plain, &after));

    // other views show other things, and the player themselves
    fixture.press(Key::F5);
    assert_eq!(
        fixture.game.play().expect("it goes on").camera.view(),
        View::Behind
    );
    let behind = fixture.picture("behind", false);
    assert!(difference(&day, &behind) > 0.05);
    for view in [View::Front, View::Rear, View::Bogie, View::Orbit] {
        fixture.press(Key::F5);
        assert_eq!(fixture.game.play().expect("it goes on").camera.view(), view);
    }
    fixture.settle();
    fixture.picture("orbit", false);
    fixture.press(Key::F6);
    assert_eq!(fixture.game.play().expect("it goes on").camera.view(), View::Free);

    // the night comes by the panel
    let play = fixture.game.play().expect("it goes on");
    let date = play.scene().weather.date;
    play.act(rsz_app::world::Act::Weather(rsz_weather::Command::Clock {
        date,
        seconds: 3600.0,
    }));
    fixture.settle();
    let (night, _) = brightness(&fixture.picture("night", false));
    assert!(night < mean * 0.5, "{night} at night, {mean} by day");
}

#[test]
fn the_controls_of_the_desk_have_names() {
    let _turn = turn();
    let maker = StillMaker {
        vehicle: Some("TEK4-007".into()),
        on_foot: false,
    };
    let Some(fixture) = begin_in(wish(), tempfile::tempdir().expect("a folder"), maker) else {
        return;
    };
    let mut fixture = fixture.load();
    fixture.picture("cab", false);
    let mut names = std::collections::BTreeSet::new();
    // over the desk from its left to its right and back, row by row, as somebody new would
    fixture.game.event(Event::Mouse(-480.0, 0.0));
    for row in 0..9 {
        let way = if row % 2 == 0 { 1.0 } else { -1.0 };
        for _ in 0..24 {
            fixture.game.event(Event::Mouse(way * 40.0, 0.0));
            // the thing under the cursor is looked for eight times a second, and the answer comes with a step of the world
            for _ in 0..2 {
                fixture.game.frame(&fixture.target.target(), 0.13, &[]);
            }
            let looked = fixture.game.play().expect("it goes on").looked().cloned();
            if let Some(looked) = looked
                && let Thing::Control(_, submodel) = &looked.thing
            {
                names.insert((submodel.to_string(), looked.name.pl.clone()));
            }
        }
        fixture.game.event(Event::Mouse(0.0, 40.0));
    }
    println!("{names:?}");
    assert!(names.len() >= 3, "{names:?}");
}

/// A scenery at rest whose cabs answer, and which remembers what the player did.
struct Driven {
    still: Box<dyn World>,
    done: Arc<Mutex<Vec<InputEvent>>>,
}

struct DrivenMaker(StillMaker, Arc<Mutex<Vec<InputEvent>>>);

impl WorldMaker for DrivenMaker {
    fn make(self: Box<Self>, content: &Arc<Content>, watch: &Watch) -> Result<Made, Message> {
        let made = Box::new(self.0).make(content, watch)?;
        let world = Driven {
            still: made.world,
            done: self.1,
        };
        Ok(Made {
            world: Box::new(world),
            ..made
        })
    }
}

impl World for Driven {
    fn step(&mut self, dt: f64, me: &Me) {
        self.still.step(dt, me);
    }

    fn act(&mut self, act: Act) {
        match act {
            Act::Input(event) => self.done.lock().expect("one thread").push(event),
            act => self.still.act(act),
        }
    }

    fn show(&mut self, scene: &mut Scene) {
        self.still.show(scene);
        scene.drives = true;
    }
}

#[test]
fn a_click_on_a_button_of_the_desk_is_its_command() {
    let _turn = turn();
    let maker = StillMaker {
        vehicle: Some("TEK4-007".into()),
        on_foot: false,
    };
    let done = Arc::new(Mutex::new(Vec::new()));
    let Some(fixture) = begin_in(
        wish(),
        tempfile::tempdir().expect("a folder"),
        DrivenMaker(maker, Arc::clone(&done)),
    ) else {
        return;
    };
    let mut fixture = fixture.load();
    // eyes on the desk: at the controls the pointer is there from the start, without it the mouse turns the view
    fixture.press(Key::LeftAlt);
    fixture.game.event(Event::Mouse(0.0, 200.0));
    fixture.frames(3);
    fixture.press(Key::LeftAlt);
    fixture.picture("desk", true);
    // the pointer goes over the picture until it is over a button
    let mut found = None;
    'search: for y in 0..15 {
        for x in 0..53 {
            let pointer = Vec2::new(x as f32 * 12.0 + 6.0, y as f32 * 9.0 + 205.0);
            fixture.game.event(Event::Pointer(pointer));
            fixture.frames(1);
            let control = fixture.game.play().expect("it goes on").control();
            if control
                .as_deref()
                .is_some_and(|control| control.ends_with("_bt") || control.ends_with("_sw"))
            {
                found = control;
                break 'search;
            }
        }
    }
    let control = found.expect("a button in sight");
    done.lock().expect("one thread").clear();
    fixture.press(Key::MouseLeft);
    fixture.frames(2);
    let done = done.lock().expect("one thread");
    let [wanted, _] = rsz_input::cab_control(&control).expect("a control for the mouse");
    let wanted = wanted.expect("the left button does something");
    assert!(
        done.iter()
            .any(|event| event.action == Action::Command(wanted) && event.phase == Phase::Press),
        "{control}: {done:?}"
    );
}

#[test]
fn walking_moves_the_player_and_every_screen_can_be_drawn() {
    let _turn = turn();
    let Some(fixture) = begin(wish()) else { return };
    let mut fixture = fixture.load();
    let feet = |fixture: &mut Fixture| {
        let player = fixture
            .game
            .play()
            .expect("it goes on")
            .scene()
            .player
            .expect("the player");
        (player.frame, player.feet)
    };
    let (frame, start) = feet(&mut fixture);
    assert_eq!(frame, Frame::World);
    fixture.game.event(Event::Key(Key::S, true));
    fixture.frames(60);
    fixture.game.event(Event::Key(Key::S, false));
    let (_, there) = feet(&mut fixture);
    assert!(start.distance(there) > 1.0, "{start} to {there}");
    // a window which lost the keyboard lets everything go
    fixture.game.event(Event::Key(Key::W, true));
    fixture.frames(2);
    fixture.game.event(Event::Focus(false));
    fixture.frames(60);
    let (_, at) = feet(&mut fixture);
    fixture.frames(30);
    assert!(feet(&mut fixture).1.distance(at) < 0.01);
    fixture.game.event(Event::Focus(true));

    for (menu, name) in [
        (Menu::Settings, "settings"),
        (Menu::Keys, "keys"),
        (Menu::Credits, "credits"),
        (Menu::Weather, "weather"),
        (Menu::Quit, "quit"),
        (Menu::Map, "map without a simulation"),
        (Menu::Trains, "trains"),
        (Menu::Hands, "hands"),
        (Menu::Realism, "difficulty"),
        (Menu::Drive, "drive"),
    ] {
        let before = fixture.picture("before", true);
        fixture.game.open(menu);
        fixture.frames(2);
        let with = fixture.picture(name, true);
        assert!(difference(&before, &with) > 0.05, "{name}");
        fixture.press(Key::Escape);
    }
    assert!(!fixture.game.take_wants().quit);
    fixture.game.open(Menu::Quit);
    fixture.frames(1);
    fixture.game.event(Event::Close);
    assert!(fixture.game.take_wants().quit);
}

#[test]
fn a_lost_card_is_made_up_for_and_a_picture_is_saved() {
    let _turn = turn();
    let Some(fixture) = begin(wish()) else { return };
    let mut fixture = fixture.load();
    let before = fixture.picture("card", false);
    let gpu = Gpu::headless(&GpuOptions::default()).expect("another card");
    fixture.game.rebuild(&gpu);
    fixture.target = Offscreen::new(&gpu, SIZE.0, SIZE.1);
    fixture.gpu = gpu;
    fixture.settle();
    let after = fixture.picture("card-again", false);
    assert!(
        difference(&before, &after) < 0.1,
        "{}",
        difference(&before, &after)
    );

    fixture.press(Key::F12);
    let folder = fixture._home.path().join("data");
    let pictures = || {
        let files = std::fs::read_dir(&folder).expect("the folder").flatten();
        files
            .filter(|file| file.file_name().to_string_lossy().ends_with(".png"))
            .count()
    };
    let start = std::time::Instant::now();
    while pictures() == 0 && start.elapsed().as_secs() < 20 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(pictures(), 1);
}

#[test]
fn a_scenery_which_is_not_there_is_told_on_the_screen() {
    let _turn = turn();
    let wish = Wish {
        scenery: "nowhere.scn".into(),
        ..wish()
    };
    let Some(mut fixture) = begin(wish) else { return };
    while fixture.game.progress().is_some() {
        fixture.frames(1);
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(
        fixture
            .game
            .fault()
            .is_some_and(|fault| fault.en.contains("nowhere.scn"))
    );
    fixture.picture("fault", true);
    fixture.press(Key::Enter);
    fixture.press(Key::Escape);
    assert!(fixture.game.take_wants().quit);
    drop(Watch::default());
}

#[test]
fn the_windows_of_a_drive_by_their_keys_and_the_drive_in_the_log() {
    let _turn = turn();
    let wish = Wish {
        scenery: "testowo_jazda.scn".into(),
        time: Some((10, 3)),
        ..Wish::default()
    };
    let home = tempfile::tempdir().expect("a folder");
    let folders = Folders::at(home.path()).expect("the folders of the player");
    let maker = RunningMaker {
        vehicle: Some("TEK4-007".into()),
        folders: Some(folders.clone()),
        ..RunningMaker::default()
    };
    let Some(fixture) = begin_in(wish, home, maker) else {
        return;
    };
    let mut fixture = fixture.load();
    let reports = folders.data.subfolder("reports").expect("the reports");
    let written = || {
        let files = std::fs::read_dir(reports.root()).expect("the reports");
        files
            .flatten()
            .find(|file| file.path().extension().is_some_and(|kind| kind == "html"))
    };
    let scene = |fixture: &mut Fixture| Arc::clone(fixture.game.play().expect("a game").scene());
    fixture.frames(30);
    let first = scene(&mut fixture);
    assert!(first.drives && first.facts.aid.is_some() && first.facts.service.is_some());
    assert!(first.facts.map.is_none() && first.facts.trains.is_none());

    // the report is written from the pause, by keys alone, and the pause says so
    fixture.press(Key::Escape);
    let before = fixture.picture("pause", true);
    assert!(written().is_none());
    // past the task and the map to the drive, where the report is the first way
    for key in [Key::Down, Key::Down, Key::Down, Key::Enter] {
        fixture.press(key);
    }
    for _ in 0..200 {
        if scene(&mut fixture).facts.log.is_some() {
            break;
        }
        fixture.frames(1);
    }
    fixture.frames(3);
    fixture.press(Key::Enter);
    fixture.frames(3);
    let page = std::fs::read_to_string(written().expect("a report").path()).expect("a page");
    assert!(page.contains("TEK4-007") || page.contains("tek4-007"), "{page}");
    let after = fixture.picture("pause with a report", true);
    assert!(difference(&before, &after) > 0.0);
    fixture.press(Key::Escape);
    fixture.press(Key::Escape);

    // the driving aid goes from short over full to nothing, and nobody works it out any more
    fixture.press(Key::F1);
    fixture.press(Key::F1);
    fixture.frames(5);
    assert!(scene(&mut fixture).facts.aid.is_none());
    fixture.press(Key::F1);
    fixture.press(Key::F2);
    fixture.frames(5);
    assert!(scene(&mut fixture).facts.aid.is_some());

    // the map opens beside the drive: the time goes on and the keys of the train work
    fixture.press(Key::Tab);
    for _ in 0..600 {
        fixture.frames(1);
        if scene(&mut fixture).facts.map.is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let open = scene(&mut fixture);
    assert!(open.facts.map.is_some() && !open.pace.paused);
    assert!(!fixture.game.take_wants().grab, "the mouse is for the map");
    fixture.picture("map", true);
    let keys = InputConfig::default();
    let chord = keys
        .keys(Context::Driving)
        .chords(Action::from(Command::ReverserDecrease))[0];
    let before = open.driving.as_ref().expect("the panel").direction;
    fixture.press(chord.key);
    fixture.frames(10);
    let after = scene(&mut fixture).driving.as_ref().expect("the panel").direction;
    assert_eq!(after, before - 1, "by {chord}");
    // dragging the map doesn't touch the train, and Escape closes the window alone
    let middle = Vec2::new(320.0, 200.0);
    fixture.game.event(Event::Pointer(middle));
    fixture.game.event(Event::Key(Key::MouseLeft, true));
    fixture.frames(1);
    fixture.game.event(Event::Pointer(middle + 40.0));
    fixture.frames(2);
    fixture.game.event(Event::Key(Key::MouseLeft, false));
    fixture.frames(1);
    fixture.press(Key::Escape);
    fixture.frames(3);
    let closed = scene(&mut fixture);
    assert!(closed.facts.map.is_none() && !closed.pace.paused);

    // another window takes the place of the first
    fixture.press(Key::Tab);
    fixture.press(Key::F10);
    fixture.frames(3);
    let trains = scene(&mut fixture);
    assert!(trains.facts.trains.is_some() && trains.facts.map.is_none());
    fixture.press(Key::F10);

    // the computer drives on, and the drive is in the log of the player at the end
    for phase in [Phase::Press, Phase::Release] {
        let event = InputEvent::new(Command::AiDriverEnable, phase);
        fixture.game.play().expect("a game").act(Act::Input(event));
    }
    // begun three minutes after the time of the scenery, its signals and its timetable are three minutes later, too: it leaves at 10:08
    for _ in 0..2200 {
        fixture.game.play().expect("a game").pass(0.2);
    }
    fixture.game.event(Event::Close);
    fixture.frames(5);
    let paused = scene(&mut fixture);
    assert!(paused.pace.paused);
    let log = paused.facts.log.clone().expect("the drive");
    assert!(log.computer_kilometres > 0.1, "{log:?}");
    fixture.picture("end of the drive", true);
    fixture.game.event(Event::Close);
    fixture.frames(1);
    assert_eq!(fixture.game.progress(), None);
    let drives = rsz_launcher_core::profile::Drives::open(folders.profile().expect("the profile"));
    let stored = drives.list().expect("the log");
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].scenery, "testowo_jazda.scn");
    let vehicle = stored[0].vehicle.as_ref().expect("the locomotive");
    assert_eq!(vehicle.model.to_lowercase(), "tek4");
    assert!(drives.log(&stored[0].id).expect("it can be read").is_some());
}
