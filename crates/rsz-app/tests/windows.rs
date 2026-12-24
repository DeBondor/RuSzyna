// SPDX-License-Identifier: MPL-2.0
//! What the windows show of the running world of Testowo, and what they do to it.

use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_app::content::files::{mount, own_world};
use rsz_app::content::footing::{ModelGrid, build, cell_of, chunk_id};
use rsz_app::content::{Content, Watch, Wish};
use rsz_app::screens::panels::{Amount, Panels};
use rsz_app::screens::{aid, task, timetable};
use rsz_app::ui::Ui;
use rsz_app::world::runner::{Happened, Order, Runner};
use rsz_app::world::running::RunningMaker;
use rsz_app::world::running::facts::hands::HandFacts;
use rsz_app::world::running::facts::map::MapFacts;
use rsz_app::world::running::facts::service::AtStation;
use rsz_app::world::running::facts::trains::DrivenBy;
use rsz_app::world::running::facts::{Facts, Wanted};
use rsz_app::world::scene::VehicleScene;
use rsz_app::world::{Act, News, Pace, Scene, WorldMaker};
use rsz_core::glam::{DVec3, Vec2};
use rsz_core::{Frame, VehicleId};
use rsz_input::{Command, InputEvent, Phase};
use rsz_map::{Aspect, Doing};
use rsz_net::roles::Permission;
use rsz_sim::Action;

const ENGINE: &str = "TEK4-007";
const ALL: Wanted = Wanted {
    aid: true,
    steps: true,
    service: true,
    map: true,
    trains: true,
    hands: true,
    log: true,
};

fn world(vehicle: Option<&str>) -> (Arc<Content>, Runner) {
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let wish = Wish {
        scenery: "testowo_jazda.scn".into(),
        seed: 1,
        ..Wish::default()
    };
    let content = Arc::new(Content::load(files, &wish, &Watch::default()).expect("it can be read"));
    let maker = RunningMaker {
        vehicle: vehicle.map(str::to_owned),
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
                aid::show(&mut ui, &panels, driving, scene.facts.aid.as_deref());
                let service = scene.facts.service.as_deref();
                timetable::show(&mut ui, Amount::Full, service, 36_000.0, 18.0, 600.0);
                task::show(&mut ui, service, &task::Journal::default(), 36_000.0, 18.0, 900.0);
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
