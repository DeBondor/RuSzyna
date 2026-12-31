// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map.cpp (semaphore_window, launcher_window, track_switch_window)
//! The card at the side of the map: what was picked and what can be done with it, or the route which is being chosen.

use rsz_core::MemCellId;
use rsz_events::signalling::SignalKind;
use rsz_map::{Doing, Found, Order, Thing, plan};
use rsz_sim::Action;
use rsz_sim::signals::{Instruction, RouteKind, RouteOrder};

use super::{CARD, Choosing, REACH, State, tools};
use crate::screens::Ask;
use crate::screens::aid::{distance, label};
use crate::text::say_with;
use crate::ui::canvas::Rect;
use crate::ui::widgets::Look;
use crate::ui::{Id, ROW, Role, Ui, palette};
use crate::world::running::facts::hands::refusal;
use crate::world::running::facts::map::MapFacts;
use crate::world::running::facts::map::dispatch::goal;

/// What a button does.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Press {
    /// Orders something.
    Do(Action),
    /// Warns first, and orders it with the next press.
    Warn(Doing),
    /// Begins to choose a route from a signal.
    Begin(MemCellId),
    /// Gives up the route which is being chosen.
    GiveUp,
}

/// A button of the card.
#[derive(Clone, Debug)]
pub(super) struct Button {
    pub text: String,
    pub look: Look,
    /// Nothing for what is so already.
    pub press: Option<Press>,
}

/// A row of the card.
#[derive(Clone, Debug)]
pub(super) enum Row {
    Words(String, u32),
    Buttons(Vec<Button>),
    /// Which obstacle to put down.
    Obstacles,
    /// Which command to send, and its two numbers.
    Commands,
    Numbers,
}

/// What the card says.
#[derive(Clone, Debug, Default)]
pub(super) struct Card {
    pub title: String,
    pub rows: Vec<Row>,
}

impl Card {
    pub fn words(&mut self, text: String, code: u32) {
        self.rows.push(Row::Words(text, code));
    }

    /// Buttons beside each other in two columns, or below each other where their words are long.
    pub fn buttons(&mut self, ui: &Ui, inner: f32, all: Vec<Button>) {
        let widths = all.iter().map(|button| ui.button_width(&button.text));
        let wide = widths.fold(0.0, f32::max);
        let columns = if wide * 2.0 + ui.px(GAP) <= inner { 2 } else { 1 };
        let mut all = all.into_iter().peekable();
        while all.peek().is_some() {
            self.rows.push(Row::Buttons(all.by_ref().take(columns).collect()));
        }
    }
}

const GAP: f32 = 6.0;

/// The action which carries an order out here.
pub(super) fn action_of(order: &Order) -> Option<Action> {
    Some(match &order.doing {
        Doing::Throw { track, position } => Action::Switch {
            track: *track,
            path: *position,
        },
        Doing::Launch { event, .. } => Action::Event(*event),
        // the lamps alone tell no driver anything: a tool of an instructor
        Doing::Lamps { model, lamp, lights } => Action::Instruct(Instruction::Lamp {
            model: *model,
            lamp: u8::try_from(*lamp).ok()?,
            state: u8::try_from(*lights.get(*lamp)?).ok()?,
        }),
        Doing::SetRoute { shunting, from, to } => Action::Route(RouteOrder::Set {
            kind: if *shunting {
                RouteKind::Shunting
            } else {
                RouteKind::Train
            },
            from: *from,
            to: goal(*to),
            via: None,
        }),
        Doing::TakeBack(number) => Action::Route(RouteOrder::Cancel(*number)),
    })
}

/// The orders to offer for something. A switch the scenery has events for is worked by them, since its logic knows of them; the hand
/// is for one without.
fn offered(found: &Found) -> Vec<&Order> {
    let by_event = found
        .orders
        .iter()
        .any(|order| matches!(order.doing, Doing::Launch { .. }));
    let is_offered = |order: &&Order| !(by_event && matches!(order.doing, Doing::Throw { .. }));
    found.orders.iter().filter(is_offered).collect()
}

fn say(ui: &Ui, text: &rsz_map::Label) -> String {
    ui.say(&label(text)).to_owned()
}

/// Whether the simulation can set a route from a signal: it has to be one a dispatcher clears.
fn begins_route(facts: &MapFacts, cell: MemCellId) -> bool {
    let signals = facts.book.scenery.signals();
    let own = signals.of_cell(cell).and_then(|own| signals.get(own));
    own.is_some_and(|own| matches!(own.head.kind, SignalKind::Main | SignalKind::Shunting))
}

/// The card of the route which is being chosen.
fn of_route(ui: &Ui, choosing: &Choosing, facts: &MapFacts, inner: f32) -> Card {
    let (map, network) = (&facts.book.map, &facts.book.scenery.network);
    let mut card = Card::default();
    let give_up = Button {
        text: ui.tr("map.route_cancel"),
        look: Look::Plain,
        press: Some(Press::GiveUp),
    };
    if let Some(fault) = &choosing.fault {
        card.words(say(ui, fault), palette::CAUTION);
    }
    let Some(to) = choosing.to else {
        let mut signals = map.signals().iter();
        let name = signals.find(|signal| signal.cell == choosing.from);
        let name = name.map_or("?", |signal| &*signal.name);
        card.title = ui.say(&say_with("map.route_title", &[("name", name)])).to_owned();
        card.words(ui.tr("map.route_choose"), palette::SOFT);
        card.buttons(ui, inner, vec![give_up]);
        return card;
    };
    card.title = map.route_name(network, choosing.from, to);
    let known = facts.route.filter(|route| route.ends == (choosing.from, to));
    let Some(known) = known else {
        card.words(ui.tr("map.route_seeking"), palette::SOFT);
        card.buttons(ui, inner, vec![give_up]);
        return card;
    };
    let way = |place: usize| known.ways[place].way;
    if let Some((length, turns)) = way(0).or(way(1)) {
        let values = [
            ("length", &*distance(ui.language(), length)),
            ("turns", &*turns.to_string()),
        ];
        card.words(
            ui.say(&say_with("map.route_way", &values)).to_owned(),
            palette::SOFT,
        );
    }
    let refused = known.ways.map(|way| way.refused);
    let mut refuse = |key: &str, why| {
        let text = format!("{}: {}", ui.tr(key), ui.say(&refusal(why)));
        card.words(text, palette::CAUTION);
    };
    match refused {
        [Some(train), Some(shunting)] if train == shunting => refuse("map.route_neither", train),
        [train, shunting] => {
            for (key, why) in [
                ("map.route_kind_train", train),
                ("map.route_kind_shunting", shunting),
            ] {
                if let Some(why) = why {
                    refuse(key, why);
                }
            }
        }
    }
    let mut buttons = Vec::new();
    for (shunting, why) in [false, true].into_iter().zip(refused) {
        let order = Order::set_route(shunting, choosing.from, to);
        if why.is_none() && order.is_allowed(facts.may) {
            buttons.push(Button {
                text: say(ui, &order.label),
                look: Look::Plain,
                press: action_of(&order).map(Press::Do),
            });
        }
    }
    buttons.push(give_up);
    card.buttons(ui, inner, buttons);
    card
}

/// The card of something which was picked.
fn of_thing(ui: &Ui, state: &State, found: &Found, facts: &MapFacts, inner: f32) -> Card {
    let mut card = Card {
        title: say(ui, &found.title),
        rows: Vec::new(),
    };
    for detail in &found.details {
        card.words(say(ui, detail), palette::SOFT);
    }
    let orders = offered(found);
    let allowed: Vec<&Order> = orders
        .iter()
        .filter(|order| order.is_allowed(facts.may))
        .copied()
        .collect();
    if !orders.is_empty() && allowed.is_empty() {
        card.words(ui.tr("map.not_allowed"), palette::SOFT);
    }
    let is_warned = |order: &Order| state.warned.as_ref() == Some(&order.doing);
    let warning = allowed.iter().find(|order| is_warned(order));
    if let Some(warning) = warning.and_then(|order| order.warning.as_ref()) {
        let text = format!("{} {}", say(ui, warning), ui.tr("map.press_again"));
        card.words(text, palette::CAUTION);
    }
    let button = |order: &&Order| Button {
        text: say(ui, &order.label),
        look: if order.holds { Look::Chosen } else { Look::Plain },
        press: if order.holds {
            None
        } else if order.warning.is_some() && !is_warned(order) {
            Some(Press::Warn(order.doing.clone()))
        } else {
            action_of(order).map(Press::Do)
        },
    };
    card.buttons(ui, inner, allowed.iter().map(button).collect());
    if let Thing::Signal(signal) = found.thing
        && facts.may.has(rsz_net::roles::Permission::Signals)
    {
        let live = facts.book.live(&facts.moment);
        let start = facts.book.map.route_start(signal, &live);
        let is_free = |cell: &MemCellId| {
            let mut routes = facts.moment.dispatched().routes.iter();
            routes.all(|route| route.from != *cell)
        };
        let start = start.filter(|cell| is_free(cell) && begins_route(facts, *cell));
        if let Some(cell) = start {
            let from = Button {
                text: ui.tr("map.route_from"),
                look: Look::Plain,
                press: Some(Press::Begin(cell)),
            };
            card.buttons(ui, inner, vec![from]);
        }
    }
    tools::add(ui, &mut card, &state.tools, found, facts, inner);
    card
}

/// How high the rows are together.
fn height_of(ui: &Ui, rows: &[Row], inner: f32) -> f32 {
    let high = |row: &Row| match row {
        Row::Words(text, _) => ui.px(2.0) + ui.words_height(Role::NOTE, text, inner),
        _ => ui.px(ROW + GAP),
    };
    rows.iter().map(high).sum()
}

/// Finds what was picked anew: a train goes on, and the card with it.
fn picked(ui: &Ui, state: &mut State, facts: &MapFacts) -> Option<Found> {
    let (thing, at) = state.picked?;
    let live = facts.book.live(&facts.moment);
    let reach = state.view.map_or(5.0, |view| view.scale) * f64::from(ui.px(REACH));
    let mut at = at;
    if let Thing::Vehicle(id) = thing
        && let Some(vehicle) = facts.moment.vehicles().iter().find(|one| one.id == id)
    {
        at = plan(vehicle.position);
        state.picked = Some((thing, at));
    }
    let found = facts.book.map.under(at, reach.max(1.0), &live);
    found.into_iter().find(|found| found.thing == thing)
}

/// What the card says now. Nothing when nothing is picked.
pub(super) fn made(ui: &Ui, state: &mut State, facts: &MapFacts, inner: f32) -> Option<Card> {
    if !facts.may.has(rsz_net::roles::Permission::Signals) {
        // the right may be taken away meanwhile
        state.route = None;
    }
    if let Some(choosing) = &state.route {
        return Some(of_route(ui, choosing, facts, inner));
    }
    let found = picked(ui, state, facts)?;
    Some(of_thing(ui, state, &found, facts, inner))
}

/// The card with what can be ordered.
pub(super) fn show(ui: &mut Ui, state: &mut State, area: Rect, facts: &MapFacts) -> Option<Ask> {
    let pad = ui.px(16.0);
    let width = ui.px(CARD).min(area.width() * 0.6);
    let inner = width - pad * 2.0;
    let card = made(ui, state, facts, inner)?;
    let head = ui.words_height(Role::HEADING, &card.title, inner);
    let rows = height_of(ui, &card.rows, inner);
    let gap = if rows > 0.0 { ui.px(8.0) } else { 0.0 };
    let height = (head + gap + rows + pad * 2.0).min(area.height() - pad * 2.0);
    let rect = Rect::new(area.max.x - width - pad, area.min.y + pad, width, height);
    ui.floating(rect);
    let mut room = rect.shrunk(pad);
    ui.words(&mut room, Role::HEADING, palette::INK, &card.title);
    room.cut_top(gap);
    let mut pressed = None;
    ui.scroll(Id::of("map orders"), room, |ui, room| {
        for (number, row) in card.rows.iter().enumerate() {
            let buttons = match row {
                Row::Words(text, code) => {
                    room.cut_top(ui.px(2.0));
                    ui.words(room, Role::NOTE, *code, text);
                    continue;
                }
                Row::Buttons(buttons) => buttons,
                other => {
                    let place = room.cut_top(ui.px(ROW));
                    room.cut_top(ui.px(GAP));
                    tools::fill(ui, place, other, &mut state.tools, &facts.tools);
                    continue;
                }
            };
            let mut place = room.cut_top(ui.px(ROW));
            room.cut_top(ui.px(GAP));
            let gap = ui.px(GAP);
            let count = buttons.len().max(1) as f32;
            let wide = (place.width() - gap * (count - 1.0)) / count;
            for (column, button) in buttons.iter().enumerate() {
                let own = place.cut_left(wide);
                place.cut_left(gap);
                let id = Id::of(("map order", number, column));
                if ui.button(id, own, &button.text, button.look) {
                    pressed = button.press.clone().or(pressed.take());
                }
            }
        }
    });
    match pressed? {
        Press::Do(action) => {
            (state.warned, state.route) = (None, None);
            Some(Ask::Do { action, afar: true })
        }
        Press::Warn(doing) => {
            state.warned = Some(doing);
            None
        }
        Press::Begin(from) => {
            state.route = Some(Choosing {
                from,
                to: None,
                fault: None,
            });
            None
        }
        Press::GiveUp => {
            state.route = None;
            None
        }
    }
}
