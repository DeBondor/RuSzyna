// SPDX-License-Identifier: MPL-2.0
//! What of the world is everybody's in a session, on a small line made up here: the climates of its scenery, its clock, and the debug
//! mode of who leads. And who comes to another cab by a key, believed by the host.
#![cfg(feature = "net")]

mod common;
#[path = "common/play.rs"]
mod play;

use std::path::Path;
use std::sync::Arc;

use play::{Play, is_playing};
use rsz_core::{PlayerId, VehicleId};
use rsz_input::{Command, Phase};
use rsz_net::roles::Role;
use rsz_net::virtual_net::LineQuality;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::net::parcel::{ASKING, ToHost, write};
use rsz_sim::{Action, Refusal, Rules, Simulation, walker_of};
use rsz_vfs::{Layer, LayerSource, Vfs};
use rsz_weather::{Choice, Date};

const LINE: &str = "//$g PUWG1992 571000 244000
time 10:20 6:00 19:30 endtime
node -1 0 line track normal 2000 1.435 0.25 25 20 0 flat unvis
  0 0 0 0  0 0 0  0 0 0  0 0 2000 0  0
endtrack
node -1 0 ground triangles grass
  -50 0 -50 0 1 0 0 0 end
  50 0 -50 0 1 0 0 0 end
  50 0 500 0 1 0 0 0
endtri
node -1 0 ground triangles grass
  -50 0 -50 0 1 0 0 0 end
  50 0 500 0 1 0 0 0 end
  -50 0 500 0 1 0 0 0
endtri
FirstInit
trainset none line 100 0
node -1 0 FIRST dynamic made none engine 0 nobody 3 0 enddynamic
endtrainset
";
/// One station, warmer than any of the built-in ones.
const CLIMATE: &str = "station Tutaj 50.0 20.0 200\nmonth 6 28 34 40 1 0 0 0 0 0 0 0\n";
const HOST: PlayerId = PlayerId(0);

fn begin(name: &str, wish: Wish) -> Play {
    begin_on(name, wish, LINE)
}

fn begin_on(name: &str, wish: Wish, line: &str) -> Play {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("session-world-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    let engine =
        include_str!("../../rsz-physics/src/diesel/fixtures/diesel_shunter.fiz").replace("L=6.94", "L=14.0");
    for (file, text) in [
        ("dynamic/made/engine.fiz", engine.as_str()),
        (
            "dynamic/made/engine.mmd",
            include_str!("fixtures/script/engine.mmd"),
        ),
        (
            "dynamic/made/engine.t3d",
            include_str!("fixtures/script/engine.t3d"),
        ),
        (
            "dynamic/made/engine.walk.toml",
            include_str!("fixtures/script/engine.walk.toml"),
        ),
        ("climate/stations.txt", CLIMATE),
        ("scenery/line.scn", line),
    ] {
        let path = root.join(file);
        std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder for tests");
        std::fs::write(path, text).expect("it can be written");
    }
    let layer = Layer::scan(LayerSource::installation(root)).expect("it was just written");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer");
    let wish = Wish {
        scenery: "line.scn".into(),
        seed: 7,
        ground: GroundDetail::Walk,
        vehicle_models: false,
        ..wish
    };
    let content = Content::load(files, &wish, &Watch::new()).expect("it can be read");
    Play::with(content, &wish, &[])
}

fn clock(simulation: &Simulation) -> (u8, u8) {
    let time = simulation.sky().time();
    (time.hour, time.minute)
}

fn engine(simulation: &Simulation) -> VehicleId {
    common::vehicle(simulation, "FIRST")
}

fn debug(play: &mut Play, on: bool) {
    let mut rules = play.simulation.rules().clone();
    rules.physics.debug = on;
    play.host
        .set_rules(&mut play.simulation, &mut play.net.host, rules);
}

fn of_host(play: &mut Play, action: &Action) -> Result<(), Refusal> {
    play.host.act(&mut play.simulation, &mut play.net.host, action)
}

#[test]
fn the_climates_of_the_scenery_are_those_of_the_session() {
    let mut play = begin("climates", Wish::default());
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(index)));
    for simulation in [&play.simulation, play.of(index)] {
        let world = simulation.sky().world();
        assert_eq!(world.stations().list().len(), 1);
        assert!(
            (world.temperature() - 31.0).abs() < 1.0,
            "{}",
            world.temperature()
        );
    }
}

#[test]
fn a_guest_who_may_moves_the_clock_of_all_on() {
    let mut play = begin("clock", Wish::default());
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let jump = Action::cab(Command::TimeJumpLarge, Phase::Press);
    assert_eq!(
        play.act(index, &jump),
        Err(Refusal::NothingToDo),
        "not in the debug mode"
    );
    debug(&mut play, true);
    let guest = play.player(index);
    play.net.host.set_role(guest, Role::Moderator);
    let follows = |play: &Play| play.of(index).rules().physics.debug;
    assert!(play.run_until(5.0, follows));
    play.run(1.0);

    let all = |play: &Play| [clock(&play.simulation), clock(play.of(index))];
    assert_eq!(all(&play), [(10, 20); 2]);
    assert_eq!(play.act(index, &jump), Ok(()));
    assert!(
        play.run_until(5.0, |play| all(play) == [(10, 40); 2]),
        "{:?}",
        all(&play)
    );

    // also from the place beside a driver, whose machine only works the controls of the cab
    let first = engine(&play.simulation);
    play.take(index, first, 1);
    assert!(play.net.clients[index].session.open_train(true));
    play.run(1.0);
    assert!(play.simulation.seat_person(walker_of(HOST), first, 1));
    play.run(0.5);
    let sit = Action::TakeCab {
        vehicle: first,
        cab: 1,
    };
    assert_eq!(of_host(&mut play, &sit), Ok(()));
    let beside = |play: &Play| play.simulation.desks().of_player(HOST) == Some(first);
    assert!(play.run_until(5.0, beside));
    assert_eq!(of_host(&mut play, &jump), Ok(()));
    assert!(
        play.run_until(5.0, |play| all(play) == [(11, 0); 2]),
        "{:?}",
        all(&play)
    );

    // and who may not change the weather leaves the clock alone
    play.net.host.set_role(guest, Role::Driver);
    play.run(1.0);
    assert_eq!(play.act(index, &jump), Err(Refusal::NotAllowed));
}

#[test]
fn the_clock_stays_that_of_now_for_the_host_and_the_guests() {
    let today = Date {
        year: 2026,
        month: 12,
        day: 24,
    };
    let wish = Wish {
        weather: Some(Choice::Live),
        now: Some((today, 72_345.0)),
        ..Wish::default()
    };
    let mut play = begin("locked", wish);
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(index)));
    let guest = play.player(index);
    play.net.host.set_role(guest, Role::Moderator);
    play.run(1.0);
    let early = rsz_weather::Command::Clock {
        date: today,
        seconds: 0.0,
    };
    let set = Action::Weather(Box::new(early.clone()));
    assert_eq!(of_host(&mut play, &set), Err(Refusal::Locked));
    assert_eq!(play.act(index, &set), Err(Refusal::Locked));
    // the host doesn't take the word of the other machine for it
    assert!(
        play.net.clients[index]
            .session
            .change(rsz_net::message::WorldChange::Weather(early))
    );
    play.run(2.0);
    for simulation in [&play.simulation, play.of(index)] {
        assert_eq!(clock(simulation).0, 20);
    }
    // unless who leads lets it go its own way
    play.simulation.set_clock_free(true);
    assert_eq!(of_host(&mut play, &set), Ok(()));
    assert!(play.run_until(5.0, |play| clock(play.of(index)).0 == 0));
}

/// Three things to click, each of which counts its clicks: 900 m from the train, 1600 m from it, and one which isn't to be clicked.
const BELLS: &str = "node -1 0 near model 20 0 1000 0 made/engine.t3d none endmodel
node -1 0 near eventlauncher 20 0 1000 5 none 0 near_rings end
node -1 0 near_count memcell 20 0 1000 none 0 0 none endmemcell
event near_rings addvalues 0 near_count * 1 0 endevent
node -1 0 far model 20 0 1700 0 made/engine.t3d none endmodel
node -1 0 far eventlauncher 20 0 1700 5 none 0 far_rings end
node -1 0 far_count memcell 20 0 1700 none 0 0 none endmemcell
event far_rings addvalues 0 far_count * 1 0 endevent
FirstInit
";

#[test]
fn a_guest_clicks_from_afar_what_somebody_could_see() {
    let mut play = begin_on("bells", Wish::default(), &LINE.replace("FirstInit\n", BELLS));
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, is_playing(index)));
    let count = |play: &Play, name: &str| {
        let events = play.simulation.events();
        let cell = events.program().cell(name).expect("it is there");
        events.cell(cell).expect("it is there").values[0]
    };
    let click = |play: &Play, name: &str| {
        let model = play.simulation.events().program().model(name);
        Action::Click {
            model: model.expect("it is there"),
            shift: false,
        }
    };
    // with the hands it is too far; from a camera outside it isn't
    let near = click(&play, "near");
    assert_eq!(play.act(index, &near), Err(Refusal::TooFar));
    let order = |play: &mut Play, action: &Action| {
        let session = &mut play.net.clients[index].session;
        play.clients[index].order(session, action)
    };
    assert_eq!(order(&mut play, &near), Ok(()));
    assert!(play.run_until(5.0, |play| count(play, "near_count") == 1.0));
    play.run(1.0);
    assert_eq!(count(&play, "near_count"), 1.0, "once");
    // nobody and nothing is where a camera could see the other one from
    let far = click(&play, "far");
    assert_eq!(order(&mut play, &far), Err(Refusal::TooFar));
    // a machine which asks all the same isn't heard
    let Action::Click { model, .. } = far else {
        panic!()
    };
    let asked = write(&ToHost::ClickFromAfar(model, false));
    play.net.clients[index].session.tell(ASKING, asked);
    play.run(1.0);
    assert_eq!(count(&play, "far_count"), 0.0);
}

#[test]
fn a_guest_who_changes_the_cab_by_a_key_is_believed() {
    let mut play = begin("cabs", Wish::default());
    let index = play.join(LineQuality::BAD);
    assert!(play.run_until(20.0, is_playing(index)));
    let first = engine(&play.simulation);
    play.take(index, first, 1);
    play.clients[index].take_placed();
    let me = play.player(index);
    let seat = |simulation: &Simulation| {
        let walker = simulation.folk().walker(walker_of(me)).expect("they are there");
        (walker.frame, walker.position, walker.state().posture)
    };
    let before = seat(&play.simulation);
    for (command, cab) in [(Command::CabChangeBackward, 2), (Command::CabChangeForward, 1)] {
        for phase in [Phase::Press, Phase::Release] {
            assert_eq!(play.act(index, &Action::cab(command, phase)), Ok(()));
        }
        // the game puts them there, as its running world does, in the step in which it is told
        let mut moved = Vec::new();
        for _ in 0..50 {
            play.step();
            let own = play.clients[index].simulation_mut().expect("it plays");
            moved = own.desks_mut().take_moved();
            if !moved.is_empty() {
                break;
            }
        }
        assert_eq!(moved.len(), 1, "{moved:?}");
        assert_eq!(
            (moved[0].player, moved[0].vehicle, moved[0].cab),
            (me, first, cab)
        );
        let own = play.clients[index].simulation_mut().expect("it plays");
        assert!(own.seat_person(walker_of(me), first, cab));
        play.run(3.0);
        assert_eq!(play.clients[index].take_placed(), None, "the host put them back");
        let (here, there) = (seat(play.of(index)), seat(&play.simulation));
        assert!(here.0 == there.0 && here.2 == there.2, "{here:?} and {there:?}");
        assert!(here.1.distance(there.1) < 0.05);
        assert_eq!(there.1.distance(before.1) > 5.0, cab == 2);
        assert!(play.of(index).is_at_controls(me));
    }
}

#[test]
fn the_keys_for_testing_work_go_by_the_rules_of_who_leads() {
    let mut play = begin("debug", Wish::default());
    let first = engine(&play.simulation);
    assert!(play.simulation.seat_person(walker_of(HOST), first, 1));
    play.run(0.5);
    let sit = Action::TakeCab {
        vehicle: first,
        cab: 1,
    };
    assert_eq!(of_host(&mut play, &sit), Ok(()));
    play.run(0.5);
    let speed = |play: &Play| {
        let body = play.simulation.vehicles().fleet().vehicle(first);
        body.expect("there").state.body.velocity.abs()
    };
    let boost = Action::cab(Command::VehicleBoost, Phase::Press);
    let _ = of_host(&mut play, &boost);
    play.run(0.1);
    assert!(speed(&play) < 0.1);
    // also at a desk somebody sat down at before
    debug(&mut play, true);
    assert_eq!(of_host(&mut play, &boost), Ok(()));
    play.run(0.1);
    let pushed = speed(&play);
    assert!(pushed > 0.5, "{pushed}");
    debug(&mut play, false);
    let _ = of_host(&mut play, &boost);
    play.run(0.1);
    assert!(speed(&play) < pushed + 0.1);
}

#[test]
fn rules_with_the_debug_mode_hold_from_the_beginning() {
    let play = begin("rules", Wish::default());
    let mut rules = Rules::default();
    rules.physics.debug = true;
    let simulation = Simulation::new(play.simulation.content(), rules);
    assert!(simulation.desks().settings.debug);
    assert!(!play.simulation.desks().settings.debug);
}
