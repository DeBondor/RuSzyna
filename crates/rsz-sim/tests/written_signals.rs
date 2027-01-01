// SPDX-License-Identifier: MPL-2.0
//! The signals a scenery writes as statements, on a small line made up here: their lamps and cells, a driver of the program who obeys
//! them, what is told of their faults, and that a saved drive and a session have them too.

mod common;
#[cfg(feature = "net")]
#[path = "common/play.rs"]
mod play;

use std::path::Path;
use std::sync::Arc;

use common::{run, speed, vehicle};
use rsz_ai::signal_scope::SpeedEnd;
use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{Action, Rules, Saved, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};

/// Where the main signals stand along the line \[m\]; the disc is 700 m before the first one, its repeater 200 m.
const A: f64 = 1200.0;
const B: f64 = 2200.0;
/// A switch close before the first main signal: a train is still on it as its head passes the signal.
const SWITCH: f64 = 1140.0;
const LIGHTS: [&str; 4] = ["disc_model", "repeater_model", "a_model", "b_model"];
/// The signals of the line.
const SIGNALS: &str = "\
node -1 0 disc signal 4 0 500 0 kind distant lamps zp distance 700 refersto a model lamps disc_model endsignal
node -1 0 again signal 4 0 1000 0 kind repeater lamps zpb refersto a model lamps repeater_model endsignal
node -1 0 a signal 4 0 1200 0 kind main lamps zpcpb refersto b model lamps a_model endsignal
node -1 0 b signal 4 0 2200 0 kind main lamps zpcpb model lamps b_model endsignal
";

fn scenery(signals: &str) -> String {
    let mut text = String::from("time 10:00 6:00 19:30 endtime\n");
    for (name, from, to, read) in [
        ("t1", 0.0, 500.0, "event2 disc_sem_distinfo"),
        ("t2", 500.0, SWITCH, ""),
        ("before", SWITCH + 33.23, A, "event2 a_sem_info"),
        ("t3", A, B, "event2 b_sem_info"),
        ("t4", B, 3400.0, ""),
    ] {
        text += &format!(
            "node -1 0 {name} track normal {} 1.435 0.25 25 20 0 flat unvis
            0 0 {from} 0 0 0 0 0 0 0 0 0 {to} 0 0 {read} endtrack\n",
            to - from
        );
    }
    text += &format!(
        "node -1 0 points track switch 33.23 1.435 0.15 25 20 0 flat unvis
        0 0 {SWITCH} 0 0 0 0 0 0 0 0 0 {} 0 0
        0 0 {SWITCH} 0 0 0 11.07 -1.2223 0 -11 1.8349 0 {} 0 300 endtrack\n",
        SWITCH + 33.23,
        SWITCH + 33.1295,
    );
    text += "node -1 0 power tractionpowersource 20 0 0 3300 0 0.1 3500 5 3 15 end\n";
    for span in -1..57 {
        let (from, to) = (60 * span, 60 * (span + 1));
        text += &format!(
            "node -1 0 none traction power 3300 3000 0.01 cu 12 0
            0.2 5.6 {from} -0.2 5.6 {to} 0.2 7 {from} -0.2 7 {to} 0.5 8 2 0 vis endtraction\n"
        );
    }
    for model in LIGHTS {
        text += &format!("node -1 0 {model} model 4 0 0 0 testowo/none.t3d none endmodel\n");
    }
    text += signals;
    text += "FirstInit\ntrainset none t1 100 0\n\
        node -1 0 LOK dynamic testowo tek4_mieta tek4 0 headdriver 3 0 enddynamic\n\
        node -1 0 W1 dynamic testowo twe1_rdza twe1 0 nobody 3 0 enddynamic\n\
        node -1 0 W2 dynamic testowo twe1_rdza twe1 0 nobody 0 0 enddynamic\nendtrainset\n";
    text
}

fn wish() -> Wish {
    Wish {
        scenery: "made.scn".into(),
        seed: 5,
        ground: GroundDetail::None,
        vehicle_models: false,
        ..Wish::default()
    }
}

fn load(name: &str, signals: &str) -> Arc<Content> {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("written-signals-{name}"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("scenery")).expect("a folder for tests");
    std::fs::write(root.join("scenery/made.scn"), scenery(signals)).expect("it can be written");
    let own = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo");
    let own = Layer::scan(LayerSource::installation(own)).expect("the content is there");
    let above = Layer::scan(LayerSource::addon("made", root)).expect("it was just written");
    let files = Vfs::new(vec![Arc::new(own), Arc::new(above)]).expect("two layers");
    Content::load(files, &wish(), &Watch::new()).expect("it can be read")
}

/// The line with the order to its driver to go at 80 km/h.
fn begin(name: &str) -> (Arc<Content>, Simulation, VehicleId) {
    let content = load(name, SIGNALS);
    let simulation = Simulation::new(&content, Rules::default());
    let engine = vehicle(&simulation, "LOK");
    (content, simulation, engine)
}

fn go(simulation: &mut Simulation, engine: VehicleId) {
    let me = simulation.enter_alone("Player", DVec3::new(-8.0, 0.0, 100.0), 0.0);
    let order = Action::Order {
        vehicle: engine,
        text: "SetVelocity".into(),
        values: [80.0, 80.0],
    };
    simulation.act(me, &order).expect("one may");
}

/// Sets an event of the scenery off, as a dispatcher does.
fn launch(simulation: &mut Simulation, event: &str) {
    let me = simulation.enter_alone("Player", DVec3::new(-8.0, 0.0, 100.0), 0.0);
    let event = simulation
        .events()
        .program()
        .event(event)
        .expect("the signal has it");
    simulation.act(me, &Action::Event(event)).expect("one may");
    run(simulation, 0.1);
}

fn cell(simulation: &Simulation, name: &str) -> (String, [f64; 2]) {
    let id = simulation.events().program().cell(name).expect("the cell");
    let holds = simulation.events().cell(id).expect("it holds something");
    (holds.text.to_string(), holds.values)
}

/// The first lamps of a model.
fn lamps<const N: usize>(simulation: &Simulation, name: &str) -> [f32; N] {
    let model = simulation.content().model_names[name];
    let all = simulation.lamps_of(model).expect("it is placed");
    std::array::from_fn(|lamp| all[lamp])
}

fn place(simulation: &Simulation, engine: VehicleId) -> f64 {
    let body = simulation.vehicles().vehicle(engine);
    body.expect("it is there").state.frame.position.z
}

/// The aspect of a signal, by its name.
fn aspect(simulation: &Simulation, signal: usize) -> String {
    let shown = simulation.signal_shown(signal).and_then(|shown| shown.aspect);
    shown.expect("it shows an aspect").name.to_string()
}

/// Everything a drive has, to the bit.
fn bytes(simulation: &Simulation) -> Vec<u8> {
    let saved = simulation.save().expect("it can be saved");
    saved.to_bytes().expect("and written")
}

#[test]
fn signals_light_their_lamps_and_write_their_cells() {
    let (content, mut simulation, _) = begin("lamps");
    let of_signals = content.report.faults.iter().map(ToString::to_string);
    let told: Vec<String> = of_signals.filter(|fault| fault.contains("sem_")).collect();
    assert_eq!(told, [] as [String; 0]);
    run(&mut simulation, 0.1);
    // at stop, the disc and the repeater of a say so
    assert_eq!(lamps(&simulation, "a_model"), [0.0, 0.0, 1.0, 0.0, 0.0]);
    assert_eq!(lamps(&simulation, "disc_model"), [0.0, 1.0]);
    assert_eq!(lamps(&simulation, "repeater_model"), [0.0, 1.0, 1.0]);
    assert_eq!(cell(&simulation, "a_sem_mem"), ("SetVelocity".into(), [0.0, 0.0]));
    assert_eq!(
        cell(&simulation, "disc_sem_distmem"),
        ("SetProximityVelocity".into(), [700.0, 0.0])
    );
    assert!(simulation.events().program().cell("again_sem_mem").is_none());

    launch(&mut simulation, "a_s2");
    // b is at stop, so a tells to expect that
    assert_eq!(lamps(&simulation, "a_model"), [0.0, 1.0, 0.0, 0.0, 0.0]);
    assert_eq!(
        cell(&simulation, "a_sem_mem"),
        ("SetVelocity".into(), [-1.0, 0.0])
    );
    assert_eq!(lamps(&simulation, "disc_model"), [1.0, 0.0]);
    assert_eq!(lamps(&simulation, "repeater_model"), [1.0, 0.0, 1.0]);
    launch(&mut simulation, "b_s2");
    assert_eq!(lamps(&simulation, "a_model"), [1.0, 0.0, 0.0, 0.0, 0.0]);
    assert_eq!(
        cell(&simulation, "a_sem_mem"),
        ("SetVelocity".into(), [-1.0, -1.0])
    );

    // whoever looks for the signals of the scenery finds what they show, and the next one on the track
    let signals = simulation.signals();
    let [a, b] = ["a", "b"].map(|name| signals.find(name).expect("it is found"));
    assert_eq!(aspect(&simulation, a), "S2");
    let ahead = simulation.signal_ahead(a).expect("b is next");
    assert_eq!(ahead.signal, b);
    assert!((ahead.distance - (B - A)).abs() < 1.0, "{}", ahead.distance);
}

#[test]
fn the_driver_slows_before_the_disc_stops_at_the_signal_and_goes_on_at_proceed() {
    let (_, mut simulation, engine) = begin("drive");
    go(&mut simulation, engine);
    let mut fastest = 0.0_f64;
    for _ in 0..300 {
        run(&mut simulation, 1.0);
        fastest = fastest.max(speed(&simulation, engine));
        if fastest > 30.0 && speed(&simulation, engine) < 0.1 {
            break;
        }
    }
    let stands = place(&simulation, engine);
    assert!(fastest > 35.0, "{fastest} km/h");
    assert!((A - 150.0..A).contains(&stands), "it stands at {stands} m");
    run(&mut simulation, 30.0);
    assert!(
        (place(&simulation, engine) - stands).abs() < 1.0,
        "it holds at stop"
    );

    // past a at 40 km/h and no faster up to b, for no switch is between them; the one under the wagons lies before the signal. Then it stops
    launch(&mut simulation, "a_s10");
    let mut past = 0.0_f64;
    let mut ends = None;
    for _ in 0..400 {
        run(&mut simulation, 1.0);
        let at = place(&simulation, engine);
        if at > A + 20.0 && ends.is_none() {
            ends = simulation
                .driver(engine)
                .map(|driver| driver.speeds.signal_speed_end);
        }
        if at > A {
            past = past.max(speed(&simulation, engine));
        }
        if at > A + 100.0 && speed(&simulation, engine) < 0.1 {
            break;
        }
    }
    // he knows it by the signal itself, which a memory cell doesn't tell him
    assert_eq!(ends, Some(SpeedEnd::Switches));
    assert!((5.0..43.0).contains(&past), "{past} km/h between a and b");
    let stands = place(&simulation, engine);
    assert!((B - 150.0..B).contains(&stands), "it stands at {stands} m");
}

#[test]
fn without_stop_at_the_signal_the_driver_does_not_stop() {
    let (_, mut simulation, engine) = begin("proceed");
    launch(&mut simulation, "a_s2");
    launch(&mut simulation, "b_s2");
    go(&mut simulation, engine);
    for _ in 0..200 {
        run(&mut simulation, 1.0);
        if place(&simulation, engine) > A + 50.0 {
            break;
        }
    }
    assert!(place(&simulation, engine) > A + 50.0);
    assert!(
        speed(&simulation, engine) > 60.0,
        "{}",
        speed(&simulation, engine)
    );
}

#[test]
fn the_faults_of_written_signals_are_told() {
    let wrong = "node -1 0 b signal 4 0 2200 0 kind main lamps zc endsignal
        node -1 0 arm signal 4 0 300 0 kind main arms 2 endsignal
        node -1 0 few signal 4 0 300 0 kind main lamps zc aspect S5 lights 1 1 1 endsignal
        node -1 0 dark signal 4 0 300 0 kind main lamps zc model lamps nowhere endsignal
        node -1 0 mute signal 4 0 300 0 kind main lamps zc tells nobody_there endsignal
        node -1 0 cell_sem_mem memcell 0 0 0 x 1 2 none endmemcell
        node -1 0 cell signal 4 0 300 0 kind main lamps zc endsignal\n";
    let content = load("faults", &format!("{SIGNALS}{wrong}"));
    let told: Vec<String> = content.report.faults.iter().map(ToString::to_string).collect();
    for (who, what) in [
        ("b", "signal"),
        ("arm", "arms"),
        ("few", "S5"),
        ("dark", "nowhere"),
        ("mute", "nobody_there"),
        ("cell_sem_mem", "memory cell"),
    ] {
        let is_it = |line: &&String| line.contains(&format!("\"{who}\"")) && line.contains(what);
        assert!(told.iter().any(|line| is_it(&line)), "{who}: {told:#?}");
    }
}

#[test]
fn a_saved_drive_goes_on_to_the_bit_with_its_signals() {
    let (content, mut simulation, engine) = begin("saved");
    go(&mut simulation, engine);
    launch(&mut simulation, "a_sz1");
    run(&mut simulation, 20.0);
    let saved = Saved::from_bytes(&bytes(&simulation)).expect("it can be read");
    let mut later = Simulation::restore(&content, &saved).expect("it is the same scenery");
    // the substitute signal goes out by itself after 90 s, in both
    for simulation in [&mut simulation, &mut later] {
        assert_eq!(lamps(simulation, "a_model"), [0.0, 0.0, 1.0, 0.0, 2.0]);
        run(simulation, 75.0);
        assert_eq!(lamps(simulation, "a_model"), [0.0, 0.0, 1.0, 0.0, 0.0]);
    }
    assert!(bytes(&simulation) == bytes(&later), "they went apart");
}

#[cfg(feature = "net")]
#[test]
fn who_joins_a_session_sees_the_signals_as_they_are() {
    use rsz_net::virtual_net::LineQuality;
    let content = load("session", SIGNALS);
    let mut play = play::Play::with(content, &wish(), &[]);
    let set = |play: &mut play::Play, event: &str| {
        let event = play.simulation.events().program().event(event).expect("it");
        let action = Action::Event(event);
        let told = play.host.act(&mut play.simulation, &mut play.net.host, &action);
        told.expect("the host may");
    };
    set(&mut play, "a_s2");
    let index = play.join(LineQuality::GOOD);
    assert!(play.run_until(20.0, play::is_playing(index)));
    assert_eq!(lamps(play.of(index), "a_model"), [0.0, 1.0, 0.0, 0.0, 0.0]);
    // and what changes later
    set(&mut play, "b_s2");
    play.run_until(3.0, |_| false);
    for simulation in [&play.simulation, play.of(index)] {
        assert_eq!(lamps(simulation, "a_model"), [1.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!(cell(simulation, "a_sem_mem").1, [-1.0, -1.0]);
        let a = simulation.signals().find("a").expect("it is found");
        assert_eq!(aspect(simulation, a), "S2");
    }
}
