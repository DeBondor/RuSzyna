// SPDX-License-Identifier: MPL-2.0
//! What lies over the picture while one plays: the mark in the middle, what can be used, the name of the thing looked at, words to
//! the player, and the times of the frames.

use rsz_core::glam::{Vec2, Vec4};
use rsz_launcher_core::text::Message;

use crate::camera::View;
use crate::play::Seen;
use crate::screens::panels::Panels;
use crate::screens::task::Journal;
use crate::screens::{Menu, aid, steps, task, timetable};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::{SMALL, TEXT, Ui, palette};
use crate::world::running::facts::Facts;
use crate::world::scene::{DrivingScene, Looked, Usable};

/// Seconds a word stays.
const TOAST: f64 = 5.0;
/// How many are shown at a time.
const TOASTS: usize = 5;

/// A word to the player.
#[derive(Clone, Debug)]
struct Toast {
    text: Message,
    left: f64,
    spoken: bool,
}

/// The words which are shown now.
#[derive(Clone, Debug, Default)]
pub struct Toasts(Vec<Toast>);

impl Toasts {
    /// Adds a word. The same one again only stays longer.
    pub fn say(&mut self, text: Message) {
        self.add(text, false);
    }

    /// Adds something which is spoken.
    pub fn caption(&mut self, text: String) {
        self.add(Message::plain(text), true);
    }

    fn add(&mut self, text: Message, spoken: bool) {
        let left = if spoken {
            // as long as one reads
            TOAST.max(text.pl.chars().count() as f64 * 0.075)
        } else {
            TOAST
        };
        if let Some(same) = self.0.iter_mut().find(|toast| toast.text == text) {
            same.left = left;
            return;
        }
        self.0.push(Toast { text, left, spoken });
        let excess = self.0.len().saturating_sub(TOASTS);
        self.0.drain(..excess);
    }

    /// Lets time pass.
    pub fn pass(&mut self, seconds: f64) {
        for toast in &mut self.0 {
            toast.left -= seconds;
        }
        self.0.retain(|toast| toast.left > 0.0);
    }

    /// Whether nothing is shown.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// What the use key does now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    /// Something within reach.
    Thing(Usable),
    /// The list of what can be done at a vehicle.
    Vehicle,
}

/// What is shown of a moment.
pub struct Hud<'h> {
    /// How one looks.
    pub view: View,
    /// What can be used now, with the keys for it.
    pub usable: Option<(Use, String)>,
    /// The pointer is there to click with, so the middle of the picture needs no mark.
    pub pointer: bool,
    /// What is looked at.
    pub looked: Option<&'h Looked>,
    /// A control has its words beside the middle of the picture.
    pub marks: bool,
    /// The keys which matter now, with the keys of their texts.
    pub hints: Vec<(String, &'static str)>,
    /// Lines of numbers in the corner.
    pub numbers: Vec<String>,
    /// The panels of the drive.
    pub panel: Panel<'h>,
}

/// What lies over the picture of a drive besides.
pub struct Panel<'h> {
    /// Which panels the player wants.
    pub panels: &'h Panels,
    /// The numbers and the advice of who drives.
    pub driving: Option<&'h DrivingScene>,
    /// What the windows show of the world.
    pub facts: &'h Facts,
    /// The steps ticked off.
    pub steps: &'h steps::State,
    /// What to do next, if the player wants to be told.
    pub shown: Option<steps::Shown<'h>>,
    /// The control which does it in the picture.
    pub mark: Option<Seen>,
    /// What was said and written.
    pub journal: &'h Journal,
    /// The second of the day.
    pub now: f64,
    /// A window or a board which is open over them.
    pub covered: Option<Menu>,
}

/// A row of text with a shadow, readable over anything.
fn bright(ui: &mut Ui, at: Vec2, size: f32, weight: Weight, code: u32, align: Align, text: &str) -> f32 {
    let off = ui.px(1.2);
    for (x, y) in [(off, off), (-off * 0.6, off * 0.6), (0.0, -off * 0.6)] {
        ui.canvas.text(
            at + Vec2::new(x, y),
            size,
            weight,
            Vec4::new(0.0, 0.0, 0.0, 0.55),
            align,
            text,
        );
    }
    ui.canvas.text(at, size, weight, colour(code, 1.0), align, text)
}

/// Draws it. Returns the room it leaves, for [`words`] and for a window.
pub fn show(ui: &mut Ui, hud: &Hud<'_>) -> Free {
    let whole = ui.canvas.whole();
    let centre = whole.centre();
    if hud.view == View::Eyes && !hud.pointer {
        ui.canvas.disc(centre, ui.px(3.4), Vec4::new(0.0, 0.0, 0.0, 0.45));
        ui.canvas.disc(centre, ui.px(2.0), colour(palette::INK, 0.9));
    }
    if let Some((usable, keys)) = &hud.usable {
        let text = ui.tr(match usable {
            Use::Thing(Usable::Seat) => "use.sit",
            Use::Thing(Usable::StandUp) => "use.stand",
            Use::Thing(Usable::Door { open: true }) => "use.close",
            Use::Thing(Usable::Door { open: false }) => "use.open",
            Use::Vehicle => "use.vehicle",
        });
        // below the mark there are the words of a control
        let down = if hud.marks { -34.0 } else { 14.0 };
        let at = Vec2::new(centre.x + ui.px(22.0), centre.y + ui.px(down));
        ui.key_hint(at, keys, &text);
    }
    if let Some(looked) = hud.looked {
        let size = ui.px(TEXT);
        let small = ui.px(SMALL);
        let y = whole.max.y - ui.px(74.0) - looked.facts.len() as f32 * small * 1.35;
        let name = ui.say(&looked.name).to_owned();
        let facts: Vec<String> = looked.facts.iter().map(|fact| ui.say(fact).to_owned()).collect();
        let fonts = &ui.canvas.fonts;
        let widest = facts
            .iter()
            .map(|fact| fonts.width(fact, small, Weight::Regular))
            .fold(fonts.width(&name, size * 1.12, Weight::Bold), f32::max);
        let pad = ui.px(12.0);
        let top = y - size * 1.12 - pad * 0.5;
        let foot = y + small * 1.45 * facts.len() as f32 + pad;
        let ground = Rect::new(centre.x - widest * 0.5 - pad, top, widest + pad * 2.0, foot - top);
        ui.canvas.rect(ground, ui.px(8.0), colour(palette::PAPER, 0.5));
        bright(
            ui,
            Vec2::new(centre.x, y),
            size * 1.12,
            Weight::Bold,
            palette::INK,
            Align::Centre,
            &name,
        );
        for (number, fact) in facts.iter().enumerate() {
            let at = Vec2::new(centre.x, y + small * 1.45 * (number + 1) as f32);
            bright(ui, at, small, Weight::Regular, palette::INK, Align::Centre, fact);
        }
    }
    let margin = ui.px(18.0);
    let size = ui.px(SMALL);
    for (number, line) in hud.numbers.iter().enumerate() {
        let at = Vec2::new(whole.max.x - margin, margin + size * (1.0 + 1.35 * number as f32));
        bright(ui, at, size, Weight::Regular, palette::INK, Align::Right, line);
    }
    let numbers = if hud.numbers.is_empty() {
        0.0
    } else {
        size * 1.35 * hud.numbers.len() as f32 + ui.px(10.0)
    };
    let free = panels(ui, &hud.panel, margin + numbers);
    // the row of the keys ends where the driving aid begins
    let mut x = whole.min.x + margin;
    let end = free.aside.unwrap_or(whole.max.x - margin);
    for (keys, text) in &hud.hints {
        let text = ui.tr(text);
        if x + ui.key_hint_width(keys, &text) > end {
            break;
        }
        let at = Vec2::new(x, whole.max.y - margin - ui.px(24.0));
        x += ui.key_hint(at, keys, &text) + ui.px(18.0);
    }
    free
}

/// Where the panels leave room.
#[derive(Clone, Copy, Debug)]
pub struct Free {
    /// Between the columns at the top of the picture, from left to right.
    top: [f32; 2],
    /// The same under the timetable, and where that ends.
    below: ([f32; 2], f32),
    /// Where the driving aid begins, if it is there: a window leaves it free.
    pub aside: Option<f32>,
}

/// The panels of the drive: on the left what is to be done, on the right the timetable over the driving aid.
fn panels(ui: &mut Ui, panel: &Panel<'_>, right_top: f32) -> Free {
    let whole = ui.canvas.whole();
    let (margin, gap) = (ui.px(18.0), ui.px(10.0));
    if let Some(mark) = panel.mark {
        match mark {
            Seen::At(at) => steps::ring(ui, at * whole.max),
            Seen::Towards(way) => steps::arrow(ui, way),
        }
    }
    let (mut left, mut right) = (whole.min.x + margin, whole.max.x - margin);
    let mut foot = whole.max.y - margin;
    // the board of the weather and the list of the hands stand at the right side, the map leaves the driving aid free
    let is_right_free = !matches!(panel.covered, Some(Menu::Weather | Menu::Hands | Menu::Conductor));
    let is_left_free = !matches!(panel.covered, Some(Menu::Map));
    let mut aside = None;
    let mut under = margin;
    if let Some(driving) = panel.driving.filter(|_| is_right_free)
        && let Some(rect) = aid::show(ui, panel.panels, driving, panel.facts.aid.as_deref())
    {
        foot = rect.min.y - gap;
        right = rect.min.x - gap;
        aside = Some(right);
    }
    let service = panel.facts.service.as_deref();
    if is_right_free
        && panel.covered != Some(Menu::Map)
        && let Some(rect) = timetable::show(ui, panel.panels.timetable, service, panel.now, right_top, foot)
    {
        right = right.min(rect.min.x - gap);
        under = rect.max.y + gap;
    }
    let mut top = margin;
    if let Some(shown) = panel.shown.as_ref().filter(|_| is_left_free) {
        top = steps::show(ui, panel.steps, shown, top);
    }
    if panel.panels.task && is_left_free {
        // over the row of the keys
        let foot = whole.max.y - margin - ui.px(38.0);
        top = task::show(ui, service, panel.journal, panel.now, top, foot);
    }
    if top > margin {
        left = steps::right_edge(ui) + gap;
    }
    Free {
        top: [left, right],
        below: ([left, aside.unwrap_or(whole.max.x - margin)], under),
        aside,
    }
}

/// The words to the player, over everything else. `free` is the room between the panels.
pub fn words(ui: &mut Ui, toasts: &Toasts, free: &Free) {
    let whole = ui.canvas.whole();
    let size = ui.px(TEXT);
    let mut top = ui.px(18.0);
    let mut foot = whole.max.y - ui.px(120.0);
    // between the columns where there is room, else under the timetable, else over all
    let (([left, right], from), least) = if free.top[1] - free.top[0] >= ui.px(300.0) {
        ((free.top, top), 300.0)
    } else {
        (free.below, 220.0)
    };
    let (centre, widest) = if right - left >= ui.px(least) {
        top = top.max(from);
        // in the middle of the picture if that is free too
        let half = ui.px(320.0).min((right - left) * 0.5);
        let centre = whole.centre().x.clamp(left + half, right - half);
        (centre, half * 2.0 - ui.px(26.0))
    } else {
        (whole.centre().x, ui.px(620.0).min(whole.width() * 0.8))
    };
    for toast in &toasts.0 {
        let text = ui.say(&toast.text).to_owned();
        let rows = ui.canvas.fonts.wrap(&text, size, Weight::Regular, widest);
        let line = ui.canvas.fonts.line(size);
        let width = rows
            .iter()
            .map(|row| ui.canvas.fonts.width(row, size, Weight::Regular))
            .fold(0.0, f32::max);
        let pad = ui.px(12.0);
        let height = line * rows.len() as f32 + pad * 1.2;
        let y = if toast.spoken { foot - height } else { top };
        let rect = Rect::new(centre - width * 0.5 - pad, y, width + pad * 2.0, height);
        let seen = (toast.left * 2.0).clamp(0.0, 1.0) as f32;
        ui.canvas
            .rect(rect, ui.px(7.0), colour(palette::PAPER, 0.88 * seen));
        if !toast.spoken {
            let mark = Rect::new(rect.min.x, rect.min.y + pad * 0.6, ui.px(3.0), height - pad * 1.2);
            ui.canvas.rect(mark, ui.px(1.5), colour(palette::ACCENT, seen));
        }
        for (number, row) in rows.iter().enumerate() {
            let at = Vec2::new(
                rect.centre().x,
                y + pad * 0.6 + size * 0.95 + line * number as f32,
            );
            ui.canvas.text(
                at,
                size,
                Weight::Regular,
                colour(palette::INK, seen),
                Align::Centre,
                row,
            );
        }
        if toast.spoken {
            foot -= height + ui.px(8.0);
        } else {
            top += height + ui.px(8.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::plain;

    #[test]
    fn words_go_away_and_the_same_one_is_not_said_twice() {
        let mut toasts = Toasts::default();
        toasts.say(plain("a"));
        toasts.pass(4.0);
        toasts.say(plain("a"));
        assert_eq!(toasts.0.len(), 1);
        toasts.pass(4.0);
        assert!(!toasts.is_empty());
        toasts.pass(1.5);
        assert!(toasts.is_empty());
        for number in 0..20 {
            toasts.say(plain(number.to_string()));
        }
        assert_eq!(toasts.0.len(), TOASTS);
        assert_eq!(toasts.0[0].text.en, "15");
    }

    #[test]
    fn what_is_spoken_stays_as_long_as_one_reads_it() {
        let mut toasts = Toasts::default();
        toasts.caption("a".repeat(200));
        toasts.pass(14.0);
        assert!(!toasts.is_empty());
    }
}
