// SPDX-License-Identifier: MPL-2.0
//! The running scenery as it is heard: the real world behind a mixer whose sound goes into a buffer. No device is opened.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use rsz_app::camera::{CameraMan, Moves, Shot, View};
use rsz_app::content::files::{mount, own_world};
use rsz_app::content::footing::{ModelGrid, build, cell_of, chunk_id};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::sound::{Mixing, Sound};
use rsz_app::world::runner::{Happened, Order, Runner};
use rsz_app::world::running::RunningMaker;
use rsz_app::world::scene::{Scene, VehicleScene};
use rsz_app::world::walking::Controls;
use rsz_app::world::{Act, News, Start, WorldMaker, WorldSound};
use rsz_audio::ListenerPlace;
use rsz_core::VehicleId;
use rsz_core::glam::DVec2;
use rsz_input::{Command, InputEvent, Phase};

/// A picture, seconds.
const PICTURE: f64 = 1.0 / 60.0;

/// What a sound has done so far.
#[derive(Clone, Copy, Debug)]
struct Seen {
    begun: u32,
    /// The lowest and the highest volume and pitch.
    gain: [f32; 2],
    pitch: [f32; 2],
    /// It plays now, and for how long without a break \[s\].
    plays: bool,
    since: f64,
}

/// Somebody who plays, with ears.
struct Played {
    /// From one picture to the next, seconds.
    step: f64,
    content: Arc<Content>,
    runner: Runner,
    sound: Sound,
    world: Option<Box<dyn WorldSound>>,
    camera: CameraMan,
    shot: Option<Shot>,
    seen: BTreeMap<String, Seen>,
    said: Vec<String>,
    /// The loudest sample since it was looked at.
    peak: f32,
    /// What is heard, while somebody wants to keep it.
    kept: Option<Vec<i16>>,
    /// Seconds of the looks and how many there were.
    cost: (f64, u32),
    worst: f64,
}

impl Played {
    fn new(game: &Path, scenery: &str, vehicle: Option<&str>) -> Self {
        Self::over(game, None, (scenery, None), vehicle)
    }

    /// With the files of a folder over those of the game, and at another time of the day.
    fn over(
        game: &Path,
        overlay: Option<&Path>,
        (scenery, time): (&str, Option<(u8, u8)>),
        vehicle: Option<&str>,
    ) -> Self {
        let files = mount(game, overlay, None, false).expect("its files");
        let wish = Wish {
            scenery: scenery.into(),
            time,
            seed: 1,
            ..Wish::default()
        };
        let content = Content::load(files.clone(), &wish, &Watch::default());
        let content = Arc::new(content.expect("it can be read"));
        let maker = RunningMaker {
            vehicle: vehicle.map(str::to_owned),
            ..RunningMaker::default()
        };
        let made = Box::new(maker)
            .make(&content, &Watch::default())
            .expect("a world");
        let start = made.start;
        let mut runner = Runner::new(made.world, start);
        let around = match start {
            Start::OnFoot { position, .. } => position,
            Start::As(state) => state.position,
            Start::Cab(id, _) => runner.scene().vehicle(id).expect("it").motion.pose.position,
        };
        let grid = ModelGrid::new(&content.places.models);
        let cell = cell_of(around);
        runner.order(Order::Ground(chunk_id(cell), build(&content, &grid, cell).chunk));
        let mut known: Vec<Arc<_>> = Vec::new();
        let scene = Arc::clone(runner.scene());
        let near = |vehicle: &&VehicleScene| vehicle.motion.pose.position.distance(around) < 60.0;
        for vehicle in scene.vehicles.iter().filter(near) {
            if !known.iter().any(|other| Arc::ptr_eq(other, &vehicle.kind)) {
                known.push(Arc::clone(&vehicle.kind));
                let form = rsz_app::stage::trains::form(&content, &vehicle.kind, None);
                runner.order(Order::Form(Arc::clone(&vehicle.kind), Arc::new(form)));
            }
        }
        Self {
            step: PICTURE,
            content,
            runner,
            sound: Sound::new(Some(files)),
            world: made.sound,
            camera: CameraMan::default(),
            shot: None,
            seen: BTreeMap::new(),
            said: Vec::new(),
            peak: 0.0,
            kept: None,
            cost: (0.0, 0),
            worst: 0.0,
        }
    }

    fn scene(&self) -> &Arc<Scene> {
        self.runner.scene()
    }

    /// A picture goes by.
    fn picture(&mut self) {
        let step = self.step;
        let mut scenes = Vec::new();
        self.runner.advance(step, &mut scenes);
        for happened in self.runner.take_happened() {
            if let Happened::News(News::Caption(text)) = happened {
                self.said.push(text);
            }
        }
        let scene = Arc::clone(self.runner.scene());
        let shot = self
            .camera
            .shoot(&scene, &Moves::default(), DVec2::ZERO, false, step, &|_, _| 10.0);
        self.shot = Some(shot);
        let begun = Instant::now();
        self.sound
            .update(&scene, &shot, None, self.world.as_mut(), step, step);
        let cost = begun.elapsed().as_secs_f64();
        self.cost = (self.cost.0 + cost, self.cost.1 + 1);
        self.worst = self.worst.max(cost);
        self.sound.audio.bank().wait();
        let mut frames = vec![0.0; (step * 96_000.0).round() as usize];
        self.sound.audio.render(&mut frames);
        self.peak = frames
            .iter()
            .fold(self.peak, |most, sample| most.max(sample.abs()));
        if let Some(kept) = &mut self.kept {
            kept.extend(frames.iter().map(|one| (one.clamp(-1.0, 1.0) * 32_767.0) as i16));
        }
        self.note();
    }

    /// Up from the seat, to and fro in the cab, and down again. `RSZ_APP_SOUNDS` names a folder which gets it as a `.wav`.
    fn walk_about(&mut self, name: &str) {
        self.kept = Some(Vec::new());
        self.go(2.0);
        let order = |played: &mut Self, uses: u32, forward: f32, seconds: f64| {
            let controls = Controls {
                uses,
                forward,
                ..Controls::default()
            };
            played.runner.order(Order::Controls(controls));
            played.go(seconds);
        };
        order(self, 1, 0.0, 1.5);
        assert!(
            self.scene().player.expect("the player").avatar.sit < 0.5,
            "up from the seat"
        );
        for _ in 0..4 {
            order(self, 1, -1.0, 0.8);
            order(self, 1, 1.0, 0.8);
        }
        order(self, 2, 0.0, 2.0);
        let kept = self.kept.take().unwrap_or_default();
        if let Some(folder) = std::env::var_os("RSZ_APP_SOUNDS") {
            let path = Path::new(&folder).join(format!("{name}.wav"));
            std::fs::write(&path, rsz_audio::encode_wav(&kept, 2, 48_000)).expect("the file");
        }
    }

    fn note(&mut self) {
        let step = self.step;
        for seen in self.seen.values_mut() {
            seen.since += step;
        }
        let heard = self
            .world
            .as_ref()
            .map(|world| world.heard(&self.sound.audio))
            .unwrap_or_default();
        let now: BTreeSet<&str> = heard.iter().map(|own| &*own.source).collect();
        for (name, seen) in &mut self.seen {
            seen.plays &= now.contains(&**name);
        }
        for own in &heard {
            let [gain, pitch] = own.level;
            let seen = self.seen.entry(own.source.clone()).or_insert(Seen {
                begun: 0,
                gain: [gain; 2],
                pitch: [pitch; 2],
                plays: false,
                since: 0.0,
            });
            if !seen.plays {
                (seen.plays, seen.since) = (true, 0.0);
                seen.begun += 1;
            }
            seen.gain = [seen.gain[0].min(gain), seen.gain[1].max(gain)];
            seen.pitch = [seen.pitch[0].min(pitch), seen.pitch[1].max(pitch)];
        }
    }

    fn go(&mut self, seconds: f64) {
        for _ in 0..(seconds / self.step).round() as u32 {
            self.picture();
        }
    }

    fn key(&mut self, command: Command, phase: Phase) {
        self.runner
            .order(Order::Act(Act::Input(InputEvent::new(command, phase))));
    }

    fn press(&mut self, command: Command, seconds: f64) {
        self.key(command, Phase::Press);
        self.go(seconds);
        self.key(command, Phase::Release);
        self.go(0.05);
    }

    /// Does what the panel says for so many seconds, or until the train goes this fast, km/h.
    fn obey(&mut self, seconds: f64, speed: f64) -> bool {
        let mut held: Option<Command> = None;
        for _ in 0..(seconds * 4.0) as u32 {
            let panel = self.scene().driving.clone().expect("the panel of a driver");
            let command = panel.advice.as_ref().and_then(|advice| advice.command);
            let is_fast = panel.speed >= speed;
            let wanted = command
                .filter(|(_, hold)| *hold && !is_fast)
                .map(|(command, _)| command);
            if held != wanted {
                if let Some(command) = held {
                    self.key(command, Phase::Release);
                }
                if let Some(command) = wanted {
                    self.key(command, Phase::Press);
                }
                held = wanted;
            }
            if is_fast {
                return true;
            }
            if let Some((command, false)) = command {
                self.press(command, 0.05);
            }
            self.go(0.25);
        }
        false
    }

    fn vehicle(&self, name: &str) -> VehicleId {
        let mut all = self.scene().vehicles.iter();
        all.find(|vehicle| vehicle.name.eq_ignore_ascii_case(name))
            .expect("the vehicle")
            .id
    }

    fn of(&self, id: VehicleId, what: &str) -> Option<&Seen> {
        self.seen.get(&format!("{} {what}", id.0))
    }

    /// Whether a sound of the scenery plays, by its file; nothing if it never did.
    fn of_scenery(&self, file: &str) -> Option<bool> {
        let mut all = self.seen.iter();
        let found = all.find(|(source, _)| source.starts_with("scenery") && source.ends_with(file));
        found.map(|(_, seen)| seen.plays)
    }

    fn mean_cost(&self) -> f64 {
        self.cost.0 / f64::from(self.cost.1.max(1))
    }

    fn table(&self) -> String {
        let mut text = String::new();
        for (name, seen) in &self.seen {
            text += &format!(
                "{name:44} begun {:4}  volume {:.2} to {:.2}  pitch {:.2} to {:.2}  {}\n",
                seen.begun,
                seen.gain[0],
                seen.gain[1],
                seen.pitch[0],
                seen.pitch[1],
                if seen.plays { "still plays" } else { "" }
            );
        }
        text
    }
}

const ENGINE: &str = "TEK4-007";

#[test]
fn our_own_train_is_heard_as_it_is_driven() {
    let world = own_world().expect("our own world");
    let mut played = Played::new(&world, "testowo_jazda.scn", Some(ENGINE));
    let own = played.vehicle(ENGINE);
    played.go(1.0);
    assert!(played.scene().noises.is_some(), "somebody listens");
    assert!(played.obey(240.0, 15.0), "{:?}", played.scene().driving);
    played.go(4.0);
    println!("{}", played.table());
    for what in [
        "compressor:",
        "converter:",
        "pantographup:",
        "tractionmotor:",
        "outernoise:",
        "wheel_clatter:",
    ] {
        assert!(played.of(own, what).is_some(), "no {what}\n{}", played.table());
    }
    let motor = played.of(own, "tractionmotor:").expect("the motor");
    assert!(
        motor.gain[1] > 2.0 * motor.gain[0],
        "it grows with the speed: {motor:?}"
    );
    assert!(played.peak > 0.05, "{}", played.peak);

    // the horn sounds as long as it is held
    let horn = "horn1:";
    assert!(played.of(own, horn).is_none());
    played.press(Command::HornLowActivate, 0.5);
    played.go(1.0);
    let blown = played.of(own, horn).expect("the horn");
    assert!(!blown.plays && blown.begun == 1, "{blown:?}");

    // it is heard from outside too
    played.camera.set_view(View::Orbit);
    played.go(1.0);
    played.peak = 0.0;
    played.go(1.0);
    assert!(played.shot.expect("a shot").follows.is_some());
    assert!(played.peak > 0.02, "{}", played.peak);
    println!("a look takes {:.3} ms", played.mean_cost() * 1000.0);
}

/// A tone as a file of the kind the recordings are.
fn tone(seconds: f32) -> Vec<u8> {
    let samples: Vec<i16> = (0..(seconds * 8000.0) as usize)
        .map(|index| ((index as f32 * 0.35).sin() * 12_000.0) as i16)
        .collect();
    rsz_audio::encode_wav(&samples, 1, 8000)
}

/// Testowo with recordings of its own: a call by radio, a siren which goes on, the conductor, the names of the stops.
fn with_voices() -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    let write = |name: &str, bytes: &[u8]| {
        let path = folder.path().join(name);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("it");
        std::fs::write(path, bytes).expect("a file");
    };
    let world = own_world().expect("our own world");
    let read = |name: &str| std::fs::read_to_string(world.join(name)).expect("the file");
    let scenery = read("scenery/testowo_jazda.scn").replace(
        "FirstInit",
        "node 4000 0 rsz_call sound 0 3 0 rsz/call endsound\n\
         node 300 0 rsz_siren sound 0 3 60 rsz/siren endsound\n\
         event keyctrl01 sound 0 rsz_call 1 5 endevent\n\
         event keyctrl02 sound 0 rsz_siren -1 endevent\n\
         event keyctrl03 sound 0 rsz_siren 0 endevent\n\
         event keyctrl04 sound 0 rsz_call 1 endevent\n\
         node -1 0 meg_near sound 0 3 60 rsz/zapowiedz endsound\n\
         node -1 0 meg_far sound 0 3 5060 rsz/zapowiedz2 endsound\n\
         node -1 0 rsz_staff sound 0 3 5060 rsz/staff endsound\n\
         event keyctrl05 sound 0 meg_near 1 endevent\n\
         event keyctrl06 sound 0 meg_far 1 endevent\n\
         event keyctrl07 sound 0 rsz_staff 1 endevent\n\
         FirstInit",
    );
    write("scenery/testowo_jazda.scn", scenery.as_bytes());
    for coach in ["twp2a", "twp2b"] {
        let name = format!("dynamic/testowo/{coach}.mmd");
        let own = read(&name).replace(
            "sounds:",
            "sounds:\n  announcements: { chime: rsz/chime next_stop: rsz/next destination: rsz/to near_stop: rsz/near stop: rsz/at }",
        );
        write(&name, own.as_bytes());
    }
    for (name, seconds, text) in [
        ("rsz/call", 1.5, "[0][10]Shunter, over.\n[12][15]Silence."),
        ("rsz/siren", 0.5, "[0][5]Alarm"),
        ("rsz/chime", 0.4, ""),
        ("rsz/zapowiedz", 1.0, "[0][10]The train to Probowice"),
        ("rsz/zapowiedz2", 1.0, "[0][10]The train at another station"),
        ("rsz/staff", 1.0, "[0][10]We are ready"),
        ("rsz/next", 0.6, "[0][5]Next stop"),
        ("rsz/to", 0.6, "[0][5]The train goes to"),
        ("rsz/near", 0.6, "[0][5]We come to"),
        ("rsz/at", 0.6, "[0][5]This is"),
        ("sip/Probowice", 0.6, "[0][5]Probowice"),
        ("sip/Testowo", 0.6, "[0][5]Testowo"),
        ("te101", 0.8, "[0][8]Ready to go!"),
    ] {
        write(&format!("sounds/{name}.wav"), &tone(seconds));
        if !text.is_empty() {
            write(&format!("sounds/{name}-pl.txt"), text.as_bytes());
        }
    }
    folder
}

#[test]
fn the_radio_and_the_scenery_speak_to_who_can_hear_them() {
    let folder = with_voices();
    let world = own_world().expect("our own world");
    let mut played = Played::over(
        &world,
        Some(folder.path()),
        ("testowo_jazda.scn", None),
        Some(ENGINE),
    );
    played.go(1.0);

    // the radio is off, and then on another channel
    played.runner.order(Order::Act(Act::SceneryEvent(1)));
    played.go(2.0);
    assert_eq!(played.said, Vec::<String>::new());
    played.obey(20.0, 1.0);
    let on = |played: &Played| {
        let noises = played.scene().noises.clone().expect("somebody listens");
        noises.cabs.first().expect("the cab").channel
    };
    if on(&played).is_none() {
        played.press(Command::RadioToggle, 0.1);
    }
    let channel = on(&played).expect("the radio is on");
    assert_ne!(channel, 5);
    played.runner.order(Order::Act(Act::SceneryEvent(1)));
    played.go(2.0);
    assert_eq!(played.said, Vec::<String>::new());
    for _ in 0..10 {
        if on(&played) != Some(5) {
            played.press(Command::RadioChannelIncrease, 0.1);
        }
    }
    assert_eq!(on(&played), Some(5));
    played.runner.order(Order::Act(Act::SceneryEvent(1)));
    played.go(0.3);
    assert_eq!(played.said, ["Shunter, over."]);
    assert!(played.seen["cab radio"].plays, "it sounds in the cab");
    played.go(2.0);
    assert!(!played.seen["cab radio"].plays);
    assert_eq!(played.said, ["Shunter, over.", "Silence."]);
    assert_eq!(
        played.of_scenery("rsz/call"),
        None,
        "nobody hears it beside the line"
    );

    // the same sound in the open, and one which goes on until it is stopped
    played.runner.order(Order::Act(Act::SceneryEvent(4)));
    played.go(0.5);
    assert_eq!(played.of_scenery("rsz/call"), Some(true));
    played.runner.order(Order::Act(Act::SceneryEvent(2)));
    played.go(3.0);
    assert_eq!(played.of_scenery("rsz/siren"), Some(true), "{}", played.table());
    played.runner.order(Order::Act(Act::SceneryEvent(3)));
    played.go(1.0);
    assert_eq!(played.of_scenery("rsz/siren"), Some(false));
    assert_eq!(played.of_scenery("rsz/call"), Some(false));
}

#[test]
fn walls_and_open_doors_count() {
    let world = own_world().expect("our own world");
    // the computer drives, so that the doors open at the platform
    let mut played = Played::new(&world, "testowo_jazda.scn", Some("TWP2-011"));
    played.go(0.5);
    let place = |played: &Played| {
        let listener = played.sound.audio.listener();
        (listener.vehicle, listener.place)
    };
    let engine = played.vehicle(ENGINE);
    for (along, expected) in [
        (6.0, ListenerPlace::FrontCab),
        (0.0, ListenerPlace::EngineCompartment),
        (-6.0, ListenerPlace::RearCab),
    ] {
        played.runner.order(Order::Place {
            frame: rsz_core::Frame::Vehicle(engine),
            position: rsz_core::glam::DVec3::new(0.0, 1.5, along),
            yaw: 0.0,
        });
        played.go(0.2);
        assert_eq!(place(&played), (Some(engine), expected));
    }
    // to the doors of a coach: they open at the platform, on one side
    for _ in 0..60 {
        let is_open = |vehicle: &VehicleScene| vehicle.doors.iter().any(|open| *open > 0.9);
        if !played.scene().vehicles.iter().any(is_open) {
            played.go(1.0);
        }
    }
    let coach = played.vehicle("TWP2-011");
    let form = {
        let scene = played.scene();
        let kind = Arc::clone(&scene.vehicle(coach).expect("it").kind);
        rsz_app::stage::trains::form(&played.content, &kind, None)
    };
    let mut open = Vec::new();
    let doors = form.openings.iter().map(|opening| {
        let inward = rsz_core::glam::DVec3::new(opening.outward.x, 0.0, opening.outward.y) * -0.6;
        opening.center + inward
    });
    let middle = rsz_core::glam::DVec3::new(0.0, 1.2, 0.0);
    for stands in doors.chain([middle]) {
        played.runner.order(Order::Place {
            frame: rsz_core::Frame::Vehicle(coach),
            position: stands,
            yaw: 0.0,
        });
        played.go(1.0);
        let is_open = played.scene().noises.as_ref().expect("somebody listens").open;
        open.push(is_open);
        let expected = if is_open {
            ListenerPlace::CabWindow
        } else {
            ListenerPlace::EngineCompartment
        };
        assert_eq!(place(&played), (Some(coach), expected));
    }
    assert!(open[0] && !open[open.len() - 1], "{open:?}");
    played.camera.set_view(View::Orbit);
    played.go(0.2);
    assert_eq!(place(&played), (Some(coach), ListenerPlace::AttachedCamera));
}

#[test]
fn the_rails_sing_before_a_train_and_the_bell_rings_at_the_crossing() {
    let world = own_world().expect("our own world");
    let mut played = Played::over(
        &world,
        None,
        ("testowo_jazda.scn", Some((10, 2))),
        Some("TWP2-011"),
    );
    played.step = 0.05;
    // beside the level crossing, a kilometre ahead of the train
    let place = rsz_core::glam::DVec3::new(-236.0, 7.0, 1091.0);
    played.camera.go_to(rsz_app::camera::Bookmark {
        position: place,
        yaw: 0.0,
        pitch: 0.0,
    });
    let engine = played.vehicle(ENGINE);
    let mut story = Vec::new();
    let mut sang_at = None;
    for second in 0..400 {
        played.go(1.0);
        let scene = played.scene();
        let away = scene
            .vehicle(engine)
            .expect("it")
            .motion
            .pose
            .position
            .distance(place);
        let rails = played
            .seen
            .get("rails")
            .filter(|seen| seen.plays)
            .map(|seen| seen.gain[1]);
        if second % 5 == 0 {
            story.push((second, away.round(), rails));
        }
        if rails.is_some() && sang_at.is_none() {
            sang_at = Some(away);
        }
        if away < 40.0 {
            break;
        }
    }
    println!("{story:?}");
    let sang_at = sang_at.unwrap_or_else(|| panic!("the rails are silent: {story:?}"));
    assert!((60.0..1500.0).contains(&sang_at), "{sang_at} m");
    // it rang while the barriers went down
    assert_eq!(played.of_scenery("testowo/dzwonek_przejazdu"), Some(false));
}

#[test]
fn the_receiver_plays_what_the_list_of_the_player_has() {
    let folder = tempfile::tempdir().expect("a folder");
    let world = own_world().expect("our own world");
    let name = "dynamic/testowo/tek4.mmd";
    let own = std::fs::read_to_string(world.join(name)).expect("the file");
    let own = own.replace("  tachometer:", "  fmradio: wooden\n  tachometer:");
    std::fs::create_dir_all(folder.path().join("dynamic/testowo")).expect("folders");
    std::fs::write(folder.path().join(name), own).expect("the file");
    // nobody answers at that port of this computer
    let list = "Nobody; http://127.0.0.1:9/nothing; 94.2\n";
    std::fs::write(folder.path().join("fmradio.txt"), list).expect("the list");
    let mut played = Played::over(
        &world,
        Some(folder.path()),
        ("testowo_jazda.scn", None),
        Some(ENGINE),
    );
    played.go(1.0);
    let receiver = |played: &Played| {
        let noises = played.scene().noises.clone().expect("somebody listens");
        noises
            .cabs
            .first()
            .expect("the cab")
            .receiver
            .expect("the receiver")
    };
    let first = receiver(&played);
    assert!((first.frequency - 94.2).abs() < 0.01 && !first.is_on, "{first:?}");
    let loudspeaker = |played: &Played| played.seen.get("cab receiver").map(|seen| seen.plays);
    assert_eq!(loudspeaker(&played), None);
    played.press(Command::FmRadioToggle, 0.1);
    assert!(receiver(&played).is_on);
    played.go(0.5);
    assert_eq!(loudspeaker(&played), Some(true));
    played.press(Command::FmRadioTuneIncrease, 1.0);
    assert!(receiver(&played).frequency > 94.3);
    played.press(Command::FmRadioToggle, 0.1);
    played.go(0.2);
    assert_eq!(loudspeaker(&played), Some(false));
}

#[test]
fn a_station_is_heard_around_it_and_the_staff_everywhere() {
    let folder = with_voices();
    let world = own_world().expect("our own world");
    let mut played = Played::over(
        &world,
        Some(folder.path()),
        ("testowo_jazda.scn", None),
        Some(ENGINE),
    );
    played.go(1.0);
    // all three have a range of -1, with which the original hears a sound everywhere
    let mut heard = |event: u8, file: &str| {
        played.said.clear();
        played.runner.order(Order::Act(Act::SceneryEvent(event)));
        played.go(0.5);
        (
            std::mem::take(&mut played.said),
            played.of_scenery(file) == Some(true),
        )
    };
    let both = |text: &str| (vec![text.to_owned()], true);
    assert_eq!(heard(5, "rsz/zapowiedz"), both("The train to Probowice"));
    assert_eq!(heard(6, "rsz/zapowiedz2"), (Vec::new(), false), "it is 5 km away");
    assert_eq!(heard(7, "rsz/staff"), both("We are ready"));
}

#[test]
fn stops_are_announced_and_the_conductor_gives_the_signal() {
    let folder = with_voices();
    let world = own_world().expect("our own world");
    // the computer drives, and the player is a passenger
    let mut played = Played::over(
        &world,
        Some(folder.path()),
        ("testowo_jazda.scn", Some((10, 2))),
        Some("TWP2-011"),
    );
    // the way takes minutes: few pictures, and only the loudest are mixed, the others are counted along
    played.step = 0.05;
    played.sound.set_mixing(&Mixing {
        output: rsz_audio::OutputMode::Mono,
        head_radius: 0.0875,
        voices: 1,
    });
    let coach = played.vehicle("TWP2-011");
    let of_sound = format!("{} announcement", coach.0);
    let conductor = format!("{} conductor", played.vehicle(ENGINE).0);
    for _ in 0..60 {
        if played.said.len() < 2 {
            played.go(1.0);
        }
    }
    assert_eq!(played.said, ["This is", "Testowo"], "where the train stands");
    played.said.clear();
    for _ in 0..700 {
        played.go(1.0);
        if played.said.iter().any(|text| text == "This is") {
            break;
        }
    }
    played.go(3.0);
    println!("{:?}\n{}", played.said, played.table());
    let at = |text: &str| played.said.iter().position(|own| own == text);
    for text in [
        "Ready to go!",
        "Next stop",
        "The train goes to",
        "We come to",
        "This is",
    ] {
        assert!(at(text).is_some(), "nobody said {text:?}: {:?}", played.said);
    }
    let next = at("Next stop").expect("it");
    assert_eq!(
        played.said[next..next + 4],
        ["Next stop", "Probowice", "The train goes to", "Probowice"]
    );
    assert!(at("We come to") > at("Next stop") && at("This is") > at("We come to"));
    assert!(played.seen[&of_sound].begun >= 3 && !played.seen[&of_sound].plays);
    assert!(played.seen.contains_key(&conductor), "{}", played.table());
}

/// What may go on as long as its device works. Everything else sounds once, and is over some seconds later.
const GOES_ON: [&str; 40] = [
    "engine:",
    "fakeengine:",
    "oilpump:",
    "fuelpump:",
    "waterpump:",
    "waterheater:",
    "genset:",
    "tractionmotor:",
    "tractionacmotor:",
    "motorblower:",
    "inverter:",
    "ventilator:",
    "radiatorfan1:",
    "radiatorfan2:",
    "transmission:",
    "brakesound:",
    "brake:",
    "emergencybrake:",
    "unbrake:",
    "curve:",
    "compressor:",
    "compressoridle:",
    "small-compressor:",
    "converter:",
    "brakingresistorventilator:",
    "heater:",
    "battery:",
    "turbo:",
    "sand:",
    "releaser:",
    "outernoise:",
    "wheelflat:",
    "engageslippery:",
    "retarder:",
    "slipperysound:",
    "horn1:",
    "horn2:",
    "horn3:",
    "derail:",
    "departuresignal:",
];

/// The longest a sound which is played once may take, seconds: a door with its warning.
const LONGEST: f64 = 25.0;

/// The trains the rules are looked at with, put on the track of a small scenery of the installation in place of its own.
const TRAINS: [(&str, &[&str]); 3] = [
    ("EP07-424", &[]),
    (
        "EN57-636ra",
        &[
            "node -1 0 EN57-636ra dynamic pkp\\en57_v2 EN57-636ra EN57RA_GSO_DSN_DN_ON8_WPR2_NG2_CG 0 headdriver 255 0 enddynamic",
            "node -1 0 EN57-636s dynamic pkp\\en57_v2 EN57-636s EN57S_DN_ON4_WPR4_NG2_S_CG 0 nobody 255 0 enddynamic",
            "node -1 0 EN57-636rb dynamic pkp\\en57_v2 EN57-636rb EN57RB_GSO_DSN_DN_ON8_WPR2_NG2_CG 0 nobody 0 0 enddynamic",
        ],
    ),
    (
        "SM42-907",
        &["node -1 0 SM42-907 dynamic PKP\\SM42_V1 6D-907 6DA 0 headdriver 3 0 enddynamic"],
    ),
];

fn game() -> Option<PathBuf> {
    std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)
}

/// The scenery `td.scn` of the installation with another train, in a folder of its own.
fn with_train(game: &Path, train: &[&str]) -> tempfile::TempDir {
    let folder = tempfile::tempdir().expect("a folder");
    let bytes = std::fs::read(game.join("scenery/td.scn")).expect("the scenery");
    let mut text = Vec::new();
    let mut is_done = train.is_empty();
    for line in bytes.split(|byte| *byte == b'\n') {
        let start = String::from_utf8_lossy(&line[..line.len().min(80)]).to_lowercase();
        let is_own = !train.is_empty() && start.starts_with("node") && start.contains(" dynamic ");
        if is_own && !is_done {
            is_done = true;
            text.extend(train.join("\n").bytes());
        } else if !is_own {
            text.extend_from_slice(line);
        }
        text.push(b'\n');
    }
    std::fs::create_dir_all(folder.path().join("scenery")).expect("a folder in it");
    std::fs::write(folder.path().join("scenery/rsz_sounds.scn"), text).expect("the file");
    folder
}

#[test]
#[ignore = "needs the game in RSZ_MASZYNA_DIR"]
fn trains_of_an_installation_are_heard_and_nothing_plays_for_ever() {
    let Some(game) = game() else { return };
    for (name, train) in TRAINS {
        let folder = with_train(&game, train);
        let mut played = Played::over(&game, Some(folder.path()), ("rsz_sounds.scn", None), Some(name));
        let own = played.vehicle(name);
        println!("\n== {name}");
        played.go(1.0);
        let moves = played.obey(300.0, 5.0);
        println!("made ready and set off: {moves}");
        println!("speed  volume and pitch");
        let mut told = -1;
        for _ in 0..60 {
            played.obey(1.0, f64::INFINITY);
            let speed = played.scene().driving.as_ref().map_or(0.0, |panel| panel.speed);
            if (speed / 10.0) as i32 == told {
                continue;
            }
            told = (speed / 10.0) as i32;
            let world = played.world.as_ref().expect("its sounds");
            let heard: Vec<String> = world
                .heard(&played.sound.audio)
                .iter()
                .filter(|heard| {
                    heard.source.starts_with(&format!("{} ", own.0)) || heard.source.starts_with("cab")
                })
                .map(|heard| format!("{} {:.2}/{:.2}", heard.source, heard.level[0], heard.level[1]))
                .collect();
            println!("{speed:5.1}  {}", heard.join(", "));
        }
        // the brake, and a while at a stand
        played.press(Command::TrainBrakeFullService, 0.2);
        for _ in 0..60 {
            played.press(Command::MasterControllerDecrease, 0.02);
        }
        played.go(60.0);
        // it stands with its machines running, and the driver stretches their legs
        played.walk_about(&format!("cab_{name}"));
        println!("{}", played.table());
        let stuck: Vec<_> = played
            .seen
            .iter()
            .filter(|(source, seen)| {
                let key = source.split_once(' ').map_or("", |(_, key)| key);
                seen.plays && seen.since > LONGEST && !GOES_ON.contains(&key) && !source.starts_with("cab")
            })
            .collect();
        assert!(stuck.is_empty(), "these play for ever: {stuck:?}");
        println!(
            "{} vehicles, a look takes {:.3} ms, the longest {:.2} ms, the loudest sample {:.2}, sources and voices {:?}",
            played.scene().vehicles.len(),
            played.mean_cost() * 1000.0,
            played.worst * 1000.0,
            played.peak,
            played.sound.audio.counts()
        );
        assert!(played.peak > 0.05);
        assert!(moves, "{name} doesn't move: {:?}", played.scene().driving);
        assert!(
            played.of(own, "outernoise:").is_some()
                || played.seen.keys().any(|key| key == "cab runningnoise:")
        );
    }
}

/// Two sceneries of the installation with many trains: what the sounds cost beside them.
#[test]
#[ignore = "needs the game in RSZ_MASZYNA_DIR"]
fn a_station_full_of_trains_costs_little() {
    let Some(game) = game() else { return };
    for scenery in ["zwierzyniec_sm42.scn", "baltyk_skm1.scn"] {
        let mut played = Played::new(&game, scenery, None);
        // where the most vehicles stand together
        let places: Vec<_> = played
            .scene()
            .vehicles
            .iter()
            .map(|vehicle| vehicle.motion.pose.position)
            .collect();
        let near = |place: &rsz_core::glam::DVec3, reach: f64| {
            places
                .iter()
                .filter(|other| other.distance(*place) < reach)
                .count()
        };
        let busiest = places
            .iter()
            .max_by_key(|place| near(place, 50.0))
            .expect("vehicles");
        let eyes = *busiest + rsz_core::glam::DVec3::new(4.0, 1.7, 0.0);
        played.runner.order(Order::Place {
            frame: rsz_core::Frame::World,
            position: eyes,
            yaw: 0.0,
        });
        played.camera.go_to(rsz_app::camera::Bookmark {
            position: eyes,
            yaw: 0.0,
            pitch: 0.0,
        });
        played.go(20.0);
        let (first, worst) = (played.mean_cost(), played.worst);
        (played.cost, played.worst) = ((0.0, 0), 0.0);
        played.go(20.0);
        // the least of some goes, since others work on this computer too
        let frames = |played: &mut Played, listens: bool| {
            played.sound.audio.set_enabled(listens);
            played.picture();
            let mut scenes = Vec::new();
            let begun = Instant::now();
            for _ in 0..100 {
                played.runner.advance(0.02, &mut scenes);
                scenes.clear();
            }
            begun.elapsed().as_secs_f64() / 100.0
        };
        let (mut listened, mut deaf) = (f64::INFINITY, f64::INFINITY);
        for _ in 0..8 {
            listened = listened.min(frames(&mut played, true));
            deaf = deaf.min(frames(&mut played, false));
        }
        println!(
            "{scenery}: {} vehicles, {} within 100 m, {} within earshot; a look {:.3} ms, the longest {:.2} ms \
             (as they come {:.3} ms, the longest {:.2} ms); a frame of the world {:.3} ms with ears, {:.3} ms without; sources {:?}",
            places.len(),
            near(busiest, 100.0),
            near(busiest, 2750.0),
            played.mean_cost() * 1000.0,
            played.worst * 1000.0,
            first * 1000.0,
            worst * 1000.0,
            listened * 1000.0,
            deaf * 1000.0,
            played.sound.audio.counts()
        );
        assert!(played.mean_cost() < 0.0005, "{} s", played.mean_cost());
    }
}
