// SPDX-License-Identifier: MPL-2.0
//! The devices of the player in the whole game, with the simulation running and stand-ins for what is plugged in. It is drawn on a real
//! card; without one the tests pass with a word. Connections stay on this computer. `RSZ_APP_PICTURES` names a folder for pictures.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpStream, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use rsz_app::content::Wish;
use rsz_app::content::files::{OWN_SCENERY, mount, own_world};
use rsz_app::devices::Ports;
use rsz_app::devices::lamps::LockKeys;
use rsz_app::devices::programs::WORD_FILE;
use rsz_app::game::{Begin, Event, Game, Progress, Setup};
use rsz_app::screens::Menu;
use rsz_app::world::running::RunningMaker;
use rsz_core::glam::Vec2;
use rsz_input::{
    CardPort, CardPorts, Command, DeskPort, DeskPorts, InputConfig, Key, LockLamps, MasterLever, PadAxis,
    PadState, PinBinding,
};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::settings::{Quality, Settings};
use rsz_render::capture::Offscreen;
use rsz_render::{Gpu, GpuOptions};
use serde_json::{Value as Json, json};

const SIZE: (u32, u32) = (960, 540);
const FRAME: f64 = 1.0 / 60.0;

fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Fixture {
    gpu: Gpu,
    game: Game,
    target: Offscreen,
    pads: Vec<PadState>,
    home: tempfile::TempDir,
}

/// The first scenario, on the seat of its locomotive.
fn begin(keys: InputConfig) -> Option<Fixture> {
    begin_in(
        &own_world().expect("our own world"),
        OWN_SCENERY,
        "TEK4-007",
        keys,
    )
}

fn begin_in(game: &std::path::Path, scenery: &str, vehicle: &str, keys: InputConfig) -> Option<Fixture> {
    let gpu = Gpu::headless(&GpuOptions::default())
        .inspect_err(|error| eprintln!("nothing is drawn: {error}"))
        .ok()?;
    let home = tempfile::tempdir().expect("a folder");
    let folders = Folders::at(home.path()).expect("the folders of a player");
    let mut settings = Settings::default();
    settings.graphics.quality = Quality::Low;
    let setup = Setup {
        settings,
        settings_dir: Some(folders.settings.clone()),
        lent: Vec::new(),
        keys,
        safe_mode: SafeMode::Off,
        cache: Some(folders.cache.clone()),
        pictures: None,
        system_language: Some("pl_PL".into()),
        sound: false,
        threaded: false,
    };
    let world = game.to_owned();
    let begin = Begin {
        files: Box::new(move || mount(&world, None, None, false)),
        wish: Wish {
            scenery: scenery.into(),
            seed: 1,
            ..Wish::default()
        },
        maker: Box::new(RunningMaker {
            vehicle: Some(vehicle.into()),
            ..RunningMaker::default()
        }),
        live_weather: false,
    };
    let game = Game::new(&gpu, setup, begin).expect("a game");
    let target = Offscreen::new(&gpu, SIZE.0, SIZE.1);
    Some(Fixture {
        gpu,
        game,
        target,
        pads: Vec::new(),
        home,
    })
}

impl Fixture {
    fn frames(&mut self, count: u32) {
        for _ in 0..count {
            self.game.frame(&self.target.target(), FRAME, &self.pads);
        }
    }

    fn load(mut self) -> Self {
        let start = Instant::now();
        while self.game.progress() == Some(Progress::Loading) {
            self.frames(1);
            std::thread::sleep(Duration::from_millis(2));
            assert!(start.elapsed().as_secs() < 240, "the loading never ends");
        }
        assert!(self.game.fault().is_none(), "{:?}", self.game.fault());
        self.frames(30);
        assert!(self.game.play().expect("it goes").scene().drives, "at the desk");
        self
    }

    /// Draws until something is so.
    fn until(&mut self, what: &str, mut done: impl FnMut(&mut Game) -> bool) {
        let start = Instant::now();
        while !done(&mut self.game) {
            assert!(start.elapsed().as_secs() < 30, "never: {what}");
            self.frames(1);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn picture(&mut self, name: &str) {
        if let Ok(folder) = std::env::var("RSZ_APP_PICTURES") {
            self.game.picture_into(&self.target, true);
            let image = self.target.read(&self.gpu).expect("the picture");
            let png = image.to_png().expect("a png");
            std::fs::write(std::path::Path::new(&folder).join(format!("{name}.png")), png).expect("a file");
        }
    }

    fn battery(game: &mut Game) -> bool {
        let scene = game.play().expect("it goes").scene().clone();
        scene
            .cab
            .as_ref()
            .and_then(|cab| cab.desk.as_ref())
            .is_some_and(|desk| desk.lamps.battery)
    }
}

/// A desk on a stand-in for a port: it answers each frame it gets with its levers.
#[derive(Clone, Default)]
struct Desk {
    /// What it sends: 16 bytes.
    levers: Arc<Mutex<[u8; 16]>>,
    got: Arc<Mutex<Vec<Vec<u8>>>>,
    asked: Arc<Mutex<Vec<(String, u32)>>>,
    waiting: bool,
}

impl DeskPorts for Desk {
    fn open(&mut self, port: &str, baud: u32) -> io::Result<Box<dyn DeskPort>> {
        self.asked.lock().unwrap().push((port.to_owned(), baud));
        Ok(Box::new(Self {
            waiting: true,
            ..self.clone()
        }))
    }
}

impl DeskPort for Desk {
    fn read(&mut self) -> io::Result<Vec<u8>> {
        if !std::mem::take(&mut self.waiting) {
            return Ok(Vec::new());
        }
        let mut frame = vec![0xEF; 4];
        frame.extend(*self.levers.lock().unwrap());
        Ok(frame)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.got.lock().unwrap().push(bytes.to_vec());
        self.waiting = true;
        Ok(())
    }

    fn is_idle(&self) -> bool {
        true
    }
}

/// No card is plugged in.
struct NoCard;

impl CardPorts for NoCard {
    fn open(&mut self) -> io::Result<Box<dyn CardPort>> {
        Err(io::ErrorKind::NotFound.into())
    }
}

#[derive(Clone, Default)]
struct Keys(Arc<Mutex<[bool; 2]>>);

impl LockKeys for Keys {
    fn are_on(&self) -> [bool; 2] {
        *self.0.lock().unwrap()
    }

    fn press(&mut self, key: usize) {
        self.0.lock().unwrap()[key] ^= true;
    }
}

fn ports(desk: &Desk, keys: &Keys) -> Ports {
    let desk = desk.clone();
    Ports {
        desk: Box::new(move || Box::new(desk.clone())),
        card: Box::new(|| Box::new(NoCard)),
        keys: Some(Box::new(keys.clone())),
    }
}

#[test]
fn a_desk_drives_a_seat_moves_and_a_gamepad_blows_the_horn() {
    let _turn = turn();
    let seat = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).expect("a port");
    seat.set_nonblocking(true).unwrap();
    let mut config = InputConfig::default();
    config.desk.enabled = true;
    config.desk.port = "COM7".into();
    config.desk.master = MasterLever::Off;
    config.desk.second_controller = false;
    config.desk.train_brake = None;
    config.desk.pins = vec![(3, PinBinding::Impulse(Command::BatteryToggle))];
    config.motion.enabled = true;
    config.motion.address = "127.0.0.1".into();
    config.motion.port = seat.local_addr().unwrap().port();
    config.lock_lamps = LockLamps::Resistors;
    let Some(fixture) = begin(config) else { return };
    let mut fixture = fixture.load();
    let (desk, keys) = (Desk::default(), Keys::default());
    assert!(
        desk.asked.lock().unwrap().is_empty(),
        "nothing is opened by itself"
    );
    fixture.game.connect(ports(&desk, &keys));
    fixture.frames(10);
    assert_eq!(desk.asked.lock().unwrap()[0], ("COM7".to_owned(), 115_200));

    // a switch of the desk
    let before = Fixture::battery(&mut fixture.game);
    desk.levers.lock().unwrap()[0] = 1 << 3;
    fixture.until("the battery", |game| Fixture::battery(game) != before);
    desk.levers.lock().unwrap()[0] = 0;
    fixture.frames(20);
    // and its lamp: byte 3 after the beginning, bit 6
    let lamp = |desk: &Desk| {
        let got = desk.got.lock().unwrap();
        got.last().expect("a frame")[4 + 3] & 1 << 6 != 0
    };
    assert_eq!(lamp(&desk), !before);

    // the lever of the independent brake, in the middle
    desk.levers.lock().unwrap()[10..12].copy_from_slice(&32768_u16.to_le_bytes());
    fixture.until("the brake", |game| {
        let scene = game.play().expect("it goes").scene().clone();
        let brake = scene.cab.as_ref().map(|cab| cab.controls.independent_brake);
        brake.is_some_and(|brake| (brake - 0.5).abs() < 0.01)
    });

    // the seat got packets of 48 bytes, about one for each step, and stands with its weight on it
    let sent = fixture.game.devices().packets();
    assert!(sent > 20, "{sent}");
    let mut packet = [0; 64];
    let mut last = None;
    while let Ok(count) = seat.recv(&mut packet) {
        assert_eq!(count, 48);
        let number = |at: usize| f32::from_le_bytes(packet[at * 4..at * 4 + 4].try_into().unwrap());
        let time = number(0);
        assert!(last.is_none_or(|last| time > last), "the time goes on");
        last = Some(time);
        assert!((number(2) - 1.0).abs() < 0.05, "1 g from below");
    }
    assert!(last.is_some());

    // the vigilance device or SHP lights Caps Lock, and it goes out with the window
    let wanted = |game: &mut Game| {
        let scene = game.play().expect("it goes").scene().clone();
        let desk = scene
            .cab
            .as_ref()
            .and_then(|cab| cab.desk.clone())
            .expect("a desk");
        LockLamps::Resistors.wanted(&desk).expect("lamps")
    };
    assert_eq!(*keys.0.lock().unwrap(), wanted(&mut fixture.game));
    fixture.game.event(Event::Focus(false));
    fixture.frames(1);
    assert_eq!(*keys.0.lock().unwrap(), [false; 2]);
    fixture.game.event(Event::Focus(true));

    // a stick turns the view
    let ahead = |game: &mut Game| game.play().expect("it goes").shot().ahead();
    fixture.press_escape_if_paused();
    let start = ahead(&mut fixture.game);
    fixture.pads = vec![PadState {
        id: 1,
        name: "stand-in".into(),
        buttons: Default::default(),
        axes: BTreeMap::from([(PadAxis::RIGHT_X, 1.0)]),
    }];
    fixture.frames(30);
    fixture.pads[0].axes.clear();
    fixture.frames(5);
    assert!(ahead(&mut fixture.game).distance(start) > 0.01, "the view turned");

    // a menu lets the desk do nothing
    fixture.game.open(Menu::Devices);
    let before = Fixture::battery(&mut fixture.game);
    desk.levers.lock().unwrap()[0] = 1 << 3;
    fixture.frames(20);
    assert_eq!(Fixture::battery(&mut fixture.game), before);
    fixture.picture("devices");
    for group in 1..5 {
        let at = Vec2::new(268.0, 127.0 + 28.4 * group as f32);
        fixture.game.event(Event::Pointer(at));
        for pressed in [true, false] {
            fixture.game.event(Event::Key(Key::MouseLeft, pressed));
            fixture.frames(1);
        }
        fixture.frames(2);
        fixture.picture(&format!("devices-{group}"));
    }
}

impl Fixture {
    /// The game may pause when its window loses the keyboard.
    fn press_escape_if_paused(&mut self) {
        let paused = |game: &mut Game| game.play().expect("it goes").pace().paused;
        self.frames(1);
        if paused(&mut self.game) {
            self.game.event(Event::Key(Key::Escape, true));
            self.frames(1);
            self.game.event(Event::Key(Key::Escape, false));
            self.frames(2);
        }
        assert!(!paused(&mut self.game));
    }
}

/// Another program, as the README tells to write one.
struct Program(BufReader<TcpStream>);

impl Program {
    fn come(port: u16, word: &str) -> Self {
        let stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).expect("the door is open");
        stream.set_read_timeout(Some(Duration::from_millis(1))).unwrap();
        let mut program = Self(BufReader::new(stream));
        program.say(&json!({"id": "hello", "do": "hello", "token": word, "name": "Pulpit dyspozytora"}));
        program
    }

    fn say(&mut self, line: &Json) {
        writeln!(self.0.get_mut(), "{line}").expect("it is still open");
    }

    /// Reads lines while the game goes on, until one is as wanted.
    fn hear(&mut self, fixture: &mut Fixture, wanted: impl Fn(&Json) -> bool) -> Json {
        let start = Instant::now();
        let mut line = String::new();
        loop {
            match self.0.read_line(&mut line) {
                Ok(0) => panic!("the game shut the door"),
                Ok(_) => {
                    let heard: Json = serde_json::from_str(&line).expect("JSON");
                    line.clear();
                    if wanted(&heard) {
                        return heard;
                    }
                }
                Err(error) if matches!(error.kind(), io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut) => {
                }
                Err(error) => panic!("{error}"),
            }
            fixture.frames(1);
            assert!(start.elapsed().as_secs() < 30, "it is never told");
        }
    }

    fn ask(&mut self, fixture: &mut Fixture, mut question: Json) -> Json {
        question["id"] = json!("q");
        self.say(&question);
        self.hear(fixture, |heard| heard["id"] == "q")
    }

    fn done(&mut self, fixture: &mut Fixture, question: Json) {
        let answer = self.ask(fixture, question.clone());
        assert_eq!(answer["ok"], true, "{question}: {answer}");
    }
}

#[test]
fn another_program_reads_the_world_and_works_in_it() {
    let _turn = turn();
    let port = {
        // one which was free a moment ago
        let free = std::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        free.local_addr().unwrap().port()
    };
    let mut config = InputConfig::default();
    config.programs.enabled = true;
    config.programs.port = port;
    let Some(fixture) = begin(config) else { return };
    let mut fixture = fixture.load();
    let folders = Folders::at(fixture.home.path()).unwrap();
    let word = folders
        .settings
        .read(WORD_FILE, 4096)
        .expect("the word was written");
    let word = String::from_utf8(word).unwrap();
    let mut program = Program::come(port, word.trim());
    let hello = program.hear(&mut fixture, |heard| heard["id"] == "hello");
    assert_eq!((&hello["ok"], &hello["protocol"]), (&json!(true), &json!(1)));
    let get = |what: &str| json!({"do": "get", "what": what});

    let scenery = program.ask(&mut fixture, get("scenery"));
    assert_eq!(scenery["scenery"]["file"], OWN_SCENERY);
    let drive = program.ask(&mut fixture, get("drive"));
    assert_eq!(drive["drive"]["vehicle"], "tek4-007");
    let trains = program.ask(&mut fixture, get("trains"));
    let own = |trains: &Json| {
        let trains = trains["trains"].as_array().unwrap();
        trains
            .iter()
            .find(|train| train["vehicle"] == "tek4-007")
            .cloned()
    };
    let own = own(&trains).expect("our train");
    assert_eq!((&own["person"], &own["vehicles"]), (&json!(true), &json!(3)));
    assert!(own["track"].is_string() && own["sections"].is_array(), "{own}");
    let track = own["track"].as_str().unwrap();
    let taken = program.ask(&mut fixture, json!({"do": "track", "name": track}));
    assert_eq!(taken["taken"], true);
    let vehicle = program.ask(&mut fixture, json!({"do": "vehicle", "name": "*"}));
    assert_eq!(vehicle["vehicle"]["name"], "tek4-007");
    assert!(vehicle["vehicle"]["pantographs"].is_array());

    // signals have their words, and those are the ones of their memory cells
    let signals = program.ask(&mut fixture, get("signals"));
    let signals = signals["signals"].as_array().unwrap().clone();
    assert!(signals.len() > 5);
    assert!(
        signals.iter().any(|signal| signal["aspect"] == "stop"),
        "{signals:?}"
    );
    assert!(signals.iter().all(|signal| signal["aspect"] != "unknown"));

    // a button held, and let go because the program is gone
    let before = drive["drive"]["battery"].clone();
    program.done(&mut fixture, json!({"do": "command", "name": "batterytoggle"}));
    fixture.frames(20);
    let drive = program.ask(&mut fixture, get("drive"));
    assert_ne!(drive["drive"]["battery"], before);
    let brake = json!({"do": "command", "name": "independentbrakeset", "value": 0.7});
    program.done(&mut fixture, brake);
    fixture.frames(10);
    let drive = program.ask(&mut fixture, get("drive"));
    let brake = drive["drive"]["independent_brake"].as_f64().unwrap();
    assert!((brake - 0.7).abs() < 0.01, "{brake}");

    // a switch nobody stands on is thrown and told of; the way back too
    program.done(
        &mut fixture,
        json!({"do": "watch", "what": ["switches", "events", "sections"], "every": 0.05}),
    );
    let all = program.hear(&mut fixture, |heard| heard["tell"] == "switches");
    let all = all["switches"].as_array().unwrap().clone();
    let free = all
        .iter()
        .find(|switch| switch["taken"] == false)
        .expect("a free one");
    let (name, path) = (free["name"].clone(), free["path"].as_u64().unwrap());
    program.done(
        &mut fixture,
        json!({"do": "switch", "track": name, "path": 1 - path}),
    );
    let told = program.hear(&mut fixture, |heard| heard["tell"] == "switches");
    let told = told["switches"].as_array().unwrap();
    assert!(told.len() < all.len(), "only what changed: {told:?}");
    assert!(
        told.iter()
            .any(|switch| switch["name"] == name && switch["path"] == 1 - path)
    );

    // an event sets a signal, and is told
    let events = program.ask(&mut fixture, get("events"));
    assert!(events["events"].as_array().unwrap().len() > 10);
    let with_events = signals.iter().find(|signal| {
        let events = signal["events"].as_array().unwrap();
        signal["aspect"] == "stop" && events.len() > 1
    });
    let signal = with_events.expect("a signal which can be set");
    let event = signal["events"][1].clone();
    program.done(&mut fixture, json!({"do": "event", "name": event}));
    program.hear(&mut fixture, |heard| {
        heard["tell"] == "events" && heard["events"]["name"] == event
    });

    // the clock, the faults, the pause; what makes no sense is refused with a word
    program.done(&mut fixture, json!({"do": "time", "seconds": 43200}));
    let clock = program.ask(&mut fixture, get("clock"));
    assert!((clock["clock"]["seconds"].as_f64().unwrap() - 43200.0).abs() < 60.0);
    program.done(
        &mut fixture,
        json!({"do": "faults", "vehicle": "*", "faults": ["converter"]}),
    );
    let vehicle = program.ask(&mut fixture, json!({"do": "vehicle", "name": "TEK4-007"}));
    assert_eq!(vehicle["vehicle"]["faults"], json!(["converter"]));
    program.done(&mut fixture, json!({"do": "pause", "on": true}));
    fixture.until("the time stands", |game| game.play().unwrap().scene().pace.paused);
    // questions are answered also then
    let still = program.ask(&mut fixture, get("clock"));
    let again = program.ask(&mut fixture, get("clock"));
    assert_eq!(still["clock"], again["clock"]);
    assert_eq!(again["clock"]["paused"], true);
    program.done(&mut fixture, json!({"do": "pause", "on": false}));
    fixture.until("the time goes", |game| !game.play().unwrap().scene().pace.paused);
    for (question, error) in [
        (json!({"do": "vehicle", "name": "nobody"}), "no_such_thing"),
        (
            json!({"do": "switch", "track": track, "path": 1}),
            "no_such_thing",
        ),
        (
            json!({"do": "command", "name": "mastercontrollerset"}),
            "impossible",
        ),
        (json!({"do": "command", "name": "pausetoggle"}), "not_for_a_cab"),
        (json!({"do": "time", "seconds": -1}), "impossible"),
        (json!({"do": "dance"}), "not_understood"),
    ] {
        let answer = program.ask(&mut fixture, question.clone());
        assert_eq!(answer["error"], error, "{question}: {answer}");
    }

    // the horn is held, the program is gone
    let horns = json!({"do": "command", "name": "hornlowactivate", "phase": "press"});
    program.done(&mut fixture, horns);
    let sounds = |fixture: &mut Fixture, program: &mut Program| {
        let vehicle = program.ask(fixture, json!({"do": "vehicle", "name": "*"}));
        vehicle["vehicle"]["horns"].as_u64().unwrap()
    };
    assert_ne!(sounds(&mut fixture, &mut program), 0);
    drop(program);
    let mut other = Program::come(port, word.trim());
    let start = Instant::now();
    while sounds(&mut fixture, &mut other) != 0 {
        assert!(start.elapsed().as_secs() < 10, "the horn goes on for ever");
    }

    // the player shuts the door
    let mut keys = InputConfig::default();
    keys.programs.port = port;
    fixture.game.open(Menu::Devices);
    fixture.frames(2);
    drop(other);
    drop(fixture);
    assert!(
        TcpStream::connect((Ipv4Addr::LOCALHOST, port)).is_err(),
        "nobody is there any more"
    );
}

#[test]
fn the_mouse_marks_names_and_turns_the_controls() {
    let _turn = turn();
    let Some(fixture) = begin(InputConfig::default()) else {
        return;
    };
    let mut fixture = fixture.load();
    // eyes on the desk
    fixture.game.event(Event::Key(Key::LeftAlt, true));
    fixture.game.event(Event::Key(Key::LeftAlt, false));
    fixture.game.event(Event::Mouse(0.0, 200.0));
    fixture.frames(3);
    fixture.game.event(Event::Key(Key::LeftAlt, true));
    fixture.game.event(Event::Key(Key::LeftAlt, false));
    fixture.frames(60);

    // the pointer goes over the picture; every control found is marked where it is and has its words
    let mut found: BTreeMap<String, Vec2> = BTreeMap::new();
    for y in 0..27 {
        for x in 0..48 {
            let at = Vec2::new(x as f32 * 20.0 + 10.0, y as f32 * 20.0 + 10.0);
            fixture.game.event(Event::Pointer(at));
            fixture.frames(1);
            if let Some(control) = fixture.game.play().unwrap().control() {
                found.entry(control).or_insert(at);
            }
        }
    }
    println!("{found:?}");
    assert!(found.len() >= 8, "{found:?}");
    let cab = |fixture: &mut Fixture| {
        let scene = fixture.game.play().unwrap().scene().clone();
        scene.cab.as_ref().expect("a cab").controls.clone()
    };
    for (control, at) in &found {
        fixture.game.event(Event::Pointer(*at));
        let label = control.clone();
        fixture.until("the mark", |game| {
            let play = game.play().unwrap();
            play.marked().is_some_and(|(marked, _)| marked == label) && play.looked().is_some()
        });
        let play = fixture.game.play().unwrap();
        let (_, [low, high]) = play.marked().unwrap();
        let size = Vec2::new(SIZE.0 as f32, SIZE.1 as f32);
        let pointer = (*at / size * 2.0 - 1.0) * Vec2::new(1.0, -1.0);
        // the ray may pass a small one by a little
        let near = 0.06;
        assert!(
            pointer.cmpge(low - near).all() && pointer.cmple(high + near).all(),
            "{control}: {pointer} isn't in {low} {high}"
        );
        let looked = play.looked().unwrap();
        assert!(!looked.name.pl.is_empty() && !looked.name.en.is_empty());
        assert!(!looked.facts.is_empty(), "{control} has no state");
    }

    // the wheel turns the handle of the brake of the locomotive, a drag moves it further
    let brake = found.get("localbrake").copied().expect("the handle is in sight");
    fixture.game.event(Event::Pointer(brake));
    fixture.frames(20);
    fixture.picture("tooltip");
    let start = cab(&mut fixture).independent_brake;
    let way = if start > 0.5 { -1.0 } else { 1.0 };
    fixture.game.event(Event::Wheel(way));
    fixture.frames(10);
    let turned = cab(&mut fixture).independent_brake;
    assert!((turned - start).abs() > 0.05, "{start} to {turned}");
    // the handle went away from under the pointer, and the wheel still turns it
    fixture.game.event(Event::Wheel(way));
    fixture.frames(10);
    let turned = cab(&mut fixture).independent_brake;
    assert!((turned - start).abs() > 0.15, "{start} to {turned}");
    let there = (0..27 * 48).find(|at| {
        let at = Vec2::new((at % 48) as f32 * 20.0 + 10.0, (at / 48) as f32 * 20.0 + 10.0);
        fixture.game.event(Event::Pointer(at));
        fixture.frames(1);
        fixture.game.play().unwrap().control().as_deref() == Some("localbrake")
    });
    assert!(there.is_some(), "it is still in sight");
    fixture.frames(10);
    fixture.game.event(Event::Key(Key::MouseLeft, true));
    fixture.frames(3);
    assert!(fixture.game.take_wants().grab, "the pointer is held");
    for _ in 0..10 {
        fixture.game.event(Event::Mouse(0.0, f64::from(way) * 10.0));
        fixture.frames(1);
    }
    fixture.frames(5);
    let dragged = cab(&mut fixture).independent_brake;
    assert!((dragged - turned).abs() > 0.05, "{turned} to {dragged}");
    assert!(fixture.game.play().unwrap().marked().is_some(), "its words stay");
    fixture.game.event(Event::Key(Key::MouseLeft, false));
    fixture.frames(3);
    assert!(!fixture.game.take_wants().grab);
}

#[test]
fn the_keys_for_a_keyboard_without_a_number_pad_are_offered_once() {
    let _turn = turn();
    let Some(fixture) = begin(InputConfig::default()) else {
        return;
    };
    let mut fixture = fixture.load();
    let folders = Folders::at(fixture.home.path()).unwrap();
    assert!(rsz_app::shell::start::is_first(Some(&folders)));
    fixture.game.offer_layout();
    fixture.frames(3);
    fixture.picture("layout");
    // the second one
    for key in [Key::Tab, Key::Enter] {
        fixture.game.event(Event::Key(key, true));
        fixture.frames(1);
        fixture.game.event(Event::Key(key, false));
        fixture.frames(1);
    }
    assert!(!rsz_app::shell::start::is_first(Some(&folders)));
    let (kept, _) = rsz_launcher_core::settings::keys::load(&folders.settings).expect("the keys");
    assert_eq!(kept.layout(), rsz_input::KeyLayout::Laptop);
    assert!(
        !fixture.game.play().unwrap().pace().paused || {
            fixture.frames(2);
            !fixture.game.play().unwrap().pace().paused
        }
    );
}

/// What the pointer finds in the picture of real cabs, looking ahead and down on the desk.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_pointer_finds_controls_in_real_cabs() {
    let _turn = turn();
    let Some(folder) = std::env::var_os("RSZ_MASZYNA_DIR").map(std::path::PathBuf::from) else {
        return;
    };
    for (scenery, vehicle) in [("td.scn", "EP07-424"), ("zwierzyniec_sm42.scn", "6DG-1204")] {
        let Some(fixture) = begin_in(&folder, scenery, vehicle, InputConfig::default()) else {
            return;
        };
        let mut fixture = fixture.load();
        fixture.frames(300);
        let mut found: BTreeMap<String, Vec2> = BTreeMap::new();
        for down in [0.0, 200.0] {
            for key in [true, false] {
                fixture.game.event(Event::Key(Key::LeftAlt, key));
            }
            fixture.game.event(Event::Mouse(0.0, down));
            fixture.frames(2);
            for key in [true, false] {
                fixture.game.event(Event::Key(Key::LeftAlt, key));
            }
            fixture.frames(60);
            for at in 0..96 * 54 {
                let at = Vec2::new((at % 96) as f32 * 10.0 + 5.0, (at / 96) as f32 * 10.0 + 5.0);
                fixture.game.event(Event::Pointer(at));
                if at.x < 10.0 {
                    fixture.frames(1);
                }
                let shape = SIZE.0 as f32 / SIZE.1 as f32;
                let size = Vec2::new(SIZE.0 as f32, SIZE.1 as f32);
                let play = fixture.game.play().unwrap();
                play.set_pointer(Some((at / size * 2.0 - 1.0) * Vec2::new(1.0, -1.0)), shape);
                if let Some(control) = play.control() {
                    found.insert(control, at);
                }
            }
        }
        println!("{vehicle}: {} {found:?}", found.len());
        let last = found
            .iter()
            .find(|(name, _)| rsz_input::cab_control(name).is_some());
        if let Some((_, at)) = last {
            fixture.game.event(Event::Pointer(*at));
            fixture.frames(60);
            fixture.picture(vehicle);
        }
        assert!(found.len() >= 15, "{vehicle}: {found:?}");
    }
}
