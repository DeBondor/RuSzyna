// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map.cpp (map_panel) in what can be done with it
//! The map: the railway from above or a station as parallel tracks, with the trains, the signals and the switches as they are now. It
//! is dragged and zoomed with the mouse or the keys, and whoever may do so works the switches and the signals from it. Beside it are
//! the stations with a search.

mod card;
mod paint;
#[cfg(test)]
mod tests;
mod tools;

use std::sync::Arc;

use rsz_core::MemCellId;
use rsz_core::glam::{DVec2, Vec2};
use rsz_map::{Doing, DrawOptions, Found, RouteEnd, Schematic, Shape, Thing, View, plan};

use crate::screens::Ask;
use crate::screens::panels::Panels;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::motion::MOVE;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, Role, Ui, palette};
use crate::world::running::facts::map::MapFacts;
use crate::world::running::facts::map::dispatch::Asked;
use paint::{enlarge, me_mark, paint, role, scale_bar};

/// The width of the list of stations and of the card of what was picked, at a scale of 1.
const SIDE: f32 = 236.0;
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

/// A route which is being chosen.
#[derive(Clone, Debug)]
struct Choosing {
    /// The signal it begins at.
    from: MemCellId,
    /// Where it is to end.
    to: Option<RouteEnd>,
    /// Why what was clicked last is no end of a route.
    fault: Option<rsz_map::Label>,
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
    route: Option<Choosing>,
    tools: tools::State,
    pointer: Option<Vec2>,
    /// Where the map was drawn last.
    area: Option<Rect>,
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
    /// Under this what a driver goes by stands at the foot of the left column.
    pub foot: f32,
}

fn language(ui: &Ui) -> rsz_map::Language {
    match ui.language() {
        rsz_launcher_core::text::Language::Polish => rsz_map::Language::Polish,
        rsz_launcher_core::text::Language::English => rsz_map::Language::English,
    }
}

/// The map takes the whole picture: the stations stand on the ground at its left, and it goes on to the edge at the right and
/// below. `None` as long as the player asks for nothing.
pub fn show(ui: &mut Ui, state: &mut State, shown: &Shown<'_>) -> Option<Ask> {
    let part = ui.motion.appeared(Id::of("map window"), MOVE);
    ui.canvas.set_fade(part);
    let mut room = ui.canvas.whole();
    ui.cover(room);
    let mut left = room;
    let mut rest = room;
    rest.min.x += ui.px(28.0 + SIDE);
    left.max.x = rest.min.x;
    // what stands at the foot of the left column was drawn already, on the same ground
    left.max.y = shown.foot.min(room.max.y);
    for ground in [left, rest] {
        ui.canvas.rect(ground, 0.0, colour(palette::GROUND, 1.0));
    }
    room.cut_left(ui.px(28.0));
    room.cut_top(ui.px(20.0));
    let mut side = room.cut_left(ui.px(SIDE));
    side.max.y = left.max.y;
    room.cut_left(ui.px(20.0));
    let title = ui.tr("map.title");
    ui.row(&mut side, Role::TITLE, palette::INK, &title);
    side.cut_top(ui.px(12.0));
    side.cut_bottom(ui.px(16.0));

    let mut head = room.cut_top(ui.px(Role::TITLE.line));
    room.cut_top(ui.px(12.0));
    head.cut_right(ui.px(22.0));
    let place = head.cut_right(ui.px(ROW));
    head.cut_right(ui.px(12.0));
    let mut asked = None;
    if ui.cross(Id::of("map close"), place) {
        asked = Some(Ask::Back);
    } else if ui.take_key(NavKey::Escape) && state.route.take().is_none() {
        // the first one gives up a route which isn't set yet
        asked = Some(Ask::Back);
    }
    let Some(facts) = shown.facts else {
        let text = ui.tr("map.making");
        ui.words(&mut side, Role::TEXT, palette::SOFT, &text);
        return asked;
    };
    let area = room;
    state.area = Some(area);
    let size = [area.width(), area.height()];
    tools(ui, state, head, facts, size);
    if let Some(ask) = stations(ui, state, &mut side, facts, size, shown.on_foot) {
        asked = asked.or(Some(ask));
    }
    picture(ui, state, area, facts, shown.panels);
    if let Some(ask) = card::show(ui, state, area, facts) {
        asked = asked.or(Some(ask));
    }
    facts.book.ask(Asked {
        route: state
            .route
            .as_ref()
            .and_then(|route| Some((route.from, route.to?))),
        thing: state.picked.map(|picked| picked.0),
    });
    asked
}

/// What changes the map, in one row over it.
fn tools(ui: &mut Ui, state: &mut State, mut head: Rect, facts: &MapFacts, size: [f32; 2]) {
    let names = ["map.view_plan", "map.view_schematic"].map(|key| ui.tr(key));
    let views = [
        (Id::of(("map", "map.view_plan")), names[0].as_str()),
        (Id::of(("map", "map.view_schematic")), names[1].as_str()),
    ];
    let chosen = usize::from(state.is_schematic);
    let mut row = head;
    let picked = ui.tabs(&mut row, Id::of("map views"), &views, chosen);
    let taken: f32 = names
        .iter()
        .map(|name| ui.width(Role::CONTROL.strong(), name).ceil() + ui.px(28.0))
        .sum();
    head.cut_left(taken + ui.px(4.0 + 12.0));
    match picked {
        Some(0) => state.is_schematic = false,
        Some(_) => {
            state.is_schematic = true;
            if state.station.is_none() {
                state.station = nearest_station(state, facts);
            }
        }
        None => {}
    }
    let mut button = |ui: &mut Ui, key: &str, is_on: bool| {
        // a sign says itself
        let text = if key.len() <= 3 {
            key.to_owned()
        } else {
            ui.tr(key)
        };
        let wide = (ui.width(Role::CONTROL.strong(), &text) + ui.px(24.0)).max(ui.px(ROW));
        if head.width() < wide {
            return false;
        }
        let place = head.cut_left(wide);
        head.cut_left(ui.px(4.0));
        let place = place.middle(place.width(), ui.px(ROW));
        let look = if is_on { Look::Chosen } else { Look::Quiet };
        ui.button(Id::of(("map", key)), place, &text, look)
    };
    let middle = [size[0] * 0.5, size[1] * 0.5];
    if !state.is_schematic {
        for (sign, factor) in [("+", 1.6), ("−", 1.0 / 1.6)] {
            if button(ui, sign, false)
                && let Some(view) = &mut state.view
            {
                view.zoom(middle, factor);
            }
        }
        if button(ui, "map.whole", false) {
            state.follows = false;
            state.view = Some(View::of(facts.book.map.bounds(), size, 30.0));
        }
        if facts.me.is_some() && button(ui, "map.follow", state.follows) {
            state.follows = !state.follows;
            if let (Some(view), true) = (&mut state.view, state.follows) {
                view.scale = view.scale.min(OWN_SCALE);
            }
        }
    }
    if button(ui, "map.legend", state.shows_legend) {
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
    let field = side.cut_top(ui.px(ROW));
    side.cut_top(ui.px(10.0));
    let hint = ui.tr("map.search");
    if ui.text_field(Id::of("map.search"), field, &hint, &mut state.search, 40) {
        ui.scroll_to_top(Id::of("map stations"));
    }
    let mut asked = None;
    let chosen = state.station.and_then(|place| map.stations().get(place));
    if let Some(station) = chosen {
        match station.standing.filter(|_| on_foot) {
            Some(standing) => {
                let mut foot = side.cut_bottom(ui.px(ROW));
                side.cut_bottom(ui.px(10.0));
                let text = ui.tr("map.go_there");
                let button = [(Id::of("map.go_there"), text.as_str(), Look::Main)];
                if ui.buttons(&mut foot, &button).is_some() {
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
                let high = ui.words_height(Role::NOTE, &text, side.width());
                let mut foot = side.cut_bottom(high);
                side.cut_bottom(ui.px(10.0));
                ui.words(&mut foot, Role::NOTE, palette::SOFT, &text);
            }
        }
    }
    // the names are in the order of the alphabet, those found best first
    let all = map.stations();
    let found: Vec<usize> = map
        .find_stations(&state.search)
        .filter_map(|station| all.iter().position(|one| std::ptr::eq(one, station)))
        .collect();
    let names: Vec<(Id, &str)> = found
        .iter()
        .filter_map(|place| Some((Id::of(("station", *place)), all.get(*place)?.caption.as_str())))
        .collect();
    let chosen = found.iter().position(|place| state.station == Some(*place));
    let mut go_to = None;
    let mut list = *side;
    // the ground of the chosen one is wider than the names, which begin where the title does
    list.min.x -= ui.px(12.0);
    ui.scroll(Id::of("map stations"), list, |ui, room| {
        if names.is_empty() {
            let text = ui.tr("map.no_station");
            room.cut_left(ui.px(12.0));
            ui.words(room, Role::NOTE, palette::SOFT, &text);
        }
        let of = Id::of("map station");
        if let Some(number) = ui.side_list(room, of, &names, chosen) {
            go_to = found
                .get(number)
                .and_then(|place| Some((*place, plan(all.get(*place)?.middle()))));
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
        let (picked, things): (_, Vec<Thing>) = match schematic {
            Some(schematic) => {
                let scale = ui.scale();
                let [size, at] = [size, at].map(|pair| pair.map(|side| side / scale));
                let thing = schematic.under(map, size, at, REACH * 1.6);
                let picked = thing.and_then(|thing| Some((thing, place_of(facts, thing)?)));
                (picked, thing.into_iter().collect())
            }
            None => {
                let point = view.to_plan(at);
                let found = map.under(point, f64::from(reach) * view.scale, &live);
                let picked = meant(&found, facts.tools.instructs).map(|found| (found.thing, found.at));
                (picked, found.iter().map(|found| found.thing).collect())
            }
        };
        match &mut state.route {
            // the start stays picked while its end is looked for
            Some(route) => match map.route_end(route.from, things) {
                Ok(end) => (route.to, route.fault) = (Some(end), None),
                Err(why) => route.fault = Some(why),
            },
            None => state.picked = picked,
        }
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
    ui.canvas.rect(area, 0.0, role(rsz_map::Role::Paper));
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
        ui.write(area, Role::TEXT, palette::SOFT, Align::Centre, &text);
    }
    if !state.is_schematic {
        let end = state.route.as_ref().and_then(|route| match route.to? {
            RouteEnd::Signal(cell) => {
                let mut signals = map.signals().iter();
                Some(plan(signals.find(|signal| signal.cell == cell)?.position))
            }
            // the way itself shows it
            RouteEnd::Track(_) => None,
        });
        for at in state.picked.map(|picked| picked.1).into_iter().chain(end) {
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
    if touch.focused {
        ui.focus_ring(area.shrunk(ui.px(5.0)), ui.px(4.0));
    }
}

/// Of several things under the mouse the one which is meant: what can be worked before what is only known, the nearest first. An
/// instructor works at trains, too.
fn meant(found: &[Found], instructs: bool) -> Option<&Found> {
    let is_worked = |found: &&Found| match found.thing {
        // it lies under everything else
        Thing::Track(_) => false,
        Thing::Obstacle(_) => true,
        Thing::Vehicle(_) => instructs,
        _ => !found.orders.is_empty(),
    };
    found.iter().find(is_worked).or(found.first())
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

fn legend(ui: &mut Ui, area: Rect) {
    let (shapes, size) = rsz_map::legend(language(ui), ui.px(21.0));
    let pad = ui.px(16.0);
    let height = (size[1] + pad * 2.0).min(area.height() - pad * 2.0);
    let rect = Rect::new(
        area.min.x + pad,
        area.max.y - height - pad,
        size[0] + pad * 2.0,
        height,
    );
    ui.floating(rect);
    ui.canvas.push(rect);
    paint(&mut ui.canvas, &shapes, rect.min + pad);
    ui.canvas.pop();
}
