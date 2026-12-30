// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (timetable_panel) in what it tells
//! The time and the next stop in the upper right corner, or the whole timetable as a narrow column: what is to be done, all stops with
//! their times, or the printed card of a timetable of the SKSRJ generator.

use rsz_core::glam::{Vec2, Vec4};
use rsz_launcher_core::text::{Language, Message};
use rsz_scenery::timetable::{Card, CardPage, Clock, Shape, Stop, station_caption};

use crate::screens::aid::{MARGIN, number};
use crate::screens::panels::Amount;
use crate::screens::task::minute;
use crate::text::{say, say_with};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Face;
use crate::ui::{INSIDE, Role, Ui, palette};
use crate::world::running::facts::service::{AtStation, RealTimes, ServiceFacts};

/// The width of the column, and of a card, at a scale of 1.
const WIDTH: f32 = 300.0;
const CARD_WIDTH: f32 = 420.0;
/// The row of a stop.
const ROW: f32 = 44.0;
/// A minute late is on time still, as the driving log has it: the fraction of a minute is no delay.
const LATE: f64 = 1.0;

/// `10:05`, with half a minute as a sign behind it, as timetables have it.
pub fn clock(time: Option<Clock>) -> String {
    let Some(time) = time.filter(|time| time.hour >= 0) else {
        return String::new();
    };
    let half = if time.minute.fract() >= 0.45 { "½" } else { "" };
    format!("{}:{:02}{half}", time.hour, time.minute as u32)
}

/// A second of the day as `10:05:30`.
fn real(second: Option<f64>) -> String {
    second.map_or_else(String::new, |second| {
        let second = second.rem_euclid(86_400.0) as u32;
        format!("{}:{:02}:{:02}", second / 3600, second / 60 % 60, second % 60)
    })
}

/// How late the train is, in words, and the colour for it.
pub fn lateness(late: f64) -> (Message, u32) {
    if late >= LATE {
        let minutes = format!("{:.0}", late.floor());
        (
            say_with("table.late", &[("minutes", &minutes)]),
            if late >= 5.0 {
                palette::STOP
            } else {
                palette::CAUTION
            },
        )
    } else if late <= -LATE {
        let minutes = format!("{:.0}", (-late).floor());
        (
            say_with("table.early", &[("minutes", &minutes)]),
            palette::CAUTION,
        )
    } else {
        (say("table.on_time"), palette::CLEAR)
    }
}

/// The train and its way: `Os 101 Halny`, `Testowo – Próbowice`.
pub fn heading(facts: &ServiceFacts) -> [String; 2] {
    let table = &facts.timetable;
    let parts = [&table.category, &table.train, &table.label];
    let name: Vec<&str> = parts
        .into_iter()
        .map(|part| part.trim())
        .filter(|part| !part.is_empty())
        .collect();
    let (from, to) = (
        station_caption(&table.from.written),
        station_caption(&table.to.written),
    );
    let way = if from.is_empty() || to.is_empty() {
        format!("{from}{to}")
    } else {
        format!("{from} – {to}")
    };
    let name = if table.stops.is_empty() {
        // `none` and the names of files tell nobody anything
        facts.name.clone()
    } else {
        name.join(" ")
    };
    [name, way]
}

/// Where the train goes from and to, for one which has a timetable.
pub fn way(facts: &ServiceFacts) -> Option<String> {
    let [_, way] = heading(facts);
    Some(way).filter(|way| !facts.timetable.stops.is_empty() && !way.is_empty())
}

/// The time, the train and what it weighs, the most important first.
pub fn parts(facts: Option<&ServiceFacts>, now: f64, language: Language) -> Vec<String> {
    let mut parts = vec![minute(now)];
    if let Some(facts) = facts {
        let [name, _] = heading(facts);
        parts.push(name);
        parts.push(facts.name.clone());
        // one without a timetable has the name of its vehicle
        parts.dedup();
        // an engine without a train has nothing to weigh
        if facts.mass >= 0.5 {
            parts.push(format!("{} t", number(language, facts.mass, 0)));
        }
    }
    parts
}

/// The train, and when it leaves its first stop: `TMS552346, odjazd 15:33`.
pub fn departs(facts: &ServiceFacts) -> Message {
    let [name, _] = heading(facts);
    let first = facts.timetable.stops.first().and_then(|stop| stop.departure);
    match first {
        Some(time) => say_with("duty.departs", &[("train", &name), ("time", &clock(Some(time)))]),
        None => Message::plain(name),
    }
}

/// What a stop has, in words the player knows: the radio channel, a stop for the driver alone, a change of direction.
fn remarks(ui: &Ui, stop: &Stop) -> String {
    let mut remarks = Vec::new();
    if let Some(channel) = stop.radio_channel {
        remarks.push(format!("R{channel}"));
    }
    if stop.technical {
        remarks.push(ui.tr("table.technical"));
    }
    if stop.turns_round() {
        remarks.push(ui.tr("table.turns"));
    }
    remarks.join(", ")
}

/// Draws the time and the next stop in the upper right corner under `top`, no wider than `width`, or the whole timetable down to `foot` at
/// most. `now` is the second of the day. Returns the rectangle it takes.
pub fn show(
    ui: &mut Ui,
    amount: Amount,
    facts: Option<&ServiceFacts>,
    now: f64,
    (top, foot): (f32, f32),
    width: f32,
) -> Option<Rect> {
    match (amount, facts) {
        (Amount::Off, _) => None,
        // too little room for a column: better the next stop alone than half a row
        (Amount::Full, Some(facts)) if foot - top >= ui.px(120.0 + ROW * 3.0) => {
            ui.on_ground();
            let rect = window(ui, facts, now, top, foot);
            ui.over_picture();
            Some(rect)
        }
        _ => Some(corner(ui, facts, now, top, width)),
    }
}

/// How it is at the next stop: words, and the lamp beside them.
fn state(ui: &Ui, facts: &ServiceFacts) -> Option<(String, u32)> {
    let status = match facts.at {
        AtStation::Coming => {
            let (words, code) = lateness(facts.late?);
            return Some((ui.say(&words).to_owned(), code));
        }
        AtStation::Standing => ("table.standing", palette::CAUTION),
        AtStation::Exchanging => ("table.exchanging", palette::STOP),
        AtStation::MayLeave => ("table.may_leave", palette::CLEAR),
    };
    Some((ui.tr(status.0), status.1))
}

/// Two lines which end at the right margin: how late it is and the time, the next stop and when one should be there.
fn corner(ui: &mut Ui, facts: Option<&ServiceFacts>, now: f64, top: f32, width: f32) -> Rect {
    let right = ui.canvas.whole().max.x - ui.px(MARGIN);
    let stop = facts.and_then(|facts| facts.timetable.stops.get(facts.shown_from));
    let facts = facts.filter(|_| stop.is_some());
    let (role, data) = (Role::CONTROL, Role::DATA.strong());
    let gap = ui.px(10.0);
    let line = ui.px(role.line);
    let mut room = Rect::new(
        right - width,
        top,
        width,
        line * if stop.is_some() { 2.0 } else { 1.0 },
    );
    let all = room;
    // figures which end at the same place in both lines
    let mut figures = |ui: &mut Ui, text: &str| {
        let mut row = room.cut_top(line);
        let place = row.cut_right(ui.width(data, text).ceil() + 1.0);
        ui.write(place, data, palette::INK, Align::Right, text);
        row.cut_right(gap);
        row
    };
    let row = figures(ui, &minute(now));
    // who is on time needs no word for it
    if let Some((words, code)) = facts.and_then(|facts| state(ui, facts)).filter(|_| {
        facts.is_some_and(|facts| {
            facts.at != AtStation::Coming || facts.late.is_some_and(|late| late.abs() >= LATE)
        })
    }) {
        ui.write(row, role, palette::INK, Align::Right, &words);
        let lamp = Vec2::new(row.max.x - ui.width(role, &words) - ui.px(11.0), row.centre().y);
        ui.lamp(lamp, ui.px(4.5), code, 1.0);
    }
    if let Some((facts, stop)) = facts.zip(stop) {
        // on the way there it is when one comes, at the stop when one leaves
        let (first, second) = if facts.at == AtStation::Coming {
            (stop.arrival, stop.departure)
        } else {
            (stop.departure, stop.arrival)
        };
        let row = figures(ui, &clock(first.or(second)));
        let name = station_caption(&stop.station.written);
        let name = ui
            .canvas
            .fonts
            .fit(&name, ui.px(role.size), role.face, row.width());
        ui.write(row, role, palette::INK, Align::Right, &name);
    }
    all
}

/// The whole timetable on its own ground.
fn window(ui: &mut Ui, facts: &ServiceFacts, now: f64, top: f32, foot: f32) -> Rect {
    let whole = ui.canvas.whole();
    let margin = ui.px(MARGIN);
    let card = facts.timetable.card.as_ref();
    let width = ui.px(if card.is_some() { CARD_WIDTH } else { WIDTH });
    let width = width.min(whole.width() - margin * 2.0);
    let mut rect = Rect::new(whole.max.x - margin - width, top, width, foot - top);
    let inner = width - ui.px(INSIDE) * 2.0;
    let head = head_of(ui, facts, inner);
    let left = facts.timetable.stops.len().saturating_sub(facts.shown_from);
    if card.is_none() {
        let wanted = head.high + ui.px(INSIDE * 2.0 + ROW * left as f32);
        rect.max.y = rect.max.y.min(rect.min.y + wanted);
    }
    let mut room = ui.window(rect, 1.0);
    let high = head.high;
    let mut place = room.cut_top(high);
    head.draw(ui, &mut place, facts, now);
    match card {
        Some(card) if left > 0 => draw_card(ui, room, card, facts),
        _ => draw_table(ui, room, facts),
    }
    rect
}

/// What stands over the stops, broken into rows.
struct Head {
    name: String,
    /// The way of the train, and what it is.
    notes: Vec<String>,
    /// What is to be done now, and then.
    orders: Vec<(String, u32)>,
    high: f32,
}

fn head_of(ui: &Ui, facts: &ServiceFacts, width: f32) -> Head {
    let [name, way] = heading(facts);
    let way = if facts.timetable.stops.is_empty() {
        ui.tr("table.none")
    } else {
        way
    };
    let role = Role::NOTE;
    let mut notes = ui.canvas.fonts.wrap(&way, ui.px(role.size), role.face, width);
    let numbers = numbers_of(ui, facts).join(" · ");
    let numbers = ui.canvas.fonts.wrap(&numbers, ui.px(role.size), role.face, width);
    notes.extend(
        numbers
            .iter()
            .take(3)
            .map(|row| row.trim_start_matches("· ").to_owned()),
    );
    let mut orders = Vec::new();
    if let Some((now, then)) = order_lines(facts, ui.language()) {
        orders.push((format!("{}: {now}", ui.tr("task.now")), palette::INK));
        orders.extend(then.map(|then| (format!("{}: {then}", ui.tr("task.then")), palette::SOFT)));
    }
    let mut high = ui.px(Role::HEADING.line + 10.0) + ui.px(role.line) * notes.len() as f32;
    if facts.late.is_some() {
        high += ui.px(Role::CONTROL.line);
    }
    for (text, _) in &orders {
        high += ui.words_height(Role::CONTROL, text, width);
    }
    if !orders.is_empty() {
        high += ui.px(8.0);
    }
    Head {
        name,
        notes,
        orders,
        high,
    }
}

impl Head {
    fn draw(&self, ui: &mut Ui, room: &mut Rect, facts: &ServiceFacts, now: f64) {
        let mut first = room.cut_top(ui.px(Role::HEADING.line));
        let time = real(Some(now));
        let right = first.cut_right(ui.width(Role::DATA.strong(), "00:00:00") + ui.px(12.0));
        ui.write(right, Role::DATA.strong(), palette::INK, Align::Right, &time);
        let role = Role::HEADING;
        let name = ui
            .canvas
            .fonts
            .fit(&self.name, ui.px(role.size), role.face, first.width());
        ui.write(first, role, palette::INK, Align::Left, &name);
        if let Some(late) = facts.late {
            let (words, code) = lateness(late);
            let words = ui.say(&words).to_owned();
            let mut row = room.cut_top(ui.px(Role::CONTROL.line));
            let lamp = row.cut_left(ui.px(16.0));
            ui.lamp(
                lamp.min + Vec2::new(ui.px(5.0), row.height() * 0.5),
                ui.px(4.5),
                code,
                1.0,
            );
            ui.write(row, Role::CONTROL, palette::INK, Align::Left, &words);
        }
        for note in &self.notes {
            ui.row(room, Role::NOTE, palette::SOFT, note);
        }
        if !self.orders.is_empty() {
            room.cut_top(ui.px(8.0));
        }
        for (text, code) in &self.orders {
            ui.words(room, Role::CONTROL, *code, text);
        }
    }
}

/// What the train is: its mass, its length, its brakes.
fn numbers_of(ui: &Ui, facts: &ServiceFacts) -> Vec<String> {
    let language = ui.language();
    let table = &facts.timetable;
    let named = |key: &str, value: String| format!("{} {value}", ui.tr(key));
    let mut all = Vec::new();
    // an engine without a train has nothing to weigh
    if facts.mass >= 0.5 {
        let mass = format!("{} t", number(language, facts.mass, 0));
        all.push(named("table.mass", mass));
    }
    if table.load > 0.0 {
        all.push(named(
            "table.load",
            format!("{} t", number(language, table.load, 0)),
        ));
    }
    all.push(format!("{} m", number(language, facts.length, 0)));
    all.push(named("table.vehicles", facts.vehicles.to_string()));
    all.push(named("table.radio", format!("R{}", facts.radio_channel)));
    if table.brake_percent > 0.0 {
        let percent = format!("{} %", number(language, table.brake_percent, 0));
        all.push(named("table.brake_percent", percent));
    }
    if facts.max_speed > 0.0 {
        all.push(named("table.max_speed", format!("{:.0} km/h", facts.max_speed)));
    }
    all
}

fn draw_table(ui: &mut Ui, mut room: Rect, facts: &ServiceFacts) {
    let row = ui.px(ROW);
    let stops = facts.timetable.stops.iter().enumerate().skip(facts.shown_from);
    let count = facts.timetable.stops.len().saturating_sub(facts.shown_from);
    let fits = (room.height() / row + 0.01).floor() as usize;
    // a row for "and so many more"
    let shown = if count > fits {
        fits.saturating_sub(1)
    } else {
        count
    };
    let mut speed_before = None;
    for (place, stop) in stops.take(shown) {
        let own = room.cut_top(row);
        let at = (place == facts.shown_from).then_some(facts.at);
        let real = facts.real.get(place).copied().unwrap_or_default();
        let is_new = std::mem::replace(&mut speed_before, stop.speed) != stop.speed;
        draw_stop(ui, own, stop, real, at, is_new);
    }
    if count > shown {
        let more = say_with("table.more", &[("count", &(count - shown).to_string())]);
        let more = ui.say(&more).to_owned();
        let row = room.cut_top(row);
        ui.write(row, Role::NOTE, palette::SOFT, Align::Left, &more);
    }
}

/// A stop: its name with what there is to know of it, and when the train leaves it, with the real time under the planned one. The speed
/// is only written where it changes, as on the printed ones.
fn draw_stop(
    ui: &mut Ui,
    room: Rect,
    stop: &Stop,
    real_times: RealTimes,
    at: Option<AtStation>,
    is_new_speed: bool,
) {
    let mut room = room;
    if at.is_some() {
        let out = ui.px(10.0);
        let ground = Rect {
            min: room.min - Vec2::new(out, 0.0),
            max: room.max + Vec2::new(out, 0.0),
        };
        let round = ui.px(6.0);
        ui.canvas.rect(ground, round, colour(palette::CHOSEN, 1.0));
    }
    // two rows, or one in the middle
    let (half, first, second) = (ui.px(19.0), ui.px(Role::DATA.line), ui.px(Role::NOTE.line));
    let halves = |rect: Rect| {
        let mut both = rect;
        both.min.y = rect.centre().y - half;
        let upper = both.cut_top(first);
        (upper, both.cut_top(second))
    };
    let mut times = room.cut_right(ui.width(Role::DATA.strong(), "00:00½").ceil() + 2.0);
    // the seconds of a real time are wider
    times.min.x -= ui.px(20.0);
    room.cut_right(ui.px(24.0));

    // when it leaves, or when it comes where it ends
    let (planned, was) = match stop.departure {
        Some(planned) => (Some(planned), real_times.departed),
        None => (stop.arrival, real_times.arrived),
    };
    let strong = Role::DATA.strong();
    let small = Role {
        size: Role::NOTE.size,
        line: Role::NOTE.line,
        ..Role::DATA
    };
    let (upper, lower) = halves(times);
    let below = match (was, stop.arrival.filter(|_| stop.departure.is_some())) {
        (Some(was), _) => {
            let late =
                planned.map(|planned| (was / 60.0 - planned.minutes() + 720.0).rem_euclid(1440.0) - 720.0);
            let code = late.map_or(palette::SOFT, |late| lateness(late).1);
            Some((real(Some(was)), code))
        }
        (None, Some(arrival)) if planned != Some(arrival) => Some((clock(Some(arrival)), palette::SOFT)),
        _ => None,
    };
    let text = clock(planned);
    match below {
        Some((below, code)) => {
            ui.write(upper, strong, palette::INK, Align::Right, &text);
            ui.write(lower, small, code, Align::Right, &below);
        }
        None => ui.write(times, strong, palette::INK, Align::Right, &text),
    }

    let status = at.and_then(|at| match at {
        AtStation::Coming => None,
        AtStation::Standing => Some(("table.standing", palette::CAUTION)),
        AtStation::Exchanging => Some(("table.exchanging", palette::STOP)),
        AtStation::MayLeave => Some(("table.may_leave", palette::CLEAR)),
    });
    let below = match status {
        Some((key, _)) => ui.tr(key),
        None => {
            let speed = stop.speed.filter(|_| is_new_speed);
            let speed = speed.map(|speed| format!("{speed:.0} km/h"));
            let all = [Some(remarks(ui, stop)).filter(|all| !all.is_empty()), speed];
            all.into_iter().flatten().collect::<Vec<_>>().join(", ")
        }
    };
    // where it stops stands out of what it only passes
    let role = if stop.arrival.is_some() {
        Role::CONTROL.strong()
    } else {
        Role::CONTROL
    };
    let name = station_caption(&stop.station.written);
    let name = ui
        .canvas
        .fonts
        .fit(&name, ui.px(role.size), role.face, room.width());
    if below.is_empty() {
        ui.write(room, role, palette::INK, Align::Left, &name);
        return;
    }
    let (upper, mut lower) = halves(room);
    ui.write(upper, role, palette::INK, Align::Left, &name);
    if let Some((_, code)) = status {
        let lamp = lower.cut_left(ui.px(14.0));
        ui.lamp(
            lamp.min + Vec2::new(ui.px(4.0), lamp.height() * 0.5),
            ui.px(4.0),
            code,
            1.0,
        );
    }
    let size = ui.px(Role::NOTE.size);
    let below = ui.canvas.fonts.fit(&below, size, Role::NOTE.face, lower.width());
    ui.write(lower, Role::NOTE, palette::SOFT, Align::Left, &below);
}

/// The letters of a card are at most so much of the height of its rows: a short text over a wide field isn't blown up.
fn card_text_size(ui: &Ui, text: &str, weight: Face, width: f32) -> f32 {
    let one = ui.canvas.fonts.width(text, 100.0, weight) / 100.0;
    if one > 0.0 { width / one } else { 0.0 }
}

/// The first page of a card on white paper, as it is printed, with the row of the station lit. The head of the page stays.
fn draw_card(ui: &mut Ui, room: Rect, card: &Card, facts: &ServiceFacts) {
    let pages: Vec<&CardPage> = card.pages.iter().filter(|page| page.width > 1.0).collect();
    let Some(first) = pages.first() else { return };
    let scale = room.width() / first.width;
    let paper = Vec4::new(0.96, 0.95, 0.91, 1.0);
    ui.canvas.rect(room, ui.px(3.0), paper);
    let head = (first.header * scale).min(room.height() * 0.6);
    let mut below = room;
    let above = below.cut_top(head);
    let row = card
        .rows
        .get(facts.shown_from)
        .copied()
        .filter(|row| row[1] > row[0]);
    // the station is a row's height under the head, and the end of the card doesn't come up from the foot
    let all: f32 = pages.iter().map(|page| page.height * scale).sum();
    let most = (all - room.height()).max(0.0);
    let shift = row.map_or(0.0, |[from, to]| {
        (from * scale - head - (to - from) * scale).clamp(0.0, most)
    });
    ui.canvas.push(below);
    if let Some([from, to]) = row {
        let lit = Rect::new(
            room.min.x,
            room.min.y + from * scale - shift,
            room.width(),
            (to - from) * scale,
        );
        // a yellowed row, as with a pen: the paper is light
        ui.canvas.rect(lit, 0.0, colour(palette::CAUTION, 0.5));
    }
    let mut origin = room.min - Vec2::new(0.0, shift);
    for page in &pages {
        draw_page(ui, page, origin, room.width() / page.width);
        origin.y += page.height * scale;
    }
    ui.canvas.pop();
    if head > 0.0 {
        ui.canvas.push(above);
        ui.canvas.rect(above, 0.0, paper);
        draw_page(ui, first, room.min, scale);
        ui.canvas.pop();
    }
}

fn draw_page(ui: &mut Ui, page: &CardPage, origin: Vec2, scale: f32) {
    let window = ui.canvas.window();
    let point = |point: [f32; 2]| origin + Vec2::from(point) * scale;
    let is_seen = |low: f32, high: f32| high >= window.min.y && low <= window.max.y;
    for element in &page.elements {
        let [r, g, b] = element.colour.map(|part| f32::from(part) / 255.0);
        let ink = Vec4::new(r, g, b, 1.0);
        match &element.shape {
            Shape::Line { ends, width } => {
                let [from, to] = ends.map(point);
                if is_seen(from.y.min(to.y), from.y.max(to.y)) {
                    ui.canvas.line(from, to, width * scale, ink);
                }
            }
            Shape::Rectangle { corners } => {
                let [a, b] = corners.map(point);
                let rect = Rect {
                    min: a.min(b),
                    max: a.max(b),
                };
                if is_seen(rect.min.y, rect.max.y) {
                    ui.canvas.rect(rect, 0.0, ink);
                }
            }
            Shape::Polygon { points } => {
                let points: Vec<Vec2> = points.iter().map(|corner| point(*corner)).collect();
                ui.canvas.area(&points, ink);
            }
            Shape::Text {
                start,
                width,
                bold,
                text,
                ..
            } => {
                let at = point(*start);
                let weight = if *bold { Face::Strong } else { Face::Sans };
                let size = card_text_size(ui, text, weight, width * scale).min(page.height * scale);
                if is_seen(at.y - size, at.y + size) && size >= 3.0 {
                    ui.canvas.text(at, size, weight, ink, Align::Left, text);
                }
            }
        }
    }
}

/// The task of the player and what is to be done now, for the panel of the scenario.
pub fn order_lines(facts: &ServiceFacts, language: Language) -> Option<(String, Option<String>)> {
    let mut orders = facts.orders.iter().map(|order| order.text(language).to_owned());
    let first = orders.next()?;
    Some((first, orders.next()))
}

/// A train with a timetable of our own, for the tests of what shows one.
#[cfg(test)]
pub(super) fn example() -> ServiceFacts {
    tests::facts(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::text::plain;
    use rsz_core::VehicleId;
    use rsz_scenery::timetable::{CardElement, Timetable};
    use rsz_text::{Diagnostics, MemoryFiles};

    pub(super) fn facts(json: bool) -> ServiceFacts {
        let diagnostics = Diagnostics::default();
        let mut files = MemoryFiles::default();
        let text = std::fs::read_to_string(
            crate::content::files::own_world()
                .expect("content/testowo")
                .join("scenery/te101.txt"),
        )
        .expect("a timetable of ours");
        files.insert("scenery/te101.txt", text);
        let mut table = Timetable::load(&files, "te101", &diagnostics).expect("our own timetable");
        if json {
            let text = |start: [f32; 2], text: &str| CardElement {
                shape: Shape::Text {
                    start,
                    width: 60.0,
                    bold: true,
                    clock: false,
                    text: text.to_owned(),
                },
                colour: [0, 0, 0],
            };
            table.card = Some(Card {
                pages: vec![CardPage {
                    width: 400.0,
                    height: 1400.0,
                    header: 40.0,
                    elements: vec![text([10.0, 20.0], "Stacja"), text([10.0, 1290.0], "Próbowice")],
                }],
                rows: vec![[40.0, 80.0], [1260.0, 1300.0]],
            });
        }
        ServiceFacts {
            vehicle: VehicleId(1),
            name: "TEK4-007".into(),
            shown_from: 0,
            next: 1,
            at: AtStation::MayLeave,
            late: Some(2.4),
            real: vec![
                RealTimes {
                    arrived: None,
                    departed: Some(36_410.0),
                },
                RealTimes::default(),
            ],
            mass: 80.0,
            length: 65.0,
            vehicles: 3,
            max_speed: 80.0,
            radio_channel: 1,
            is_train: true,
            task: Some(plain("Dojedź do Próbowic")),
            orders: vec![plain("Jedź pociągowo"), plain("Czekaj")],
            timetable: Arc::new(table),
        }
    }

    fn drawn(facts: &ServiceFacts, amount: Amount, foot: f32) -> (f32, usize) {
        let mut ui = Ui::default();
        ui.begin(Vec2::new(1280.0, 800.0), Default::default(), 0.0);
        let end = show(&mut ui, amount, Some(facts), 36_420.0, (18.0, foot), 228.0);
        assert!(ui.canvas.cut.is_empty(), "{:?}", ui.canvas.cut);
        (end.map_or(18.0, |rect| rect.max.y), ui.canvas.quads.len())
    }

    #[test]
    fn delays_in_words() {
        assert_eq!(lateness(0.9).0.pl, "o czasie");
        assert_eq!(lateness(2.4).0.pl, "2 min opóźnienia");
        assert_eq!(lateness(-3.0).0.en, "3 min early");
        assert_eq!(real(Some(36_065.0)), "10:01:05");
        assert_eq!(clock(Some(Clock { hour: 9, minute: 5.5 })), "9:05½");
        assert_eq!(clock(None), "");
    }

    #[test]
    fn the_table_stays_in_its_room() {
        let facts = facts(false);
        assert_eq!(heading(&facts)[0], "101");
        assert_eq!(way(&facts).as_deref(), Some("Testowo – Probowice"));
        let parts = parts(Some(&facts), 36_420.0, Language::Polish);
        assert_eq!(parts, ["10:07", "101", "TEK4-007", "80 t"]);
        let (short, few) = drawn(&facts, Amount::Short, 700.0);
        let (full, many) = drawn(&facts, Amount::Full, 700.0);
        assert!(
            short < full && full < 700.0 && few < many,
            "{short} {full} {few} {many}"
        );
        // hardly any room is left: the next stop has to do
        assert_eq!(
            drawn(&facts, Amount::Full, 90.0),
            drawn(&facts, Amount::Short, 90.0)
        );
        assert_eq!(drawn(&facts, Amount::Off, 700.0), (18.0, 0));
    }

    #[test]
    fn a_card_goes_along_with_the_train() {
        let mut facts = facts(true);
        let at_start = drawn(&facts, Amount::Full, 500.0).1;
        facts.shown_from = 1;
        let at_end = drawn(&facts, Amount::Full, 500.0).1;
        // the letters far down the card are drawn once it is there
        assert!(at_end > at_start, "{at_end} {at_start}");
        assert_eq!(
            order_lines(&facts, Language::Polish),
            Some(("Jedź pociągowo".into(), Some("Czekaj".into())))
        );
    }
}
