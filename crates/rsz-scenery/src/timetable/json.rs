// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/timetablejson.cpp
//! Timetables the SKSRJ generator exports. A value which is missing or of another type counts as not given.

use rsz_text::Diagnostics;
use serde_json::Value;

use super::text::take_flags;
use super::{
    Card, CardElement, CardPage, Clock, Fault, MOST_STOPS, Shape, StationName, Stop, Timetable, Unread,
    choose_channel,
};

const VERSION: i32 = 1;

fn to_number(value: &Value) -> Option<f64> {
    // what is drawn stays within a float, whatever the file says
    value.as_f64().map(|number| number.clamp(-1e6, 1e6))
}

fn number(block: &Value, name: &str) -> Option<f64> {
    to_number(block.get(name)?)
}

fn float(block: &Value, name: &str) -> f32 {
    number(block, name).unwrap_or_default() as f32
}

fn text<'j>(block: &'j Value, name: &str) -> &'j str {
    block.get(name).and_then(Value::as_str).unwrap_or_default()
}

fn list<'j>(block: &'j Value, name: &str) -> &'j [Value] {
    block
        .get(name)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or_default()
}

/// With underscores for spaces, as the timetables drawn with letters have the names.
fn station(name: &str) -> StationName {
    StationName::new(name.replace(' ', "_"))
}

/// A time given in minutes from midnight.
fn clock(block: &Value, name: &str) -> Option<Clock> {
    let minutes = number(block, name).filter(|minutes| *minutes >= 0.0)? % (24.0 * 60.0);
    let hour = (minutes / 60.0) as i32;
    Some(Clock {
        hour,
        minute: (minutes - f64::from(hour) * 60.0) as f32,
    })
}

pub(super) fn read(
    name: &str,
    json: &[u8],
    file: &str,
    diagnostics: &Diagnostics,
) -> Result<Timetable, Box<Unread>> {
    let mut timetable = Timetable {
        train: name.to_owned(),
        ..Timetable::default()
    };
    match read_into(&mut timetable, json, file, diagnostics) {
        Ok(()) => Ok(timetable),
        Err(fault) => Err(Box::new(Unread {
            fault,
            read: timetable,
        })),
    }
}

fn read_into(
    timetable: &mut Timetable,
    json: &[u8],
    file: &str,
    diagnostics: &Diagnostics,
) -> Result<(), Fault> {
    // serde_json has a limit of its own on how deep the values are
    let root: Value = serde_json::from_slice(json).map_err(|_| Fault::Malformed)?;
    if text(&root, "format") != "sksrj-timetable" {
        return Err(Fault::Foreign);
    }
    if number(&root, "version").map(|version| version as i32) != Some(VERSION) {
        return Err(Fault::Malformed);
    }
    if let Some(train) = root.get("train").filter(|train| train.is_object()) {
        read_train(train, timetable);
    }
    let mut card = Card::default();
    let stops = list(&root, "stations");
    if stops.len() > MOST_STOPS {
        return Err(Fault::TooLong);
    }
    let mut channel = None;
    for stop in stops {
        let previous = timetable.stops.last();
        let (mut flags, speed) = (
            previous.map_or(timetable.flags, |stop| stop.flags),
            previous.and_then(|stop| stop.speed),
        );
        let (name, stop_point) = (text(stop, "name"), text(stop, "stopPoint"));
        // the board names the stop, the name is what the player sees
        let (shown, matched) = match (name.is_empty(), stop_point.is_empty()) {
            (true, true) => return Err(Fault::Malformed),
            (true, false) => (stop_point, stop_point),
            (false, true) => (name, name),
            (false, false) => (name, stop_point),
        };
        let entries: Vec<&str> = list(stop, "ware").iter().filter_map(Value::as_str).collect();
        let ware = take_flags(&mut flags, &entries.join(","), diagnostics, file, 0);
        let (arrival, departure) = times(stop);
        timetable.stops.push(Stop {
            station: StationName {
                ascii: station(matched).ascii,
                written: station(shown).written,
            },
            km: float(stop, "km"),
            speed: number(stop, "vmax").map(|speed| speed as f32).or(speed),
            arrival,
            departure,
            ride: 0.0,
            tracks: if number(stop, "tracks").is_some_and(|tracks| tracks >= 2.0) {
                2
            } else {
                1
            },
            technical: entries.contains(&"pt"),
            radio_channel: choose_channel(&ware, &mut channel),
            ware,
            flags,
        });
        card.rows.push([float(stop, "top"), float(stop, "bottom")]);
    }
    if timetable.stops.is_empty() {
        return Err(Fault::Malformed);
    }
    card.pages = list(&root, "card").iter().filter_map(page).collect();
    timetable.card = (!card.pages.is_empty()).then_some(card);
    Ok(())
}

fn read_train(train: &Value, timetable: &mut Timetable) {
    if !text(train, "name").is_empty() {
        text(train, "name").clone_into(&mut timetable.train);
    }
    text(train, "category").clone_into(&mut timetable.category);
    timetable.from = station(text(train, "from"));
    timetable.to = station(text(train, "to"));
    timetable.brake_percent = number(train, "brakePercent").unwrap_or_default();
    text(train, "engine").clone_into(&mut timetable.engine);
    timetable.load = number(train, "load").unwrap_or_default();
}

/// The arrival and the departure. One which isn't given is the other one if the train stops.
fn times(stop: &Value) -> (Option<Clock>, Option<Clock>) {
    let (arrival, departure) = (clock(stop, "arrival"), clock(stop, "departure"));
    match stop.get("stop").and_then(Value::as_bool) {
        Some(true) => (arrival.or(departure), departure.or(arrival)),
        _ => (None, departure.or(arrival)),
    }
}

fn page(source: &Value) -> Option<CardPage> {
    let (width, height) = (float(source, "width"), float(source, "height"));
    (width > 0.0 && height > 0.0).then(|| CardPage {
        width,
        height,
        header: float(source, "header").clamp(0.0, height),
        elements: list(source, "ops").iter().filter_map(element).collect(),
    })
}

/// One element of the drawing, if it is of a kind known here: a later version of the generator may bring others.
fn element(source: &Value) -> Option<CardElement> {
    let parts = source.as_array()?;
    let float = |index: usize| parts.get(index).and_then(to_number).unwrap_or_default() as f32;
    let text = |index: usize| parts.get(index).and_then(Value::as_str).unwrap_or_default();
    let (shape, colour) = match text(0) {
        "line" => (
            Shape::Line {
                ends: [[float(1), float(2)], [float(3), float(4)]],
                width: float(5),
            },
            6,
        ),
        "rect" => (
            Shape::Rectangle {
                corners: [[float(1), float(2)], [float(1) + float(3), float(2) + float(4)]],
            },
            5,
        ),
        "polygon" => {
            let coordinates = parts.get(1)?.as_array()?;
            let at = |value: &Value| to_number(value).unwrap_or_default() as f32;
            let points = coordinates
                .as_chunks()
                .0
                .iter()
                .map(|[x, y]| [at(x), at(y)])
                .collect();
            (Shape::Polygon { points }, 2)
        }
        // the size of the letters (4) follows from the width
        "text" => (
            Shape::Text {
                start: [float(1), float(2)],
                width: float(3),
                bold: text(5).contains('b'),
                clock: text(5).contains('t'),
                text: text(6).to_owned(),
            },
            7,
        ),
        _ => return None,
    };
    Some(CardElement {
        shape,
        colour: self::colour(text(colour)),
    })
}

/// `#RRGGBB`, or black.
fn colour(code: &str) -> [u8; 3] {
    let digits = code
        .strip_prefix('#')
        .filter(|digits| digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit()));
    let [_, red, green, blue] = digits
        .and_then(|digits| u32::from_str_radix(digits, 16).ok())
        .unwrap_or_default()
        .to_be_bytes();
    [red, green, blue]
}
