// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_timetable_json.cpp

use serde_json::{Value, json};

use super::*;

fn exported() -> Value {
    json!({
        "format": "sksrj-timetable", "version": 1, "generator": "SKSRJ Timetable generator 1.0.0",
        "train": {"name": "ROJ1", "category": "ROJ", "from": "Żabia Góra", "to": "Dolna", "brakePercent": 64,
                  "engine": "EN57", "load": 126},
        "stations": [
            {"name": "Żabia Góra", "stopPoint": "Żabia Góra", "km": 1.5, "tracks": 2, "stop": true,
             "ware": ["ph", "R1", "H"], "vmax": 60, "departure": 372, "top": 71.5, "bottom": 116.95},
            {"name": "Las", "stopPoint": "Las_po", "km": 3, "tracks": 2, "stop": false, "ware": ["po"], "vmax": 110,
             "departure": 374.6, "top": 116.95, "bottom": 116.95},
            {"name": "Środkowa", "stopPoint": "Srodkowa_T", "km": 7.25, "tracks": 1, "stop": true,
             "ware": ["pt", "R1", "R4", "@", "stopien=nie"], "arrival": 1439.5, "departure": 1441,
             "top": 116.95, "bottom": 162.4},
            {"name": "Dolna", "km": 9, "tracks": 1, "stop": true, "ware": [], "vmax": 40, "arrival": 10,
             "top": 162.4, "bottom": 200}
        ],
        "card": [
            {"width": 419.53, "height": 250, "header": 71.5, "ops": [
                ["line", 1, 2, 3, 4, 0.5, "#000000"],
                ["rect", 10, 20, 30, 40, "#D9D9D9"],
                ["polygon", [0, 0, 5, 0, 5, 5], "#000000"],
                ["text", 11, 12, 13.5, 10, "bt", "23:50", "#A8A8A8"],
                ["text", 11, 12, 13.5, 10, "", "23:50", "#000000"],
                ["spiral", 1, 2, 3]
            ]},
            {"width": 419.53, "height": 100, "header": 0, "ops": []}
        ]
    })
}

fn read(source: &Value) -> Result<Timetable, Box<Unread>> {
    read_text(&source.to_string())
}

fn read_text(json: &str) -> Result<Timetable, Box<Unread>> {
    Timetable::from_json("roj1", json.as_bytes(), "roj1.json", &Diagnostics::default())
}

fn close(time: Option<Clock>, hour: i32, minute: f32) -> bool {
    time.is_some_and(|time| time.hour == hour && (time.minute - minute).abs() < 1e-3)
}

#[test]
fn the_train_and_its_stations() {
    let data = read(&exported()).unwrap();
    assert_eq!((data.train.as_str(), data.category.as_str()), ("ROJ1", "ROJ"));
    assert_eq!(data.from.ascii, "Zabia_Gora");
    assert_eq!(station_caption(&data.from.written), "Żabia Góra");
    assert_eq!(
        (data.brake_percent, data.engine.as_str(), data.load),
        (64.0, "EN57", 126.0)
    );
    let [first, passed, third, last] = data.stops.as_slice() else {
        panic!("{} stops", data.stops.len());
    };
    assert_eq!(
        (first.station.ascii.as_str(), first.km, first.tracks),
        ("Zabia_Gora", 1.5, 2)
    );
    // it stands there from its arrival on, though only the departure is given
    assert!(close(first.arrival, 6, 12.0) && close(first.departure, 6, 12.0));
    assert!(passed.arrival.is_none() && close(passed.departure, 6, 14.6));
    assert!(close(third.arrival, 23, 59.5) && close(third.departure, 0, 1.0));
    // the speed is the one before, when not given
    assert_eq!((third.tracks, third.speed), (1, Some(110.0)));
    assert!(last.station.ascii == "Dolna" && close(last.departure, 0, 10.0));
    // a station is found by the name of its board, not by the one shown
    assert!(stop_point_is_for(
        "PassengerStopPoint:las_PO",
        &passed.station.ascii
    ));
    assert_eq!(station_caption(&passed.station.written), "Las");
}

#[test]
fn the_ware_holds_what_it_does_in_the_other_timetables() {
    let stops = read(&exported()).unwrap().stops;
    let channels: Vec<_> = stops.iter().map(|stop| stop.radio_channel).collect();
    assert_eq!(channels, [Some(1), None, Some(4), None]);
    assert_eq!((stops[0].technical, stops[2].technical), (false, true));
    assert_eq!(stops[2].ware, "pt,R1,R4,@");
    assert!(stops[2].turns_round());
    assert_eq!(
        (
            stops[1].flags.doorstep,
            stops[2].flags.doorstep,
            stops[3].flags.doorstep
        ),
        (None, NO, NO)
    );
}

#[test]
fn the_card() {
    let data = read(&exported()).unwrap();
    let card = data.card.clone().unwrap();
    assert_eq!((card.pages.len(), card.pages[0].header), (2, 71.5));
    let elements = &card.pages[0].elements;
    assert_eq!(elements.len(), 5);
    assert!(matches!(
        elements[0].shape,
        Shape::Line {
            ends: [_, [3.0, 4.0]],
            ..
        }
    ));
    assert_eq!(
        elements[1].shape,
        Shape::Rectangle {
            corners: [[10.0, 20.0], [40.0, 60.0]]
        }
    );
    assert_eq!(elements[1].colour, [217; 3]);
    assert!(matches!(&elements[2].shape, Shape::Polygon { points } if points.len() == 3));
    assert_eq!(
        elements[3].shape,
        Shape::Text {
            start: [11.0, 12.0],
            width: 13.5,
            bold: true,
            clock: true,
            text: "23:50".into()
        }
    );
    assert_eq!(
        card.rows,
        [[71.5, 116.95], [116.95, 116.95], [116.95, 162.4], [162.4, 200.0]]
    );

    let text = |minutes, index: usize| {
        let card = data.clone().moved(minutes).card.unwrap();
        match &card.pages[0].elements[index].shape {
            Shape::Text { text, .. } => text.clone(),
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        (text(25, 3).as_str(), text(-25 * 60, 3).as_str()),
        ("00:15", "22:50")
    );
    // not a time of the timetable
    assert_eq!(text(25, 4), "23:50");
}

#[test]
fn files_which_cannot_be_read() {
    let fault = |json: &str| read_text(json).unwrap_err().fault;
    assert_eq!(fault(""), Fault::Malformed);
    assert_eq!(fault("{\"format\": "), Fault::Malformed);
    assert_eq!(fault("[1, 2]"), Fault::Foreign);
    assert_eq!(fault("{\"format\": \"another\"}"), Fault::Foreign);
    let changed = |key: &str, value: Value| {
        let mut source = exported();
        source[key] = value;
        read(&source).unwrap_err().fault
    };
    assert_eq!(changed("version", json!(2)), Fault::Malformed);
    assert_eq!(changed("stations", json!([])), Fault::Malformed);
    assert_eq!(changed("stations", json!(["a station", 5])), Fault::Malformed);
    let mut source = exported();
    let station = source["stations"][1].clone();
    source["stations"] = json!(vec![station.clone(); MOST_STOPS]);
    assert_eq!(read(&source).unwrap().stops.len(), MOST_STOPS);
    assert_eq!(
        changed("stations", json!(vec![station; MOST_STOPS + 1])),
        Fault::TooLong
    );
}

#[test]
fn values_of_a_wrong_type_are_not_given() {
    let mut source = exported();
    source["train"] = json!(7);
    source["stations"][0]["km"] = json!("far");
    source["stations"][0]["ware"] = json!([1, null, "R2"]);
    source["stations"][0]["departure"] = json!({});
    source["card"][0]["ops"] = json!([
        ["text"],
        ["line", "x"],
        5,
        ["polygon", 3],
        ["rect", 1e300, 1, 1, 1, "red"]
    ]);
    let data = read(&source).unwrap();
    assert_eq!((data.train.as_str(), data.stops[0].km), ("roj1", 0.0));
    assert_eq!(
        (data.stops[0].ware.as_str(), data.stops[0].departure),
        ("R2", None)
    );
    assert_eq!(data.card.unwrap().pages[0].elements.len(), 3);
    source["card"] = json!("none");
    assert_eq!(read(&source).unwrap().card, None);
}
