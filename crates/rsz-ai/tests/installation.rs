// SPDX-License-Identifier: MPL-2.0
//! The drivers of real sceneries drive their trains for a while: none may pass a signal at stop, nor break his train. Run with
//! `cargo test --release -p rsz-ai --test installation -- --ignored --nocapture`.
//! `RSZ_SCENERY` names other sceneries, with commas between them; `RSZ_SECONDS` another time.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Instant;

use rsz_ai::table::Source;
use rsz_ai::{Drivers, Orders, Told};
use rsz_core::VehicleId;
use support::{Content, FRAME, Session, on_one_thread, tell, trace};

fn run(content: &Content, name: &str, seconds: f64) {
    let mut session = Session::new(content, name);
    let mut told: BTreeMap<&str, usize> = BTreeMap::new();
    let (mut dangers, mut stops) = (Vec::new(), Vec::new());
    let (mut signals, mut most, mut fastest) = (BTreeSet::new(), 0, 0.0_f64);
    let start = Instant::now();
    let before: BTreeMap<VehicleId, f64> = (session.vehicles.vehicles())
        .map(|vehicle| (vehicle.id(), vehicle.state.travelled))
        .collect();
    let mut next_line = 0.0;
    let watched = std::env::var("RSZ_WATCH").ok();
    for frame in 0..(seconds / FRAME) as usize {
        session.frame();
        if let (Some(every), Some(id)) = (
            trace(),
            watched.as_ref().and_then(|name| session.vehicles.find(name)),
        ) && session.now >= next_line
        {
            next_line += every;
            tell(&session, id);
        }
        for telling in session.drivers.take_told() {
            let by = session.name(telling.by).to_owned();
            let kind = match &telling.what {
                Told::PassedAtDanger { .. } => {
                    dangers.push(format!("{:.1} s, {by}: {:?}", session.now, telling.what));
                    "passed at danger"
                }
                Told::SignalPassed(_) => "passed",
                Told::Station(visit) => {
                    let short = visit.distance - visit.stop_at;
                    stops.push(format!(
                        "{:.0} s, {by}: {:?} at {}, {short:.1} m before the place to stop at",
                        session.now, visit.kind, visit.station
                    ));
                    "station"
                }
                Told::TimetableUnreadable { .. } => "timetable not read",
                Told::HornRequested { .. } => "horn",
                Told::Destination { .. } => "destination",
                Told::DestinationOver => "destination over",
                Told::Announcement { .. } => "announcement",
                Told::OrderDropped(_) => "order dropped",
                Told::PowerStall { .. } => "power stall",
                Told::BrakesNotCharged { .. } => "brakes not charged",
                Told::OrdersChanged { .. } => continue,
                _ => "other",
            };
            *told.entry(kind).or_default() += 1;
        }
        if frame % 50 == 0 {
            for driver in session.drivers.iter() {
                fastest = fastest.max(session.state(driver.vehicle).body.speed);
                let points = &driver.table.points;
                most = most.max(points.len());
                let signs = points
                    .iter()
                    .filter(|point| matches!(point.source, Some(Source::Event(_))));
                signals.extend(signs.map(|point| format!("{:?}", point.source)));
            }
        }
    }
    let count = session.drivers.iter().count();
    let ran: Vec<(f64, VehicleId)> = session
        .drivers
        .iter()
        .filter_map(|driver| {
            let vehicle = session.vehicles.vehicle(driver.vehicle)?;
            let way = (vehicle.state.travelled - before.get(&driver.vehicle)?).abs();
            Some((way, driver.vehicle))
        })
        .collect();
    let trains = session
        .drivers
        .iter()
        .filter(|driver| driver.assignment.list.current().any(Orders::OBEY_TRAIN))
        .count();
    let mut text = format!(
        "{name}: {} vehicles, {} not placed, {count} drivers, {trains} with a train on the line, {} commands of events\n    \
         {seconds} s in {:.2?}; {:.2?} of it for the drivers, their longest turn {:.1?} (vehicle {}, {:.1} s); up to {most} \
         places ahead, {} signs seen\n    {} trains ran, {:.1} km together, at most {fastest:.0} km/h; told: {told:?}",
        session.vehicles.ids().len(),
        session.lost.len(),
        session.commands,
        start.elapsed(),
        session.thinking,
        session.longest.0,
        session.longest.1.0,
        session.longest.2,
        signals.len(),
        ran.iter().filter(|(metres, _)| *metres > 1.0).count(),
        ran.iter().map(|(metres, _)| metres).sum::<f64>() / 1000.0,
    );
    for (way, id) in ran.iter().filter(|(metres, _)| *metres > 1.0) {
        text += &format!("\n    {}: {way:.0} m", session.name(*id));
    }
    for line in dangers.iter().chain(&session.accidents).chain(&stops) {
        text += &format!("\n    {line}");
    }
    for driver in session.drivers.iter() {
        let speeds = &driver.speeds;
        assert!(speeds.desired.is_finite() && speeds.next.is_finite() && speeds.distance.is_finite());
    }
    let bytes = postcard::to_allocvec(&session.drivers).expect("they can be written");
    let read: Drivers = postcard::from_bytes(&bytes).expect("and read");
    assert!(
        read == session.drivers,
        "{name}: the drivers saved and read are others"
    );
    println!(
        "{text}\n    a state of {} bytes, {} a driver",
        bytes.len(),
        bytes.len() / count.max(1)
    );
    assert!(dangers.is_empty(), "{name}: passed at danger");
    assert!(session.accidents.is_empty(), "{name}: accidents");
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn drivers_of_sceneries_drive_their_trains() {
    let Some(content) = Content::installation() else {
        return;
    };
    let usual = "td.scn,zwierzyniec_sm42.scn,calkowo_osobowy.scn".to_owned();
    let seconds = std::env::var("RSZ_SECONDS")
        .ok()
        .and_then(|time| time.parse().ok());
    for name in std::env::var("RSZ_SCENERY").unwrap_or(usual).split(',') {
        on_one_thread(|| run(&content, name, seconds.unwrap_or(300.0)));
    }
}
