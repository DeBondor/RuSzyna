// SPDX-License-Identifier: MPL-2.0
//! The things one can use.

use rsz_core::glam::Vec2;

use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Weight;
use crate::ui::{Id, NavKey, SMALL, TEXT, Ui, palette};

/// How a button looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// One of several.
    #[default]
    Plain,
    /// The one most will want.
    Main,
    /// It is chosen: a tab.
    Chosen,
}

impl Ui {
    /// A button. True when it was pressed.
    pub fn button(&mut self, id: Id, rect: Rect, text: &str, look: Look) -> bool {
        let touch = self.touch(id, rect, false);
        let radius = self.px(6.0);
        let (ground, ink) = match (look, touch.hot || touch.held) {
            (Look::Main, false) => (colour(palette::ACCENT, 1.0), palette::ON_ACCENT),
            (Look::Main, true) => (colour(palette::ACCENT_RAISED, 1.0), palette::ON_ACCENT),
            (Look::Chosen, _) => (colour(palette::SIGN, 1.0), palette::INK),
            (Look::Plain, false) => (colour(palette::CARD, 0.92), palette::INK),
            (Look::Plain, true) => (colour(palette::RAISED, 1.0), palette::INK),
        };
        self.canvas.rect(rect, radius, ground);
        if look != Look::Main {
            let edge = if look == Look::Chosen {
                palette::ACCENT
            } else {
                palette::RULE
            };
            let thickness = self.px(1.0).max(1.0);
            self.canvas.outline(rect, radius, thickness, colour(edge, 1.0));
        }
        if touch.focused {
            self.focus_frame(rect, radius);
        }
        let size = self.px(TEXT);
        let weight = if look == Look::Main {
            Weight::Bold
        } else {
            Weight::Regular
        };
        let inside = rect.shrunk(self.px(4.0));
        self.canvas
            .text_in(inside, size, weight, colour(ink, 1.0), Align::Centre, text);
        touch.clicked
    }

    /// The ground of a row with a name on its left. Returns the room for the value on its right and whether it was pressed.
    fn named_row(
        &mut self,
        id: Id,
        rect: Rect,
        name: &str,
        value_width: f32,
        takes_sides: bool,
    ) -> (Rect, bool, bool) {
        let touch = self.touch(id, rect, takes_sides);
        if touch.hot || touch.focused {
            self.canvas
                .rect(rect, self.px(5.0), colour(palette::RAISED, 0.75));
        }
        if touch.focused {
            self.focus_frame(rect, self.px(5.0));
        }
        let mut room = rect.shrunk(0.0);
        room.cut_left(self.px(10.0));
        room.cut_right(self.px(10.0));
        let value = room.cut_right(value_width);
        room.cut_right(self.px(12.0));
        let size = self.px(TEXT);
        self.canvas.text_in(
            room,
            size,
            Weight::Regular,
            colour(palette::INK, 1.0),
            Align::Left,
            name,
        );
        (value, touch.clicked, touch.focused)
    }

    /// Yes or no. True when it was changed.
    pub fn switch(&mut self, id: Id, rect: Rect, name: &str, on: &mut bool) -> bool {
        let width = self.px(48.0);
        let (room, clicked, _) = self.named_row(id, rect, name, width, false);
        let body = room.middle(width, self.px(24.0));
        let half = body.height() * 0.5;
        let ground = if *on { palette::ACCENT } else { palette::RULE };
        self.canvas.rect(body, half, colour(ground, 1.0));
        let x = if *on { body.max.x - half } else { body.min.x + half };
        let knob = if *on { palette::ON_ACCENT } else { palette::INK };
        self.canvas.disc(
            Vec2::new(x, body.centre().y),
            half - self.px(4.0),
            colour(knob, 1.0),
        );
        if clicked {
            *on = !*on;
        }
        clicked
    }

    /// A number on a slide. `shown` is its text. True when it was changed.
    #[allow(clippy::too_many_arguments, reason = "a slide has as many sides")]
    pub fn slider(
        &mut self,
        id: Id,
        rect: Rect,
        name: &str,
        value: &mut f64,
        (least, most, step): (f64, f64, f64),
        shown: &str,
    ) -> bool {
        let (mut room, _, _) = self.named_row(id, rect, name, rect.width() * 0.46, true);
        let text = room.cut_right(self.px(74.0));
        let size = self.px(TEXT);
        self.canvas.text_in(
            text,
            size,
            Weight::Regular,
            colour(palette::FAINT, 1.0),
            Align::Right,
            shown,
        );
        let line = room.middle(room.width(), self.px(6.0));
        let reach = (most - least).max(1e-9);
        let before = *value;
        if self.held == Some(id)
            && let Some(pointer) = self.input.pointer
        {
            let share = f64::from((pointer.x - line.min.x) / line.width().max(1.0)).clamp(0.0, 1.0);
            // a press on the name isn't meant for the slide
            if self.input.held && pointer.x > line.min.x - self.px(16.0) {
                *value = least + share * reach;
            }
        }
        if self.focus == Some(id) {
            let small = if step > 0.0 { step } else { reach / 20.0 };
            while self.take_key(NavKey::Left) {
                *value -= small;
            }
            while self.take_key(NavKey::Right) {
                *value += small;
            }
        }
        if step > 0.0 && *value != before {
            *value = least + ((*value - least) / step).round() * step;
        }
        *value = value.clamp(least, most.max(least));
        let share = ((*value - least) / reach).clamp(0.0, 1.0) as f32;
        let x = line.min.x + line.width() * share;
        let half = line.height() * 0.5;
        self.canvas.rect(line, half, colour(palette::RULE, 1.0));
        let done = Rect {
            min: line.min,
            max: Vec2::new(x, line.max.y),
        };
        self.canvas.rect(done, half, colour(palette::ACCENT, 1.0));
        self.canvas.disc(
            Vec2::new(x, line.centre().y),
            self.px(9.0),
            colour(palette::INK, 1.0),
        );
        *value != before
    }

    /// One of several, with an arrow to either side. True when it was changed.
    pub fn choice(&mut self, id: Id, rect: Rect, name: &str, chosen: &mut usize, all: &[&str]) -> bool {
        let (room, _, _) = self.named_row(id, rect, name, rect.width() * 0.46, true);
        let before = *chosen;
        let count = all.len().max(1);
        let mut inside = room;
        let less = inside.cut_left(self.px(30.0));
        let more = inside.cut_right(self.px(30.0));
        let (mut back, mut on) = (0, 0);
        if self.held == Some(id)
            && self.input.released
            && let Some(pointer) = self.input.pointer.filter(|pointer| rect.contains(*pointer))
        {
            if less.contains(pointer) {
                back += 1;
            } else if pointer.x >= inside.min.x {
                on += 1;
            }
        }
        if self.focus == Some(id) {
            while self.take_key(NavKey::Left) {
                back += 1;
            }
            while self.take_key(NavKey::Right) {
                on += 1;
            }
        }
        *chosen = (*chosen + on + count * back.max(1) - back) % count;
        let size = self.px(TEXT);
        for (place, sign) in [(less, "‹"), (more, "›")] {
            let faint = colour(palette::ACCENT, 1.0);
            self.canvas
                .text_in(place, size * 1.4, Weight::Bold, faint, Align::Centre, sign);
        }
        let text = all.get(*chosen).copied().unwrap_or("");
        self.canvas.text_in(
            inside,
            size,
            Weight::Regular,
            colour(palette::INK, 1.0),
            Align::Centre,
            text,
        );
        *chosen != before
    }

    /// A line to write in. True when the text was changed.
    pub fn text_field(&mut self, id: Id, rect: Rect, hint: &str, text: &mut String, longest: usize) -> bool {
        let touch = self.touch(id, rect, true);
        let radius = self.px(6.0);
        let focused = self.focus == Some(id);
        self.writes[0] |= focused;
        self.canvas.rect(rect, radius, colour(palette::PAPER, 0.95));
        let edge = if focused { palette::ACCENT } else { palette::EDGE };
        let thickness = self.px(if focused { 2.0 } else { 1.0 }).max(1.0);
        self.canvas.outline(rect, radius, thickness, colour(edge, 1.0));
        let mut letters: Vec<char> = text.chars().collect();
        let mut caret = self
            .carets
            .get(&id)
            .copied()
            .unwrap_or(letters.len())
            .min(letters.len());
        let before = letters.clone();
        if touch.hot && self.input.pressed {
            caret = letters.len();
        }
        if focused {
            for letter in std::mem::take(&mut self.input.typed).chars() {
                if !letter.is_control() && letters.len() < longest {
                    letters.insert(caret, letter);
                    caret += 1;
                }
            }
            for key in std::mem::take(&mut self.input.keys) {
                match key {
                    NavKey::Left => caret = caret.saturating_sub(1),
                    NavKey::Right => caret = (caret + 1).min(letters.len()),
                    NavKey::Home => caret = 0,
                    NavKey::End => caret = letters.len(),
                    NavKey::Backspace if caret > 0 => {
                        caret -= 1;
                        letters.remove(caret);
                    }
                    NavKey::Delete if caret < letters.len() => {
                        letters.remove(caret);
                    }
                    NavKey::Backspace | NavKey::Delete => {}
                    other => self.input.keys.push(other),
                }
            }
        }
        self.carets.insert(id, caret);
        let changed = letters != before;
        if changed {
            *text = letters.iter().collect();
        }
        let size = self.px(TEXT);
        let room = rect.shrunk(self.px(10.0));
        let start: String = letters.iter().take(caret).collect();
        let to_caret = self.canvas.fonts.width(&start, size, Weight::Regular);
        // the end which is written at stays in sight
        let shift = (to_caret - room.width() + self.px(4.0)).max(0.0);
        self.canvas.push(room);
        let foot = rect.centre().y + size * 0.345;
        let place = Vec2::new(room.min.x - shift, foot);
        if letters.is_empty() {
            self.canvas.text(
                place,
                size,
                Weight::Regular,
                colour(palette::EDGE, 1.0),
                Align::Left,
                hint,
            );
        } else {
            self.canvas.text(
                place,
                size,
                Weight::Regular,
                colour(palette::INK, 1.0),
                Align::Left,
                text,
            );
        }
        if focused && self.time.fract() < 0.6 {
            let bar = Rect::new(
                room.min.x + to_caret - shift,
                rect.centre().y - size * 0.6,
                self.px(2.0).max(1.0),
                size * 1.2,
            );
            self.canvas.rect(bar, 0.0, colour(palette::ACCENT, 1.0));
        }
        self.canvas.pop();
        changed
    }

    /// A room which is higher than its window. `inside` gets the room, whose top is where the wheel and the keys have brought it, and
    /// cuts off what it uses.
    pub fn scroll(&mut self, id: Id, window: Rect, inside: impl FnOnce(&mut Self, &mut Rect)) {
        let height = self.heights.get(&id).copied().unwrap_or(0.0);
        let most = (height - window.height()).max(0.0);
        let mut shift = self.scrolls.get(&id).copied().unwrap_or(0.0);
        if self.input.pointer.is_some_and(|pointer| window.contains(pointer)) {
            shift -= std::mem::take(&mut self.input.wheel) * self.px(60.0);
        }
        for (key, by) in [
            (NavKey::PageUp, -0.9),
            (NavKey::PageDown, 0.9),
            (NavKey::Home, -1e6),
            (NavKey::End, 1e6),
        ] {
            while most > 0.0 && self.take_key(key) {
                shift += window.height() * by;
            }
        }
        // what the keyboard goes to comes into sight
        if self.by_keyboard
            && let Some(spot) = self.last_spots.iter().find(|spot| {
                Some(spot.id) == self.focus
                    && spot.rect.min.x >= window.min.x
                    && spot.rect.max.x <= window.max.x
            })
        {
            let margin = self.px(12.0);
            if spot.rect.min.y < window.min.y + margin {
                shift -= window.min.y + margin - spot.rect.min.y;
            } else if spot.rect.max.y > window.max.y - margin {
                shift += spot.rect.max.y - window.max.y + margin;
            }
        }
        shift = shift.clamp(0.0, most);
        self.scrolls.insert(id, shift);
        self.canvas.push(window);
        let bar = self.px(6.0);
        let mut room = Rect {
            min: Vec2::new(window.min.x, window.min.y - shift),
            max: Vec2::new(window.max.x - bar * 2.0, window.min.y - shift + 1e7),
        };
        let top = room.min.y;
        inside(self, &mut room);
        self.heights.insert(id, room.min.y - top);
        if most > 0.0 {
            let share = window.height() / height;
            let length = (window.height() * share).max(self.px(24.0));
            let at = window.min.y + (window.height() - length) * (shift / most);
            let mark = Rect::new(window.max.x - bar, at, bar, length);
            self.canvas.rect(mark, bar * 0.5, colour(palette::EDGE, 0.7));
        }
        self.canvas.pop();
    }

    /// Lets a scrolled room begin at its top again.
    pub fn scroll_to_top(&mut self, id: Id) {
        self.scrolls.remove(&id);
    }

    /// How far something is, 0 to 1.
    pub fn progress(&mut self, rect: Rect, share: f32) {
        let half = rect.height() * 0.5;
        self.canvas.rect(rect, half, colour(palette::RULE, 0.9));
        let share = if share.is_finite() {
            share.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if share > 0.0 {
            let done = Rect::new(
                rect.min.x,
                rect.min.y,
                (rect.width() * share).max(rect.height()),
                rect.height(),
            );
            self.canvas.rect(done, half, colour(palette::ACCENT, 1.0));
        }
    }

    /// How wide [`Ui::key_hint`] is, pixels.
    pub fn key_hint_width(&self, key: &str, text: &str) -> f32 {
        let size = self.px(SMALL);
        let cap = self.canvas.fonts.width(key, size, Weight::Bold) + self.px(14.0);
        cap.max(self.px(24.0)) + self.px(16.0) + self.canvas.fonts.width(text, size, Weight::Regular)
    }

    /// A key as it is drawn beside a hint, with what it does. Returns the width.
    pub fn key_hint(&mut self, at: Vec2, key: &str, text: &str) -> f32 {
        let size = self.px(SMALL);
        let pad = self.px(7.0);
        let width = self.canvas.fonts.width(key, size, Weight::Bold) + pad * 2.0;
        let cap = Rect::new(at.x, at.y, width.max(self.px(24.0)), self.px(24.0));
        let whole = cap.width() + self.px(16.0) + self.canvas.fonts.width(text, size, Weight::Regular);
        let ground = Rect::new(cap.min.x, cap.min.y, whole, cap.height());
        self.canvas
            .rect(ground, self.px(4.0), colour(palette::PAPER, 0.4));
        self.canvas.rect(cap, self.px(4.0), colour(palette::PAPER, 0.85));
        self.canvas.outline(
            cap,
            self.px(4.0),
            self.px(1.0).max(1.0),
            colour(palette::EDGE, 1.0),
        );
        self.canvas.text_in(
            cap,
            size,
            Weight::Bold,
            colour(palette::ACCENT, 1.0),
            Align::Centre,
            key,
        );
        let gap = self.px(8.0);
        let x = cap.max.x + gap;
        let foot = cap.centre().y + size * 0.345;
        for (shift, code, opacity) in [(self.px(1.0), 0, 0.8), (0.0, palette::INK, 1.0)] {
            let place = Vec2::new(x + shift, foot + shift);
            self.canvas.text(
                place,
                size,
                Weight::Regular,
                colour(code, opacity),
                Align::Left,
                text,
            );
        }
        x + self.canvas.fonts.width(text, size, Weight::Regular) - at.x
    }
}
