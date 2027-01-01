// SPDX-License-Identifier: MPL-2.0
//! Sceneries of a few lines, made up here, with what those of an installation don't have: an overhead line made by types with its
//! substation, scripts which keep files, settings of a scenery, and the physics log.

mod common;
#[cfg(feature = "net")]
#[path = "common/play.rs"]
mod play;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use common::{run, speed, vehicle};
use rsz_ai::PhysicsLog;
use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_sim::load::ground::GroundDetail;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{Action, Happening, Refusal, Rules, Saved, Simulation};
use rsz_text::Severity;
use rsz_track::catenary::Switch;
use rsz_vfs::{Layer, LayerSource, Vfs};
use rsz_weather::Date;

/// The spans of the line, of 60 m each.
const SPANS: usize = 18;

/// A line of one chain over a straight track along `z`, fed in its middle over a disconnector.
fn overhead_line() -> String {
    let mut text = String::from("skin test\n");
    let mut names = String::new();
    for support in 0..=SPANS {
        let z = 60.0 * support as f64;
        let _ = write!(names, "p{support} ");
        let raised = if support == 0 || support == SPANS {
            0.5
        } else {
            0.0
        };
        let (card, zigzag) = if support % 2 == 0 {
            (1124, 0.2)
        } else {
            (1113, -0.2)
        };
        let _ = writeln!(
            text,
            "node 1500 0 p{support} suspension scheme {card} 1 at {zigzag} {} {z} pole 1201 -2.75 0 {z} endsuspension",
            5.6 + raised,
        );
    }
    let end = 60.0 * SPANS as f64;
    for (name, z, toward, guy) in [("a", -60.0, 0.0, 270), ("b", end + 60.0, end, 90)] {
        let _ = writeln!(
            text,
            "node 1500 0 {name} anchor device 0461 network YC120-2C pole 1201 -2.75 0 {z} toward 0 5.6 {toward} \
             color zolty guy {guy} 6.5 0 35 0 0 endanchor"
        );
    }
    let _ = writeln!(
        text,
        "node -1 0 t chain power pt voltage 3300 current 2500 state 0 type YC120-2C anchor_start a anchor_end b middle p9 \
         suspensions {names} endchain"
    );
    text.push_str(
        "node -1 0 pt substation at 12 0 540 outlet a disconnector od1 trip 4000 endsubstation\n\
         node -1 0 od1 disconnector state closed from t p9 to cable - card 0655 enddisconnector\n",
    );
    text
}

const TRACKS: &str = "node -1 0 tor1 track normal 1100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
     0 0 0 0  0 0 0  0 0 0  0 0 1100 0  0 endtrack\n";
const TRAIN: &str = "trainset none tor1 120 0\n\
     node -1 0 LOK dynamic testowo tek4_mieta tek4 0 headdriver 3 0 enddynamic\n\
     node -1 0 WAGON dynamic testowo twe1_rdza twe1 0 nobody 0 20 coal enddynamic\n\
     endtrainset\n";

/// A folder with a scenery and its files, over our own content.
struct Made {
    root: PathBuf,
}

impl Made {
    fn new(name: &str, files: &[(&str, &str)]) -> Self {
        let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("made-{name}"));
        // of an earlier run
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("scenery")).expect("a folder for tests");
        for (path, text) in files {
            std::fs::write(root.join("scenery").join(path), text).expect("it can be written");
        }
        Self { root }
    }

    fn load(&self, wish: Wish) -> Arc<Content> {
        let content = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo");
        let layer = Layer::scan(LayerSource::installation(content)).expect("the content is there");
        let above = Layer::scan(LayerSource::addon("made", self.root.clone())).expect("it was just written");
        let files = Vfs::new(vec![Arc::new(layer), Arc::new(above)]).expect("two layers");
        let wish = Wish {
            scenery: "made.scn".into(),
            ground: GroundDetail::None,
            vehicle_models: false,
            ..wish
        };
        Content::load(files, &wish, &Watch::new()).expect("it can be read")
    }
}

fn errors(content: &Content) -> Vec<String> {
    let faults = content.report.faults.iter();
    faults
        .filter(|fault| fault.severity == Severity::Error)
        .map(ToString::to_string)
        .collect()
}

/// The voltage at the pantographs \[V\].
fn volts(simulation: &Simulation, id: VehicleId) -> f64 {
    let body = simulation.vehicles().fleet().vehicle(id).expect("it is there");
    let voltage = body.state.electrics.pantograph_circuit.voltage;
    voltage.0[0].max(voltage.0[1])
}

#[test]
fn a_train_goes_under_a_line_made_by_types_and_stops_without_its_current() {
    let scenery = format!(
        "time 10:00 6:00 19:30 endtime\n{TRACKS}catenary siec.txt endcatenary\n\
         event wylacz disconnector 0 od1 open endevent\nevent zalacz disconnector 0 od1 closed endevent\n\
         FirstInit\n{TRAIN}"
    );
    let line = overhead_line();
    let made = Made::new("line", &[("made.scn", &scenery), ("siec.txt", &line)]);
    let content = made.load(Wish::default());
    assert_eq!(errors(&content), [] as [String; 0]);
    assert!(content.line.is_some() && content.wires.wires().len() >= SPANS);

    let mut simulation = Simulation::new(&content, Rules::default());
    let me = simulation.enter_alone("Player", DVec3::new(-8.0, 0.0, 100.0), 0.0);
    let engine = vehicle(&simulation, "LOK");
    let go = Action::Order {
        vehicle: engine,
        text: "SetVelocity".into(),
        values: [60.0, 60.0],
    };
    simulation.act(me, &go).expect("one may");
    let feed = |simulation: &Simulation| {
        let supply = simulation.supply().expect("the scenery has one");
        // parted from the line it isn't in the circuit at all
        supply.feed("pt").map_or(0.0, |feed| feed.current)
    };
    let mut lowest = f64::INFINITY;
    let mut most = 0.0_f64;
    for _ in 0..90 {
        run(&mut simulation, 1.0);
        let volts = volts(&simulation, engine);
        if volts > 0.0 {
            lowest = lowest.min(volts);
        }
        most = most.max(feed(&simulation));
        if speed(&simulation, engine) > 25.0 {
            break;
        }
    }
    assert!(
        speed(&simulation, engine) > 25.0,
        "{} km/h",
        speed(&simulation, engine)
    );
    // the substation gives what the train takes, and the line loses some of its voltage on the way
    assert!(most > 100.0, "{most} A");
    assert!((2000.0..3299.0).contains(&lowest), "{lowest} V");

    // a state taken now goes on to the bit, the voltages in the line among it
    let bytes = simulation
        .save()
        .expect("it can be saved")
        .to_bytes()
        .expect("and written");
    let saved = Saved::from_bytes(&bytes).expect("and read");
    let mut again = Simulation::restore(&content, &saved).expect("and gone on from");
    for _ in 0..60 {
        simulation.step();
        again.step();
        let states = [&simulation, &again].map(|one| one.save().expect("it can be saved"));
        assert!(
            states[0].differences(&states[1]).is_empty(),
            "{:?}",
            states[0].differences(&states[1])
        );
    }

    // the disconnector parts the line from its substation
    let event = content.program.event("wylacz").expect("the event is there");
    simulation.act(me, &Action::Event(event)).expect("one may");
    run(&mut simulation, 1.0);
    assert_eq!((volts(&simulation, engine), feed(&simulation)), (0.0, 0.0));
    let told = simulation.take_happenings();
    assert!(
        told.iter()
            .any(|happening| matches!(happening, Happening::Disconnector { .. }))
    );
    let event = content.program.event("zalacz").expect("the event is there");
    simulation.act(me, &Action::Event(event)).expect("one may");
    run(&mut simulation, 1.0);
    assert!(volts(&simulation, engine) > 2000.0);

    // and so does its lever
    let work = Action::Disconnector { index: 0 };
    let lever = simulation.disconnector(0).expect("it is there");
    assert_eq!((lever.name, lever.card), ("od1", "0655"));
    assert_eq!((lever.state, lever.next), (Switch::Closed, Switch::Open));
    assert_eq!(simulation.can_reach(me, &work), Ok(()), "from any distance");
    simulation.act(me, &work).expect("one may");
    run(&mut simulation, 1.0);
    assert_eq!(volts(&simulation, engine), 0.0);
    assert_eq!(
        simulation.disconnector(0).expect("it is there").next,
        Switch::Closed
    );
    let none = Action::Disconnector { index: 1 };
    assert_eq!(simulation.act(me, &none), Err(Refusal::NoSuchThing));
}

/// One with an earthing contact, whose lever goes from closed over open to earthed and back.
#[cfg(feature = "net")]
#[test]
fn a_guest_works_a_disconnector_for_everybody() {
    use rsz_net::virtual_net::LineQuality;

    let scenery = format!(
        "time 10:00 6:00 19:30 endtime
{TRACKS}catenary siec.txt endcatenary
FirstInit
{TRAIN}"
    );
    let line = overhead_line().replace("card 0655", "card 0663");
    let made = Made::new("lever", &[("made.scn", &scenery), ("siec.txt", &line)]);
    let wish = Wish {
        scenery: "made.scn".into(),
        ..Wish::default()
    };
    let mut play = play::Play::with(made.load(Wish::default()), &wish, &[]);
    let guests = [LineQuality::BAD, LineQuality::GOOD].map(|quality| play.join(quality));
    for guest in guests {
        assert!(play.run_until(20.0, play::is_playing(guest)));
    }
    let work = Action::Disconnector { index: 0 };
    let lever = |simulation: &Simulation| {
        let lever = simulation.disconnector(0).expect("it is there");
        (lever.state, lever.next)
    };
    let states = [
        (Switch::Open, Switch::Earthed),
        (Switch::Earthed, Switch::Open),
        (Switch::Open, Switch::Closed),
        (Switch::Closed, Switch::Open),
    ];
    for state in states {
        assert_eq!(play.act(guests[0], &work), Ok(()), "a guest may");
        play.run(1.5);
        assert_eq!(lever(&play.simulation), state);
        for guest in guests {
            assert_eq!(lever(play.of(guest)), state, "as the host has it");
        }
    }
}

#[test]
fn older_wires_have_no_circuit_of_their_own() {
    let content = common::content(common::DRIVE);
    assert!(content.line.is_none() && content.supply.is_none());
    let simulation = Simulation::new(&content, Rules::default());
    assert!(simulation.supply().is_none());
}

#[test]
fn a_script_keeps_a_file_in_the_folder_of_its_scenery() {
    let script = "local before = eu07.read_data_file('runs.txt') or '0'\n\
                  local count = tonumber(before) + 1\n\
                  eu07.write_file('runs.txt', tostring(count))\n";
    let scenery = format!("time 10:00 6:00 19:30 endtime\n{TRACKS}lua licznik.lua\nFirstInit\n");
    let made = Made::new("script", &[("made.scn", &scenery), ("licznik.lua", script)]);
    let data = made.root.join("of-the-player");
    let wish = || Wish {
        script_data: Some(data.clone()),
        ..Wish::default()
    };
    for runs in ["1", "2"] {
        let mut simulation = Simulation::new(&made.load(wish()), Rules::default());
        let faults: Vec<_> = simulation
            .take_happenings()
            .into_iter()
            .filter(|happening| matches!(happening, Happening::Script { error: true, .. }))
            .collect();
        assert!(faults.is_empty(), "{faults:?}");
        let kept = std::fs::read_to_string(data.join("made").join("runs.txt")).expect("the script wrote it");
        assert_eq!(kept, runs);
    }
    // where the game gives no folder nothing is written, and the script goes on without
    let mut simulation = Simulation::new(&made.load(Wish::default()), Rules::default());
    simulation.step();
    let kept = std::fs::read_to_string(data.join("made").join("runs.txt")).expect("it is still there");
    assert_eq!(kept, "2");
}

#[test]
fn the_settings_of_a_scenery_hold_in_the_simulation() {
    let scenery = format!(
        "config movelight 32 scenario.time.override 21:30 scenario.weather.temperature -9 friction 0.5 pause yes \
         python.enabled no execonexit format endconfig\ntime 10:00 6:00 19:30 endtime\n{TRACKS}FirstInit\n{TRAIN}"
    );
    let made = Made::new("config", &[("made.scn", &scenery)]);
    let content = made.load(Wish::default());
    let mut simulation = Simulation::new(&content, Rules::default());
    let clock = simulation.sky().world().clock();
    assert_eq!((clock.date().month, clock.date().day), (2, 1));
    let time = simulation.sky().time();
    assert_eq!((time.hour, time.minute), (21, 30));
    assert!((f64::from(simulation.sky().world().temperature()) + 9.0).abs() < 1.0);
    assert!((simulation.vehicles().settings().friction - 0.5).abs() < 1e-6);
    // the gaps at the joints are wider in the frost, whether or not rails buckle by themselves
    run(&mut simulation, 1.0);
    let rails = simulation.network().rail_temperature();
    assert!(
        rails.is_some_and(|heat| (-12.0..0.0).contains(&heat)),
        "{rails:?}"
    );
    assert!((content.hours_later - 11.5).abs() < 1e-3);
    assert!(content.begins_paused && content.without == [rsz_scenery::config::Runtime::Python]);
    // what the player asks for goes before the scenery
    let asked = made.load(Wish {
        time: Some((6, 15)),
        date: Some(Date {
            year: 2026,
            month: 7,
            day: 4,
        }),
        temperature: Some(28.0),
        ..Wish::default()
    });
    let simulation = Simulation::new(&asked, Rules::default());
    let time = simulation.sky().time();
    assert_eq!((time.hour, time.minute), (6, 15));
    assert_eq!(simulation.sky().world().clock().date().month, 7);
}

#[test]
fn the_physics_of_the_trains_can_be_written_down() {
    let scenery = format!("time 10:00 6:00 19:30 endtime\n{TRACKS}FirstInit\n{TRAIN}");
    let made = Made::new("tape", &[("made.scn", &scenery)]);
    let mut simulation = Simulation::new(&made.load(Wish::default()), Rules::default());
    let folder = made.root.join("tapes");
    simulation
        .log_physics(PhysicsLog::Trains, &folder)
        .expect("the folder can be made");
    run(&mut simulation, 2.0);
    let faults = simulation
        .log_physics(PhysicsLog::Off, &folder)
        .expect("nothing is opened");
    assert_eq!(faults, []);
    let size = |folder: &Path| {
        std::fs::metadata(folder.join("LOK.dat"))
            .map(|file| file.len())
            .unwrap_or(0)
    };
    let written = size(&folder);
    assert!(written > 500, "{written} bytes");
    // off again: not a line more
    run(&mut simulation, 1.0);
    assert_eq!(size(&folder), written);
}

#[test]
fn a_state_taken_at_any_moment_goes_on_to_the_bit() {
    let line = overhead_line();
    let scenery =
        format!("time 10:00 6:00 19:30 endtime\n{TRACKS}catenary siec.txt endcatenary\nFirstInit\n{TRAIN}");
    let made = Made::new("moments", &[("made.scn", &scenery), ("siec.txt", &line)]);
    let content = made.load(Wish::default());
    let mut simulation = Simulation::new(&content, Rules::default());
    let me = simulation.enter_alone("Player", DVec3::new(-8.0, 0.0, 100.0), 0.0);
    let go = Action::Order {
        vehicle: vehicle(&simulation, "LOK"),
        text: "SetVelocity".into(),
        values: [60.0, 60.0],
    };
    simulation.act(me, &go).expect("one may");
    // from cold to 60 km/h: the pantographs go up, the breaker closes, the relays and the controller work. Each state is followed for
    // two seconds, for a timer which was forgotten shows only as it runs out
    let every = std::env::var("RSZ_EVERY")
        .ok()
        .and_then(|text| text.parse().ok())
        .unwrap_or(43);
    let mut others: std::collections::VecDeque<(u64, Simulation)> = Default::default();
    for frame in 0..3000_u64 {
        if frame % every == 0 {
            let bytes = simulation
                .save()
                .expect("it can be saved")
                .to_bytes()
                .expect("and written");
            let saved = Saved::from_bytes(&bytes).expect("and read");
            let again = Simulation::restore(&content, &saved).expect("and gone on from");
            others.push_back((frame, again));
        }
        simulation.step();
        for (_, again) in &mut others {
            again.step();
        }
        if others.front().is_some_and(|(from, _)| frame - from >= 100) {
            let (from, again) = others.pop_front().expect("there is one");
            let states = [&simulation, &again].map(|one| one.save().expect("it can be saved"));
            let apart = states[0].differences(&states[1]);
            if !apart.is_empty() {
                let [one, other] = [&simulation, &again].map(|one| {
                    let id = vehicle(one, "LOK");
                    let world = one.vehicles().vehicle(id).expect("there");
                    let body = one.vehicles().fleet().vehicle(id).expect("there");
                    format!("{:?}\n{:?}", world.state, body.state)
                });
                let same = |(one, other): &(u8, u8)| one == other;
                let at = one.bytes().zip(other.bytes()).take_while(same).count();
                let part = |text: &str| {
                    text.chars()
                        .skip(at.saturating_sub(300))
                        .take(420)
                        .collect::<String>()
                };
                panic!("saved at {from}: {apart:?}\n{}\n{}", part(&one), part(&other));
            }
        }
    }
}
