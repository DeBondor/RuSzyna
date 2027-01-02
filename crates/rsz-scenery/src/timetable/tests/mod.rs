// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_timetable.cpp, tests/unit/test_timetable_start.cpp
//! The timetables of the C++ tests, which are made up, not from the game.

use proptest::prelude::*;
use rsz_text::MemoryFiles;

use super::*;

mod characterisation;
mod json;
mod names;

/// The header, three stations, a change of the speed at the second one.
const TEXT: &str = "\
\x20___________________________________________________________________
[ Rodzaj i numer pociagu                         | Os1234           ]
[ Kategoria                                      | Os               ]
%FLAGS%[________________________________________________|__________________]
[                                                | Gorna            ]
[ Relacja pociagu                                | Dolna            ]
[________________________________________________|__________________]
[ Wymagany % ciezaru hamujacego                  |  60%             ]
[________________________________________________|__________________]
[ Seria i obciazenie lokomotywy                  |  EN57  120       ]
[________________________________________________|__________________]
[ 1.13  | 60  | Gorna                            1    |    |        ]
[       |     | %WARE1%                          1  12.47  |        ]
[       |     |----------------------------------1---------|--------]
[ 5.06  |_____| Srodkowa                         1  12.54  | 7      ]
[       | 40  | %WARE2%                          1  12.55  |        ]
[       |     |----------------------------------1---------|--------]
[ 9.16  |     | Dolna                            2  13.01  | 6      ]
[       |     | %WARE3%                          2    |    |        ]
[_______|_____|__________________________________2_________|________]
";

fn text_with(flags: &str, wares: [&str; 3]) -> String {
    let [first, second, third] = wares;
    TEXT.replace("%FLAGS%", flags)
        .replace("%WARE1%", first)
        .replace("%WARE2%", second)
        .replace("%WARE3%", third)
}

fn plain() -> String {
    text_with("", ["R2,H", "po", "R3"])
}

fn read(text: &str) -> Result<Timetable, Box<Unread>> {
    Timetable::from_text("file", text, "file.txt", &Diagnostics::default())
}

fn flags(
    doors: Option<bool>,
    doorstep: Option<bool>,
    conductor: Option<bool>,
    brake_test: Option<bool>,
) -> ServiceFlags {
    ServiceFlags {
        central_doors: doors,
        doorstep,
        conductor,
        brake_test,
    }
}

const YES: Option<bool> = Some(true);
const NO: Option<bool> = Some(false);

fn at(hour: i32, minute: f32) -> Option<Clock> {
    Some(Clock { hour, minute })
}

#[test]
fn a_timetable_is_read() {
    let data = read(&plain()).unwrap();
    assert_eq!((data.train.as_str(), data.category.as_str()), ("Os1234", "Os"));
    assert_eq!(
        (data.from.ascii.as_str(), data.to.ascii.as_str()),
        ("Gorna", "Dolna")
    );
    assert_eq!(
        (data.brake_percent, data.engine.as_str(), data.load),
        (60.0, "EN57", 120.0)
    );
    let [first, second, last] = data.stops.as_slice() else {
        panic!("{} stops", data.stops.len());
    };
    assert_eq!((first.station.ascii.as_str(), first.km), ("Gorna", 1.13));
    assert_eq!((first.arrival, first.departure), (None, at(12, 47.0)));
    assert_eq!((first.ware.as_str(), first.radio_channel), ("R2,H", Some(2)));
    assert_eq!(second.station.ascii, "Srodkowa");
    assert_eq!((second.arrival, second.departure), (at(12, 54.0), at(12, 55.0)));
    assert_eq!(
        (second.ride, second.ware.as_str(), second.radio_channel),
        (7.0, "po", None)
    );
    assert_eq!((last.station.ascii.as_str(), last.tracks), ("Dolna", 2));
    // the departure is the arrival, for the delay
    assert_eq!((last.arrival, last.departure), (at(13, 1.0), at(13, 1.0)));
    assert_eq!(last.radio_channel, Some(3));
    // 60 km/h up to the change at the second station
    assert_eq!(
        data.stops.iter().map(|stop| stop.speed).collect::<Vec<_>>(),
        [Some(60.0), Some(60.0), Some(40.0)]
    );
    assert!(data.flags.is_empty() && data.stops.iter().all(|stop| stop.flags.is_empty()));
}

#[test]
fn flags_of_the_header_are_of_the_whole_train() {
    let row = "[ Flagi AI                                      | kierownik=nie, proba_hamulca=nie ]\n";
    let data = read(&text_with(row, ["R2,H", "po", "R3"])).unwrap();
    assert_eq!(data.flags, flags(None, None, NO, NO));
    assert!(data.stops.iter().all(|stop| stop.flags == data.flags));
    assert_eq!(
        (data.category.as_str(), data.from.ascii.as_str(), data.stops.len()),
        ("Os", "Gorna", 3)
    );
}

#[test]
fn flags_of_a_station_hold_from_it_on() {
    let wares = ["R2,H", "po,stopien=nie,drzwi_centralne=tak", "R3,stopien=tak"];
    let data = read(&text_with("[ Flagi AI | proba_hamulca=nie ]\n", wares)).unwrap();
    assert_eq!(data.stops[0].flags, flags(None, None, None, NO));
    assert_eq!(data.stops[1].flags, flags(YES, NO, None, NO));
    assert_eq!(data.stops[2].flags, flags(YES, YES, None, NO));
    assert_eq!(
        (data.stops[1].ware.as_str(), data.stops[2].ware.as_str()),
        ("po", "R3")
    );
    assert_eq!(data.stops[2].radio_channel, Some(3));
}

#[test]
fn flags_change_nothing_else() {
    let wares = [
        "kierownik=tak,R2,H",
        "po,drzwi_centralne=tak",
        "R3,stopien=nie,proba_hamulca=nie",
    ];
    let mut flagged = read(&text_with("[ Flagi AI | kierownik=nie ]\n", wares)).unwrap();
    flagged.flags = ServiceFlags::default();
    for stop in &mut flagged.stops {
        stop.flags = ServiceFlags::default();
    }
    assert_eq!(flagged, read(&plain()).unwrap());
}

#[test]
fn what_is_no_flag_stays_in_the_ware() {
    let take = |ware: &str| {
        let (mut flags, mut messages) = (ServiceFlags::default(), Vec::new());
        let rest = flags.take_from(ware, &mut |message| messages.push(message));
        (rest, flags, messages.len())
    };
    assert_eq!(take("po,,R2"), ("po,,R2".to_owned(), ServiceFlags::default(), 0));
    assert_eq!(take(""), (String::new(), ServiceFlags::default(), 0));
    assert_eq!(
        take("po,foo=1,kierownik=moze,R2"),
        ("po,foo=1,R2".to_owned(), ServiceFlags::default(), 2)
    );
    assert_eq!(
        take("Kierownik=NIE,STOPIEN=1,ph"),
        ("ph".to_owned(), flags(None, YES, NO, None), 0)
    );
}

#[test]
fn a_cut_timetable_is_an_error() {
    let text = plain();
    let cut = |mark: &str| read(&text[..text.find(mark).unwrap()]).unwrap_err();
    for mark in ["Srodkowa", "Wymagany", "Rodzaj"] {
        assert_eq!(cut(mark).fault, Fault::Truncated, "{mark}");
    }
    // between two stations: the row which is expected isn't there
    let unread = cut("[ 9.16");
    assert_eq!((unread.fault, unread.read.stops.len()), (Fault::NoRow, 3));
}

#[test]
fn there_is_a_limit_on_the_stops() {
    let text = plain();
    let (begin, end) = (text.find("[ 5.06").unwrap(), text.find("[ 9.16").unwrap());
    let long = [&text[..begin], &text[begin..end].repeat(MOST_STOPS), &text[end..]].concat();
    let unread = read(&long).unwrap_err();
    assert_eq!(
        (unread.fault, unread.read.stops.len()),
        (Fault::TooLong, MOST_STOPS)
    );
}

#[test]
fn the_first_stop_is_where_the_train_starts() {
    let arrival = |station: &str, from: &str| {
        let text = plain()
            .replacen("| Gorna ", &format!("| {from} "), 1)
            .replace("| 60  | Gorna", &format!("| 60  | {station}"));
        read(&text).unwrap().with_start().stops[0].arrival
    };
    for (station, from) in [
        ("Stacja1", "Stacja1"),
        ("ZAGORZ", "Zagorz"),
        ("Leosin", "LEOSIN"),
        ("ZAGÓRZ", "Zagorz"),
    ] {
        assert_eq!(arrival(station, from), at(12, 47.0), "{station} {from}");
    }
    for (station, from) in [
        ("Tarnawa_Dolna", "Zagorz"),
        ("Nowy_Zagorz", "Zagorz"),
        ("Zagorz", "Nowy_Zagorz"),
        ("Zagorz_Towarowy", "Zagorz"),
        ("Stacja_1", "Stacja-1"),
    ] {
        assert_eq!(arrival(station, from), None, "{station} {from}");
    }
}

#[test]
fn a_name_is_a_file_or_a_speed() {
    let mut files = MemoryFiles::default();
    files.insert("scenery/td/os1.txt", plain());
    let diagnostics = Diagnostics::default();
    let load = |name| Timetable::load(&files, name, &diagnostics);
    let read = load("td\\os1").unwrap();
    assert_eq!(
        (read.train.as_str(), read.stops[0].arrival),
        ("Os1234", at(12, 47.0))
    );
    assert_eq!(load("50").unwrap().speed_limit, Some(50.0));
    for name in ["10", "200", "os2", "none"] {
        assert_eq!(load(name).unwrap_err().fault, Fault::Missing, "{name}");
    }
    assert!(diagnostics.is_empty());
    files.insert("scenery/td/os1.json", "{}");
    assert_eq!(
        Timetable::load(&files, "td/os1", &diagnostics)
            .unwrap()
            .stops
            .len(),
        3
    );
    assert!(diagnostics.is_empty());
    files.insert("scenery/td/os1.json", "{");
    assert_eq!(
        Timetable::load(&files, "td/os1", &diagnostics)
            .unwrap()
            .stops
            .len(),
        3
    );
    assert_eq!(diagnostics.list()[0].at.file.as_ref(), "scenery/td/os1.json");
}

#[test]
fn times_move_round_the_clock() {
    let times = |minutes| {
        let moved = read(&plain()).unwrap().moved(minutes);
        (
            moved.stops[0].arrival,
            moved.stops[0].departure,
            moved.stops[2].arrival,
        )
    };
    assert_eq!(times(0), (None, at(12, 47.0), at(13, 1.0)));
    assert_eq!(times(13), (None, at(13, 0.0), at(13, 14.0)));
    assert_eq!(times(-13 * 60), (None, at(23, 47.0), at(0, 1.0)));
    assert_eq!(times(24 * 60 * 3 + 1), (None, at(12, 48.0), at(13, 2.0)));
}

proptest! {
    #[test]
    fn garbage_gives_a_timetable_or_an_error(
        words in prop::collection::vec(
            prop::sample::select(vec![
                "[", "|", "]", "1", "2", "12.54", "x", "\n", "___________________", "[______________", "_______|", "|_____|",
                "_|_", "Rodzaj", "Relacja", "Wymagany", "Seria", "Flagi", "kierownik=nie,", "R1,pt", "ź=", "-1", "9e99",
            ]),
            0..300,
        ),
        at in 0..1500_usize,
    ) {
        let _ = read(&words.join(" "));
        let _ = read(&words.concat());
        let mut damaged = plain();
        damaged.insert_str(at.min(damaged.len()), &words.join(" "));
        let _ = read(&damaged);
    }

    #[test]
    fn garbage_is_no_json_timetable(json in ".*", version in any::<f64>(), stop in ".*") {
        let read = |json: &str| Timetable::from_json("x", json.as_bytes(), "x.json", &Diagnostics::default());
        let _ = read(&json);
        let _ = read(&format!(r#"{{"format":"sksrj-timetable","version":{version:e},"stations":[{json}]}}"#));
        let _ = read(&serde_json::json!({
            "format": "sksrj-timetable", "version": 1, "train": stop,
            "stations": [{"name": stop, "km": version, "arrival": version, "stop": true, "ware": [stop]}],
            "card": [{"width": 1, "height": version, "ops": [["polygon", [version]], ["text", stop], [stop]]}],
        }).to_string());
    }
}
