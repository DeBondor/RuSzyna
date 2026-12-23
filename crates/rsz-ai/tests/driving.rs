// SPDX-License-Identifier: MPL-2.0
//! Trains which drive by themselves: on the small world of RuSzyna's own, and with real vehicles on small sceneries of an
//! installation (`RSZ_MASZYNA_DIR`). Run with
//! `cargo test --release -p rsz-ai --test driving -- --ignored --nocapture`. `RSZ_TRACE` = seconds between the lines tells what
//! each driver does.

mod support;

use rsz_ai::Told;
use rsz_ai::told::{StationVisit, Visit};
use rsz_core::{End, VehicleId};
use rsz_vehicle_def::fiz::Couplings;
use support::{Content, FRAME, Session, on_one_thread, tell, trace};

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
    /// Where it stood for 5 s and more: when, after how many metres, how far the place was it made for, and why.
    stops: Vec<(f64, f64, f64)>,
    /// The stops at stations: the name, how far the head stood before the place to stop at, and when.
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
    for _ in 0..(seconds / FRAME) as usize {
        session.frame();
        for telling in session.drivers.take_told() {
            match telling.what {
                Told::PassedAtDanger(sign) => {
                    let name = session.name(telling.by).to_owned();
                    drive
                        .dangers
                        .push(format!("{:.1} s: {name} passed {sign:?} at danger", session.now));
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
        if let Some(every) = trace
            && session.now >= next_line
        {
            next_line += every;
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
    let mut text = format!(
        "{what}: {} vehicles, {:.0} t; {:.0} s, {:.1?} of it the drivers\n    moved after {:.1} s, 20 km/h after {:.1} s, at most \
         {:.1} km/h and {:.1} over the limit of the track, {:.2} bar, {:.0} m",
        train.len(),
        mass / 1000.0,
        session.now,
        session.thinking,
        drive.moved.unwrap_or(f64::NAN),
        drive.under_way.unwrap_or(f64::NAN),
        drive.fastest,
        drive.over_limit,
        drive.brakes,
        drive.way
    );
    for (time, way, ahead) in &drive.stops {
        text += &format!(
            "\n    stood at {time:.1} s after {way:.1} m, {ahead:.1} m before the place it made for"
        );
    }
    for (station, short, time) in &drive.stations {
        text += &format!("\n    {station}: {short:.1} m before the place to stop at, at {time:.1} s");
    }
    for bad in drive
        .dangers
        .iter()
        .chain(&session.accidents)
        .chain(&session.lost)
    {
        text += &format!("\n    {bad}");
    }
    println!("{text}");
}

/// Nothing went wrong.
fn check(session: &Session<'_>, drive: &Drive, most_over: f64) {
    assert_eq!(drive.dangers, [""; 0]);
    assert_eq!(session.accidents, [""; 0]);
    assert_eq!(session.lost, [""; 0]);
    assert!(
        drive.over_limit < most_over,
        "{} km/h over the limit",
        drive.over_limit
    );
}

#[test]
fn the_first_drive_from_testowo_to_probowice() {
    on_one_thread(|| {
        let content = Content::testowo();
        let mut session = Session::new(&content, "testowo_jazda.scn");
        let id = session.vehicles.find("tek4-007").expect("the scenery has it");
        let result = drive(&mut session, id, 700.0, |_, drive| !drive.stops.is_empty());
        report("testowo_jazda", &session, id, &result);
        check(&session, &result, 3.0);
        // the departure is at 10:05, not a second before
        assert!((300.0..310.0).contains(&result.moved.expect("it moved")));
        // the head within 10 m before the board
        let [_, (station, short, time)] = &result.stations[..] else {
            panic!("{:?}", result.stations);
        };
        assert_eq!(station, "Probowice");
        assert!((0.0..10.0).contains(short) && *time < 620.0);
    });
}

/// A train of the installation: what it is called, its vehicles, and the driver's name.
struct Train {
    name: &'static str,
    vehicles: String,
}

fn vehicle(name: &str, model: &str, driver: &str, coupling: u32, load: &str) -> String {
    format!("node -1 0 {name} dynamic {model} 0 {driver} {coupling} {load} enddynamic\n")
}

/// Wagons all alike behind an engine.
fn wagons(count: usize, model: &str, coupling: u32, load: &str) -> String {
    let coupling = |number| if number + 1 == count { 0 } else { coupling };
    (0..count)
        .map(|number| vehicle(&format!("w{number}"), model, "nobody", coupling(number), load))
        .collect()
}

/// Those of the task: a locomotive of the EU07 family with coaches, a unit, a shunter with a few wagons, a long freight train.
fn trains() -> [Train; 4] {
    let coach = r"pkp\bdhpumn_v3 bdhpumn_50512608068-6 BDHPUMN_TAPICERKA_1";
    let coal = r"pkp\412w_v2 31515362022-6 412W";
    [
        Train {
            name: "EU07 with 4 coaches",
            vehicles: vehicle("head", r"pkp\4e_v1 4e-004 4e", "headdriver", 3, "0")
                + &wagons(4, coach, 3, "0"),
        },
        Train {
            name: "EN57",
            vehicles: vehicle(
                "head",
                r"pkp\en57_v2 EN57-1000ra EN57RA_GSO_WKM1_KM_NS_N",
                "headdriver",
                255,
                "0",
            ) + &vehicle(
                "s",
                r"pkp\en57_v2 EN57-1000s EN57S_WKM1_KM_NS_S",
                "nobody",
                255,
                "0",
            ) + &vehicle(
                "rb",
                r"pkp\en57_v2 EN57-1000rb EN57RB_GSO_WKM1_KM_NS",
                "nobody",
                0,
                "0",
            ),
        },
        Train {
            name: "SM42 with 6 loaded wagons",
            vehicles: vehicle("head", r"pkp\sm42_v1 6d-284 6d", "headdriver", 3, "0")
                + &wagons(6, coal, 3, "40 coal"),
        },
        Train {
            name: "ET22 with 24 wagons of coal",
            vehicles: vehicle("head", r"pkp\et22_v3 201e-753 201e", "headdriver", 3, "0")
                + &wagons(24, coal, 3, "60 coal"),
        },
    ]
}

/// The text of a scenery without its trains, and where they'd begin.
fn without_trains(content: &Content, scenery: &str) -> (String, usize) {
    let mut text = content.text(scenery).expect("it is there").replace("\r\n", "\n");
    while let Some(start) = text.to_ascii_lowercase().find("\ntrainset ") {
        let end = text[start..]
            .to_ascii_lowercase()
            .find("endtrainset")
            .expect("every one ends");
        text.replace_range(start..start + end + "endtrainset".len(), "\n");
    }
    let start = text.find("FirstInit").expect("trains stand after it");
    (text, start)
}

/// Drives the trains side by side, each in a session of its own.
fn each_train(work: impl Fn(&Train) + Sync) {
    let trains = trains();
    std::thread::scope(|scope| {
        for train in &trains {
            let work = &work;
            scope.spawn(move || on_one_thread(|| work(train)));
        }
    });
}

/// From the station of `td.scn` by its timetable to the next stop, and on to where the way is closed.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn trains_drive_on_the_test_loop() {
    each_train(|train| {
        let Some(mut content) = Content::installation() else {
            return;
        };
        let (mut text, start) = without_trains(&content, "scenery/td.scn");
        let time = text.find("\ntime ").expect("it has one") + 1;
        let end = time + text[time..].find('\n').expect("a line ends");
        // the key which sets the way out is pressed by the clock
        let key = "node -1 0 rsz_way eventlauncher 0 0 0 -1 none 1034 keyctrl04 end\n";
        text += &format!(
            "\ntrainset td/rozklad tdo_n1734 0.0 0.1\n{}endtrainset\n",
            train.vehicles
        );
        text.insert_str(start, key);
        text.replace_range(time..end, "time 10:32 6:00 20:00 endtime");
        content.over.insert("scenery/rsz_drive.scn", text);
        let mut session = Session::new(&content, "rsz_drive.scn");
        let id = session.vehicles.find("head").expect("it was put down");
        let result = drive(&mut session, id, 1500.0, |_, drive| drive.stops.len() >= 3);
        report(&format!("td.scn, {}", train.name), &session, id, &result);
        check(&session, &result, 3.0);
        assert!(
            result
                .stations
                .iter()
                .any(|(station, short, _)| { station == "Przystanek" && (-1.0..30.0).contains(short) })
        );
    });
}

/// From Testowo to Próbowice, where the entry is held at stop for a minute after the train stands before it.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn trains_of_an_installation_drive_to_probowice() {
    each_train(|train| {
        let Some(mut content) = Content::testowo_and_installation() else {
            return;
        };
        let signals = "scenery/testowo/sygnaly.inc";
        let text = content.text(signals).expect("it is there");
        let entry = "event te_b_wjazd multiple 0 te_b_it1 ";
        assert!(text.contains(entry));
        let held =
            "event te_b_wjazd multiple 0 none te_b_a_s1 endevent\nevent rsz_wjazd multiple 0 te_b_it1 ";
        content.over.insert(signals, text.replace(entry, held));
        let (text, _) = without_trains(&content, "scenery/testowo_jazda.scn");
        let text = text.replace("time 10:00", "time 10:02")
            + &format!(
                "\ntrainset te101 te_t1_0300 170 0.1\n{}endtrainset\n",
                train.vehicles
            );
        content.over.insert("scenery/rsz_drive.scn", text);
        let mut session = Session::new(&content, "rsz_drive.scn");
        let id = session.vehicles.find("head").expect("it was put down");
        let first = drive(&mut session, id, 1500.0, |_, drive| !drive.stops.is_empty());
        report(
            &format!("testowo, {}, to the red signal", train.name),
            &session,
            id,
            &first,
        );
        check(&session, &first, 3.0);
        let head = session.vehicles.vehicle(id).expect("there").state.travelled;
        for _ in 0..(60.0 / FRAME) as usize {
            session.frame();
        }
        let crept = (session.vehicles.vehicle(id).expect("there").state.travelled - head).abs();
        assert!(crept < 1.0, "{crept} m at the red signal");
        session.launch("rsz_wjazd");
        let second = drive(&mut session, id, 900.0, |_, drive| !drive.stops.is_empty());
        report(
            &format!("testowo, {}, to the platform", train.name),
            &session,
            id,
            &second,
        );
        check(&session, &second, 3.0);
        let [(station, short, _)] = &second.stations[..] else {
            panic!("{}: {:?}", train.name, second.stations);
        };
        assert!(station == "Probowice" && (-1.0..30.0).contains(short));
    });
}

/// A track of 100 m with a train on it, which has nowhere to go: it may not run off its end.
#[test]
#[ignore = "needs a MaSzyna installation"]
fn nobody_leaves_a_track_which_leads_nowhere() {
    let Some(content) = Content::installation() else {
        return;
    };
    let mut session = Session::new(&content, "mini.scn");
    let id = session.vehicles.ids()[0];
    session.act(|around, drivers| {
        drivers.command(
            around,
            id,
            &rsz_events::Contents::new("Obey_train", [0.0, 0.0]),
            None,
        );
    });
    let result = drive(&mut session, id, 180.0, |_, _| false);
    report("mini", &session, id, &result);
    check(&session, &result, 1.0);
}

/// The freight train of `testowo_spacer`, which its driver takes over in the rear cab, and the passenger train before it.
#[test]
fn two_trains_meet_between_testowo_and_probowice() {
    on_one_thread(|| {
        let mut content = Content::testowo();
        let text = content.text("scenery/testowo_spacer.scn").expect("it is there");
        // its speed is along its train, whose tail he sits in
        let (forwards, backwards) = ("te602 te_b_t2_3350 110 0.1", "te602 te_b_t2_3350 110 -0.1");
        let text = text
            .replace("time 10:05", "time 10:12")
            .replace(forwards, backwards);
        assert!(text.contains(backwards));
        content.over.insert("scenery/rsz_drive.scn", text);
        let mut session = Session::new(&content, "rsz_drive.scn");
        let id = session.vehicles.find("tek4-007").expect("the scenery has it");
        let result = drive(&mut session, id, 700.0, |_, drive| !drive.stops.is_empty());
        report("train 103", &session, id, &result);
        check(&session, &result, 3.0);
        let id = session.vehicles.find("tek4-012").expect("the scenery has it");
        let result = drive(&mut session, id, 1500.0, |_, drive| !drive.stops.is_empty());
        report("train 602", &session, id, &result);
        check(&session, &result, 3.0);
        assert!(result.stations.iter().any(|(station, ..)| station == "Testowo"));
    });
}

/// Shunting on the second track of Testowo: an engine goes to three wagons and couples them, turns round and pulls them off, leaves
/// two of them, and goes on with the first.
#[test]
fn an_engine_couples_wagons_and_leaves_some() {
    on_one_thread(|| {
        let mut content = Content::testowo();
        // the distributor of a wagon doesn't take the independent brake: that of a locomotive does
        let engine = "dynamic/testowo/tek4.fiz";
        let text = content.text(engine).expect("it is there");
        content
            .over
            .insert(engine, text.replace("BrakeValve=ESt3", "BrakeValve=LSt"));
        let (text, _) = without_trains(&content, "scenery/testowo_jazda.scn");
        let text = text
            + "\ntrainset none te_a_t2_0233 60 0.01\nnode -1 0 engine dynamic testowo tek4_sliwka tek4 0 headdriver 3 0 \
               enddynamic\nendtrainset\ntrainset none te_a_t2_0359 110 0\n"
            + &(1..=3)
                .map(|number| {
                    let coupling = if number == 3 { 0 } else { 3 };
                    vehicle(
                        &format!("wagon{number}"),
                        "testowo twe1_rdza twe1",
                        "nobody",
                        coupling,
                        "20 coal",
                    )
                })
                .collect::<String>()
            + "endtrainset\n";
        content.over.insert("scenery/rsz_drive.scn", text);
        let mut session = Session::new(&content, "rsz_drive.scn");
        let id = session.vehicles.find("engine").expect("it was put down");
        let order = |session: &mut Session<'_>, text: &str, values| {
            let contents = rsz_events::Contents::new(text, values);
            session.act(|around, drivers| drivers.command(around, id, &contents, None));
        };
        let count = |session: &Session<'_>| session.vehicles.train(id, End::Front, Couplings::COUPLER).len();
        let place = |session: &Session<'_>| session.vehicles.vehicle(id).expect("there").state.frame.position;
        let start = place(&session);

        // to all of them, then back
        order(&mut session, "Shunt", [-1.0, -3.0]);
        let there = drive(&mut session, id, 300.0, |session, _| count(session) == 4);
        report("to the wagons", &session, id, &there);
        assert_eq!(count(&session), 4);
        let coupled_at = place(&session);
        let back = drive(&mut session, id, 120.0, |_, drive| drive.way > 40.0);
        report("back with them", &session, id, &back);
        assert!(back.way > 40.0 && place(&session).distance(start) < coupled_at.distance(start));

        // the engine and one wagon go on, the others stay
        order(&mut session, "Shunt", [1.0, 0.0]);
        let parted = drive(&mut session, id, 300.0, |session, _| count(session) == 2);
        report("with one wagon", &session, id, &parted);
        assert_eq!(count(&session), 2);
        let parted_at = place(&session);
        drive(&mut session, id, 60.0, |_, drive| drive.way > 15.0);
        assert!(place(&session).distance(coupled_at) > parted_at.distance(coupled_at) + 5.0);
        assert_eq!(session.accidents, [""; 0]);
    });
}
