// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): application/driveruipanels.cpp (debug_panel::render) in what the window is for
//! The debug window: the pages of `rsz-panels`, one at a time. The world makes the page in front, here it is drawn, and what is changed in
//! it goes back as a command. What the player has no right to change is shown and can't be pressed.

mod lay;
#[cfg(test)]
pub(crate) mod tests;

use std::sync::Arc;
use std::time::Duration;

use rsz_core::glam::Vec2;
use rsz_launcher_core::text::Language;
use rsz_panels::text::number;
use rsz_panels::{CommandItem, ControlKind, Graph, Page, PageKind, PanelCommand, State as How};

use crate::screens::Ask;
use crate::screens::page::window;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::CAPITALS;
use crate::ui::widgets::Look;
use crate::ui::{Id, ROW, Role, Ui, palette};
use crate::world::running::panels::{PanelAct, language_of};
use lay::{Laid, Laying, Piece, line, name_width, word};

/// The width of the window, pixels at a scale of 1.
const WIDTH: f32 = 680.0;
/// Its height, as long as there is room: one which changed with every page would jump.
const HEIGHT: f32 = 640.0;
/// The width of the list of the pages.
const SIDE: f32 = 204.0;
/// The page beside the list needs so much, or the list becomes one which opens.
const LEAST: f32 = 320.0;
/// For so long in a picture a new page is laid out.
const PATIENCE: Duration = Duration::from_micros(60);
/// For so long a value just set is shown in place of the one the world told before, seconds.
const ECHO: f64 = 0.5;
/// The longest text one can write, as in the original.
const LONGEST: usize = 127;

/// What the window remembers.
pub struct State {
    /// The page in front.
    pub page: PageKind,
    /// Whether the debug mode is on, and whether this player may switch it. None: nothing is known of it, and there is no switch.
    pub mode: Option<(bool, bool)>,
    laid: Option<Laid>,
    laying: Option<Laying>,
    patience: Duration,
    /// What is being written, and where.
    draft: Option<(Id, String)>,
    /// A number just set, where, and when.
    sent: Option<(Id, f64, f64)>,
}

impl Default for State {
    fn default() -> Self {
        Self {
            page: PageKind::Vehicle,
            mode: None,
            laid: None,
            laying: None,
            patience: PATIENCE,
            draft: None,
            sent: None,
        }
    }
}

impl State {
    /// The window is closed: nothing of what it showed is kept.
    pub fn close(&mut self) {
        let (page, mode, patience) = (self.page, self.mode, self.patience);
        *self = Self {
            page,
            mode,
            patience,
            ..Self::default()
        };
    }

    /// Brings what is shown up to the page the world told last.
    fn follow(&mut self, ui: &Ui, page: Option<&Arc<Page>>, width: f32) {
        let Some(page) = page.filter(|page| page.kind == self.page) else {
            (self.laid, self.laying) = (None, None);
            return;
        };
        let is_old = |laid: &Laid| laid.page.kind != page.kind || !laid.fits(ui, width);
        if self.laid.as_ref().is_some_and(is_old) {
            self.laid = None;
        }
        self.laying = self.laying.take().filter(|laying| laying.fits(ui, width));
        if self.laying.is_none() && !self.laid.as_ref().is_some_and(|laid| laid.is_of(ui, page, width)) {
            self.laying = Some(Laying::new(ui, page, width));
        }
        if self
            .laying
            .as_mut()
            .is_some_and(|laying| laying.go(ui, self.patience))
        {
            self.laid = self.laying.take().map(Laying::end);
        }
    }
}

/// The window. `page` is the one in front as the world told it, and `foot` where what stands in the lower corner begins.
pub fn show(ui: &mut Ui, state: &mut State, page: Option<&Arc<Page>>, foot: f32) -> Option<Ask> {
    let title = ui.tr("debug.title");
    let (mut room, leaves) = window(ui, WIDTH, ui.px(HEIGHT), foot, &title);
    let mut asked = leaves.then_some(Ask::Back);
    if let Some(other) = choose_page(ui, state.page, &mut room) {
        state.close();
        state.page = other;
        ui.scroll_to_top(Id::of("debug page"));
    }
    if let Some((on, may)) = state.mode {
        let row = room.cut_top(ui.px(ROW));
        let (name, mut wanted) = (ui.tr("debug.mode"), on);
        if !may {
            ui.name(row, &name, palette::SOFT);
        } else if ui.switch(Id::of("debug mode"), row, &name, &mut wanted) {
            asked = Some(Ask::Command(rsz_input::Command::DebugToggle));
        }
        room.cut_top(ui.px(8.0));
    }
    // the bar of the room which is scrolled takes as much
    let width = room.width() - ui.px(12.0);
    state.follow(ui, page, width);
    let Some(laid) = state.laid.take() else {
        let words = ui.tr("debug.waits");
        ui.words(&mut room, Role::TEXT, palette::SOFT, &words);
        return asked;
    };
    ui.scroll(Id::of("debug page"), room, |ui, room| {
        let seen = ui.canvas.window();
        // the keyboard goes on to what is a little out of sight
        let around = seen.height();
        let top = room.min.y;
        for (number, (at, high, piece)) in laid.pieces.iter().enumerate() {
            let place = Rect::new(room.min.x, top + at, width, *high);
            if place.max.y < seen.min.y - around {
                continue;
            }
            if place.min.y > seen.max.y + around {
                break;
            }
            let in_sight = place.max.y >= seen.min.y && place.min.y <= seen.max.y;
            if let Some(command) = draw(ui, state, &laid.page, (number, place, in_sight), piece) {
                asked = Some(Ask::Panels(PanelAct::Do(command)));
            }
        }
        room.cut_top(laid.high);
    });
    state.laid = Some(laid);
    asked
}

/// The list of the pages: at the side, or as one which opens where there is too little room. Returns another one.
fn choose_page(ui: &mut Ui, now: PageKind, room: &mut Rect) -> Option<PageKind> {
    let names = PageKind::ALL.map(|page| word(ui, page.title_key()));
    let high = ui.px(ROW) * names.len() as f32;
    let at = now.index();
    let number = if room.width() >= ui.px(SIDE + LEAST) && room.height() >= high {
        let mut side = room.cut_left(ui.px(SIDE));
        room.cut_left(ui.px(20.0));
        side.min.x -= ui.px(12.0);
        let all: Vec<(Id, &str)> = PageKind::ALL
            .iter()
            .zip(&names)
            .map(|(page, name)| (Id::of(("debug tab", *page)), name.as_str()))
            .collect();
        ui.side_list(&mut side, Id::of("debug tabs"), &all, Some(at))
    } else {
        let row = room.cut_top(ui.px(ROW));
        room.cut_top(ui.px(8.0));
        let all = names.each_ref().map(String::as_str);
        let (mut chosen, name) = (at, ui.tr("debug.page"));
        let changed = ui.choice(Id::of("debug pages"), row, &name, &mut chosen, &all);
        changed.then_some(chosen)
    };
    number.and_then(|number| PageKind::ALL.get(number).copied().filter(|page| *page != now))
}

/// The sign of a state. It says by its form what its colour says.
fn sign(ui: &mut Ui, place: Rect, how: How) {
    let (text, code) = match how {
        How::Fine => return,
        How::Warning => ("!", palette::CAUTION),
        How::Fault => ("×", palette::STOP),
    };
    ui.write(place, Role::CONTROL.strong(), code, Align::Left, text);
}

/// Rows of words from the top of a place.
fn rows(ui: &mut Ui, place: Rect, role: Role, code: u32, align: Align, all: &[String]) {
    let (high, size) = (line(ui, role), ui.px(role.size));
    let left = match align {
        Align::Left => place.min.x,
        Align::Centre => place.centre().x,
        Align::Right => place.max.x,
    };
    for (number, text) in all.iter().enumerate() {
        let foot = place.min.y + high * (number as f32 + 0.5) + size * CAPITALS * 0.5;
        let at = Vec2::new(left, foot);
        ui.canvas
            .text(at, size, role.face, colour(code, 1.0), align, text);
    }
}

/// A thin line at the foot of a row.
fn underline(ui: &mut Ui, place: Rect) {
    let thin = ui.px(1.0).max(1.0);
    let foot = Rect::new(place.min.x, place.max.y - thin, place.width(), thin);
    ui.canvas.rect(foot, 0.0, colour(palette::LINE, 1.0));
}

fn draw(
    ui: &mut Ui,
    state: &mut State,
    page: &Page,
    (number, place, in_sight): (usize, Rect, bool),
    piece: &Piece,
) -> Option<PanelCommand> {
    let edge = ui.px(4.0);
    match piece {
        Piece::Words(words, role, code) => rows(ui, place, *role, *code, Align::Left, words),
        Piece::Value {
            name,
            value,
            below,
            state,
        } if in_sight => {
            underline(ui, place);
            let mut inner = place;
            inner.cut_top(edge);
            let mut words = inner;
            if *state != How::Fine {
                let mut at = words.cut_left(ui.px(lay::SIGN));
                sign(ui, at.cut_top(line(ui, Role::CONTROL)), *state);
            }
            rows(ui, words, Role::CONTROL, palette::INK, Align::Left, name);
            if *below {
                inner.cut_top(line(ui, Role::CONTROL) * name.len() as f32);
                rows(ui, inner, Role::DATA, palette::INK, Align::Left, value);
            } else {
                rows(ui, inner, Role::DATA, palette::INK, Align::Right, value);
            }
        }
        Piece::Cells {
            cells,
            state,
            head,
            command,
        } => {
            let id = Id::of(("debug row", number));
            let touch = command
                .as_ref()
                .map(|_| ui.touch(id, place, false))
                .unwrap_or_default();
            let chosen = command.clone().filter(|_| touch.clicked);
            if !in_sight {
                // the keyboard may be at it before the page has moved there
                return chosen;
            }
            if touch.hot {
                ui.canvas.rect(place, edge, colour(palette::HOVER, 1.0));
            }
            if touch.focused {
                ui.focus_ring(place.shrunk(ui.px(2.0)), edge);
            }
            underline(ui, place);
            let mut inner = place;
            inner.cut_top(edge);
            let mut at = inner;
            sign(ui, at.cut_top(line(ui, Role::DATA)), *state);
            let (role, code) = if *head {
                (Role::NOTE, palette::SOFT)
            } else {
                (Role::DATA, palette::INK)
            };
            for (left, words) in cells {
                let mut own = inner;
                own.min.x += left;
                rows(ui, own, role, code, Align::Left, words);
            }
            return chosen;
        }
        Piece::Graph(section, at, last) if in_sight => {
            let graph = page
                .sections
                .get(*section)
                .and_then(|section| section.graphs.get(*at));
            if let Some(graph) = graph {
                draw_graph(ui, place, graph, last);
            }
        }
        Piece::Control(item, name, options) => return control(ui, state, place, item, name, options),
        Piece::Buttons(all) => {
            let mut pressed = None;
            for (at, ([left, top, wide], name, item)) in all.iter().enumerate() {
                let own = Rect::new(place.min.x + left, place.min.y + top, *wide, ui.px(ROW));
                if item.enabled {
                    if ui.button(Id::of(("debug button", number, at)), own, name, Look::Plain) {
                        pressed = Some(item.command.clone());
                    }
                } else {
                    let thin = ui.px(1.0).max(1.0);
                    ui.canvas
                        .outline(own, ui.px(6.0), thin, colour(palette::LINE, 1.0));
                    ui.write(own, Role::CONTROL, palette::QUIET, Align::Centre, name);
                }
            }
            return pressed;
        }
        Piece::Value { .. } | Piece::Graph(..) => {}
    }
    None
}

fn draw_graph(ui: &mut Ui, place: Rect, graph: &Graph, last: &str) {
    let edge = ui.px(6.0);
    ui.canvas.rect(place, edge, colour(palette::RAISED, 1.0));
    let inner = place.shrunk(edge);
    let reach = (graph.max - graph.min).max(1e-6);
    // the newest is at the right, and a graph which has just begun doesn't stretch
    let count = graph.samples.len().max(SAMPLES);
    let empty = count - graph.samples.len();
    let point = |(number, sample): (usize, &f32)| {
        let share = ((sample - graph.min) / reach).clamp(0.0, 1.0);
        let across = (number + empty) as f32 / (count - 1) as f32;
        Vec2::new(
            inner.min.x + inner.width() * across,
            inner.max.y - inner.height() * share,
        )
    };
    let points: Vec<Vec2> = graph.samples.iter().enumerate().map(point).collect();
    let (wide, ink) = (ui.px(1.5), colour(palette::CLEAR, 1.0));
    for pair in points.windows(2) {
        ui.canvas.line(pair[0], pair[1], wide, ink);
    }
    let language = language_of(ui.language());
    let limit = |value: f32| format!("{} {}", number(value.into(), 1, language), graph.unit);
    let (high, role) = (line(ui, Role::NOTE), Role::NOTE);
    let mut words = inner;
    let top = words.cut_top(high);
    ui.write(top, role, palette::SOFT, Align::Left, &limit(graph.max));
    ui.write(top, role, palette::INK, Align::Right, last);
    let foot = words.cut_bottom(high);
    ui.write(foot, role, palette::SOFT, Align::Left, &limit(graph.min));
}

/// A graph is at least so many samples wide.
const SAMPLES: usize = 150;

/// A step one likes to set a number by: a hundredth of what it goes over, but 1, 2 or 5 of its kind, and none its figures don't show.
fn step_of(least: f64, most: f64, decimals: u8) -> f64 {
    let fine = ((most - least) / 100.0).max(1e-9);
    let kind = 10_f64.powf(fine.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|times| times * kind)
        .find(|step| *step >= fine * 0.999);
    step.unwrap_or(fine).max(10_f64.powi(-i32::from(decimals)))
}

/// A number as one writes it, with the comma or the sign of either language.
fn read_number(text: &str) -> Option<f64> {
    let text = text.trim().replace(',', ".").replace('−', "-");
    text.parse().ok().filter(|number: &f64| number.is_finite())
}

/// What a number is shown as on its slide.
fn shown(ui: &Ui, item: &CommandItem, value: f64, decimals: u8, unit: &str) -> String {
    if matches!(item.command, PanelCommand::SetTimeOfDay(_)) {
        let minutes = value.round().max(0.0) as u32;
        return format!("{}:{:02}", minutes / 60, minutes % 60);
    }
    let value = number(value, decimals.into(), language_of(ui.language()));
    format!("{value} {unit}").trim_end().to_owned()
}

/// Something to change. Returns the command with its new value.
fn control(
    ui: &mut Ui,
    state: &mut State,
    place: Rect,
    item: &CommandItem,
    name: &str,
    options: &[String],
) -> Option<PanelCommand> {
    let id = Id::of(("debug control", item.key, &item.detail));
    if !item.enabled {
        fixed(ui, place, item, name, options);
        return None;
    }
    // the grounds of the rows reach out, so that their words begin where the others do
    let mut wide = place;
    wide.min.x -= ui.px(12.0);
    wide.max.x += ui.px(12.0);
    match &item.kind {
        ControlKind::Button => None,
        ControlKind::Toggle { value } => {
            let mut on = *value;
            ui.switch(id, wide, name, &mut on).then(|| item.command.clone())
        }
        ControlKind::Slider {
            value,
            min,
            max,
            decimals,
            logarithmic,
            unit,
        } => {
            let time = ui.time();
            let sent = state.sent.filter(|(of, _, at)| *of == id && time - at < ECHO);
            let now = sent.map_or(*value, |(_, value, _)| value);
            let text = shown(ui, item, now, *decimals, unit);
            let is_log = *logarithmic && *min > 0.0;
            let round = |value: f64| {
                let parts = 10_f64.powi(i32::from(*decimals));
                ((value * parts).round() / parts).clamp(*min, *max)
            };
            let new = if is_log {
                let mut at = now.clamp(*min, *max).ln();
                let changed = ui.slider(id, wide, name, &mut at, (min.ln(), max.ln(), 0.0), &text);
                changed.then(|| round(at.exp()))
            } else {
                let mut at = now.clamp(*min, *max);
                let step = step_of(*min, *max, *decimals);
                let changed = ui.slider(id, wide, name, &mut at, (*min, *max, step), &text);
                changed.then(|| round(at))
            };
            let new = new.filter(|new| *new != now)?;
            state.sent = Some((id, new, time));
            Some(item.command.with_number(new))
        }
        ControlKind::Choice { selected, .. } => {
            let all: Vec<&str> = options.iter().map(String::as_str).collect();
            let mut chosen = *selected;
            let changed = ui.choice(id, wide, name, &mut chosen, &all);
            changed.then(|| item.command.with_choice(chosen))
        }
        ControlKind::TextInput {
            value,
            placeholder_key,
        } => {
            let hint = word(ui, placeholder_key);
            let text = field(ui, state, (id, place), name, value, &hint)?;
            Some(item.command.with_text(&text))
        }
        ControlKind::NumberInput { value, unit } => {
            let comma = match ui.language() {
                Language::Polish => ",",
                Language::English => ".",
            };
            let written = value.to_string().replace('.', comma);
            let text = field(ui, state, (id, place), name, &written, unit)?;
            read_number(&text).map(|number| item.command.with_number(number))
        }
    }
}

/// A line to write in beside its name. Returns the text when it changed. While it is written in, it is what the player writes.
fn field(
    ui: &mut Ui,
    state: &mut State,
    (id, place): (Id, Rect),
    name: &str,
    value: &str,
    hint: &str,
) -> Option<String> {
    let mut place = place.middle(place.width(), place.height() - ui.px(4.0));
    if !name.is_empty() {
        let words = place.cut_left(name_width(ui, place.width()) + ui.px(12.0));
        ui.name(words, name, palette::INK);
        place.cut_left(ui.px(12.0));
    }
    let own = state.draft.take_if(|(of, _)| *of == id);
    let mut text = match own {
        Some((_, text)) if ui.is_focused(id) => text,
        _ => value.to_owned(),
    };
    let changed = ui.text_field(id, place, hint, &mut text, LONGEST);
    if ui.is_focused(id) {
        state.draft = Some((id, text.clone()));
    }
    changed.then_some(text)
}

/// Something the player may not change now: what it is, without the means to change it.
fn fixed(ui: &mut Ui, place: Rect, item: &CommandItem, name: &str, options: &[String]) {
    let language = language_of(ui.language());
    let value = match &item.kind {
        ControlKind::Button => String::new(),
        ControlKind::Toggle { value } => rsz_panels::Value::Flag(*value).text(language),
        ControlKind::Slider {
            value,
            decimals,
            unit,
            ..
        } => shown(ui, item, *value, *decimals, unit),
        ControlKind::Choice { selected, .. } => options.get(*selected).cloned().unwrap_or_default(),
        ControlKind::TextInput { value, .. } => value.clone(),
        ControlKind::NumberInput { value, unit } => format!("{} {unit}", number(*value, 2, language)),
    };
    let mut row = place;
    let value = value.trim();
    let width = (ui.width(Role::DATA, value).ceil() + 1.0).min(place.width() * 0.52);
    let size = ui.px(Role::DATA.size);
    let short = ui.canvas.fonts.fit(value, size, Role::DATA.face, width);
    let right = row.cut_right(width);
    ui.write(right, Role::DATA, palette::SOFT, Align::Right, &short);
    row.cut_right(ui.px(12.0));
    ui.name(row, name, palette::SOFT);
    underline(ui, place);
}
