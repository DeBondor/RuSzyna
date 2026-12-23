// SPDX-License-Identifier: MPL-2.0
//! Trains which drive by themselves: on the small world of RuSzyna, and on an installation (`RSZ_MASZYNA_DIR`). Run with
//! `cargo test --release -p rsz-ai --test driving -- --ignored --nocapture`. `RSZ_TRACE` = seconds between the lines tells what
//! each driver does.

mod support;

use rsz_ai::Told;
use rsz_ai::told::{StationVisit, Visit};
use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::Couplings;
use support::{Content, FRAME, Session, tell, trace};

/// What became of a drive.
#[derive(Debug, Default)]
struct Drive {
    /// When the train first went at 1 km/h, and at 20 km/h \[s\].
    moved: Option<f64>,
    under_way: Option<f64>,
    /// The highest speed \[km/h\], and by how much the limit of the track under the head was exceeded at the most.
    fastest: f64,
    over_limit: f64,
    /// The highest pressure in the cylinders on the way \[bar\].
    brakes: f64,
    /// How far it went \[m\].
    way: f64,
    /// Where it stood for 5 s and more: when, after how many metres, how far the place ahead was which the table had.
    stops: Vec<(f64, f64, f64)>,
    /// The stops at stations: the name, how far the head stood from where it was to stop, and when.
    stations: Vec<(String, f64, f64)>,
    dangers: Vec<String>,
}

/// Drives for so many seconds, or until `done`.
fn drive(
    session: &mut Session<'_>,
    id: VehicleId,
    seconds: f64,
    done: impl Fn(&Session<'_>, &Drive) -> bool,
) -> Drive {
    let mut drive = Drive::default();
    let start = session.vehicles.vehicle(id).expect("there").state.travelled;
    let (mut standing, mut next_line) = (0.0, 0.0);
    let trace = trace();
    let frames = (seconds / FRAME) as usize;
    for _ in 0..frames {
        session.frame();
        for telling in session.drivers.take_told() {
            match telling.what {
                Told::PassedAtDanger(sign) => {
                    let name = session.name(telling.by).to_owned();
                    drive
                        .dangers
                        .push(format!("{name} passed {sign:?} at {:.1} s", session.now));
                }
                Told::Station(Visit {
                    kind: StationVisit::Stopped,
                    station,
                    distance,
                    stop_at,
                    ..
                }) if telling.by == id => {
                    drive.stations.push((station, distance - stop_at, session.now));
                }
                _ => {}
            }
        }
        if trace.is_some_and(|every| {
            session.now >= next_line && {
                next_line += every;
                true
            }
        }) {
            tell(session, id);
        }
        let own = session.state(id);
        let speed = own.body.speed;
        drive.way = (session.vehicles.vehicle(id).expect("there").state.travelled - start).abs();
        drive.fastest = drive.fastest.max(speed);
        let limit = own.body.track.max_speed;
        if limit > 0.0 {
            drive.over_limit = drive.over_limit.max(speed - limit);
        }
        if speed > 1.0 {
            drive.moved.get_or_insert(session.now);
        }
        if speed > 20.0 {
            drive.under_way.get_or_insert(session.now);
        }
        if drive.under_way.is_some() {
            drive.brakes = drive.brakes.max(own.air.brakes.cylinder_pressure);
        }
        if speed > 0.05 || drive.moved.is_none() {
            standing = 0.0;
        } else {
            let before = standing;
            standing += FRAME;
            if before < 5.0 && standing >= 5.0 {
                let ahead = session
                    .drivers
                    .get(id)
                    .map_or(0.0, |driver| driver.speeds.distance);
                drive.stops.push((session.now - 5.0, drive.way, ahead));
            }
        }
        if done(session, &drive) {
            break;
        }
    }
    drive
}

fn report(what: &str, session: &Session<'_>, id: VehicleId, drive: &Drive) {
    let train = session.vehicles.train(id, End::Front, Couplings::COUPLER);
    let mass: f64 = train
        .iter()
        .map(|(id, _)| session.state(*id).body.mass.total)
        .sum();
    println!("{what}: {} vehicles, {:.0} t; {:.0} s, {:.1?} of it the drivers", train.len(), mass / 1000.0, session.now, session.thinking);
    println!(
        "    moved after {:.1?} s, 20 km/h after {:.1?} s, at most {:.1} km/h and {:.1} over the limit, {:.2} bar, {:.0} m",
        drive.moved, drive.under_way, drive.fastest, drive.over_limit, drive.brakes, drive.way
    );
    for (time, way, ahead) in &drive.stops {
        println!("    stood at {time:.1} s after {way:.1} m, {ahead:.1} m before the place it made for");
    }
    for (station, short, time) in &drive.stations {
        println!("    {station}: {short:.1} m short of the stop at {time:.1} s");
    }
    for bad in drive
        .dangers
        .iter()
        .chain(&session.accidents)
        .chain(&session.lost)
    {
        println!("    {bad}");
    }
}

#[test]
fn the_first_drive_from_testowo_to_probowice() {
    let content = Content::testowo();
    let mut session = Session::new(&content, "testowo_jazda.scn");
    println!("{:?}", session.lost);
    let id = session.vehicles.find("tek4-007").expect("the scenery has it");
    let result = drive(&mut session, id, 900.0, |session, drive| {
        drive.stops.len() > 1 && session.driver(id).service.run.index > 2
    });
    report("testowo_jazda", &session, id, &result);
    assert_eq!(result.dangers, [""; 0]);
    assert_eq!(session.accidents, [""; 0]);
    assert!(result.over_limit < 5.0);
}
