// SPDX-License-Identifier: MPL-2.0
//! What the windows show of the running world of Testowo, and what they do to it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_app::content::files::{mount, own_world};
use rsz_app::content::footing::{ModelGrid, build, cell_of, chunk_id};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::screens::levers::Moved;
use rsz_app::screens::panels::{Amount, Panels};
use rsz_app::screens::{aid, timetable};
use rsz_app::ui::Ui;
use rsz_app::world::runner::{Happened, Order, Runner};
use rsz_app::world::running::RunningMaker;
use rsz_app::world::running::facts::hands::HandFacts;
use rsz_app::world::running::facts::map::MapFacts;
use rsz_app::world::running::facts::service::AtStation;
use rsz_app::world::running::facts::trains::DrivenBy;
use rsz_app::world::running::facts::vehicle::{LogFact, PanelOf};
use rsz_app::world::running::facts::{Facts, Wanted};
use rsz_app::world::scene::VehicleScene;
use rsz_app::world::{Act, News, Pace, Scene, WorldMaker};
use rsz_core::glam::{DVec3, Vec2};
use rsz_core::{Frame, VehicleId};
use rsz_input::{Command, InputEvent, Phase};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::settings::{Realism, Settings, set_realism};
use rsz_map::{Aspect, Doing};
use rsz_net::roles::Permission;
use rsz_sim::{Action, Tending};

const ENGINE: &str = "TEK4-007";
const ALL: Wanted = Wanted {
    aid: true,
    ahead: true,
    steps: true,
    service: true,
    map: true,
    trains: true,
    hands: true,
    conductor: true,
    log: true,
    panel: Some(PanelOf::Nearest),
    // tests/debug.rs has it
    debug: None,
};

fn world(vehicle: Option<&str>) -> (Arc<Content>, Runner) {
    world_in(vehicle, None)
}

/// The same with the folders of a player.
fn world_in(vehicle: Option<&str>, folders: Option<Folders>) -> (Arc<Content>, Runner) {
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let wish = Wish {
        scenery: "testowo_jazda.scn".into(),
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
    let mut runner = Runner::new(made.world, made.start);
    let scene = Arc::clone(runner.scene());
    let mut known: Vec<Arc<_>> = Vec::new();
    for vehicle in &scene.vehicles {
        if !known.iter().any(|other| Arc::ptr_eq(other, &vehicle.kind)) {
            known.push(Arc::clone(&vehicle.kind));
            let form = rsz_app::stage::trains::form(&content, &vehicle.kind, None);
            runner.order(Order::Form(Arc::clone(&vehicle.kind), Arc::new(form)));
        }
    }
    (content, runner)
}

/// The ground around a place, as the stage brings it.
fn ground(content: &Content, runner: &mut Runner, around: DVec3) {
    let grid = ModelGrid::new(&content.places.models);
    let middle = cell_of(around);
    for x in -1..=1 {
        for z in -1..=1 {
            let cell = (middle.0 + x, middle.1 + z);
            runner.order(Order::Ground(chunk_id(cell), build(content, &grid, cell).chunk));
        }
    }
}

fn go(runner: &mut Runner, seconds: f64) {
    let mut scenes = Vec::new();
    for _ in 0..(seconds * 20.0).round() as u32 {
        runner.advance(0.05, &mut scenes);
        scenes.clear();
    }
}

fn act(runner: &mut Runner, act: Act) {
    runner.order(Order::Act(act));
}

fn doing(runner: &mut Runner, action: Action, afar: bool) {
    let action = Box::new(action);
    act(runner, Act::Do { action, afar });
}

fn facts(runner: &Runner) -> Facts {
    runner.scene().facts.clone()
}

fn named<'s>(scene: &'s Scene, name: &str) -> &'s VehicleScene {
    let mut all = scene.vehicles.iter();
    all.find(|vehicle| vehicle.name.eq_ignore_ascii_case(name))
        .expect("it is there")
}

/// The words the world refused something with.
fn refusals(runner: &mut Runner) -> Vec<String> {
    let happened = runner.take_happened();
    let said = happened.into_iter().filter_map(|happened| match happened {
        Happened::News(News::Say(word)) => Some(word.key),
        _ => None,
    });
    said.filter(|key| key.starts_with("sim.refused")).collect()
}

/// The map once it is made, on its own thread.
fn map(runner: &mut Runner) -> Arc<MapFacts> {
    let begun = Instant::now();
    while begun.elapsed() < Duration::from_secs(20) {
        go(runner, 0.5);
        if let Some(map) = facts(runner).map {
            return map;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("there is no map");
}

#[test]
fn who_drives_sees_the_aid_the_steps_the_timetable_and_the_drive() {
    let (_, mut runner) = world(Some(ENGINE));
    go(&mut runner, 0.5);
    let nothing = facts(&runner);
    assert!(nothing.aid.is_none() && nothing.service.is_none() && nothing.log.is_none());
    act(&mut runner, Act::Watch(ALL));
    go(&mut runner, 1.0);
    let first = facts(&runner);
    let service = first.service.expect("the timetable");
    assert_eq!(service.timetable.train, "101");
    assert_eq!((service.shown_from, service.vehicles), (0, 3));
    let task = service.task.as_ref().expect("the task of the scenario");
    assert!(task.pl.starts_with("Zabierz podróżnych") && task.en.starts_with("Take the passengers"));
    assert!(service.orders[0].pl.contains("Uruchom"), "{:?}", service.orders);
    assert!(first.aid.expect("the aid").battery > 0.0);

    // the computer drives, and all is told of it as of a person
    for phase in [Phase::Press, Phase::Release] {
        let event = InputEvent::new(Command::AiDriverEnable, phase);
        act(&mut runner, Act::Input(event));
    }
    let (mut standing, mut signal, mut departed, mut slow) = (false, None, None, true);
    for _ in 0..90 {
        go(&mut runner, 5.0);
        let now = facts(&runner);
        let aid = now.aid.expect("the aid");
        signal = signal.or(aid
            .signal
            .filter(|signal| matches!(signal.aspect, Aspect::Go { .. })));
        let service = now.service.expect("the timetable");
        standing |= service.at != AtStation::Coming;
        departed = departed.or(service.real[0].departed);
        let speed = runner.scene().driving.as_ref().expect("the panel").speed;
        slow &= speed < 40.0;
        if departed.is_some() && speed > 50.0 {
            assert!(aid.voltage.is_some_and(|volts| volts > 2500.0), "{aid:?}");
            assert_eq!(service.shown_from, 1, "the first station is behind");
            assert!(service.late.is_some_and(|late| late.abs() < 1.5), "{service:?}");
            break;
        }
    }
    assert!(standing && signal.is_some() && !slow);
    let departed = departed.unwrap_or_else(|| panic!("it left: {:#?}", facts(&runner).log));
    assert!(
        (36_300.0..36_360.0).contains(&departed),
        "at {departed} s of the day"
    );

    // the drive so far is known, and what ends it comes in a pause too
    let log = facts(&runner).log.expect("the drive");
    assert!(log.computer_kilometres > 0.1, "{log:?}");
    runner.order(Order::Pace(Pace {
        paused: true,
        speed: 1.0,
    }));
    runner.take_happened();
    act(&mut runner, Act::EndDrive);
    go(&mut runner, 0.1);
    let ended = runner
        .take_happened()
        .into_iter()
        .find_map(|happened| match happened {
            Happened::News(News::Ended(ended)) => Some(ended),
            _ => None,
        });
    let ended = ended.expect("an answer").expect("a drive");
    assert_eq!(ended.0.log.trains, ["101"]);
}

#[test]
fn a_person_is_told_the_steps_and_where_the_controls_are() {
    let (_, mut runner) = world(Some(ENGINE));
    act(&mut runner, Act::Watch(ALL));
    go(&mut runner, 5.0);
    let scene = Arc::clone(runner.scene());
    let advice = scene.driving.as_ref().and_then(|panel| panel.advice.clone());
    let advice = advice.expect("what to do first");
    assert!(advice.command.is_some());
    let steps = scene.facts.steps.clone().expect("the steps");
    assert!(!steps.is_empty(), "a cold locomotive has something to be done");
    let own = named(&scene, ENGINE);
    let mut marks = Vec::new();
    for _ in 0..240 {
        let scene = Arc::clone(runner.scene());
        let advice = scene.driving.as_ref().and_then(|panel| panel.advice.clone());
        let steps = scene.facts.steps.clone().unwrap_or_default();
        marks.extend(steps.iter().filter_map(|step| step.mark));
        marks.extend(advice.as_ref().and_then(|advice| advice.mark));
        if let Some((command, _)) = advice.and_then(|advice| advice.command) {
            for phase in [Phase::Press, Phase::Release] {
                act(&mut runner, Act::Input(InputEvent::new(command, phase)));
                go(&mut runner, 0.1);
            }
        }
        go(&mut runner, 0.3);
    }
    assert!(!marks.is_empty(), "no control was ever named");
    for mark in marks {
        assert_eq!(mark.vehicle, own.id);
        // in the cab, before the seat of the driver
        assert!(mark.place.length() < 12.0 && mark.place.y > 0.5, "{mark:?}");
    }
}

#[test]
fn the_map_shows_the_world_and_works_its_switches() {
    let (content, mut runner) = world(None);
    act(&mut runner, Act::Watch(ALL));
    let first = map(&mut runner);
    let book = Arc::clone(&first.book);
    assert_eq!((book.map.signals().len(), book.map.stations().len()), (13, 2));
    assert!(
        first
            .moment
            .vehicles()
            .iter()
            .any(|one| one.label.as_deref() == Some("101"))
    );
    assert!(first.may.has(Permission::Switches) && first.may.has(Permission::Events));

    // every switch nobody stands on goes over and is seen to do so
    let switch = {
        let live = book.live(&first.moment);
        let mut free = book.map.switches().iter();
        let free = free.find(|switch| !live.switch(switch.track).occupied);
        free.expect("a free switch").clone()
    };
    let before = book.live(&first.moment).switch(switch.track).set;
    let orders = {
        let live = book.live(&first.moment);
        let found = book.map.under(rsz_map::plan(switch.points), 0.5, &live);
        found[0].orders.clone()
    };
    let other = orders
        .iter()
        .find(|order| !order.holds && matches!(order.doing, Doing::Throw { .. }))
        .expect("the other way");
    let Doing::Throw { track, position } = other.doing else {
        unreachable!("it was looked for")
    };
    assert_eq!(track, switch.track);
    // by hand it is too far away, from the map it isn't
    let throw = Action::Switch {
        track,
        path: position,
    };
    doing(&mut runner, throw.clone(), false);
    go(&mut runner, 0.1);
    assert_eq!(refusals(&mut runner), ["sim.refused.too_far"]);
    doing(&mut runner, throw, true);
    go(&mut runner, 3.0);
    let now = facts(&runner).map.expect("the map");
    let state = book.live(&now.moment).switch(track);
    assert_ne!(state.set, before);
    assert!(!state.moving);

    // a station is found without its Polish letters, and one can go there
    let station = book
        .map
        .find_stations("probowice")
        .next()
        .expect("the other station");
    let standing = station.standing.expect("a place to stand");
    assert!(standing.sure, "its platform is known");
    ground(&content, &mut runner, standing.feet);
    runner.order(Order::Place {
        frame: Frame::World,
        position: standing.feet + DVec3::Y * 0.05,
        yaw: standing.yaw(),
    });
    go(&mut runner, 2.0);
    let feet = runner.scene().player.expect("the player").feet;
    assert!(feet.distance(standing.feet) < 0.3, "{feet} for {}", standing.feet);
    let me = facts(&runner)
        .map
        .expect("the map")
        .me
        .expect("the player on it")
        .0;
    assert!(me.distance(feet) < 0.2);
}

#[test]
fn hands_part_two_wagons_and_join_them_again() {
    let (content, mut runner) = world(None);
    act(&mut runner, Act::Watch(ALL));
    go(&mut runner, 0.5);
    let scene = Arc::clone(runner.scene());
    let [first, second] = ["TWE1-0231", "TWE1-0232"].map(|name| named(&scene, name));
    let between = (first.motion.pose.position + second.motion.pose.position) * 0.5;
    let aside = first.motion.pose.rotation * DVec3::X * 2.3;
    let place = between + aside;
    ground(&content, &mut runner, place);
    runner.order(Order::Place {
        frame: Frame::World,
        position: DVec3::new(place.x, 0.3, place.z),
        yaw: 0.0,
    });
    go(&mut runner, 1.5);
    let hands = |runner: &Runner| facts(runner).hands.expect("the vehicle beside them");
    let action = |hands: &HandFacts, name: &str, refused: bool| {
        let thing = hands.things.iter().find(|thing| thing.name.key == name);
        let thing = thing.unwrap_or_else(|| panic!("{name} in {hands:#?}"));
        assert_eq!(thing.refused.is_some(), refused, "{thing:?}");
        thing.action.clone()
    };
    let now = hands(&runner);
    assert!(now.neighbour.is_some() && now.name.starts_with("TWE1-023"));
    let part = action(&now, "hands.brake_hose", false);
    doing(&mut runner, part, false);
    go(&mut runner, 0.5);
    let now = hands(&runner);
    assert!(matches!(
        action(&now, "hands.brake_hose", false),
        Action::Couple { .. }
    ));
    // the coupler itself is under no tension, since they stand
    let part = action(&now, "hands.coupler", false);
    assert!(matches!(part, Action::Uncouple { .. }));
    doing(&mut runner, part, false);
    go(&mut runner, 0.5);
    let said = refusals(&mut runner);
    let now = hands(&runner);
    if said.is_empty() {
        assert!(now.neighbour.is_none() && now.gap.is_some(), "{now:?}");
        for expected in ["hands.coupler", "hands.brake_hose"] {
            let join = action(&now, "hands.coupler", false);
            assert!(matches!(join, Action::Couple { .. }), "{expected}");
            doing(&mut runner, join, false);
            go(&mut runner, 0.5);
            if hands(&runner).neighbour.is_some() {
                break;
            }
        }
        assert!(hands(&runner).neighbour.is_some(), "joined again");
    } else {
        assert_eq!(said, ["sim.refused.stretched"]);
    }
    // the hand brake turns
    let loosen = action(&hands(&runner), "hands.hand_brake", false);
    doing(&mut runner, loosen, false);
    go(&mut runner, 0.3);
    assert!(refusals(&mut runner).is_empty());
}

#[test]
fn a_conductor_opens_the_doors_and_lets_the_train_go() {
    let (_, mut runner) = world(None);
    act(&mut runner, Act::Watch(ALL));
    go(&mut runner, 0.5);
    assert_eq!(facts(&runner).conductor, None, "nowhere near a train");
    let coach = named(runner.scene(), "TWP2-011").id;
    runner.order(Order::Place {
        frame: Frame::Vehicle(coach),
        position: DVec3::new(0.0, 1.3, 0.0),
        yaw: 0.0,
    });
    go(&mut runner, 1.0);
    let now = |runner: &Runner| facts(runner).conductor.expect("the train they are in");
    let press = |runner: &mut Runner, name: &str| {
        let facts = now(runner);
        let thing = facts.things.iter().find(|thing| thing.name.key == name);
        let thing = thing.unwrap_or_else(|| panic!("{name} in {facts:#?}"));
        if let Some(refused) = &thing.refused {
            return Err(refused.key.clone());
        }
        doing(runner, thing.action.clone(), false);
        go(runner, 0.6);
        Ok(thing.state.key.clone())
    };
    let state = |runner: &Runner, name: &str| {
        let facts = now(runner);
        let thing = facts.things.iter().find(|thing| thing.name.key == name);
        thing.expect("it is there").state.key.clone()
    };
    let said = |runner: &mut Runner| {
        let happened = runner.take_happened().into_iter();
        let said = happened.filter_map(|happened| match happened {
            Happened::News(News::Say(word)) => Some(word.key),
            _ => None,
        });
        said.collect::<Vec<_>>()
    };
    assert_eq!(now(&runner).name, "101");
    let signal = press(&mut runner, "conductor.signal");
    assert_eq!(signal, Err("sim.refused.not_conductor".into()));
    assert_eq!(
        press(&mut runner, "conductor.duty"),
        Ok("conductor.duty_nobody".into())
    );
    assert!(now(&runner).serves);
    assert!(said(&mut runner).contains(&"conductor.now_you".to_owned()));
    // it is 10:00, and the train leaves at 10:05
    let signal = press(&mut runner, "conductor.signal");
    assert_eq!(signal, Err("conductor.signal_in".into()));

    assert_eq!(
        press(&mut runner, "conductor.left"),
        Ok("conductor.doors_shut".into())
    );
    go(&mut runner, 4.0);
    assert_eq!(state(&runner, "conductor.left"), "conductor.doors_open");
    assert_eq!(state(&runner, "conductor.right"), "conductor.doors_shut");
    assert_eq!(
        press(&mut runner, "conductor.all"),
        Ok("conductor.some_open".into())
    );
    go(&mut runner, 6.0);
    assert_eq!(state(&runner, "conductor.all"), "conductor.doors_shut");

    // ten minutes later it is time
    let clock = rsz_weather::Command::Clock {
        date: runner.scene().weather.date,
        seconds: 10.0 * 3600.0 + 6.0 * 60.0,
    };
    act(&mut runner, Act::Weather(clock));
    go(&mut runner, 1.0);
    said(&mut runner);
    assert_eq!(
        press(&mut runner, "conductor.signal"),
        Ok("conductor.signal_may".into())
    );
    assert!(said(&mut runner).contains(&"conductor.called".to_owned()));
}

#[test]
fn another_train_is_taken_over_from_the_list() {
    let (content, mut runner) = world(Some(ENGINE));
    act(&mut runner, Act::Watch(ALL));
    go(&mut runner, 1.0);
    let trains = facts(&runner).trains.expect("the trains");
    assert_eq!(trains.trains.len(), 3);
    assert_eq!(trains.trains[0].driver, DrivenBy::Me);
    assert_eq!(trains.trains[0].train, "101");
    let other = trains
        .trains
        .iter()
        .find(|train| train.name == "TEK4-012")
        .expect("the locomotive at the other station");
    assert_eq!((other.driver, other.vehicles), (DrivenBy::Nobody, 4));
    let (vehicle, cab): (VehicleId, u8) = (other.vehicle, other.cab.expect("it has a cab"));
    ground(&content, &mut runner, other.position);
    runner.order(Order::Sit(vehicle, cab));
    go(&mut runner, 2.0);
    let scene = Arc::clone(runner.scene());
    assert!(scene.drives);
    assert_eq!(scene.player.expect("the player").frame, Frame::Vehicle(vehicle));
    let trains = scene.facts.trains.clone().expect("the trains");
    assert_eq!(trains.trains[0].name, "TEK4-012");
    assert_eq!(trains.trains[0].driver, DrivenBy::Me);
    assert_eq!(
        scene.facts.service.as_ref().map(|service| service.vehicle),
        Some(vehicle)
    );
}

/// The words of the world since they were asked for last.
fn words(runner: &mut Runner) -> Vec<rsz_launcher_core::text::Message> {
    let happened = runner.take_happened();
    let said = happened.into_iter().filter_map(|happened| match happened {
        Happened::News(News::Say(word)) => Some(word),
        _ => None,
    });
    said.collect()
}

#[test]
fn the_panel_of_a_vehicle_shows_it_and_its_buttons_work() {
    let home = tempfile::tempdir().expect("a folder");
    let folders = Folders::at(home.path()).expect("the folders of a player");
    let (_, mut runner) = world_in(Some(ENGINE), Some(folders));
    act(&mut runner, Act::Watch(ALL));
    go(&mut runner, 1.0);
    let panel = |runner: &Runner| facts(runner).vehicle.expect("the panel is open");
    let own = panel(&runner);
    // without a choice it is the one the player sits in
    assert_eq!(own.name, ENGINE);
    assert!(own.may_tend && own.may_stop && own.has_start && own.train.len() > 1);
    let seen = own.seen.as_ref().expect("it moves here");
    assert!(seen.engine.is_some() && !seen.air.alarm_chain && seen.motion.speed < 1.0);
    // any other vehicle of the train has a panel, too
    let (wagon, _) = own.train[1].clone();
    let wanted = Wanted {
        panel: Some(PanelOf::Vehicle(wagon)),
        ..Wanted::default()
    };
    act(&mut runner, Act::Watch(wanted));
    go(&mut runner, 0.1);
    let other = panel(&runner);
    assert_eq!((other.vehicle, &other.train), (wagon, &own.train));
    act(&mut runner, Act::Watch(ALL));
    go(&mut runner, 0.1);

    // the brake pipe is broken, and the repair closes it
    let vehicle = own.vehicle;
    let what = Tending::BreakPipe;
    doing(&mut runner, Action::Tend { vehicle, what }, true);
    go(&mut runner, 4.0);
    let broken = panel(&runner);
    let air = &broken.seen.as_ref().expect("it moves here").air;
    assert!(air.alarm_chain && air.brake_pipe < 1.0, "{air:?}");
    doing(&mut runner, Action::Repair(vehicle), true);
    go(&mut runner, 0.5);
    assert!(!panel(&runner).seen.as_ref().expect("still").air.alarm_chain);
    assert!(refusals(&mut runner).is_empty());

    // the log goes into the player's folder, and the word says where
    act(&mut runner, Act::LogPhysics { vehicle, on: true });
    go(&mut runner, 2.0);
    let LogFact::On(file) = panel(&runner).log.clone() else {
        panic!("no log is written");
    };
    assert!(std::path::Path::new(&file).starts_with(home.path()));
    act(&mut runner, Act::LogPhysics { vehicle, on: false });
    go(&mut runner, 0.1);
    assert_eq!(panel(&runner).log, LogFact::Off);
    let said = words(&mut runner);
    for key in ["inspect.log_begun", "inspect.log_ended"] {
        let word = said.iter().find(|word| word.key == key).expect(key);
        assert!(word.en.contains(&file) && word.pl.contains(&file));
    }
    let text = std::fs::read_to_string(&file).expect("the log is there");
    assert!(text.starts_with("Time[s] Velocity[m/s]"));
    assert!(
        (40..=43).contains(&text.lines().count()),
        "{}",
        text.lines().count()
    );
    // a closed panel asks nothing of the simulation
    act(&mut runner, Act::Watch(Wanted::default()));
    go(&mut runner, 0.1);
    assert!(facts(&runner).vehicle.is_none());
}

#[test]
fn another_difficulty_holds_in_the_drive_which_runs() {
    let (_, mut runner) = world(Some(ENGINE));
    go(&mut runner, 1.0);
    let place = |runner: &Runner| named(runner.scene(), ENGINE).motion.pose.position;
    let before = place(&runner);
    for set in [Realism::Easy, Realism::Full, Realism::Usual] {
        let mut settings = Settings::default();
        set_realism(&mut settings, set);
        act(&mut runner, Act::Rules(Box::new(settings.realism.clone())));
        // also while the time stands, for the window stops it
        runner.order(Order::Pace(Pace {
            paused: true,
            ..Pace::default()
        }));
        go(&mut runner, 0.1);
        let rules = facts(&runner).rules.expect("they are always told");
        assert_eq!(rules.chosen, settings.realism, "{set:?}");
        assert!(!rules.locked);
        runner.order(Order::Pace(Pace::default()));
        go(&mut runner, 0.5);
        assert!(place(&runner).distance(before) < 0.05);
    }
    assert!(refusals(&mut runner).is_empty());
}

/// What the facts cost a frame of the simulation, with every window open at once.
#[test]
#[ignore = "measures, and needs a quiet computer"]
fn what_the_windows_cost() {
    let (_, mut runner) = world(Some(ENGINE));
    let mut measure = |wanted: Wanted| {
        act(&mut runner, Act::Watch(wanted));
        go(&mut runner, 5.0);
        let begun = Instant::now();
        go(&mut runner, 30.0);
        begun.elapsed().as_secs_f64() / 3000.0 * 1e6
    };
    let nothing = measure(Wanted::default());
    let usual = measure(Wanted {
        aid: true,
        steps: true,
        service: true,
        ..Wanted::default()
    });
    let all = measure(ALL);
    // the panels for a picture, with the letters known already
    let scene = Arc::clone(runner.scene());
    let mut ui = Ui::default();
    let panels = Panels::default();
    let mut picture = |shown: bool| {
        let begun = Instant::now();
        for _ in 0..500 {
            ui.begin(Vec2::new(1920.0, 1080.0), Default::default(), 0.016);
            if shown {
                let driving = scene.driving.as_deref().expect("the panel");
                let shown = aid::Shown {
                    panels: &panels,
                    driving,
                    facts: &scene.facts,
                    moment: scene.moment,
                    moved: &Moved::default(),
                    right: 1892.0,
                };
                aid::show(&mut ui, &shown);
                let service = scene.facts.service.as_deref();
                timetable::show(&mut ui, Amount::Full, service, 36_000.0, (18.0, 600.0), 340.0);
            }
            ui.end();
        }
        begun.elapsed().as_secs_f64() / 500.0 * 1e6
    };
    picture(true);
    println!(
        "the panels of a picture: {:.0} us",
        picture(true) - picture(false)
    );
    println!("a step: {nothing:.0} us, with the panels {usual:.0} us, with every window {all:.0} us");
}
