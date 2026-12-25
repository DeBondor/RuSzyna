// SPDX-License-Identifier: MPL-2.0
//! The traffic of whole sceneries for an hour of their time, in the simulation the game runs: which trains pass a signal at stop,
//! derail, break a coupler, stand without a reason or fall behind their timetables. Run with
//! `RSZ_SCENERY=l053_poranek.scn cargo test --release -p rsz-ai --test endurance -- --ignored --nocapture`, one scenery after
//! another, for a large one takes gigabytes. `RSZ_SECONDS` names another time. `RSZ_WATCH` names vehicles whose drivers are told
//! every `RSZ_TRACE` seconds (5), with the switches thrown meanwhile.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

use rsz_ai::scene::SignId;
use rsz_ai::told::StationVisit;
use rsz_ai::{Driver, Orders, Told};
use rsz_core::VehicleId;
use rsz_core::glam::DVec3;
use rsz_physics::Event;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::{FRAME, Happening, Rules, Simulation};
use rsz_vehicle::world::Notice;
use rsz_vfs::{Layer, LayerSource, Vfs};

/// A train which stands longer than this is looked into \[s\].
const LONG_STAND: f64 = 600.0;
/// And one which lost more time than this on the way \[min\].
const LATE: f64 = 5.0;

/// What is watched of a train.
#[derive(Default)]
struct Train {
    stands_since: Option<f64>,
    told: bool,
    /// How early it was at its first station \[min\], under 0 late.
    first: Option<f64>,
    late_told: bool,
    stations: usize,
    /// What has taken its time so far \[s\].
    spent: BTreeMap<&'static str, u32>,
}

fn name(simulation: &Simulation, id: VehicleId) -> String {
    let vehicle = simulation.vehicles().vehicle(id);
    vehicle.map_or("somebody", |vehicle| vehicle.name()).to_owned()
}

/// The name of a sign.
fn sign(content: &Content, sign: Option<SignId>) -> String {
    match sign {
        Some(SignId::Event(event)) => {
            let name = content.program.event_name(event);
            name.map_or_else(|| "an event without a name".to_owned(), ToString::to_string)
        }
        Some(SignId::Road(..)) => "a road".to_owned(),
        None => "no sign".to_owned(),
    }
}

/// How a driver stands, for whoever looks into it.
fn state(simulation: &Simulation, content: &Content, driver: &Driver) -> String {
    let speeds = &driver.speeds;
    format!(
        "{:?} {:?}, wants {:.0}, then {:.0} in {:.0} m by {}, signal {:.0}/{:.0}, vehicle ahead {:.0} m, waits {:.0} s, action {:.0} s, \
         engine {}, power {}, ready {}, brakes {:.1} bar, train \"{}\" {}/{} to \"{}\", {:?}",
        driver.assignment.list.current(),
        driver.stop_reason,
        speeds.desired,
        speeds.next,
        speeds.distance,
        sign(content, driver.table.sign),
        speeds.signal,
        speeds.signal_next,
        driver.obstacle.distance,
        driver.timers.stop,
        driver.timers.action,
        driver.power.engine_active,
        power(simulation, driver),
        driver.train.ready,
        driver.train.brake_pressure,
        driver.service.run.name(),
        driver.service.run.index,
        driver.service.run.count(),
        driver.service.next_stop,
        simulation
            .vehicles()
            .vehicle(driver.vehicle)
            .map(|vehicle| vehicle.state.frame.position.round()),
    )
}

/// The voltage over the vehicle with the motors and what of its devices is off.
fn power(simulation: &Simulation, driver: &Driver) -> String {
    let motors = simulation.vehicles().fleet().vehicle(driver.controlling);
    let volts = motors.map_or(0.0, |motors| {
        motors.state.electrics.pantograph_circuit.supply_voltage
    });
    let train = &driver.train;
    let off = [
        (train.line_breaker_open, "line breaker"),
        (train.converter.present && !train.converter.on, "converter"),
        (train.compressor.present && !train.compressor.on, "compressor"),
        (train.converter_overloaded, "converter's relay"),
        (driver.power.too_cold, "warmth"),
    ];
    let off: Vec<_> = off.iter().filter(|(is, _)| *is).map(|(_, name)| *name).collect();
    format!("{volts:.0} V, off {off:?}")
}

/// Why a train stands, where that is as it should be.
fn reason(driver: &Driver) -> Option<&'static str> {
    let orders = driver.assignment.list.current();
    let speeds = &driver.speeds;
    if orders.is_empty() || orders == Orders::RELEASE_ENGINE {
        Some("without orders")
    } else if driver.service.at_stop {
        Some("for its departure")
    } else if driver.obstacle.distance < 100.0 {
        Some("behind a vehicle")
    } else if speeds.next == 0.0 && driver.table.sign.is_some() {
        Some("before a signal at stop")
    } else if driver.flags.stop_here && speeds.signal_next == 0.0 {
        Some("until a signal clears")
    } else if driver.service.run.count() > 0 && driver.service.run.index >= driver.service.run.count() {
        Some("at the end of its run")
    } else if driver.flags.track_end {
        Some("at the end of the line")
    } else {
        None
    }
}

/// What takes the time of a train now.
fn spent(driver: &Driver, speed: f64) -> &'static str {
    let speeds = &driver.speeds;
    if speed <= 0.1 {
        reason(driver).unwrap_or("standing")
    } else if driver.obstacle.distance < 1000.0 {
        "going behind a vehicle"
    } else if speeds.next == 0.0 && driver.table.sign.is_some() {
        "going towards a signal at stop or a station"
    } else if speeds.signal >= 0.0 && speeds.desired <= speeds.signal + 1.0 {
        "going as slowly as a signal says"
    } else if speeds.desired <= 41.0 {
        "going at 40 km/h or less"
    } else {
        "going freely"
    }
}

fn play(files: &Vfs, scenery: &str, seconds: f64) {
    let wish = Wish {
        scenery: scenery.to_owned(),
        ..Wish::default()
    };
    let content = Content::load(files.clone(), &wish, &Watch::new()).expect("it is there");
    let mut simulation = Simulation::new(&content, Rules::default());
    let start = simulation.vehicles().vehicles().next();
    let start = start.map_or(DVec3::ZERO, |vehicle| {
        vehicle.state.frame.position + vehicle.state.frame.left * 4.0 + DVec3::Y
    });
    simulation.enter_alone("Test", start, 0.0);
    let before: BTreeMap<VehicleId, f64> = (simulation.vehicles().vehicles())
        .map(|vehicle| (vehicle.id(), vehicle.state.travelled))
        .collect();
    println!(
        "{scenery}: {} vehicles, {} drivers",
        before.len(),
        simulation.drivers().iter().count()
    );
    let watched = std::env::var("RSZ_WATCH").ok();
    let every = std::env::var("RSZ_TRACE")
        .ok()
        .and_then(|every| every.parse().ok());
    let every = every.unwrap_or(5.0);
    let mut next_line = 0.0;
    let mut trains: BTreeMap<VehicleId, Train> = BTreeMap::new();
    let mut counts: BTreeMap<&'static str, usize> = BTreeMap::new();
    let begin = Instant::now();
    for frame in 0..(seconds / FRAME) as u64 {
        simulation.step();
        let now = simulation.time();
        if watched.is_some() && now >= next_line {
            next_line = now + every;
            for name in watched.iter().flat_map(|names| names.split(',')) {
                let Some(id) = simulation.vehicles().find(name) else {
                    continue;
                };
                let speed = simulation.vehicles().fleet().vehicle(id);
                let speed = speed.map_or(0.0, |vehicle| vehicle.state.body.velocity * 3.6);
                let track = simulation
                    .vehicles()
                    .vehicle(id)
                    .and_then(|vehicle| vehicle.track());
                let track = track.and_then(|track| simulation.network().track(track));
                let track = track.and_then(|track| track.name.as_deref()).unwrap_or("-");
                let told = simulation.driver(id);
                let told = told.map_or_else(String::new, |driver| state(&simulation, &content, driver));
                println!("    {now:.1} s {name}: {speed:.1} km/h on {track}; {told}");
            }
        }
        for happening in simulation.take_happenings() {
            match happening {
                Happening::Accident(notice) => {
                    let what = match &notice {
                        Notice::Derailed { .. } => "derailed",
                        Notice::BufferStop { .. } => "hit a buffer stop",
                        Notice::RunThrough { .. } => "ran through a switch",
                    };
                    *counts.entry(what).or_default() += 1;
                    let text = notice.content().text;
                    println!(
                        "{scenery}:   {now:.0} s: {} {what}: {text}",
                        name(&simulation, notice.vehicle())
                    );
                }
                Happening::Switch { track, path } if watched.is_some() => {
                    let name = simulation
                        .network()
                        .track(track)
                        .and_then(|track| track.name.as_deref());
                    println!("    {now:.1} s: {} to {path}", name.unwrap_or("a switch"));
                }
                Happening::Vehicle(event) => {
                    let what = match event.event {
                        Event::CouplerBroke { .. } => "broke a coupler",
                        Event::Crushed { .. } => "was crushed",
                        _ => continue,
                    };
                    *counts.entry(what).or_default() += 1;
                    println!(
                        "{scenery}:   {now:.0} s: {} {what}",
                        name(&simulation, event.vehicle)
                    );
                }
                Happening::Driver(telling) => match telling.what {
                    Told::PassedAtDanger(event) => {
                        *counts.entry("passed at danger").or_default() += 1;
                        let speed = simulation.vehicles().fleet().vehicle(telling.by);
                        println!(
                            "{scenery}:   {now:.0} s: {} passed {} at danger at {:.0} km/h; {}",
                            name(&simulation, telling.by),
                            sign(&content, Some(event)),
                            speed.map_or(0.0, |vehicle| vehicle.state.body.speed),
                            simulation
                                .driver(telling.by)
                                .map_or_else(String::new, |driver| state(&simulation, &content, driver)),
                        );
                    }
                    Told::SignalPassed(_) => *counts.entry("signals").or_default() += 1,
                    Told::Station(visit) => {
                        *counts.entry("stations").or_default() += 1;
                        let Some(driver) = simulation.driver(telling.by) else {
                            continue;
                        };
                        if visit.kind == StationVisit::Ready {
                            continue;
                        }
                        let train = trains.entry(telling.by).or_default();
                        train.stations += 1;
                        let early = driver.service.run.latency();
                        let first = *train.first.get_or_insert(early);
                        if early < first.min(0.0) - LATE && !train.late_told {
                            train.late_told = true;
                            *counts.entry("late").or_default() += 1;
                            println!(
                                "{scenery}:   {now:.0} s: {} is {:.1} min late at {} (first {first:.1}); seconds {:?}; {}",
                                name(&simulation, telling.by),
                                -early,
                                visit.station,
                                train.spent,
                                state(&simulation, &content, driver),
                            );
                        }
                    }
                    Told::BrakesNotCharged { .. } => *counts.entry("brakes not charged").or_default() += 1,
                    Told::PowerStall { .. } => *counts.entry("without voltage").or_default() += 1,
                    Told::TimetableUnreadable { .. } => {
                        *counts.entry("timetables not read").or_default() += 1
                    }
                    _ => {}
                },
                _ => {}
            }
        }
        if frame % 50 != 0 {
            continue;
        }
        // a cab its driver has left for the other one doesn't stand and wait
        for (id, train) in &mut trains {
            if simulation.driver(*id).is_none() {
                (train.stands_since, train.told) = (None, false);
            }
        }
        for driver in simulation.drivers().iter() {
            let Some(vehicle) = simulation.vehicles().vehicle(driver.vehicle) else {
                continue;
            };
            if !driver.flags.primary || !vehicle.is_rail() {
                continue;
            }
            let train = trains.entry(driver.vehicle).or_default();
            let speed = simulation.vehicles().fleet().vehicle(driver.vehicle);
            let speed = speed.map_or(0.0, |vehicle| vehicle.state.body.speed);
            *train.spent.entry(spent(driver, speed)).or_default() += 1;
            if speed > 0.1 {
                train.stands_since = None;
                train.told = false;
                continue;
            }
            let since = *train.stands_since.get_or_insert(now);
            if now - since < LONG_STAND || train.told {
                continue;
            }
            train.told = true;
            match reason(driver) {
                Some(why) => *counts.entry(why).or_default() += 1,
                None => {
                    *counts.entry("without a reason").or_default() += 1;
                    println!(
                        "{scenery}:   {now:.0} s: {} stands without a reason; {}",
                        vehicle.name(),
                        state(&simulation, &content, driver)
                    );
                }
            }
        }
    }
    let ways: Vec<f64> = simulation
        .drivers()
        .iter()
        .filter_map(|driver| {
            let vehicle = simulation.vehicles().vehicle(driver.vehicle)?;
            Some((vehicle.state.travelled - before.get(&driver.vehicle)?).abs())
        })
        .collect();
    println!(
        "{scenery}: {seconds:.0} s in {:.0} s; {} went, {:.0} km together; {counts:?}",
        begin.elapsed().as_secs_f64(),
        ways.iter().filter(|way| **way > 1.0).count(),
        ways.iter().sum::<f64>() / 1000.0,
    );
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn an_hour_of_traffic() {
    let Some(folder) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let layer = Layer::scan(LayerSource::installation(&folder)).expect("the installation can be read");
    let files = Vfs::new(vec![Arc::new(layer)]).expect("one layer has no conflicts");
    let seconds = std::env::var("RSZ_SECONDS").ok();
    let seconds = seconds.and_then(|seconds| seconds.parse().ok()).unwrap_or(3600.0);
    for scenery in std::env::var("RSZ_SCENERY")
        .unwrap_or("td.scn".to_owned())
        .split(',')
    {
        play(&files, scenery, seconds);
    }
}
