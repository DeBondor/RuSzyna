// SPDX-License-Identifier: MPL-2.0
//! The simulation behind the picture: somebody sits down in the locomotive of the first scenario and drives it by the keys the
//! assistant names.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_app::content::files::{mount, own_world};
use rsz_app::content::footing::{ModelGrid, build, cell_of, chunk_id};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::world::runner::{Happened, Order, Runner};
use rsz_app::world::running::RunningMaker;
use rsz_app::world::running::facts::Wanted;
use rsz_app::world::scene::{Scene, Usable, VehicleModel, VehicleScene};
use rsz_app::world::thread::WorldThread;
use rsz_app::world::walking::Controls;
use rsz_app::world::{Act, News, Start, Thing, WorldMaker};
use rsz_core::Frame;
use rsz_core::glam::DVec3;
use rsz_input::{Command, InputEvent, Phase};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::profile::Drives;
use rsz_launcher_core::text::Language;
use rsz_record::blackbox::Recording;
use rsz_vehicle::odometer::{Day, file as odometer_file};

const ENGINE: &str = "TEK4-007";

/// A runner in our own world with the ground around the start and the forms of the vehicles there, as the stage brings them.
fn runner(scenery: &str, vehicle: Option<&str>) -> (Arc<Content>, Runner) {
    runner_in(&own_world().expect("our own world"), scenery, vehicle)
}

fn runner_in(game: &Path, scenery: &str, vehicle: Option<&str>) -> (Arc<Content>, Runner) {
    runner_with(game, scenery, vehicle, None)
}

fn runner_with(
    game: &Path,
    scenery: &str,
    vehicle: Option<&str>,
    folders: Option<Folders>,
) -> (Arc<Content>, Runner) {
    let files = mount(game, None, None, false).expect("its files");
    let wish = Wish {
        scenery: scenery.into(),
        seed: 1,
        ..Wish::default()
    };
    let content = Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"));
    let maker = RunningMaker {
        vehicle: vehicle.map(str::to_owned),
        folders,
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
    let middle = cell_of(around);
    for x in -1..=1 {
        for z in -1..=1 {
            let cell = (middle.0 + x, middle.1 + z);
            runner.order(Order::Ground(chunk_id(cell), build(&content, &grid, cell).chunk));
        }
    }
    let mut known = Vec::new();
    let scene = Arc::clone(runner.scene());
    let near = |vehicle: &&VehicleScene| vehicle.motion.pose.position.distance(around) < 120.0;
    for vehicle in scene.vehicles.iter().filter(near) {
        let kind = &vehicle.kind;
        if known.iter().any(|other| Arc::ptr_eq(other, kind)) {
            continue;
        }
        known.push(Arc::clone(kind));
        let form = rsz_app::stage::trains::form(&content, kind, None);
        runner.order(Order::Form(Arc::clone(kind), Arc::new(form)));
    }
    (content, runner)
}

fn go(runner: &mut Runner, seconds: f64) {
    let mut scenes = Vec::new();
    for _ in 0..(seconds * 20.0).round() as u32 {
        runner.advance(0.05, &mut scenes);
        scenes.clear();
    }
}

fn engine(scene: &Scene) -> &VehicleScene {
    let found = scene
        .vehicles
        .iter()
        .find(|vehicle| vehicle.name.eq_ignore_ascii_case(ENGINE));
    found.expect("the locomotive")
}

fn key(runner: &mut Runner, command: Command, phase: Phase) {
    runner.order(Order::Act(Act::Input(InputEvent::new(command, phase))));
}

/// Does only what the panel says for so many seconds, or until the train goes this fast, km/h.
fn obey(runner: &mut Runner, seconds: f64, speed: f64) -> bool {
    let mut held: Option<Command> = None;
    for _ in 0..(seconds * 4.0) as u32 {
        let panel = runner.scene().driving.clone().expect("the panel of a driver");
        if panel.speed >= speed {
            if let Some(command) = held {
                key(runner, command, Phase::Release);
            }
            return true;
        }
        let command = panel.advice.as_ref().and_then(|advice| advice.command);
        let wanted = command.filter(|(_, hold)| *hold).map(|(command, _)| command);
        if held != wanted {
            if let Some(command) = held {
                key(runner, command, Phase::Release);
            }
            if let Some(command) = wanted {
                key(runner, command, Phase::Press);
            }
            held = wanted;
        }
        if let Some((command, false)) = command {
            key(runner, command, Phase::Press);
            go(runner, 0.05);
            key(runner, command, Phase::Release);
        }
        go(runner, 0.25);
    }
    false
}

#[test]
fn somebody_in_the_cab_drives_off_with_what_the_panel_says() {
    let (_, mut runner) = runner("testowo_jazda.scn", Some(ENGINE));
    assert!(!runner.is_waiting(), "they sit in the cab");
    go(&mut runner, 1.0);
    let scene = Arc::clone(runner.scene());
    let own = engine(&scene);
    let player = scene.player.expect("the player");
    assert_eq!(player.frame, Frame::Vehicle(own.id));
    assert_eq!(player.usable, Some(Usable::StandUp));
    assert!(scene.drives, "the keys are those of the locomotive");
    assert!(scene.cab.is_some());
    assert!(
        own.parts.iter().any(
            |part| matches!(part.model, VehicleModel::Cab(_) | VehicleModel::Main) && part.visible.is_some()
        ),
        "the controls and the lamps are there"
    );
    let start = own.motion.pose.position;

    assert!(obey(&mut runner, 240.0, 12.0), "{:#?}", runner.scene().driving);
    let scene = Arc::clone(runner.scene());
    let own = engine(&scene);
    let gone = own.motion.pose.position.distance(start);
    assert!(gone > 5.0, "it went {gone} m");
    assert!(own.motion.velocity.length() > 3.0);
    // the coaches came along, and so did the player on the seat
    let coach = own.coupled.into_iter().flatten().next().expect("a coach");
    let coach = scene.vehicle(coach.0).expect("it is seen");
    let between = coach.motion.pose.position.distance(own.motion.pose.position);
    assert!(between < 25.0, "{between} m between them");
    assert_eq!(scene.player.expect("the player").frame, Frame::Vehicle(own.id));

    // power off and the brake on
    let before = scene.driving.as_ref().expect("the panel").throttle[0];
    assert!(before > 0, "it was driven by the controller");
    for _ in 0..40 {
        key(&mut runner, Command::MasterControllerDecrease, Phase::Press);
        go(&mut runner, 0.1);
        key(&mut runner, Command::MasterControllerDecrease, Phase::Release);
        go(&mut runner, 0.1);
    }
    key(&mut runner, Command::TrainBrakeFullService, Phase::Press);
    go(&mut runner, 0.1);
    key(&mut runner, Command::TrainBrakeFullService, Phase::Release);
    go(&mut runner, 45.0);
    let scene = runner.scene();
    let panel = scene.driving.as_ref().expect("the panel");
    assert_eq!(panel.throttle[0], 0);
    assert!(panel.pressures[0] < 4.2, "{panel:?}");
    assert!(panel.speed < 0.5, "it stopped: {panel:?}");
}

#[test]
fn a_drive_leaves_its_recording_its_log_its_report_and_the_odometers() {
    let home = tempfile::tempdir().expect("a folder");
    let folders = Folders::at(home.path()).expect("the folders");
    let world = own_world().expect("our own world");
    let kilometres = || {
        let path = folders
            .profile()
            .unwrap()
            .disk_path("eu07_odometers.txt")
            .unwrap();
        let store = odometer_file::load(&path, Day::of(2026, 12, 24).unwrap()).expect("the odometers");
        store.find(&ENGINE.to_lowercase())
    };
    let mut last = None;
    for drive in 1..=2 {
        let (_, mut runner) = runner_with(&world, "testowo_jazda.scn", Some(ENGINE), Some(folders.clone()));
        go(&mut runner, 1.0);
        assert!(obey(&mut runner, 240.0, 12.0), "{:#?}", runner.scene().driving);
        runner.take_happened();
        runner.order(Order::Act(Act::Report(Language::Polish)));
        go(&mut runner, 0.1);
        let said = runner.take_happened();
        assert!(
            said.iter().any(|happened| matches!(happened, Happened::News(News::Say(word)) if word.key == "say.report_written")),
            "{said:#?}"
        );
        drop(runner);
        let now = kilometres().expect("the locomotive has an odometer");
        assert!(
            last.is_none_or(|last| now > last),
            "drive {drive}: {last:?}, then {now} km"
        );
        last = Some(now);
    }

    let files = |folder: &str| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(folders.data.root().join(folder)).expect("the folder");
        entries.map(|entry| entry.unwrap().path()).collect()
    };
    let recordings = files("recordings");
    assert_eq!(recordings.len(), 2, "{recordings:?}");
    for recording in &recordings {
        Recording::read(recording).expect("a whole recording");
    }
    let drives = Drives::open(folders.profile().unwrap())
        .list()
        .expect("the log of drives");
    assert_eq!(drives.len(), 2);
    let entry = &drives[0];
    assert!(entry.recording.is_some());
    assert!(entry.vehicle.is_some(), "{entry:#?}");
    let report = std::fs::read_to_string(&files("reports")[0]).expect("the report");
    assert!(report.contains("<html lang=\"pl\">") && report.contains("testowo_jazda"));
}

#[test]
fn who_gets_up_works_the_controls_standing_until_they_walk_away() {
    let (_, mut runner) = runner("testowo_jazda.scn", Some(ENGINE));
    go(&mut runner, 1.0);
    assert!(runner.scene().drives);
    let said = |runner: &mut Runner, key: &str| {
        runner
            .take_happened()
            .iter()
            .any(|happened| matches!(happened, Happened::News(News::Say(word)) if word.key == key))
    };
    assert!(said(&mut runner, "say.cab_taken"));
    runner.order(Order::Controls(Controls {
        uses: 1,
        ..Controls::default()
    }));
    go(&mut runner, 1.0);
    assert!(!runner.scene().drives && runner.scene().stands, "they stand");
    assert!(runner.scene().driving.is_some(), "the train is theirs still");
    assert!(said(&mut runner, "say.cab_stood"));
    // a switch out of reach from the seat
    let battery = |runner: &Runner| runner.scene().facts.aid.as_ref().map(|aid| aid.battery > 1.0);
    runner.order(Order::Act(Act::Watch(Wanted {
        aid: true,
        ..Wanted::default()
    })));
    go(&mut runner, 0.5);
    let before = battery(&runner).expect("the numbers of the train");
    for phase in [Phase::Press, Phase::Release] {
        let event = InputEvent::new(Command::BatteryToggle, phase);
        runner.order(Order::Act(Act::Input(event)));
        go(&mut runner, 0.5);
    }
    assert_eq!(battery(&runner), Some(!before));
    // they look down and round for the seat
    let mut controls = Controls {
        uses: 1,
        ..Controls::default()
    };
    controls.turned.y = -0.8;
    let sees_seat = (0..24).any(|_| {
        controls.turned.x += std::f64::consts::TAU / 24.0;
        runner.order(Order::Controls(controls));
        go(&mut runner, 0.05);
        runner.scene().player.expect("the player").usable == Some(Usable::Seat)
    });
    assert!(sees_seat);
    controls.uses = 2;
    runner.order(Order::Controls(controls));
    go(&mut runner, 1.0);
    let happened = runner.take_happened();
    assert!(runner.scene().drives, "and sit again: {happened:#?}");
    assert!(!runner.scene().stands);

    // up again and out of the train
    controls.uses = 3;
    runner.order(Order::Controls(controls));
    go(&mut runner, 1.0);
    assert!(runner.scene().stands);
    let engine = engine(runner.scene()).motion.pose.position;
    runner.order(Order::Place {
        frame: Frame::World,
        position: engine + DVec3::new(6.0, 1.0, 0.0),
        yaw: 0.0,
    });
    go(&mut runner, 2.0);
    let scene = runner.scene();
    assert!(!scene.stands && !scene.drives && scene.driving.is_none());
    assert!(said(&mut runner, "say.cab_left"));
}

#[test]
fn on_foot_the_trains_go_by_themselves_and_things_answer() {
    let (content, mut runner) = runner("testowo_jazda.scn", None);
    go(&mut runner, 1.0);
    let scene = Arc::clone(runner.scene());
    assert!(!scene.drives && scene.driving.is_none());
    assert_eq!(scene.vehicles.len(), 10);
    assert_eq!(scene.player.expect("the player").frame, Frame::World);
    let own = engine(&scene);
    let (id, start): (_, DVec3) = (own.id, own.motion.pose.position);

    runner.order(Order::Act(Act::Look(Some(Thing::Vehicle(id)))));
    go(&mut runner, 0.5);
    let looked = runner.scene().looked.clone().expect("an answer");
    assert!(
        looked
            .facts
            .iter()
            .any(|fact| fact.key == "look.driven_by_computer"),
        "{looked:?}"
    );

    // a signal clears at 10:03, and the train leaves at 10:05
    let mut changed = false;
    for _ in 0..80 {
        go(&mut runner, 5.0);
        changed |= !runner.scene().models.is_empty();
        if engine(runner.scene()).motion.pose.position.distance(start) > 100.0 {
            break;
        }
    }
    let gone = engine(runner.scene()).motion.pose.position.distance(start);
    assert!(gone > 100.0, "it left: {gone} m");
    assert!(changed, "the signals show something else than at rest");
    for (id, change) in runner.scene().models.iter() {
        let place = &content.places.models[id.index()];
        let lights = change.lights.as_deref().unwrap_or_default();
        assert!(lights.len() >= place.lights.len() || lights.is_empty());
    }
}

#[test]
fn a_train_clears_the_snow_the_tracks_hold() {
    let (content, mut runner) = runner("testowo_jazda.scn", Some(ENGINE));
    // a day in summer
    go(&mut runner, 1.5);
    assert!(runner.scene().swept.is_none());
    let snow = rsz_weather::Command::Snow {
        depth: 0.4,
        drift: 0.0,
        fresh: 1.0,
        tracks: 1.0,
    };
    runner.order(Order::Act(Act::Weather(snow)));
    for phase in [Phase::Press, Phase::Release] {
        key(&mut runner, Command::AiDriverEnable, phase);
    }
    let start = engine(runner.scene()).motion.pose.position;
    for _ in 0..300 {
        go(&mut runner, 2.0);
        if engine(runner.scene()).motion.pose.position.distance(start) > 100.0 {
            break;
        }
    }
    let scene = Arc::clone(runner.scene());
    let now = engine(&scene).motion.pose.position;
    assert!(now.distance(start) > 100.0, "it didn't leave");
    let swept = scene.swept.as_ref().expect("a train went over the tracks");
    let lying = &scene.weather.air.snow;
    let snow = rsz_track::Snowfall {
        brought: lying.brought,
        depth: lying.depth.into(),
        drift: lying.drift.into(),
    };
    let depth = |place: DVec3| {
        let spot = content.network.nearest(place, 5.0, |_| true).expect("a track");
        swept
            .get(&spot.track)
            .copied()
            .unwrap_or_default()
            .depth(spot.distance, 1.0, &snow)
    };
    let way = (now - start).normalize();
    // behind it, and as far ahead as it hasn't come yet
    assert!(depth(start.midpoint(now)) < 0.02);
    assert!(depth(now + way * 120.0) > 0.3);
}

#[test]
fn it_goes_on_a_thread_of_its_own_as_fast_as_the_clock() {
    let (_, runner) = runner("testowo_jazda.scn", Some(ENGINE));
    let thread = WorldThread::start(runner).expect("a thread");
    let begin = Instant::now();
    while begin.elapsed() < Duration::from_millis(1500) {
        std::thread::sleep(Duration::from_millis(16));
        thread.scene(Instant::now());
    }
    let scene = thread.scene(Instant::now());
    assert!(thread.is_running());
    assert!(scene.drives);
    let late = begin.elapsed().as_secs_f64() - scene.time;
    assert!(late.abs() < 0.6, "it is {late} s behind");
}

/// The assistant answers a person who sits in a cab as the scenery has it: some are ready to go, others stand cold.
#[test]
#[ignore = "needs the game in RSZ_MASZYNA_DIR"]
fn real_vehicles_are_driven_off_with_what_the_panel_says() {
    let game = PathBuf::from(std::env::var_os("RSZ_MASZYNA_DIR").expect("the folder of the game"));
    let cases = [
        ("td.scn", "EP07-424"),
        ("zwierzyniec_sm42.scn", "6DG-1204"),
        ("baltyk_skm1.scn", "EN57AL-1230ra"),
        ("baltyk_skm1.scn", "EP09-046'22"),
    ];
    let game = &game;
    let drive = |(scenery, vehicle): (&str, &str)| {
        let (_, mut runner) = runner_in(game, scenery, Some(vehicle));
        go(&mut runner, 1.0);
        let drives = runner.scene().drives;
        let moved = drives && obey(&mut runner, 300.0, 8.0);
        let begin = Instant::now();
        go(&mut runner, 5.0);
        let step = begin.elapsed().as_secs_f64() / 500.0 * 1000.0;
        let panel = runner.scene().driving.clone();
        let speed = panel.as_ref().map_or(0.0, |panel| panel.speed);
        let advice = panel.and_then(|panel| Some(panel.advice.as_ref()?.name.en.clone()));
        let line = format!("{vehicle}: moved {moved}, {speed:.0} km/h, {step:.2} ms a step, now: {advice:?}");
        println!("{line}");
        (moved, line)
    };
    let done: Vec<_> = std::thread::scope(|scope| {
        let threads: Vec<_> = cases.map(|case| scope.spawn(move || drive(case))).into();
        threads
            .into_iter()
            .map(|thread| thread.join().expect("a drive"))
            .collect()
    });
    assert!(done.iter().all(|(moved, _)| *moved), "{done:#?}");
}

#[test]
fn the_key_for_the_radio_stop_stops_the_trains_of_others() {
    let (_, mut runner) = runner("testowo_jazda.scn", None);
    // 2 km is as far as it is heard
    let near = |runner: &Runner| {
        let scene = runner.scene();
        let feet = scene.player.expect("the player").feet;
        let goes = scene.vehicles.iter().filter(|vehicle| {
            vehicle.motion.velocity.length() > 4.0 && vehicle.motion.pose.position.distance(feet) < 1200.0
        });
        goes.map(|vehicle| vehicle.id).collect::<Vec<_>>()
    };
    let mut waited = 0;
    while near(&runner).is_empty() {
        go(&mut runner, 2.0);
        waited += 2;
        assert!(waited < 900, "no train comes by");
    }
    let trains = near(&runner);
    key(&mut runner, Command::GlobalRadioStop, Phase::Press);
    key(&mut runner, Command::GlobalRadioStop, Phase::Release);
    // the driver goes on a while after the train stood
    let mut slowest = vec![f64::INFINITY; trains.len()];
    for _ in 0..60 {
        go(&mut runner, 1.0);
        for (id, slowest) in trains.iter().zip(&mut slowest) {
            let vehicle = runner.scene().vehicle(*id).expect("it is there");
            *slowest = slowest.min(vehicle.motion.velocity.length());
        }
    }
    assert!(slowest.iter().all(|speed| *speed < 0.1), "{slowest:?} m/s");
}
