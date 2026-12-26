// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (timetable_panel) in what it tells
//! The timetable during a drive: the next stop alone, all stops with planned and real times, or the printed card of a timetable of the
//! SKSRJ generator.

use rsz_core::glam::{Vec2, Vec4};
use rsz_launcher_core::text::{Language, Message};
use rsz_scenery::timetable::{Card, CardPage, Clock, Shape, Stop, station_caption};

use crate::screens::aid::number;
use crate::screens::panels::Amount;
use crate::text::{say, say_with};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::{SMALL, TEXT, Ui, palette};
use crate::world::running::facts::service::{AtStation, RealTimes, ServiceFacts};

/// The width of the table, and of a card, at a scale of 1.
const WIDTH: f32 = 500.0;
const CARD_WIDTH: f32 = 620.0;
/// A minute late is on time still, as the driving log has it: the fraction of a minute is no delay.
const LATE: f64 = 1.0;

/// `10:05`, with half a minute as a sign behind it, as timetables have it.
pub(super) fn clock(time: Option<Clock>) -> String {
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
fn heading(facts: &ServiceFacts) -> [String; 2] {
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

/// Draws the timetable in the upper right corner under `top`, down to `foot` at most. `now` is the second of the day. Returns the
/// rectangle it takes.
pub fn show(
    ui: &mut Ui,
    amount: Amount,
    facts: Option<&ServiceFacts>,
    now: f64,
    top: f32,
    foot: f32,
) -> Option<Rect> {
    if amount == Amount::Off {
        return None;
    }
    let whole = ui.canvas.whole();
    let margin = ui.px(18.0);
    let place = |width: f32| {
        let width = width.min(whole.width() - margin * 2.0);
        Rect::new(whole.max.x - margin - width, top, width, (foot - top).max(0.0))
    };
    let Some(facts) = facts else {
        let mut rect = place(ui.px(WIDTH));
        rect.max.y = rect.min.y + ui.px(48.0);
        ui.sheet(rect);
        let size = ui.px(TEXT);
        let text = ui.tr("table.no_train");
        ui.canvas.text_in(
            rect.shrunk(ui.px(12.0)),
            size,
            Weight::Regular,
            colour(palette::FAINT, 1.0),
            Align::Left,
            &text,
        );
        return Some(rect);
    };
    let card = facts.timetable.card.as_ref().filter(|_| amount == Amount::Full);
    let mut rect = place(ui.px(if card.is_some() { CARD_WIDTH } else { WIDTH }));
    let head = head_height(ui);
    let pad = ui.px(14.0);
    if amount == Amount::Full && rect.height() < head + pad * 2.0 + ui.px(70.0) {
        // too little room for a table: better the next stop alone than half a row
        return show(ui, Amount::Short, Some(facts), now, top, foot);
    }
    let row = ui.px(42.0);
    let summary = if amount == Amount::Full {
        ui.px(SMALL) * 1.45 * 2.0 + ui.px(10.0)
    } else {
        0.0
    };
    let left = facts.timetable.stops.len().saturating_sub(facts.shown_from);
    if amount == Amount::Short {
        rect.max.y = rect.min.y + head + pad * 2.0 + if left > 0 { row } else { 0.0 };
    } else if card.is_none() {
        let table = if left > 0 {
            ui.px(26.0) + row * left as f32
        } else {
            0.0
        };
        let wanted = head + pad * 2.0 + summary + table;
        rect.max.y = rect.max.y.min(rect.min.y + wanted);
    }
    ui.sheet(rect);
    let mut room = rect.shrunk(pad);
    let mut top_rows = room.cut_top(head);
    draw_head(ui, &mut top_rows, facts, now);
    if amount == Amount::Short {
        if let Some(stop) = facts.timetable.stops.get(facts.shown_from) {
            let real = facts.real.get(facts.shown_from).copied().unwrap_or_default();
            draw_stop(ui, room, stop, real, Some(facts.at), Columns::of(ui, room, false));
        }
        return Some(rect);
    }
    let mut bottom = room.cut_bottom(summary);
    draw_summary(ui, &mut bottom, facts);
    match card {
        None if left == 0 => {}
        Some(card) => draw_card(ui, room, card, facts),
        None => draw_table(ui, room, facts, row),
    }
    Some(rect)
}

fn head_height(ui: &Ui) -> f32 {
    ui.px(TEXT) * 1.4 + ui.px(SMALL) * 1.5 + ui.px(6.0)
}

fn draw_head(ui: &mut Ui, room: &mut Rect, facts: &ServiceFacts, now: f64) {
    let (size, small) = (ui.px(TEXT), ui.px(SMALL));
    let [name, way] = heading(facts);
    let mut first = room.cut_top(size * 1.4);
    let mut second = room.cut_top(small * 1.5);
    let time = real(Some(now));
    let taken = ui.canvas.fonts.width("00:00:00", size, Weight::Bold) + ui.px(10.0);
    let right = first.cut_right(taken);
    let ink = colour(palette::ACCENT, 1.0);
    ui.canvas
        .text_in(right, size, Weight::Bold, ink, Align::Right, &time);
    let ink = colour(palette::INK, 1.0);
    ui.canvas
        .text_in(first, size, Weight::Bold, ink, Align::Left, &name);
    if let Some(late) = facts.late {
        let (words, code) = lateness(late);
        let words = ui.say(&words).to_owned();
        let taken = ui.canvas.fonts.width(&words, small, Weight::Bold) + ui.px(10.0);
        let right = second.cut_right(taken.min(second.width() * 0.6));
        ui.canvas.text_in(
            right,
            small,
            Weight::Bold,
            colour(code, 1.0),
            Align::Right,
            &words,
        );
    }
    let way = if facts.timetable.stops.is_empty() {
        ui.tr("table.none")
    } else {
        way
    };
    let faint = colour(palette::FAINT, 1.0);
    ui.canvas
        .text_in(second, small, Weight::Regular, faint, Align::Left, &way);
}

fn draw_summary(ui: &mut Ui, room: &mut Rect, facts: &ServiceFacts) {
    let small = ui.px(SMALL);
    let rule = room.cut_top(ui.px(10.0));
    let line = Rect::new(rule.min.x, rule.centre().y, rule.width(), ui.px(1.0).max(1.0));
    ui.canvas.rect(line, 0.0, colour(palette::RULE, 1.0));
    let language = ui.language();
    let table = &facts.timetable;
    let mut first = vec![("table.mass", format!("{} t", number(language, facts.mass, 0)))];
    if table.load > 0.0 {
        first.push(("table.load", format!("{} t", number(language, table.load, 0))));
    }
    first.push((
        "table.length",
        format!("{} m, {}", number(language, facts.length, 0), facts.vehicles),
    ));
    let mut second = vec![("table.radio", format!("R{}", facts.radio_channel))];
    if table.brake_percent > 0.0 {
        second.push((
            "table.brake_percent",
            format!("{} %", number(language, table.brake_percent, 0)),
        ));
    }
    if facts.max_speed > 0.0 {
        second.push(("table.max_speed", format!("{:.0} km/h", facts.max_speed)));
    }
    for values in [first, second] {
        let row = room.cut_top(small * 1.45);
        let mut x = row.min.x;
        for (key, value) in values {
            let name = format!("{} ", ui.tr(key));
            let foot = row.centre().y + small * 0.345;
            let faint = colour(palette::FAINT, 1.0);
            let ink = colour(palette::INK, 1.0);
            let wide = ui.canvas.fonts.width(&name, small, Weight::Regular)
                + ui.canvas.fonts.width(&value, small, Weight::Bold);
            if x + wide > row.max.x {
                break;
            }
            let at = Vec2::new(x, foot);
            x += ui
                .canvas
                .text(at, small, Weight::Regular, faint, Align::Left, &name);
            let at = Vec2::new(x, foot);
            x += ui.canvas.text(at, small, Weight::Bold, ink, Align::Left, &value) + ui.px(18.0);
        }
    }
}

/// Where the columns of the table are.
#[derive(Clone, Copy, Debug)]
struct Columns {
    /// The width of the kilometres and of the speed on the left; 0 without them.
    km: f32,
    speed: f32,
    /// The width of a time.
    time: f32,
}

impl Columns {
    fn of(ui: &Ui, room: Rect, all: bool) -> Self {
        let small = ui.px(SMALL);
        let wide = |text: &str| ui.canvas.fonts.width(text, small, Weight::Bold) + ui.px(12.0);
        let time = wide("00:00:00");
        let is_wide = all && room.width() > ui.px(380.0);
        Self {
            km: if is_wide { wide("000,0") } else { 0.0 },
            speed: if is_wide { wide("km/h") } else { 0.0 },
            time,
        }
    }
}

fn draw_table(ui: &mut Ui, mut room: Rect, facts: &ServiceFacts, row: f32) {
    let small = ui.px(SMALL);
    let columns = Columns::of(ui, room, true);
    let mut head = room.cut_top(ui.px(26.0));
    let faint = colour(palette::FAINT, 1.0);
    let label = |ui: &mut Ui, rect: Rect, align, key: &str| {
        let text = ui.tr(key);
        ui.canvas
            .text_in(rect, small, Weight::Regular, faint, align, &text);
    };
    if columns.km > 0.0 {
        let km = head.cut_left(columns.km);
        label(ui, km, Align::Left, "table.km");
        let speed = head.cut_left(columns.speed);
        label(ui, speed, Align::Left, "table.speed");
    }
    let departure = head.cut_right(columns.time);
    label(ui, departure, Align::Right, "table.departure");
    let arrival = head.cut_right(columns.time);
    label(ui, arrival, Align::Right, "table.arrival");
    label(ui, head, Align::Left, "table.station");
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
        let mut columns = columns;
        let mut rest = own;
        if columns.km > 0.0 {
            let language = ui.language();
            let km = rest.cut_left(columns.km);
            let speed = rest.cut_left(columns.speed);
            if stop.km > 0.0 {
                let text = number(language, f64::from(stop.km), 1);
                ui.canvas
                    .text_in(km, small, Weight::Regular, faint, Align::Left, &text);
            }
            // only where it changes, as on the printed ones
            if stop.speed != speed_before {
                let text = stop.speed.map_or_else(String::new, |speed| format!("{speed:.0}"));
                ui.canvas
                    .text_in(speed, small, Weight::Bold, faint, Align::Left, &text);
            }
            speed_before = stop.speed;
            (columns.km, columns.speed) = (0.0, 0.0);
        }
        draw_stop(ui, rest, stop, real, at, columns);
    }
    if count > shown {
        let more = say_with("table.more", &[("count", &(count - shown).to_string())]);
        let more = ui.say(&more).to_owned();
        let row = room.cut_top(row);
        ui.canvas
            .text_in(row, small, Weight::Regular, faint, Align::Left, &more);
    }
}

/// A stop: its name with what there is to know of it, the planned times, and under them the real ones.
fn draw_stop(
    ui: &mut Ui,
    room: Rect,
    stop: &Stop,
    real_times: RealTimes,
    at: Option<AtStation>,
    columns: Columns,
) {
    let (size, small) = (ui.px(TEXT), ui.px(SMALL));
    let mut room = room;
    if let Some(at) = at {
        let code = match at {
            AtStation::Coming => palette::ACCENT,
            AtStation::Standing => palette::CAUTION,
            AtStation::Exchanging => palette::STOP,
            AtStation::MayLeave => palette::CLEAR,
        };
        let ground = Rect {
            min: room.min - Vec2::new(ui.px(6.0), 0.0),
            max: room.max + Vec2::new(ui.px(6.0), 0.0),
        };
        ui.canvas.rect(ground, ui.px(4.0), colour(palette::SIGN, 0.9));
        let mark = Rect::new(ground.min.x, ground.min.y, ui.px(3.0), ground.height());
        ui.canvas.rect(mark, ui.px(1.5), colour(code, 1.0));
    }
    let departure = room.cut_right(columns.time);
    let arrival = room.cut_right(columns.time);
    room.cut_right(ui.px(8.0));
    let halves = |rect: Rect| {
        let mut lower = rect;
        let upper = lower.cut_top(rect.height() * 0.54);
        (upper, lower)
    };
    let ink = colour(palette::INK, 1.0);
    let faint = colour(palette::FAINT, 1.0);
    let (upper, lower) = halves(room);
    let name = station_caption(&stop.station.written);
    let weight = if stop.arrival.is_some() {
        Weight::Bold
    } else {
        Weight::Regular
    };
    let status = at.and_then(|at| match at {
        AtStation::Coming => None,
        AtStation::Standing => Some(("table.standing", palette::CAUTION)),
        AtStation::Exchanging => Some(("table.exchanging", palette::STOP)),
        AtStation::MayLeave => Some(("table.may_leave", palette::CLEAR)),
    });
    let below = match status {
        Some((key, code)) => (ui.tr(key), code),
        None => (remarks(ui, stop), palette::FAINT),
    };
    let upper = if below.0.is_empty() { room } else { upper };
    ui.canvas.text_in(upper, size, weight, ink, Align::Left, &name);
    ui.canvas.text_in(
        lower,
        small,
        Weight::Regular,
        colour(below.1, 1.0),
        Align::Left,
        &below.0,
    );
    for (rect, planned, was) in [
        (arrival, stop.arrival, real_times.arrived),
        (departure, stop.departure, real_times.departed),
    ] {
        let (upper, lower) = halves(rect);
        let mut text = clock(planned);
        if text.is_empty() {
            // the train passes, or it is the last one
            text = "–".to_owned();
        }
        let upper = if was.is_some() { upper } else { rect };
        ui.canvas
            .text_in(upper, size, Weight::Regular, ink, Align::Right, &text);
        if was.is_some() {
            let late = planned
                .zip(was)
                .map(|(planned, was)| (was / 60.0 - planned.minutes() + 720.0).rem_euclid(1440.0) - 720.0);
            let code = late.map_or(palette::FAINT, |late| lateness(late).1);
            let text = real(was);
            ui.canvas.text_in(
                lower,
                small,
                Weight::Regular,
                colour(code, 1.0),
                Align::Right,
                &text,
            );
        }
    }
    let line = Rect::new(room.min.x, room.max.y - 1.0, departure.max.x - room.min.x, 1.0);
    ui.canvas.rect(line, 0.0, faint * Vec4::new(1.0, 1.0, 1.0, 0.18));
}

/// The letters of a card are at most so much of the height of its rows: a short text over a wide field isn't blown up.
fn card_text_size(ui: &Ui, text: &str, weight: Weight, width: f32) -> f32 {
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
        ui.canvas.rect(lit, 0.0, colour(palette::ACCENT, 0.45));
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
                let weight = if *bold { Weight::Bold } else { Weight::Regular };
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::text::plain;
    use rsz_core::VehicleId;
    use rsz_scenery::timetable::{CardElement, Timetable};
    use rsz_text::{Diagnostics, MemoryFiles};

    fn facts(json: bool) -> ServiceFacts {
        let diagnostics = Diagnostics::default();
        let mut files = MemoryFiles::default();
        let text = include_str!("../../../../content/testowo/scenery/te101.txt");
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
        ui.begin(Vec2::new(1280.0, 720.0), Default::default(), 0.0);
        let end = show(&mut ui, amount, Some(facts), 36_420.0, 18.0, foot);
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
        let (short, few) = drawn(&facts, Amount::Short, 700.0);
        let (full, many) = drawn(&facts, Amount::Full, 700.0);
        assert!(
            short < full && full < 700.0 && few < many,
            "{short} {full} {few} {many}"
        );
        // hardly any room is left: the next stop has to do
        assert!(drawn(&facts, Amount::Full, 90.0).0 < 200.0);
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
