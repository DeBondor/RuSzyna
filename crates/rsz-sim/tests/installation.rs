// SPDX-License-Identifier: MPL-2.0
//! Real sceneries for ten minutes of their time, with the drivers of the program, the events and somebody who looks on. Run with
//! `cargo test --release -p rsz-sim --test installation -- --ignored --nocapture --test-threads 4 small` and then `... large`.
//! `RSZ_SCENERY` names others for the test `named`, with commas between them; `RSZ_SECONDS` another time.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rsz_core::PlayerId;
use rsz_core::glam::DVec3;
use rsz_input::{Command, Phase};
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{Action, FRAME, Happening, Refusal, Rules, Saved, Simulation, walker_of};
use rsz_text::Severity;
use rsz_vehicle::world::Notice;
use rsz_vfs::{Layer, LayerSource, Vfs};

fn files() -> Option<Vfs> {
    let folder = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    Some(Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts"))
}

fn seconds(usual: f64) -> f64 {
    let told = std::env::var("RSZ_SECONDS").ok();
    told.and_then(|seconds| seconds.parse().ok()).unwrap_or(usual)
}

#[derive(Default)]
struct Tally {
    kinds: BTreeMap<&'static str, usize>,
    accidents: Vec<String>,
    dangers: Vec<String>,
}

impl Tally {
    fn count(&mut self, what: &'static str) {
        *self.kinds.entry(what).or_default() += 1;
    }

    fn take(&mut self, simulation: &mut Simulation) {
        let now = simulation.time();
        for happening in simulation.take_happenings() {
            match happening {
                Happening::Accident(notice) => {
                    let what = match &notice {
                        Notice::Derailed { .. } => "derailed",
                        Notice::BufferStop { .. } => "buffer stop",
                        Notice::RunThrough { .. } => "switch run through",
                    };
                    self.count(what);
                    let name = simulation
                        .vehicles()
                        .vehicle(notice.vehicle())
                        .map_or("somebody", |vehicle| vehicle.name());
                    self.accidents
                        .push(format!("{now:.0} s: {name} {what}: {}", notice.content().text));
                }
                Happening::Driver(telling) => match telling.what {
                    rsz_ai::Told::PassedAtDanger(_) => {
                        self.count("passed at danger");
                        let name = simulation.vehicles().vehicle(telling.by);
                        let name = name.map_or("somebody", |vehicle| vehicle.name());
                        self.dangers.push(format!("{now:.0} s: {name}"));
                    }
                    rsz_ai::Told::SignalPassed(_) => self.count("signals passed"),
                    rsz_ai::Told::Station(_) => self.count("stations"),
                    rsz_ai::Told::TimetableUnreadable { .. } => self.count("timetables not read"),
                    _ => {}
                },
                Happening::Sound { .. } => self.count("sounds of the scenery"),
                Happening::Switch { .. } => self.count("switches"),
                Happening::Removed(_) => self.count("vehicles gone"),
                Happening::Script { error: true, .. } => self.count("errors of scripts"),
                _ => {}
            }
        }
    }
}

fn play(files: &Vfs, scenery: &str, seconds: f64) {
    let begin = Instant::now();
    let wish = Wish {
        scenery: scenery.to_owned(),
        vehicle_models: true,
        ..Wish::default()
    };
    let content = Content::load(files.clone(), &wish, &Watch::new()).expect("it is there");
    let read = begin.elapsed();
    let count = |severity| {
        let faults = content.report.faults.iter();
        faults.filter(|fault| fault.severity == severity).count()
    };
    let parts: Vec<String> = content
        .report
        .seconds
        .iter()
        .map(|(stage, seconds)| format!("{stage:?} {seconds:.1}"))
        .collect();
    println!(
        "{scenery}: read in {read:.1?} ({}); {} errors, {} warnings, {} models missing",
        parts.join(", "),
        count(Severity::Error),
        count(Severity::Warning),
        content.places.missing.len(),
    );
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for fault in &content.report.faults {
        if fault.severity == Severity::Error {
            // the same sentence with other names and numbers
            let text = fault.to_string();
            let words = text.split_whitespace();
            let plain = words.filter(|word| word.chars().all(|letter| letter.is_alphabetic()));
            *kinds.entry(plain.collect::<Vec<_>>().join(" ")).or_default() += 1;
        }
    }
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    for (kind, count) in kinds.iter().take(8) {
        println!("{scenery}:     {count} times: {kind}");
    }
    let begin = Instant::now();
    let mut simulation = Simulation::new(&content, Rules::default());
    let start = content
        .cameras
        .values()
        .next()
        .map(|camera| camera.position)
        .filter(|place| *place != DVec3::ZERO)
        .or_else(|| {
            let vehicle = simulation.vehicles().vehicles().next()?;
            Some(vehicle.state.frame.position + vehicle.state.frame.left * 4.0 + DVec3::Y)
        })
        .unwrap_or_default();
    simulation.enter_alone("Test", start, 0.0);
    println!(
        "{scenery}: {} vehicles of {} kinds, {} drivers, {} events, begun in {:.1?}",
        simulation.vehicles().ids().len(),
        content.depot.len(),
        simulation.drivers().iter().count(),
        content.program.event_count(),
        begin.elapsed(),
    );
    let before: BTreeMap<_, _> = simulation
        .vehicles()
        .vehicles()
        .map(|vehicle| (vehicle.id(), vehicle.state.travelled))
        .collect();
    let mut tally = Tally::default();
    let (mut longest, mut long) = (Duration::ZERO, 0);
    let begin = Instant::now();
    let frames = (seconds / FRAME) as u64;
    let mut kept = None;
    for frame in 0..frames {
        let start = Instant::now();
        simulation.step();
        let took = start.elapsed();
        if frame > 50 {
            longest = longest.max(took);
        }
        long += usize::from(took.as_secs_f64() > FRAME);
        tally.take(&mut simulation);
        if frame + 100 == frames {
            let saved = simulation.save().expect("it can be saved");
            kept = Some(saved.to_bytes().expect("and written"));
        }
    }
    let took = begin.elapsed();
    let driven: Vec<f64> = simulation
        .drivers()
        .iter()
        .filter_map(|driver| {
            let vehicle = simulation.vehicles().vehicle(driver.vehicle)?;
            Some((vehicle.state.travelled - before.get(&driver.vehicle)?).abs())
        })
        .collect();
    println!(
        "{scenery}: {seconds:.0} s in {took:.1?}, {:.1} times as fast as the time, {:.2} ms a frame, the longest {longest:.1?}, {long} over 20 ms",
        seconds / took.as_secs_f64(),
        took.as_secs_f64() * 1000.0 / frames as f64,
    );
    println!(
        "{scenery}: {} trains went, {:.1} km together, {:.1} km the farthest; {:?}",
        driven.iter().filter(|way| **way > 1.0).count(),
        driven.iter().sum::<f64>() / 1000.0,
        driven.iter().copied().fold(0.0, f64::max) / 1000.0,
        tally.kinds,
    );
    for line in tally.accidents.iter().chain(&tally.dangers).take(12) {
        println!("{scenery}:     {line}");
    }
    for vehicle in simulation.vehicles().vehicles() {
        let place = vehicle.state.frame.position;
        assert!(place.is_finite(), "{} is nowhere", vehicle.name());
    }
    // the last two seconds once more, from the state before them
    if let Some(kept) = kept {
        println!("{scenery}: a saved state of {} kB", kept.len() / 1000);
        let saved = Saved::from_bytes(&kept).expect("it can be read");
        let mut again = Simulation::restore(&content, &saved).expect("and gone on from");
        for _ in 0..99 {
            again.step();
        }
        let bytes = |simulation: &mut Simulation| {
            let saved = simulation.save().expect("it can be saved");
            saved.to_bytes().expect("and written")
        };
        assert!(
            bytes(&mut again) == bytes(&mut simulation),
            "{scenery}: it goes on another way"
        );
    }
}

fn run(scenery: &str) {
    if let Some(files) = files() {
        play(&files, scenery, seconds(600.0));
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn small_mini() {
    run("mini.scn");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn small_mini_road() {
    run("mini_road.scn");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn small_td() {
    run("td.scn");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn small_zwierzyniec() {
    run("zwierzyniec_sm42.scn");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn large_l053() {
    run("l053_poranek.scn");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn named() {
    for scenery in std::env::var("RSZ_SCENERY").unwrap_or_default().split(',') {
        if !scenery.is_empty() {
            run(scenery);
        }
    }
}

/// The small engines with nothing but a hand brake can be taken and go, and the motor car of a unit still has no place for a driver.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn small_engines_without_a_train_brake_are_driven() {
    let Some(files) = files() else { return };
    let wish = Wish {
        scenery: "td.scn".into(),
        ..Wish::default()
    };
    let content = Content::load(files, &wish, &Watch::new()).expect("the scenery can be read");
    let me = PlayerId(0);
    let tries = [
        ("dl2_v2", "dl2_smk_jaworzyna", "dl2", true),
        ("el16_v2", "asf_pkpic_krakow_plaszow", "asf", true),
        ("dr2_v1", "machajka", "dr2", true),
        ("en57akl_v1", "none", "akl_s", false),
    ];
    for (folder, skin, kind, is_driven) in tries {
        let mut simulation = Simulation::new(&content, Rules::default());
        simulation.enter_alone("Driver", DVec3::ZERO, 0.0);
        let text = format!(
            "trainset none tdo_n25 50 0
            node -1 0 TRIED dynamic pkp/{folder} {skin} {kind} 0 nobody 0 0 enddynamic
            endtrainset"
        );
        assert_eq!(simulation.act(me, &Action::Spawn(text)), Ok(()), "{kind}");
        let find = |simulation: &Simulation| simulation.vehicles().find("tried").expect("it stands there");
        let id = find(&simulation);
        simulation.seat_person(walker_of(me), id, 1);
        let taken = simulation.act(me, &Action::TakeCab { vehicle: id, cab: 1 });
        let wanted = if is_driven {
            Ok(())
        } else {
            Err(Refusal::NothingToDo)
        };
        assert_eq!(taken, wanted, "{kind}");
        if !is_driven {
            continue;
        }
        let hold = |simulation: &mut Simulation, command, seconds: f64| {
            let _ = simulation.act(me, &Action::cab(command, Phase::Press));
            (0..(seconds / FRAME) as u32).for_each(|_| simulation.step());
            let _ = simulation.act(me, &Action::cab(command, Phase::Release));
            (0..5).for_each(|_| simulation.step());
        };
        hold(&mut simulation, Command::BatteryEnable, 0.5);
        hold(&mut simulation, Command::PantographRaiseFront, 0.5);
        // the main switch of the one, the starter of the other
        hold(&mut simulation, Command::LineBreakerClose, 4.0);
        hold(&mut simulation, Command::ReverserIncrease, 0.1);
        for _ in 0..25 {
            hold(&mut simulation, Command::ManualBrakeDecrease, 0.1);
        }
        // the first gear
        hold(&mut simulation, Command::SecondControllerIncrease, 0.1);
        let mut fastest = 0.0_f64;
        for _ in 0..40 {
            hold(&mut simulation, Command::MasterControllerIncrease, 0.5);
            // the key is held: that is how the crank of the handcar is pushed, a little each time
            for _ in 0..25 {
                let push = Action::cab(Command::MasterControllerIncrease, Phase::Repeat);
                let _ = simulation.act(me, &push);
                simulation.step();
            }
            let body = simulation.vehicles().fleet().vehicle(id).expect("it is there");
            fastest = fastest.max(body.state.body.velocity.abs() * 3.6);
        }
        println!("{kind}: taken, up to {fastest:.1} km/h");
        assert!(fastest > 2.0, "{kind}: {fastest} km/h");
    }
}
