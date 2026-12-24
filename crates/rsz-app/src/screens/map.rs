// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map.cpp (map_panel) in what can be done with it
//! The map: the railway from above or a station as parallel tracks, with the trains, the signals and the switches as they are now. It
//! is dragged and zoomed with the mouse or the keys, and whoever may do so works the switches and the signals from it. Beside it are
//! the stations with a search.

use std::sync::Arc;

use rsz_core::glam::{DVec2, Vec2, Vec4};
use rsz_map::{Doing, DrawOptions, Found, Live, Order, Schematic, Shape, Theme, Thing, View, plan};
use rsz_sim::Action;

use crate::screens::Ask;
use crate::screens::aid::label;
use crate::screens::panels::Panels;
use crate::ui::canvas::{Align, Canvas, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, SMALL, TEXT, Ui, palette};
use crate::world::running::facts::map::MapFacts;

/// The width of the list of stations and of the card of what was picked, at a scale of 1.
const SIDE: f32 = 250.0;
const CARD: f32 = 300.0;
/// The mouse picks what is this near, pixels at a scale of 1.
const REACH: f32 = 14.0;
/// Moved less than this a press is a click, pixels at a scale of 1.
const CLICK: f32 = 5.0;
/// A notch of the wheel makes it so much larger.
const NOTCH: f64 = 1.25;
/// Metres to a pixel around a station, and around the player.
const STATION_SCALE: f64 = 1.6;
const OWN_SCALE: f64 = 0.8;

/// What the shapes kept were made of.
#[derive(Clone, PartialEq)]
struct Made {
    facts: usize,
    view: Option<View>,
    size: [f32; 2],
    options: [bool; 3],
    station: Option<usize>,
}

/// What the window remembers.
#[derive(Default)]
pub struct State {
    view: Option<View>,
    /// The player stays in the middle.
    follows: bool,
    /// A station is shown as parallel tracks.
    is_schematic: bool,
    schematic: Option<(usize, Option<Schematic>)>,
    shows_legend: bool,
    search: String,
    station: Option<usize>,
    /// What was picked: the thing and the place of the plan it was found at.
    picked: Option<(Thing, DVec2)>,
    /// An order which was warned of and waits for a second press.
    warned: Option<Doing>,
    pointer: Option<Vec2>,
    dragged: f32,
    kept: Option<(Made, Vec<Shape>)>,
}

impl State {
    /// Looks at a station, by its place in the list of the map.
    fn go_to(&mut self, station: usize, at: DVec2, size: [f32; 2]) {
        self.station = Some(station);
        self.follows = false;
        let scale = self
            .view
            .map_or(STATION_SCALE, |view| view.scale.min(STATION_SCALE));
        self.view = Some(View::new(at, scale, size));
    }
}

/// Everything the window is given.
pub struct Shown<'s> {
    /// The map as it is now. Nothing while it is made, or where there is none.
    pub facts: Option<&'s Arc<MapFacts>>,
    /// What the player wants on it.
    pub panels: &'s Panels,
    /// The player walks, and so may be put somewhere else.
    pub on_foot: bool,
    /// The room for the window.
    pub room: Rect,
}

fn language(ui: &Ui) -> rsz_map::Language {
    match ui.language() {
        rsz_launcher_core::text::Language::Polish => rsz_map::Language::Polish,
        rsz_launcher_core::text::Language::English => rsz_map::Language::English,
    }
}

fn role(role: rsz_map::Role) -> Vec4 {
    let [r, g, b] = role.colour(Theme::Dark).map(|part| f32::from(part) / 255.0);
    Vec4::new(r, g, b, 1.0)
}

/// A line of points with gaps of a pattern.
fn dashed(canvas: &mut Canvas, points: &[Vec2], width: f32, ink: Vec4, [on, off]: [f32; 2]) {
    let period = (on + off).max(1.0);
    let mut along = 0.0_f32;
    for pair in points.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let long = from.distance(to);
        // a line far longer than any picture has been cut before
        if long <= 0.0 || !long.is_finite() || long > 1e5 {
            continue;
        }
        let way = (to - from) / long;
        let mut at = 0.0;
        while at < long {
            let phase = (along + at).rem_euclid(period);
            let (is_on, rest) = if phase < on {
                (true, on - phase)
            } else {
                (false, period - phase)
            };
            // never less than a hair, or the rounding would keep it here for good
            let step = rest.max(0.01).min(long - at).max(0.01);
            if is_on {
                canvas.line(from + way * at, from + way * (at + step).min(long), width, ink);
            }
            at += step;
        }
        along = (along + long).rem_euclid(period);
    }
}

/// Draws the shapes of `rsz-map` with their corner at `origin`.
fn paint(canvas: &mut Canvas, shapes: &[Shape], origin: Vec2) {
    for shape in shapes {
        match shape {
            Shape::Line {
                points,
                role: own,
                width,
                dash,
            } => {
                let points: Vec<Vec2> = points.iter().map(|point| origin + Vec2::from(*point)).collect();
                match dash {
                    Some(dash) => dashed(canvas, &points, *width, role(*own), *dash),
                    None => {
                        for pair in points.windows(2) {
                            canvas.line(pair[0], pair[1], *width, role(*own));
                        }
                    }
                }
            }
            Shape::Area { points, role: own } => {
                let points: Vec<Vec2> = points.iter().map(|point| origin + Vec2::from(*point)).collect();
                canvas.area(&points, role(*own));
            }
            Shape::Text {
                text,
                at,
                size,
                align,
                role: own,
            } => {
                let size = size / 1.05;
                let at = origin + Vec2::new(at[0], at[1] + size * 0.345);
                let align = match align {
                    rsz_map::Align::Left => Align::Left,
                    rsz_map::Align::Middle => Align::Centre,
                    rsz_map::Align::Right => Align::Right,
                };
                // a rim of the paper keeps a text off the lines under it
                let rim = Vec4::new(0.09, 0.095, 0.11, 0.85);
                for shift in [
                    Vec2::new(1.0, 0.0),
                    Vec2::new(-1.0, 0.0),
                    Vec2::new(0.0, 1.0),
                    Vec2::new(0.0, -1.0),
                ] {
                    canvas.text(at + shift, size, Weight::Regular, rim, align, text);
                }
                canvas.text(at, size, Weight::Regular, role(*own), align, text);
            }
        }
    }
}

/// The same shape, so many times as large.
fn enlarge(shape: &mut Shape, scale: f32) {
    let grow = |point: &mut [f32; 2]| *point = point.map(|part| part * scale);
    match shape {
        Shape::Line {
            points, width, dash, ..
        } => {
            points.iter_mut().for_each(grow);
            *width *= scale;
            *dash = dash.map(|dash| dash.map(|part| part * scale));
        }
        Shape::Area { points, .. } => points.iter_mut().for_each(grow),
        Shape::Text { at, size, .. } => {
            grow(at);
            *size *= scale;
        }
    }
}

/// The action which carries an order out here.
fn action_of(order: &Order) -> Option<Action> {
    match &order.doing {
        Doing::Throw { track, position } => Some(Action::Switch {
            track: *track,
            path: *position,
        }),
        Doing::Launch { event, .. } => Some(Action::Event(*event)),
        // the lamps alone tell no driver anything: a tool of an instructor
        Doing::Lamps { .. } => None,
    }
}

/// The orders to offer for something. A switch the scenery has events for is worked by them, since its logic knows of them; the hand
/// is for one without.
fn offered(found: &Found) -> Vec<&Order> {
    let is_by_event = |order: &&Order| matches!(order.doing, Doing::Launch { .. });
    let by_event: Vec<&Order> = found.orders.iter().filter(is_by_event).collect();
    if by_event.is_empty() {
        found.orders.iter().collect()
    } else {
        by_event
    }
}

/// Of several things under the mouse the one which is meant: what can be worked before what is only known, the nearest first.
fn meant(found: &[Found]) -> Option<&Found> {
    let worked = found.iter().find(|found| !found.orders.is_empty());
    worked.or(found.first())
}

/// The window. `None` as long as the player asks for nothing.
pub fn show(ui: &mut Ui, state: &mut State, shown: &Shown<'_>) -> Option<Ask> {
    let mut room = ui.panel(shown.room);
    let title = ui.tr("map.title");
    let mut head = room.cut_top(ui.px(ROW));
    room.cut_top(ui.px(10.0));
    let mut asked = None;
    let close = head.cut_right(ui.px(110.0));
    let text = ui.tr("menu.close");
    if ui.button(Id::of("map close"), close, &text, Look::Plain) || ui.take_key(NavKey::Escape) {
        asked = Some(Ask::Back);
    }
    let size = ui.px(TEXT * 1.35);
    // on a small screen the buttons have a row of their own
    let mut tools_row = head;
    let is_narrow = head.width() < ui.px(900.0);
    if is_narrow {
        tools_row = room.cut_top(ui.px(ROW - 4.0));
        room.cut_top(ui.px(8.0));
    }
    let wide = ui.canvas.fonts.width(&title, size, Weight::Bold) + ui.px(24.0);
    let place = head.cut_left(wide);
    let ink = colour(palette::INK, 1.0);
    ui.canvas
        .text_in(place, size, Weight::Bold, ink, Align::Left, &title);
    if !is_narrow {
        tools_row = head;
    }
    let Some(facts) = shown.facts else {
        let text = ui.tr("map.making");
        let size = ui.px(TEXT);
        let faint = colour(palette::FAINT, 1.0);
        ui.canvas
            .text_in(room, size, Weight::Regular, faint, Align::Centre, &text);
        return asked;
    };
    let mut side = room.cut_left(ui.px(SIDE).min(room.width() * 0.32));
    room.cut_left(ui.px(14.0));
    let area = room;
    let size = [area.width(), area.height()];
    tools(ui, state, tools_row, facts, size);
    if let Some(ask) = stations(ui, state, &mut side, facts, size, shown.on_foot) {
        asked = asked.or(Some(ask));
    }
    picture(ui, state, area, facts, shown.panels);
    if let Some(ask) = card(ui, state, area, facts) {
        asked = asked.or(Some(ask));
    }
    asked
}

/// The buttons over the map.
fn tools(ui: &mut Ui, state: &mut State, mut head: Rect, facts: &MapFacts, size: [f32; 2]) {
    let mut button = |ui: &mut Ui, key: &str, look: Look| {
        let text = if key.len() <= 3 {
            key.to_owned()
        } else {
            ui.tr(key)
        };
        let wide = ui.canvas.fonts.width(&text, ui.px(TEXT), Weight::Regular) + ui.px(28.0);
        let place = head.cut_left(wide.max(ui.px(ROW)));
        head.cut_left(ui.px(8.0));
        place.width() + 0.5 >= wide.max(ui.px(ROW)) && ui.button(Id::of(("map", key)), place, &text, look)
    };
    let chosen = |on: bool| if on { Look::Chosen } else { Look::Plain };
    if button(ui, "map.view_plan", chosen(!state.is_schematic)) {
        state.is_schematic = false;
    }
    if button(ui, "map.view_schematic", chosen(state.is_schematic)) {
        state.is_schematic = true;
        if state.station.is_none() {
            state.station = nearest_station(state, facts);
        }
    }
    let middle = [size[0] * 0.5, size[1] * 0.5];
    if !state.is_schematic {
        for (sign, factor) in [("+", 1.6), ("−", 1.0 / 1.6)] {
            if button(ui, sign, Look::Plain)
                && let Some(view) = &mut state.view
            {
                view.zoom(middle, factor);
            }
        }
        if button(ui, "map.whole", Look::Plain) {
            state.follows = false;
            state.view = Some(View::of(facts.book.map.bounds(), size, 30.0));
        }
        if facts.me.is_some() && button(ui, "map.follow", chosen(state.follows)) {
            state.follows = !state.follows;
            if let (Some(view), true) = (&mut state.view, state.follows) {
                view.scale = view.scale.min(OWN_SCALE);
            }
        }
    }
    if button(ui, "map.legend", chosen(state.shows_legend)) {
        state.shows_legend = !state.shows_legend;
    }
}

/// The station nearest to the middle of the picture.
fn nearest_station(state: &State, facts: &MapFacts) -> Option<usize> {
    let centre = state.view.map(|view| view.centre)?;
    let stations = facts.book.map.stations().iter().enumerate();
    let away = |(_, station): &(usize, &rsz_map::Station)| plan(station.middle()).distance_squared(centre);
    stations
        .min_by(|a, b| away(a).total_cmp(&away(b)))
        .map(|(place, _)| place)
}

/// The list on the left with its search, and the button to go there.
fn stations(
    ui: &mut Ui,
    state: &mut State,
    side: &mut Rect,
    facts: &MapFacts,
    size: [f32; 2],
    on_foot: bool,
) -> Option<Ask> {
    let map = &facts.book.map;
    let field = side.cut_top(ui.px(38.0));
    side.cut_top(ui.px(8.0));
    let hint = ui.tr("map.search");
    if ui.text_field(Id::of("map.search"), field, &hint, &mut state.search, 40) {
        ui.scroll_to_top(Id::of("map stations"));
    }
    let mut asked = None;
    let chosen = state.station.and_then(|place| map.stations().get(place));
    if let Some(station) = chosen {
        let foot = side.cut_bottom(ui.px(ROW));
        side.cut_bottom(ui.px(8.0));
        match station.standing.filter(|_| on_foot) {
            Some(standing) => {
                let text = ui.tr("map.go_there");
                if ui.button(Id::of("map.go_there"), foot, &text, Look::Main) {
                    asked = Some(Ask::GoTo {
                        // somewhat over a guess, since the feet look for the ground below them
                        position: standing.feet
                            + rsz_core::glam::DVec3::Y * if standing.sure { 0.05 } else { 1.0 },
                        yaw: standing.yaw(),
                    });
                }
            }
            None => {
                let text = ui.tr(if on_foot { "map.no_place" } else { "map.go_on_foot" });
                let small = ui.px(SMALL);
                let faint = colour(palette::FAINT, 1.0);
                ui.canvas
                    .text_in(foot, small, Weight::Regular, faint, Align::Left, &text);
            }
        }
    }
    // the names are in the order of the alphabet, those found best first
    let all = map.stations();
    let found: Vec<usize> = map
        .find_stations(&state.search)
        .filter_map(|station| all.iter().position(|one| std::ptr::eq(one, station)))
        .collect();
    let mut go_to = None;
    ui.scroll(Id::of("map stations"), *side, |ui, room| {
        if found.is_empty() {
            let text = ui.tr("map.no_station");
            ui.paragraph(room, &text, SMALL, palette::FAINT);
        }
        for place in found {
            let Some(station) = all.get(place) else { continue };
            let row = room.cut_top(ui.px(ROW - 6.0));
            room.cut_top(ui.px(4.0));
            let look = if state.station == Some(place) {
                Look::Chosen
            } else {
                Look::Plain
            };
            if ui.button(Id::of(("station", place)), row, &station.caption, look) {
                go_to = Some((place, plan(station.middle())));
            }
        }
    });
    if let Some((place, at)) = go_to {
        state.go_to(place, at, size);
    }
    asked
}

/// The map itself, with the mouse and the keys on it.
fn picture(ui: &mut Ui, state: &mut State, area: Rect, facts: &Arc<MapFacts>, panels: &Panels) {
    let map = &facts.book.map;
    let live = facts.book.live(&facts.moment);
    let size = [area.width(), area.height()];
    let at_first = || match facts.me {
        Some((me, _)) => View::new(plan(me), OWN_SCALE * 2.0, size),
        None => View::of(map.bounds(), size, 30.0),
    };
    let mut view = state.view.unwrap_or_else(at_first);
    view.size = size;

    let touch = ui.touch_all(Id::of("map area"), area);
    let pointer = ui.input.pointer.filter(|pointer| area.contains(*pointer));
    let pixel = |at: Vec2| (at - area.min).to_array();
    if touch.held && ui.input.pressed {
        state.dragged = 0.0;
    } else if touch.held
        && let (Some(now), Some(before)) = (ui.input.pointer, state.pointer)
    {
        let by = now - before;
        state.dragged += by.length();
        if !state.is_schematic && state.dragged > ui.px(CLICK) && by != Vec2::ZERO {
            view.pan(by.to_array());
            state.follows = false;
        }
    }
    state.pointer = ui.input.pointer;
    if let Some(at) = pointer
        && !state.is_schematic
    {
        let notches = std::mem::take(&mut ui.input.wheel);
        if notches != 0.0 {
            view.zoom(pixel(at), rsz_core::math::pow(NOTCH, f64::from(notches)));
        }
    }
    if ui.is_focused(Id::of("map area")) && !state.is_schematic {
        let step = area.width() * 0.08;
        for (key, by) in [
            (NavKey::Left, [step, 0.0]),
            (NavKey::Right, [-step, 0.0]),
            (NavKey::Up, [0.0, step]),
            (NavKey::Down, [0.0, -step]),
        ] {
            while ui.take_key(key) {
                view.pan(by);
                state.follows = false;
            }
        }
        for (key, factor) in [(NavKey::PageUp, NOTCH), (NavKey::PageDown, 1.0 / NOTCH)] {
            while ui.take_key(key) {
                view.zoom([size[0] * 0.5, size[1] * 0.5], factor);
            }
        }
    }
    if state.follows
        && let Some((me, _)) = facts.me
    {
        view.centre = plan(me);
    }
    state.view = Some(view);

    if state.is_schematic {
        let station = state.station;
        let known = state.schematic.as_ref().map(|known| known.0);
        if let Some(station) = station.filter(|station| known != Some(*station)) {
            let made = map.schematic(&facts.book.scenery.network, station);
            state.schematic = Some((station, made));
        }
    }
    let schematic = state
        .schematic
        .as_ref()
        .filter(|_| state.is_schematic)
        .and_then(|known| known.1.as_ref());

    let is_click = touch.clicked && (state.dragged <= ui.px(CLICK) || touch.focused);
    if is_click {
        let at = pointer.map_or([size[0] * 0.5, size[1] * 0.5], pixel);
        let reach = ui.px(REACH);
        state.warned = None;
        state.picked = match schematic {
            Some(schematic) => {
                let scale = ui.scale();
                let [size, at] = [size, at].map(|pair| pair.map(|side| side / scale));
                let thing = schematic.under(map, size, at, REACH * 1.6);
                thing.and_then(|thing| Some((thing, place_of(facts, thing)?)))
            }
            None => {
                let point = view.to_plan(at);
                let found = map.under(point, f64::from(reach) * view.scale, &live);
                meant(&found).map(|found| (found.thing, found.at))
            }
        };
        if let Some((Thing::Station(station), _)) = state.picked {
            state.station = Some(station);
        }
    }

    let options = [panels.map_wires, panels.map_surroundings, panels.map_names];
    let made = Made {
        facts: Arc::as_ptr(facts) as usize,
        view: (!state.is_schematic).then_some(view),
        size,
        options,
        station: state.station.filter(|_| state.is_schematic),
    };
    if state.kept.as_ref().is_none_or(|kept| kept.0 != made) {
        let shapes = match schematic {
            Some(schematic) => {
                // it knows no scale of its own: drawn for a usual screen, and made larger
                let scale = ui.scale();
                let size = size.map(|side| side / scale);
                let mut shapes = schematic.draw(map, &live, facts.moment.marks(), size);
                shapes.iter_mut().for_each(|shape| enlarge(shape, scale));
                shapes
            }
            None if state.is_schematic => Vec::new(),
            None => {
                let options = DrawOptions {
                    size: ui.scale(),
                    language: language(ui),
                    wires: options[0],
                    surroundings: options[1],
                    names: options[2],
                    ..DrawOptions::default()
                };
                map.draw(&view, &live, facts.moment.marks(), &options)
            }
        };
        state.kept = Some((made, shapes));
    }
    ui.canvas.rect(area, ui.px(4.0), role(rsz_map::Role::Paper));
    ui.canvas.push(area);
    if let Some((_, shapes)) = &state.kept {
        paint(&mut ui.canvas, shapes, area.min);
    }
    if state.is_schematic && schematic.is_none() {
        let text = ui.tr(if state.station.is_some() {
            "map.no_schematic"
        } else {
            "map.choose_station"
        });
        let size = ui.px(TEXT);
        let faint = colour(palette::FAINT, 1.0);
        ui.canvas
            .text_in(area, size, Weight::Regular, faint, Align::Centre, &text);
    }
    if !state.is_schematic {
        if let Some((_, at)) = state.picked {
            let at = area.min + Vec2::from(view.to_picture(at));
            let radius = ui.px(13.0);
            let around = Rect {
                min: at - radius,
                max: at + radius,
            };
            let ink = role(rsz_map::Role::Highlight);
            ui.canvas.outline(around, radius, ui.px(2.5), ink);
        }
        if let Some((me, front)) = facts.me {
            me_mark(ui, area.min + Vec2::from(view.to_picture(plan(me))), front, &view);
        }
        scale_bar(ui, area, view.scale);
        if touch.focused {
            // what Enter would pick
            let (at, half, ink) = (area.centre(), ui.px(9.0), role(rsz_map::Role::Highlight));
            for way in [Vec2::X, Vec2::Y] {
                ui.canvas.line(at - way * half, at + way * half, ui.px(2.0), ink);
            }
        }
    }
    if state.shows_legend {
        legend(ui, area);
    }
    ui.canvas.pop();
    let edge = ui.px(1.0).max(1.0);
    ui.canvas
        .outline(area, ui.px(4.0), edge, colour(palette::RULE, 1.0));
    if touch.focused {
        ui.focus_frame(area, ui.px(4.0));
    }
}

/// Where a switch or a signal is on the plan.
fn place_of(facts: &MapFacts, thing: Thing) -> Option<DVec2> {
    let map = &facts.book.map;
    Some(plan(match thing {
        Thing::Switch(place) => map.switches().get(place)?.points,
        Thing::Signal(place) => map.signals().get(place)?.position,
        _ => return None,
    }))
}

/// The player on the map: an arrow the way their vehicle points, or a disc.
fn me_mark(ui: &mut Ui, at: Vec2, front: Option<rsz_core::glam::DVec3>, view: &View) {
    let size = ui.px(8.0);
    let ink = colour(palette::ACCENT, 1.0);
    let rim = Vec4::new(0.05, 0.06, 0.08, 1.0);
    let way = front.map(|front| {
        let ahead = view.to_picture(view.centre + plan(front) * view.scale * 100.0);
        let from = view.to_picture(view.centre);
        (Vec2::from(ahead) - Vec2::from(from)).normalize_or_zero()
    });
    match way.filter(|way| *way != Vec2::ZERO) {
        Some(way) => {
            let across = Vec2::new(-way.y, way.x);
            let corners = |size: f32| {
                [
                    at + way * size * 1.5,
                    at - way * size + across * size,
                    at - way * size - across * size,
                ]
            };
            ui.canvas.area(&corners(size * 1.35), rim);
            ui.canvas.area(&corners(size), ink);
        }
        None => {
            ui.canvas.disc(at, size * 1.1, rim);
            ui.canvas.disc(at, size * 0.75, ink);
        }
    }
}

/// How long a round number of metres is.
fn scale_bar(ui: &mut Ui, area: Rect, scale: f64) {
    let most = f64::from(ui.px(150.0)) * scale;
    let mut metres = 1.0;
    'found: loop {
        for step in [1.0, 2.0, 5.0] {
            if metres * step * 2.0 > most || metres > 1e6 {
                metres *= step;
                break 'found;
            }
        }
        metres *= 10.0;
    }
    let long = (metres / scale) as f32;
    let foot = area.max - ui.px(16.0);
    let ink = colour(palette::INK, 0.9);
    let from = Vec2::new(foot.x - long, foot.y);
    ui.canvas.line(from, foot, ui.px(2.0), ink);
    for end in [from, foot] {
        ui.canvas.line(end, end - Vec2::Y * ui.px(6.0), ui.px(2.0), ink);
    }
    let text = if metres >= 1000.0 {
        format!("{:.0} km", metres / 1000.0)
    } else {
        format!("{metres:.0} m")
    };
    let at = Vec2::new(foot.x - long * 0.5, foot.y - ui.px(8.0));
    let small = ui.px(SMALL);
    ui.canvas
        .text(at, small, Weight::Regular, ink, Align::Centre, &text);
}

fn legend(ui: &mut Ui, area: Rect) {
    let (shapes, size) = rsz_map::legend(language(ui), ui.px(21.0));
    let pad = ui.px(10.0);
    let height = (size[1] + pad * 2.0).min(area.height());
    let rect = Rect::new(
        area.min.x + pad,
        area.max.y - height - pad,
        size[0] + pad * 2.0,
        height,
    );
    ui.canvas.rect(rect, ui.px(5.0), role(rsz_map::Role::Paper));
    ui.canvas
        .outline(rect, ui.px(5.0), 1.0, colour(palette::EDGE, 0.8));
    ui.canvas.push(rect);
    paint(&mut ui.canvas, &shapes, rect.min + pad);
    ui.canvas.pop();
}

/// The card of what was picked, with what can be ordered.
fn card(ui: &mut Ui, state: &mut State, area: Rect, facts: &MapFacts) -> Option<Ask> {
    let (thing, at) = state.picked?;
    let live: Live<'_> = facts.book.live(&facts.moment);
    let reach = state.view.map_or(5.0, |view| view.scale) * f64::from(ui.px(REACH));
    let mut found = facts.book.map.under(at, reach.max(1.0), &live);
    // a train goes on, and the card with it
    if let Thing::Vehicle(id) = thing
        && let Some(vehicle) = facts.moment.vehicles().iter().find(|one| one.id == id)
    {
        let now = plan(vehicle.position);
        state.picked = Some((thing, now));
        found = facts.book.map.under(now, reach.max(1.0), &live);
    }
    let found = found.into_iter().find(|found| found.thing == thing)?;
    let orders = offered(&found);
    let (pad, gap) = (ui.px(12.0), ui.px(6.0));
    let width = ui.px(CARD).min(area.width() * 0.6);
    let inner = width - pad * 2.0;
    let say = |ui: &Ui, text: &rsz_map::Label| ui.say(&label(text)).to_owned();
    let title = say(ui, &found.title);
    let (size, small) = (ui.px(TEXT), ui.px(SMALL));
    let titles = ui.canvas.fonts.wrap(&title, size, Weight::Bold, inner);
    let mut notes: Vec<(String, u32)> = Vec::new();
    for detail in &found.details {
        let text = say(ui, detail);
        let rows = ui.canvas.fonts.wrap(&text, small, Weight::Regular, inner);
        notes.extend(rows.into_iter().map(|row| (row, palette::INK)));
    }
    let may = orders.iter().any(|order| order.is_allowed(facts.may));
    if !orders.is_empty() && !may {
        let text = ui.tr("map.not_allowed");
        let rows = ui.canvas.fonts.wrap(&text, small, Weight::Regular, inner);
        notes.extend(rows.into_iter().map(|row| (row, palette::FAINT)));
    }
    let warning = orders
        .iter()
        .find(|order| state.warned.as_ref() == Some(&order.doing))
        .and_then(|order| order.warning.as_ref());
    if let Some(warning) = warning {
        let text = format!("{} {}", say(ui, warning), ui.tr("map.press_again"));
        let rows = ui.canvas.fonts.wrap(&text, small, Weight::Regular, inner);
        notes.extend(rows.into_iter().map(|row| (row, palette::CAUTION)));
    }
    let shown = if may { orders.as_slice() } else { &[] };
    let button = ui.px(34.0);
    let wide = shown
        .iter()
        .map(|order| {
            let text = say(ui, &order.label);
            ui.canvas.fonts.width(&text, size, Weight::Regular)
        })
        .fold(0.0, f32::max)
        + ui.px(16.0);
    let columns = if wide * 2.0 + gap <= inner { 2 } else { 1 };
    let head = titles.len() as f32 * size * 1.35 + notes.len() as f32 * small * 1.4 + gap;
    let buttons = (button + gap) * shown.len().div_ceil(columns) as f32;
    let height = (head + buttons + pad * 2.0).min(area.height() - pad * 2.0);
    let rect = Rect::new(area.max.x - width - pad, area.min.y + pad, width, height);
    ui.canvas.rect(rect, ui.px(6.0), colour(palette::CARD, 0.97));
    ui.canvas
        .outline(rect, ui.px(6.0), 1.0, colour(palette::EDGE, 0.9));
    let mut room = rect.shrunk(pad);
    for row in &titles {
        let place = room.cut_top(size * 1.35);
        let ink = colour(palette::INK, 1.0);
        ui.canvas
            .text_in(place, size, Weight::Bold, ink, Align::Left, row);
    }
    for (row, code) in &notes {
        let place = room.cut_top(small * 1.4);
        let ink = colour(*code, 1.0);
        ui.canvas
            .text_in(place, small, Weight::Regular, ink, Align::Left, row);
    }
    room.cut_top(gap);
    let mut asked = None;
    let mut warned = None;
    ui.scroll(Id::of("map orders"), room, |ui, room| {
        for (number, orders) in shown.chunks(columns).enumerate() {
            let mut row = room.cut_top(button);
            room.cut_top(gap);
            let wide = (row.width() - gap * (columns as f32 - 1.0)) / columns as f32;
            for (place, order) in orders.iter().enumerate() {
                let own = row.cut_left(wide);
                row.cut_left(gap);
                let look = if order.holds { Look::Chosen } else { Look::Plain };
                let text = say(ui, &order.label);
                if !ui.button(Id::of(("map order", number, place)), own, &text, look) || order.holds {
                    continue;
                }
                if order.warning.is_some() && state.warned.as_ref() != Some(&order.doing) {
                    warned = Some(order.doing.clone());
                } else {
                    asked = action_of(order).map(|action| Ask::Do { action, afar: true });
                }
            }
        }
    });
    if warned.is_some() || asked.is_some() {
        state.warned = warned;
    }
    asked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dashed_line_has_its_gaps_and_an_end() {
        let mut canvas = Canvas::default();
        canvas.begin(Vec2::new(200.0, 100.0));
        let points = [Vec2::new(0.0, 50.0), Vec2::new(100.0, 50.0)];
        dashed(&mut canvas, &points, 2.0, Vec4::ONE, [10.0, 10.0]);
        assert_eq!(canvas.quads.len(), 5);
        canvas.quads.clear();
        // round a corner the pattern goes on
        let points = [points[0], Vec2::new(5.0, 50.0), Vec2::new(5.0, 90.0)];
        dashed(&mut canvas, &points, 2.0, Vec4::ONE, [10.0, 10.0]);
        assert_eq!(canvas.quads.len(), 4);
        let odd = [Vec2::new(f32::NAN, 0.0), Vec2::ZERO, Vec2::ZERO];
        dashed(&mut canvas, &odd, 2.0, Vec4::ONE, [0.0, 0.0]);
        assert_eq!(canvas.quads.len(), 4);
    }

    #[test]
    fn without_a_map_the_window_says_so_and_can_be_left() {
        let mut ui = Ui::default();
        let input = crate::ui::UiInput {
            keys: vec![NavKey::Escape],
            ..Default::default()
        };
        ui.begin(Vec2::new(1280.0, 720.0), input, 0.0);
        let shown = Shown {
            facts: None,
            panels: &Panels::default(),
            on_foot: true,
            room: Rect::new(10.0, 10.0, 900.0, 700.0),
        };
        assert_eq!(show(&mut ui, &mut State::default(), &shown), Some(Ask::Back));
        assert!(!ui.canvas.quads.is_empty());
    }
}
