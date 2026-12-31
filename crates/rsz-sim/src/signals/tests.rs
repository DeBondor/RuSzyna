// SPDX-License-Identifier: MPL-2.0
//! Signals, ways and routes in a station of a few lines, without any train. Trains go through routes in `tests/signals.rs`.

use std::sync::{Arc, OnceLock};

use proptest::prelude::*;
use rsz_core::PlayerId;
use rsz_vfs::{Layer, LayerSource, Vfs};

use super::*;
use crate::action::{Action, Refusal};
use crate::happening::Happening;
use crate::load::ground::GroundDetail;
use crate::load::{Content, Watch, Wish};
use crate::rules::Rules;
use crate::save::Saved;

/// A main signal of five lamps as the templates of the sceneries write it.
fn signal(name: &str, x: f64, z: f64) -> String {
    let aspects = [
        ("s1", "0 0 1 0 0", "SetVelocity 0 0"),
        ("s2", "1 0 0 0 0", "SetVelocity -1 -1"),
        ("s5", "0 1 0 0 0", "SetVelocity -1 0"),
        ("s10", "1 0 0 1 0", "SetVelocity 40 -1"),
        ("s13", "0 1 0 1 0", "SetVelocity 40 0"),
        ("ms2", "0 0 0 0 1", "ShuntVelocity 40 0"),
    ];
    let aspects = aspects.map(|(alias, lamps, command)| {
        format!(
            "event {name}_{alias} multiple 0 none {name}_{alias}_l {name}_{alias}_v endevent
            event {name}_{alias}_l lights 0 {name} {lamps} endevent
            event {name}_{alias}_v updatevalues 0 {name}_sem {command} endevent\n"
        )
    });
    format!(
        "node -1 0 {name} model {x} 0 {z} 0 semafor.t3d none lights 0 0 1 0 0 endmodel
        node -1 0 {name}_sem memcell {x} 0 {z} SetVelocity 0 0 none endmemcell
        event {name}_info getvalues 0 {name}_sem endevent\n{}",
        aspects.concat()
    )
}

/// A straight track, with what follows its geometry.
fn track(name: &str, from: [f64; 2], to: [f64; 2], more: &str) -> String {
    format!(
        "node -1 0 {name} track normal 100 1.435 0.15 25 20 0 flat unvis
        {} 0 {} 0 0 0 0 0 0 0 {} 0 {} 0 0 {more} endtrack\n",
        from[0], from[1], to[0], to[1]
    )
}

/// ```text
///         st_a             /-- t2 --- st_b2
/// t0 ----------|-- sw ----<
///                          \-- t1 --- st_b1 |---- t3 ------
///                                              st_c (the other way)
/// ```
fn scenery() -> String {
    let mut text = String::new();
    text += &track("t0", [0.0, 0.0], [0.0, 100.0], "event2 st_a_info");
    text += "node -1 0 sw track switch 33.23 1.435 0.15 25 20 0 flat unvis
        0 0 100 0 0 0 0 0 0 0 0 0 133.23 0 0
        0 0 100 0 0 0 11.07 -1.2223 0 -11 1.8349 0 133.1295 0 300 endtrack\n";
    text += &track("t1", [0.0, 133.23], [0.0, 333.0], "event2 st_b1_info");
    text += &track("t2", [1.8349, 133.1295], [12.0, 333.0], "event2 st_b2_info");
    text += &track("t3", [0.0, 333.0], [0.0, 533.0], "event1 st_c_info");
    for (name, x, z) in [
        ("st_a", -3.0, 100.0),
        ("st_b1", -3.0, 333.0),
        ("st_b2", 15.0, 333.0),
        ("st_c", 3.0, 433.0),
    ] {
        text += &signal(name, x, z);
    }
    text += "event sw_p switch 0 sw 0 endevent
        event sw_m switch 0 sw 1 endevent
        event aside multiple 0 none sw_m st_a_s13 endevent
        node -1 0 __dispatch.route memcell 0 0 0 none 0 0 none endmemcell
        event asks updatevalues 0 __dispatch.route train:st_a:st_b1 0 0 endevent
        node -1 0 held memcell 0 0 0 none 0 0 none endmemcell
        event hold updatevalues 0 held none 0 1 endevent
        event entry multiple 0 held sw_p st_c_s2 condition memcompare * * 0 endevent\n";
    text
}

fn content() -> &'static Arc<Content> {
    static CONTENT: OnceLock<Arc<Content>> = OnceLock::new();
    CONTENT.get_or_init(|| {
        let folder = tempfile::tempdir().expect("a folder for tests");
        std::fs::create_dir_all(folder.path().join("scenery")).expect("it can be made");
        std::fs::write(folder.path().join("scenery/made.scn"), scenery()).expect("it can be written");
        let layer = Layer::scan(LayerSource::installation(folder.path())).expect("it was just written");
        let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts");
        let wish = Wish {
            scenery: "made.scn".into(),
            ground: GroundDetail::None,
            vehicle_models: false,
            ..Wish::default()
        };
        Content::load(files, &wish, &Watch::new()).expect("it can be read")
    })
}

fn made() -> Simulation {
    let mut simulation = Simulation::new(content(), Rules::default());
    stand_at_points(&mut simulation);
    simulation.step();
    simulation.take_happenings();
    simulation
}

const ME: PlayerId = PlayerId(0);

/// Nobody holds a person up in a world without ground, so they are put there anew when something is to be worked by hand.
fn stand_at_points(simulation: &mut Simulation) {
    simulation.enter_alone("Dispatcher", DVec3::new(1.5, 0.0, 100.0), 0.0);
}

fn own(name: &str) -> usize {
    content()
        .signals()
        .find(name)
        .unwrap_or_else(|| panic!("there is no signal {name}"))
}

fn cell(name: &str) -> MemCellId {
    content().signals().all()[own(name)]
        .cell
        .expect("drivers read it")
}

fn track_of(name: &str) -> TrackId {
    content()
        .network
        .find(name)
        .unwrap_or_else(|| panic!("there is no track {name}"))
}

fn event(name: &str) -> EventId {
    content()
        .program
        .event(name)
        .unwrap_or_else(|| panic!("there is no event {name}"))
}

fn to(name: &str) -> RouteGoal {
    RouteGoal::Signal(cell(name))
}

fn order(simulation: &mut Simulation, from: &str, goal: RouteGoal) -> Result<(), Refusal> {
    let set = RouteOrder::Set {
        kind: RouteKind::Train,
        from: cell(from),
        to: goal,
        via: None,
    };
    simulation.act(ME, &Action::Route(set))
}

fn aspect(simulation: &Simulation, name: &str) -> String {
    let shown = simulation.signal_shown(own(name)).expect("it tells something");
    shown
        .aspect
        .map_or_else(String::new, |aspect| aspect.name.to_string())
}

fn run(simulation: &mut Simulation, seconds: f64) {
    for _ in 0..(seconds / crate::FRAME).round() as u64 {
        simulation.step();
    }
}

fn news(simulation: &mut Simulation) -> Vec<RouteNews> {
    let told = simulation.take_happenings().into_iter();
    told.filter_map(|happening| match happening {
        Happening::Route { news, .. } => Some(news),
        _ => None,
    })
    .collect()
}

#[test]
fn signals_stand_where_the_events_of_the_tracks_read_them() {
    let signals = content().signals();
    assert_eq!(signals.all().len(), 4);
    for (name, track, distance, forwards) in [
        ("st_a", "t0", 100.0, true),
        ("st_b1", "t1", 199.77, true),
        ("st_c", "t3", 100.0, false),
    ] {
        let place = signals.place(own(name)).expect("it stands somewhere");
        assert_eq!(
            (place.track, place.forwards),
            (track_of(track), forwards),
            "{name}"
        );
        assert!(
            (place.distance - distance).abs() < 0.05,
            "{name}: {}",
            place.distance
        );
        assert!(signals.all()[own(name)].is_understood(), "{name}");
    }
    let sw = track_of("sw");
    assert_eq!(signals.switch_event(sw, 0), Some(event("sw_p")));
    assert_eq!(signals.switch_event(sw, 1), Some(event("sw_m")));
}

#[test]
fn a_way_goes_over_the_switches_as_they_have_to_be_set() {
    let simulation = made();
    let way = |from: &str, goal, via: Option<&str>| {
        let via = via.map(track_of);
        simulation.way_between(RouteKind::Train, cell(from), goal, via)
    };
    let sw = track_of("sw");
    let straight = way("st_a", to("st_b1"), None).expect("there is a way");
    assert_eq!(straight.switches().collect::<Vec<_>>(), [(sw, 0)]);
    assert!((straight.length() - 233.0).abs() < 0.1, "{}", straight.length());
    let aside = way("st_a", to("st_b2"), None).expect("there is a way");
    assert_eq!(
        (aside.turns(), aside.switches().collect::<Vec<_>>()),
        (1, vec![(sw, 1)])
    );
    // over two signals, cut at the one between
    let far = way("st_a", RouteGoal::Track(track_of("t3")), None).expect("there is a way");
    assert_eq!(far.legs.len(), 2);
    assert_eq!(
        (far.legs[0].to, far.legs[1].from),
        (Some(own("st_b1")), own("st_b1"))
    );
    // against the way of the trains, onto a track which isn't on it, and from the other end of the switch
    assert_eq!(way("st_b1", to("st_c"), None), Err(Refusal::NoWay));
    assert_eq!(way("st_a", to("st_b1"), Some("t2")), Err(Refusal::NoWay));
    let back = way("st_c", RouteGoal::Track(track_of("t0")), None).expect("there is a way");
    assert_eq!(back.switches().collect::<Vec<_>>(), [(sw, 0)]);
    assert_eq!(back.legs.len(), 1, "signals for the other way don't cut it");
}

#[test]
fn a_route_throws_and_locks_its_switch_clears_its_signal_and_can_be_taken_back() {
    let mut simulation = made();
    let sw = track_of("sw");
    let lies = |simulation: &Simulation| simulation.network().state(sw).set;
    assert_eq!(
        (lies(&simulation), aspect(&simulation, "st_a").as_str()),
        (0, "S1")
    );
    assert_eq!(order(&mut simulation, "st_a", to("st_b2")), Ok(()));
    assert_eq!(simulation.dispatch().routes()[0].stage, Stage::Throwing);
    run(&mut simulation, 10.0);
    // the next one says stop, and the switch leads aside
    assert_eq!(
        (lies(&simulation), aspect(&simulation, "st_a").as_str()),
        (1, "S13")
    );
    assert_eq!(simulation.dispatch().routes()[0].stage, Stage::Set);
    assert_eq!(news(&mut simulation), [RouteNews::Locked, RouteNews::Cleared]);

    // nobody else gets the switch: by hand, by an event, or for another route
    let by_hand = Action::Switch { track: sw, path: 0 };
    stand_at_points(&mut simulation);
    assert_eq!(simulation.act(ME, &by_hand), Err(Refusal::Locked));
    assert_eq!(
        simulation.act(ME, &Action::Event(event("sw_p"))),
        Err(Refusal::Locked)
    );
    assert_eq!(
        simulation.act(ME, &Action::Event(event("sw_m"))),
        Ok(()),
        "it lies so"
    );
    let across = RouteGoal::Track(track_of("t0"));
    assert_eq!(order(&mut simulation, "st_c", across), Err(Refusal::RouteTaken));
    assert_eq!(
        order(&mut simulation, "st_a", to("st_b1")),
        Err(Refusal::RouteTaken)
    );

    let number = simulation.dispatch().routes()[0].number;
    let cancel = Action::Route(RouteOrder::Cancel(number));
    assert_eq!(simulation.act(ME, &cancel), Ok(()));
    run(&mut simulation, 1.0);
    assert_eq!(aspect(&simulation, "st_a"), "S1");
    assert!(simulation.dispatch().is_empty());
    assert_eq!(news(&mut simulation), [RouteNews::Over]);
    assert_eq!(simulation.act(ME, &cancel), Err(Refusal::NoSuchThing));
    stand_at_points(&mut simulation);
    assert_eq!(simulation.act(ME, &by_hand), Ok(()));
}

#[test]
fn a_signal_follows_the_next_one_of_the_way() {
    let mut simulation = made();
    assert_eq!(order(&mut simulation, "st_a", to("st_b1")), Ok(()));
    run(&mut simulation, 10.0);
    assert_eq!(aspect(&simulation, "st_a"), "S5", "the next one says stop");
    assert_eq!(
        order(&mut simulation, "st_b1", RouteGoal::Track(track_of("t3"))),
        Ok(())
    );
    run(&mut simulation, 1.0);
    assert_eq!(aspect(&simulation, "st_a"), "S2", "the next one lets trains on");
}

#[test]
fn the_events_of_the_scenery_win() {
    let mut simulation = made();
    assert_eq!(order(&mut simulation, "st_a", to("st_b1")), Ok(()));
    run(&mut simulation, 10.0);
    news(&mut simulation);
    simulation
        .events
        .launch(&mut simulation.rail, event("sw_m"), None);
    run(&mut simulation, 1.0);
    assert_eq!(news(&mut simulation), [RouteNews::Broken]);
    assert_eq!(aspect(&simulation, "st_a"), "S1");

    // a route the scenery has set itself takes its tracks from ours
    let mut simulation = made();
    assert_eq!(simulation.act(ME, &Action::Event(event("aside"))), Ok(()));
    run(&mut simulation, 10.0);
    assert_eq!(aspect(&simulation, "st_a"), "S13");
    assert_eq!(
        order(&mut simulation, "st_a", to("st_b1")),
        Err(Refusal::RouteTaken)
    );
    let across = RouteGoal::Track(track_of("t0"));
    assert_eq!(order(&mut simulation, "st_c", across), Err(Refusal::RouteTaken));

    // and its conditions hold for ours, where it has the same route
    let mut simulation = made();
    assert_eq!(simulation.act(ME, &Action::Event(event("hold"))), Ok(()));
    run(&mut simulation, 0.1);
    assert_eq!(
        order(&mut simulation, "st_c", across),
        Err(Refusal::HeldByScenery)
    );
}

#[test]
fn a_scenery_asks_for_routes_by_its_cell() {
    let mut simulation = made();
    let asking = content().program.cell(ASKING_CELL).expect("the cell");
    let answer = |simulation: &Simulation| {
        let cell = simulation.events().cell(asking).expect("the cell");
        cell.text.to_lowercase()
    };
    let ask = |simulation: &mut Simulation, text: &str| {
        let text = rsz_scenery::Name::from(text);
        simulation.events.write_cell(asking, Some(&text), [None, None]);
        run(simulation, 0.1);
    };
    assert_eq!(simulation.act(ME, &Action::Event(event("asks"))), Ok(()));
    run(&mut simulation, 0.1);
    assert_eq!(answer(&simulation), "done");
    assert_eq!(simulation.dispatch().routes().len(), 1);
    ask(&mut simulation, "train:st_c:t0");
    assert!(
        answer(&simulation).starts_with("refused:"),
        "{}",
        answer(&simulation)
    );
    ask(&mut simulation, "back:st_a");
    assert_eq!(answer(&simulation), "done");
    assert!(simulation.dispatch().is_empty());
    ask(&mut simulation, "shunt:st_a:st_b2");
    assert_eq!(answer(&simulation), "done");
    run(&mut simulation, 10.0);
    assert_eq!(aspect(&simulation, "st_a").to_lowercase(), "ms2");
}

#[test]
fn a_route_is_saved_and_goes_on_alike() {
    let mut simulation = made();
    assert_eq!(order(&mut simulation, "st_a", to("st_b2")), Ok(()));
    simulation.step();
    let bytes = simulation.save().expect("saved").to_bytes().expect("written");
    let saved = Saved::from_bytes(&bytes).expect("read");
    let mut again = Simulation::restore(content(), &saved).expect("gone on from");
    assert_eq!(again.dispatch(), simulation.dispatch());
    for _ in 0..1000 {
        simulation.step();
        again.step();
    }
    assert_eq!(simulation.dispatch().routes()[0].stage, Stage::Set);
    assert_eq!(again.dispatch(), simulation.dispatch());
    let write = |simulation: &mut Simulation| simulation.save().expect("saved").to_bytes().expect("written");
    assert!(write(&mut again) == write(&mut simulation), "they went apart");
}

#[test]
fn what_makes_no_sense_isnt_taken_from_a_file_or_the_line() {
    let mut simulation = made();
    assert_eq!(order(&mut simulation, "st_a", to("st_b1")), Ok(()));
    let content = content();
    let is_sound = |dispatch: &Dispatch| dispatch.sound(&content.network, &content.program).is_some();
    let good = simulation.dispatch().clone();
    assert!(is_sound(&good));
    let wrongs: [fn(&mut SetRoute); 5] = [
        |route| route.elements[0].track = TrackId(9999),
        |route| route.elements[0].path = 7,
        |route| route.elements[0].to = f64::NAN,
        |route| route.from = MemCellId(9999),
        |route| route.to = Some(MemCellId(9999)),
    ];
    for wrong in wrongs {
        let mut bad = good.clone();
        wrong(&mut bad.routes[0]);
        assert!(!is_sound(&bad), "{bad:?}");
    }
    let mut far = good.clone();
    far.routes[0].let_go = usize::MAX;
    assert!(is_sound(&far) && far.routes()[0].locked().is_empty());
}

#[test]
fn obstacles_are_put_down_and_taken_away() {
    let mut simulation = made();
    let put = |model: &str, position| {
        Action::Instruct(Instruction::Obstacle {
            name: "drzewo".into(),
            model: model.into(),
            position,
        })
    };
    let model = "node -1 0 none model 0 0 0 0 drzewo.t3d none endmodel";
    let at = DVec3::new(0.0, 0.0, 50.0);
    assert_eq!(simulation.act(ME, &put(model, at)), Ok(()));
    let obstacle = simulation.dispatch().obstacles()[0].clone();
    assert_eq!((obstacle.position, obstacle.hit), (at, false));
    assert_eq!(simulation.act(ME, &put("node", at)), Err(Refusal::Impossible));
    assert_eq!(
        simulation.act(ME, &put(&format!("{model} {model}"), at)),
        Err(Refusal::Impossible)
    );
    assert_eq!(
        simulation.act(ME, &put(model, DVec3::NAN)),
        Err(Refusal::Impossible)
    );
    let clear = Action::Instruct(Instruction::Clear(obstacle.number));
    assert_eq!(simulation.act(ME, &clear), Ok(()));
    assert_eq!(simulation.act(ME, &clear), Err(Refusal::NoSuchThing));
}

#[test]
fn the_file_of_obstacles_is_read() {
    let kinds = obstacle_bank("Drzewo:node -1 0 none model 0 0 0 0 a.t3d none endmodel\r\nbez modelu\n");
    assert_eq!(kinds.len(), 1);
    assert_eq!(kinds[0].0, "Drzewo");
    assert_eq!(
        [0.0, 1.0, 2.0, -1.0].map(next_lamp_state),
        [Some(1), Some(2), Some(0), None]
    );
}

fn number() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), -1e9..1e9_f64]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn whatever_a_scenery_asks_for_is_answered(
        texts in prop::collection::vec("(train|shunt|back):(st_a|st_c|t0|x)?(:(st_b1|st_b2|t0|t3|:))?|\\PC{0,20}", 1..6)
    ) {
        let mut simulation = made();
        let asking = content().program.cell(ASKING_CELL).expect("the cell");
        for text in texts {
            let text = rsz_scenery::Name::from(text);
            simulation.events.write_cell(asking, Some(&text), [None, None]);
            simulation.step();
        }
        prop_assert!(simulation.dispatch().routes().len() <= 4);
    }

    #[test]
    fn whatever_an_instructor_sends_does_no_harm(
        model in "(node -1 0 none model 0 0 0 0 a.t3d none endmodel)?\\PC{0,40}",
        x in number(), id in 0..20_u32, lamp: u8, state: u8,
    ) {
        let mut simulation = made();
        let orders = [
            Instruction::Obstacle { name: model.clone(), model: model.clone(), position: DVec3::new(x, 0.0, x) },
            Instruction::Lamp { model: InstanceId(id), lamp, state },
            Instruction::Command { vehicle: VehicleId(id), text: model, values: [x, x] },
            Instruction::TrainSignal { vehicle: VehicleId(id), signal: TrainSignal::Pc6 },
            Instruction::Clear(id),
        ];
        for order in orders {
            let _ = simulation.act(ME, &Action::Instruct(order));
        }
        simulation.step();
        for obstacle in simulation.dispatch().obstacles() {
            prop_assert!(obstacle.is_sound());
        }
    }
}
