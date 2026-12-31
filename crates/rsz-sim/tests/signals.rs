// SPDX-License-Identifier: MPL-2.0
//! Signals, routes of a dispatcher and the tools of an instructor in our own world, with its trains, alone and in a session; and how much
//! of the signals of installed sceneries is understood: `heavy cargo test -p rsz-sim --test signals -- --ignored --nocapture`,
//! `RSZ_SCENERY` names other sceneries with commas between them.

mod common;
#[cfg(feature = "net")]
#[path = "common/play.rs"]
mod play;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use common::{DRIVE, content, run, vehicle};
use rsz_core::glam::DVec3;
use rsz_core::{End, MemCellId, PlayerId, TrackId, VehicleId};
use rsz_events::Passage;
use rsz_events::signalling::{Indication, cell_read_at};
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::signals::{
    Instruction, RouteGoal, RouteKind, RouteNews, RouteOrder, Signals, Stage, TrainSignal,
};
use rsz_sim::{Action, Happening, Refusal, Rules, Saved, Simulation, walker_of};
use rsz_vfs::{Layer, LayerSource, Vfs};

const ME: PlayerId = PlayerId(0);
const TRAIN: &str = "TEK4-007";
const MODEL: &str = "node -1 0 none model 0 0 0 0 testowo/naped.t3d none endmodel";

fn begun() -> Simulation {
    let mut simulation = Simulation::new(&content(DRIVE), Rules::default());
    simulation.enter_alone("Dispatcher", DVec3::new(-5.2, 1.2, 30.0), 0.0);
    simulation.step();
    simulation
}

fn cell(name: &str) -> MemCellId {
    let content = content(DRIVE);
    let signals = content.signals();
    let own = signals
        .find(name)
        .unwrap_or_else(|| panic!("there is no signal {name}"));
    signals.all()[own].cell.expect("drivers read it")
}

fn track(name: &str) -> TrackId {
    let found = content(DRIVE).network.find(name);
    found.unwrap_or_else(|| panic!("there is no track {name}"))
}

fn set(kind: RouteKind, from: &str, to: RouteGoal) -> Action {
    let from = cell(from);
    Action::Route(RouteOrder::Set {
        kind,
        from,
        to,
        via: None,
    })
}

fn train_route(from: &str, to: &str) -> Action {
    set(RouteKind::Train, from, RouteGoal::Signal(cell(to)))
}

fn event(name: &str) -> Action {
    let event = content(DRIVE).program.event(name);
    Action::Event(event.unwrap_or_else(|| panic!("there is no event {name}")))
}

fn aspect(simulation: &Simulation, name: &str) -> String {
    let own = simulation.signals().find(name).expect("the signal");
    let shown = simulation.signal_shown(own).expect("it tells something");
    shown
        .aspect
        .map_or_else(String::new, |aspect| aspect.name.to_string())
}

fn of_routes(told: Vec<Happening>) -> Vec<RouteNews> {
    let told = told.into_iter();
    told.filter_map(|happening| match happening {
        Happening::Route { news, .. } => Some(news),
        _ => None,
    })
    .collect()
}

fn news(simulation: &mut Simulation) -> Vec<RouteNews> {
    of_routes(simulation.take_happenings())
}

/// Pushes a train on at a speed until something is so. False: it isn't after so many seconds.
fn drive(
    simulation: &mut Simulation,
    train: VehicleId,
    speed: f64,
    seconds: f64,
    done: impl Fn(&Simulation) -> bool,
) -> bool {
    for _ in 0..(seconds / rsz_sim::FRAME) as u64 {
        if done(simulation) {
            return true;
        }
        simulation.push_train(train, speed);
        simulation.step();
    }
    done(simulation)
}

fn head(simulation: &Simulation, train: VehicleId) -> DVec3 {
    simulation
        .vehicles()
        .vehicle(train)
        .expect("it is there")
        .end(End::Front)
}

#[test]
fn the_signals_of_our_world_are_understood_and_stand_where_they_should() {
    let content = content(DRIVE);
    let signals = content.signals();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for (own, signal) in signals.all().iter().enumerate() {
        assert!(signal.is_understood(), "{}: {:?}", signal.name, signal.doubts);
        assert!(signals.place(own).is_some(), "{} stands nowhere", signal.name);
        *kinds.entry(format!("{:?}", signal.head.kind)).or_default() += 1;
    }
    let wanted = [("Distant", 2), ("Main", 6), ("Shunting", 5)];
    assert_eq!(kinds, wanted.map(|(kind, count)| (kind.to_owned(), count)).into());
    let c1 = signals
        .place(signals.find("te_a_c1").expect("it"))
        .expect("it stands");
    assert_eq!((c1.track, c1.forwards), (track("te_t1_0480"), true));
    let d = signals
        .place(signals.find("te_a_d").expect("it"))
        .expect("it stands");
    assert_eq!((d.track, d.forwards), (track("te_t1_0800"), false));
    assert!(
        signals.scenery_routes().len() >= 8,
        "{:?}",
        signals.scenery_routes().len()
    );
}

#[test]
fn a_train_sees_the_signals_ahead_of_it() {
    let simulation = begun();
    let train = vehicle(&simulation, TRAIN);
    let ahead = simulation.signals_ahead_of(train, End::Front, 2500.0);
    let name = |own: usize| simulation.signals().all()[own].name.to_string();
    let names: Vec<String> = ahead.iter().map(|ahead| name(ahead.signal)).collect();
    assert_eq!(names, ["te_a_c1", "te_b_toa", "te_b_a"]);
    let away = 220.0 - head(&simulation, train).z;
    assert!(
        (ahead[0].distance - away).abs() < 6.0,
        "{} of {away}",
        ahead[0].distance
    );
    assert!(!ahead[0].shown.as_ref().expect("it says stop").told.lets_on());
    let c1 = simulation.signals().find("te_a_c1").expect("it");
    let next = simulation.signal_ahead(c1).expect("there is one");
    assert_eq!(name(next.signal), "te_b_a");
}

#[test]
fn a_route_is_let_go_behind_the_train() {
    let mut simulation = begun();
    let train = vehicle(&simulation, TRAIN);
    // the switch lies wrong at first
    let points = track("te_a_zwr2");
    assert_eq!(simulation.act(ME, &event("te_a_zwr2_m")), Ok(()));
    run(&mut simulation, 8.0);
    news(&mut simulation);
    let goal = RouteGoal::Track(track("te_t1_0800"));
    assert_eq!(
        simulation.act(ME, &set(RouteKind::Train, "te_a_c1", goal)),
        Ok(())
    );
    assert_eq!(
        aspect(&simulation, "te_a_c1"),
        "S1",
        "not before the switch lies right"
    );
    run(&mut simulation, 8.0);
    assert_eq!(aspect(&simulation, "te_a_c1"), "S5");
    assert_eq!(simulation.network().state(points).set, 0);

    // whatever needs the switch is refused
    assert_eq!(simulation.act(ME, &event("te_a_zwr2_m")), Err(Refusal::Locked));
    assert_eq!(simulation.act(ME, &event("te_a_wyjazd2")), Err(Refusal::Locked));
    assert_eq!(
        simulation.act(ME, &train_route("te_a_c2", "te_b_a")),
        Err(Refusal::RouteTaken)
    );

    let entered = |simulation: &Simulation| {
        let route = simulation.dispatch().routes().first();
        route.is_some_and(|route| route.stage == Stage::Entered)
    };
    assert!(drive(&mut simulation, train, 15.0, 30.0, entered));
    run(&mut simulation, 0.1);
    assert_eq!(
        aspect(&simulation, "te_a_c1"),
        "S1",
        "it goes back behind the first axles"
    );
    // it isn't taken back from under a train on the move
    let number = simulation.dispatch().routes()[0].number;
    let cancel = Action::Route(RouteOrder::Cancel(number));
    assert_eq!(simulation.act(ME, &cancel), Err(Refusal::Occupied));

    // saved with the train on it, it goes on to the bit
    let bytes = simulation.save().expect("saved").to_bytes().expect("written");
    let saved = Saved::from_bytes(&bytes).expect("read");
    let mut again = Simulation::restore(&content(DRIVE), &saved).expect("gone on from");
    assert_eq!(again.dispatch(), simulation.dispatch());
    for own in [&mut simulation, &mut again] {
        drive(own, train, 15.0, 3.0, |_| false);
    }
    let write = |own: &mut Simulation| own.save().expect("saved").to_bytes().expect("written");
    assert!(write(&mut simulation) == write(&mut again), "they went apart");

    let is_locked = |simulation: &Simulation| simulation.dispatch().holds(points).is_some();
    assert!(is_locked(&simulation));
    assert!(drive(
        &mut simulation,
        train,
        15.0,
        30.0,
        |simulation| !is_locked(simulation)
    ));
    let tail = vehicle(&simulation, "TWP2-012");
    let tail = simulation.vehicles().vehicle(tail).expect("it");
    let last = tail.end(End::Front).z.min(tail.end(End::Rear).z);
    assert!(last > 305.0, "the last coach is off the switch: {last}");
    assert!(drive(&mut simulation, train, 15.0, 30.0, |simulation| {
        simulation.dispatch().is_empty()
    }));
    assert_eq!(
        news(&mut simulation),
        [
            RouteNews::Locked,
            RouteNews::Cleared,
            RouteNews::Entered,
            RouteNews::Over
        ]
    );
}

#[test]
fn a_track_with_vehicles_is_only_for_shunting() {
    let mut simulation = begun();
    let goal = RouteGoal::Track(track("te_b_t2_3350"));
    let train = set(RouteKind::Train, "te_b_a", goal);
    assert_eq!(simulation.act(ME, &train), Err(Refusal::Occupied));
    let shunting = set(RouteKind::Shunting, "te_b_a", goal);
    assert_eq!(simulation.act(ME, &shunting), Ok(()));
    run(&mut simulation, 10.0);
    assert_eq!(aspect(&simulation, "te_b_a").to_lowercase(), "ms2");
    assert_eq!(simulation.network().state(track("te_b_zwr1")).set, 1);
}

#[test]
fn a_disc_follows_its_signal() {
    let mut simulation = begun();
    // the last signal of the station is one for shunting: a train may be let in as far as that
    assert_eq!(simulation.act(ME, &train_route("te_b_a", "te_b_tm1")), Ok(()));
    run(&mut simulation, 1.0);
    assert_eq!(aspect(&simulation, "te_b_a"), "S5");
    assert_eq!(aspect(&simulation, "te_b_toa"), "Os2");
    let number = simulation.dispatch().routes()[0].number;
    assert_eq!(
        simulation.act(ME, &Action::Route(RouteOrder::Cancel(number))),
        Ok(())
    );
    run(&mut simulation, 1.0);
    assert_eq!(aspect(&simulation, "te_b_a"), "S1");
    assert_eq!(aspect(&simulation, "te_b_toa"), "Os1");
}

#[test]
fn the_routes_of_the_scenery_go_before_ours() {
    let mut simulation = begun();
    assert_eq!(simulation.act(ME, &event("te_a_wyjazd1")), Ok(()));
    run(&mut simulation, 1.0);
    assert_eq!(aspect(&simulation, "te_a_c1"), "S5");
    for from in ["te_a_c1", "te_a_c2"] {
        assert_eq!(
            simulation.act(ME, &train_route(from, "te_b_a")),
            Err(Refusal::RouteTaken),
            "{from}"
        );
    }
    // a train far on the line: the scenery lets nobody after it, though the first part of the line is free
    let mut simulation = begun();
    let engine = "trainset none te_t1_2050 100 0
        node -1 0 OBCY dynamic testowo tek4_mieta tek4 0 nobody 0 0 enddynamic
        endtrainset";
    assert_eq!(simulation.act(ME, &Action::Spawn(engine.into())), Ok(()));
    run(&mut simulation, 1.0);
    let goal = RouteGoal::Track(track("te_t1_0800"));
    let route = set(RouteKind::Train, "te_a_c1", goal);
    assert_eq!(simulation.act(ME, &route), Err(Refusal::HeldByScenery));
}

#[test]
fn an_instructor_has_his_tools() {
    let mut simulation = begun();
    let train = vehicle(&simulation, TRAIN);
    let act = |simulation: &mut Simulation, what| simulation.act(ME, &Action::Instruct(what));
    let signal = |signal| Instruction::TrainSignal {
        vehicle: train,
        signal,
    };
    let shows = |simulation: &Simulation| {
        let driver = simulation.driver(train).expect("somebody drives it");
        (driver.flags.signal_pc6, driver.flags.signal_a1)
    };
    for (which, wanted) in [
        (TrainSignal::Pc6, (true, false)),
        (TrainSignal::A1, (false, true)),
        (TrainSignal::Usual, (false, false)),
    ] {
        assert_eq!(act(&mut simulation, signal(which)), Ok(()));
        assert_eq!(shows(&simulation), wanted, "{which:?}");
    }
    // a wagon has no driver to tell
    let wagon = vehicle(&simulation, "TWE1-0231");
    let command = |vehicle| Instruction::Command {
        vehicle,
        text: "Warning_signal".into(),
        values: [1.0, 1.0],
    };
    assert_eq!(act(&mut simulation, command(wagon)), Err(Refusal::NothingToDo));
    assert_eq!(act(&mut simulation, command(train)), Ok(()));

    let model = content(DRIVE).model_names["te_a_c1"];
    let lamp = |lamp, state| Instruction::Lamp { model, lamp, state };
    assert_eq!(act(&mut simulation, lamp(3, 2)), Ok(()));
    let lamps = simulation.lamps_of(model).expect("it has some");
    assert_eq!(lamps[..5], [0.0, 0.0, 1.0, 2.0, 0.0]);
    assert_eq!(act(&mut simulation, lamp(9, 1)), Err(Refusal::Impossible));
    assert_eq!(act(&mut simulation, lamp(0, 3)), Err(Refusal::Impossible));

    let end = End::Front;
    let repair = Action::RepairCoupler { vehicle: train, end };
    assert_eq!(
        simulation.act(ME, &repair),
        Err(Refusal::NothingToDo),
        "nothing is broken"
    );
}

#[test]
fn a_train_runs_into_an_obstacle_once() {
    let mut simulation = begun();
    let train = vehicle(&simulation, TRAIN);
    assert!(simulation.seat_person(walker_of(ME), train, 1));
    let take = Action::TakeCab {
        vehicle: train,
        cab: 1,
    };
    assert_eq!(simulation.act(ME, &take), Ok(()));
    let start = head(&simulation, train);
    let put = Instruction::Obstacle {
        name: "napęd".into(),
        model: MODEL.into(),
        position: start + DVec3::new(0.3, 0.0, 40.0),
    };
    assert_eq!(simulation.act(ME, &Action::Instruct(put)), Ok(()));
    let obstacle = simulation.dispatch().obstacles()[0].clone();
    assert!(obstacle.place(&content(DRIVE).files).is_some(), "it can be drawn");
    let mut hits = Vec::new();
    for _ in 0..800 {
        simulation.push_train(train, 10.0);
        simulation.step();
        let told = simulation.take_happenings().into_iter();
        hits.extend(told.filter_map(|happening| match happening {
            Happening::ObstacleHit { obstacle, vehicle } => Some((obstacle, vehicle)),
            _ => None,
        }));
    }
    assert!(head(&simulation, train).z > start.z + 45.0, "it came past");
    assert_eq!(hits, [(obstacle.number, train)]);
    assert!(simulation.dispatch().obstacles()[0].hit);
}

#[cfg(feature = "net")]
#[test]
fn a_dispatcher_of_a_session_sets_routes_for_all() {
    use play::{Play, is_playing};
    use rsz_net::roles::Role;
    use rsz_net::virtual_net::LineQuality;

    let mut play = Play::on(DRIVE, &[]);
    let first = play.join(LineQuality::GOOD);
    assert!(play.run_until(40.0, is_playing(first)));
    let me = play.player(first);
    let goal = RouteGoal::Track(track("te_t1_3330"));
    let route = set(RouteKind::Train, "te_b_a", goal);
    let order = |play: &mut Play, action: &Action| {
        let session = &mut play.net.clients[first].session;
        play.clients[first].order(session, action)
    };
    play.net.host.set_role(me, Role::Driver);
    play.run(1.0);
    assert_eq!(order(&mut play, &route), Err(Refusal::NotAllowed));
    play.net.host.set_role(me, Role::Dispatcher);
    play.run(1.0);
    assert_eq!(order(&mut play, &route), Ok(()));
    let is_set = |simulation: &Simulation| {
        let route = simulation.dispatch().routes().first();
        route.is_some_and(|route| route.stage == Stage::Set) && aspect(simulation, "te_b_a") == "S5"
    };
    assert!(play.run_until(10.0, |play| is_set(&play.simulation) && is_set(play.of(first))));
    assert_eq!(
        of_routes(play.clients[first].take_happenings()),
        [RouteNews::Locked, RouteNews::Cleared]
    );

    // the tools of an instructor are for who leads, not even for a moderator
    let put = Action::Instruct(Instruction::Obstacle {
        name: "napęd".into(),
        model: MODEL.into(),
        position: DVec3::new(0.0, 0.2, 200.0),
    });
    play.net.host.set_role(me, Role::Moderator);
    play.run(1.0);
    assert_eq!(order(&mut play, &put), Err(Refusal::NotAllowed));
    assert_eq!(play.simulation.act(PlayerId(0), &put), Ok(()));

    // who comes later is told of all of it
    let late = play.join(LineQuality::BAD);
    assert!(play.run_until(40.0, is_playing(late)));
    let same = |play: &Play| {
        let own = play.simulation.dispatch();
        [first, late].iter().all(|index| {
            let other = play.of(*index).dispatch();
            other.routes() == own.routes() && other.obstacles() == own.obstacles()
        })
    };
    assert!(play.run_until(10.0, same), "{:?}", play.of(late).dispatch());
    assert_eq!(play.of(late).dispatch().obstacles().len(), 1);

    let number = play.simulation.dispatch().routes()[0].number;
    let cancel = Action::Route(RouteOrder::Cancel(number));
    assert_eq!(order(&mut play, &cancel), Ok(()));
    assert!(play.run_until(10.0, |play| {
        same(play) && play.simulation.dispatch().routes().is_empty()
    }));
}

/// Sceneries of the installation with stations written in different ways.
const INSTALLED: &str = "tomaszewo_eie1401.scn,l053_poranek.scn,calkowo_osobowy.scn,baltyk_km.scn,drawinowo.scn,linia61_osobowy1.scn,wrzosy_eie2620.scn";

#[test]
#[ignore = "needs a MaSzyna installation"]
fn signals_of_installed_sceneries_are_understood() {
    let Some(folder) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts");
    let named = std::env::var("RSZ_SCENERY").unwrap_or_else(|_| INSTALLED.into());
    for scenery in named.split(',') {
        if !folder.join("scenery").join(scenery).exists() {
            println!("{scenery}: not installed");
            continue;
        }
        let wish = Wish {
            scenery: scenery.into(),
            ground: GroundDetail::None,
            vehicle_models: false,
            ..Wish::default()
        };
        let content = Content::load(files.clone(), &wish, &Watch::new()).expect("it can be read");
        let before = Instant::now();
        let signals = content.signals();
        let took = before.elapsed();
        report(scenery, signals, took.as_secs_f64());
        missed(&content);
    }
}

fn report(scenery: &str, signals: &Signals, seconds: f64) {
    let all = signals.all();
    let mut doubts: BTreeMap<String, usize> = BTreeMap::new();
    let mut examples: BTreeMap<String, &str> = BTreeMap::new();
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut nowhere = 0;
    for (own, signal) in all.iter().enumerate() {
        *kinds.entry(format!("{:?}", signal.head.kind)).or_default() += 1;
        for doubt in &signal.doubts {
            let doubt = format!("{doubt:?}");
            let kind = doubt.split(['(', ' ', '{']).next().unwrap_or_default().to_owned();
            examples.entry(kind.clone()).or_insert(&signal.name);
            *doubts.entry(kind).or_default() += 1;
        }
        nowhere += usize::from(signals.place(own).is_none());
    }
    let understood = all.iter().filter(|signal| signal.is_understood()).count();

    let sure = all.iter().filter(|signal| signal.doubts.is_empty()).count();
    println!(
        "{scenery}: {understood} of {} signals understood, {sure} without any doubt, {nowhere} without a place, {} routes of its own, {seconds:.2} s\n  \
         kinds {kinds:?}\n  doubts {doubts:?}, for example {examples:?}",
        all.len(),
        signals.scenery_routes().len(),
    );
}

/// The cells drivers read a signal from by the events of the tracks, whatever those are called, and which of them no signal was found for:
/// the finder can't count what it has overlooked.
fn missed(content: &Arc<Content>) {
    let simulation = Simulation::new(content, Rules::default());
    let (program, network) = (&content.program, &content.network);
    let mut cells = BTreeSet::new();
    for track in (0..network.tracks().len()).map(TrackId::from) {
        for passage in [Passage::ByStart, Passage::ByEnd] {
            for driven in [true, false] {
                for first in program.track_events(track, passage, driven) {
                    let chain = std::iter::successors(Some(*first), |event| program.next_of_name(*event));
                    cells.extend(chain.take(64).filter_map(|event| cell_read_at(program, event)));
                }
            }
        }
    }
    let speaks = |cell: &MemCellId| {
        let contents = simulation.events().cell(*cell);
        contents.is_some_and(|cell| Indication::of_cell(&cell.text, cell.values).is_some())
    };
    cells.retain(speaks);
    let read = cells.len();
    cells.retain(|cell| content.signals().of_cell(*cell).is_none());
    let names = cells.iter().filter_map(|cell| program.cell_name(*cell));
    let names: Vec<String> = names.map(ToString::to_string).collect();
    let step = (names.len() / 12).max(1);
    let some: Vec<&String> = names.iter().step_by(step).collect();
    println!(
        "  of {read} cells read at the tracks {} belong to no signal found ({} named), such as {some:?}",
        cells.len(),
        names.len()
    );
}
