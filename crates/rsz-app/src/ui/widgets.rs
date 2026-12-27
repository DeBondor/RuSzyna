// SPDX-License-Identifier: MPL-2.0
//! The things one can use.

use rsz_core::glam::Vec2;

use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::font::Face;
use crate::ui::motion::{Along, MOVE};
use crate::ui::theme::between;
use crate::ui::{Id, NavKey, PAD, Role, Ui, palette};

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
    /// Only its words: what is seldom wanted.
    Quiet,
}

/// Among so many short words the chosen one is seen at once; more of them open as a list.
const SEGMENTS: usize = 4;
/// How long a button says that it copied something, seconds.
const SAYS_COPIED: f64 = 2.0;

impl Ui {
    /// A button. True when it was pressed.
    pub fn button(&mut self, id: Id, rect: Rect, text: &str, look: Look) -> bool {
        let touch = self.touch(id, rect, false);
        let is_high = rect.height() > self.px(44.0);
        let radius = if look == Look::Main && is_high {
            rect.height() * 0.5
        } else {
            self.px(6.0)
        };
        let over = touch.hot || touch.held;
        let (ground, ink) = match (look, over) {
            (Look::Main, false) => (Some(colour(palette::INK, 1.0)), palette::GROUND),
            (Look::Main, true) => (Some(between(palette::INK, palette::SOFT, 0.35)), palette::GROUND),
            (Look::Chosen, _) => (Some(colour(palette::CHOSEN, 1.0)), palette::INK),
            (Look::Plain, false) => (Some(colour(palette::RAISED, 1.0)), palette::INK),
            (Look::Plain | Look::Quiet, true) => (Some(colour(palette::HOVER, 1.0)), palette::INK),
            (Look::Quiet, false) => (None, palette::SOFT),
        };
        if let Some(ground) = ground {
            self.canvas.rect(rect, radius, ground);
        }
        if touch.focused {
            self.focus_ring(rect, radius);
        }
        let role = match look {
            Look::Main if is_high => Role::LEAD.strong(),
            Look::Main | Look::Chosen => Role::CONTROL.strong(),
            Look::Plain | Look::Quiet => Role::CONTROL,
        };
        let inside = rect.shrunk(self.px(4.0));
        self.write(inside, role, ink, Align::Centre, text);
        touch.clicked
    }

    /// A button at the right end of a row which copies some words, and says so for a while.
    pub fn copy_button(&mut self, id: Id, row: &mut Rect, words: &str) {
        let done = self
            .copied
            .is_some_and(|(of, when)| of == id && self.time - when < SAYS_COPIED);
        let texts = ["ui.copy", "ui.copied"].map(|key| self.tr(key));
        // it is as wide as the longer word, or it would jump
        let wide = texts.each_ref().map(|text| self.button_width(text));
        let place = row.cut_right(wide[0].max(wide[1]));
        row.cut_right(self.px(8.0));
        if self.button(id, place, &texts[usize::from(done)], Look::Plain) {
            self.copies = Some(words.to_owned());
            self.copied = Some((id, self.time));
        }
    }

    /// How wide a button has to be for its words, pixels.
    pub fn button_width(&self, text: &str) -> f32 {
        (self.width(Role::CONTROL.strong(), text) + self.px(PAD * 2.0)).ceil()
    }

    /// Buttons beside each other from the left, each as wide as its words. Those which don't fit any more go on in the next row.
    /// Returns the number of the pressed one.
    pub fn buttons(&mut self, room: &mut Rect, all: &[(Id, &str, Look)]) -> Option<usize> {
        let (height, gap) = (self.px(crate::ui::ROW), self.px(8.0));
        // the words of a quiet one begin where those over it do, and its ground, when it is seen, is wider
        if let Some((_, _, Look::Quiet)) = all.first() {
            room.min.x -= self.px(PAD);
        }
        let (mut row, mut pressed) = (room.cut_top(height), None);
        let whole = row.width();
        for (number, (id, text, look)) in all.iter().enumerate() {
            let width = self.button_width(text).min(whole);
            if row.width() < width - 0.5 {
                room.cut_top(gap);
                row = room.cut_top(height);
            }
            let place = row.cut_left(width);
            row.cut_left(gap);
            if self.button(*id, place, text, *look) {
                pressed = Some(number);
            }
        }
        pressed
    }

    /// A way to go in a menu, with the mark of the menu `of` under the one the player is at.
    pub fn way(&mut self, of: Id, room: Rect, id: Id, rect: Rect, text: &str) -> bool {
        let touch = self.touch(id, rect, false);
        if touch.hot && self.input.pointer.is_some() && !self.is_by_keyboard() {
            self.focus(id);
        }
        let is_at = self.is_focused(id);
        if is_at {
            self.motion.set_mark(of, room, rect);
        }
        let (role, code) = if is_at {
            (Role::CONTROL.strong(), palette::INK)
        } else {
            (Role::CONTROL, palette::SOFT)
        };
        let mut words = rect;
        words.cut_left(self.px(12.0));
        words.cut_right(self.px(12.0));
        self.write(words, role, code, Align::Left, text);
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
        let round = self.px(6.0);
        if touch.hot {
            self.canvas.rect(rect, round, colour(palette::HOVER, 1.0));
        }
        if touch.focused {
            self.focus_ring(rect.shrunk(self.px(2.0)), round);
        }
        let mut room = rect;
        room.cut_left(self.px(12.0));
        room.cut_right(self.px(12.0));
        let value = room.cut_right(value_width);
        room.cut_right(self.px(12.0));
        self.name(room, name, palette::INK);
        (value, touch.clicked, touch.focused)
    }

    /// The name of a row, in the middle of its height: over two lines where one is too short for it.
    pub fn name(&mut self, room: Rect, name: &str, code: u32) {
        let role = Role::CONTROL;
        let rows = self
            .canvas
            .fonts
            .wrap(name, self.px(role.size), role.face, room.width());
        if rows.len() != 2 {
            self.write(room, role, code, Align::Left, name);
            return;
        }
        let mut both = room.middle(room.width(), self.px(18.0) * 2.0);
        for row in rows {
            let place = both.cut_top(self.px(18.0));
            self.write(place, role, code, Align::Left, &row);
        }
    }

    /// Yes or no. True when it was changed.
    pub fn switch(&mut self, id: Id, rect: Rect, name: &str, on: &mut bool) -> bool {
        let width = self.px(36.0);
        let (room, clicked, _) = self.named_row(id, rect, name, width, false);
        let body = room.middle(width, self.px(20.0));
        let at = self
            .motion
            .to(Id::of(("lever", id)), f32::from(u8::from(*on)), MOVE);
        let half = body.height() * 0.5;
        let track = if *on { palette::INK } else { palette::CHOSEN };
        self.canvas.rect(body, half, colour(track, 1.0));
        if !*on {
            let thin = self.px(1.0).max(1.0);
            self.canvas.outline(body, half, thin, colour(palette::QUIET, 1.0));
        }
        let x = body.min.x + half + (body.width() - 2.0 * half) * at;
        let thumb = if *on { palette::GROUND } else { palette::QUIET };
        self.canvas
            .disc(Vec2::new(x, body.centre().y), self.px(7.0), colour(thumb, 1.0));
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
        let widest = (self.width(Role::DATA, shown).ceil() + 1.0).max(self.px(56.0));
        let text = room.cut_right(widest);
        room.cut_right(self.px(12.0));
        self.write(text, Role::DATA, palette::SOFT, Align::Right, shown);
        let round = self.px(8.0);
        let line = room.shrunk(0.0).middle(room.width() - round * 2.0, self.px(4.0));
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
        self.canvas.rect(line, half, colour(palette::LINE, 1.0));
        let done = Rect {
            min: line.min,
            max: Vec2::new(x, line.max.y),
        };
        self.canvas.rect(done, half, colour(palette::INK, 1.0));
        self.canvas
            .disc(Vec2::new(x, line.centre().y), round, colour(palette::INK, 1.0));
        *value != before
    }

    /// One of several. A few short ones stand beside each other, more open as a list. True when it was changed.
    pub fn choice(&mut self, id: Id, rect: Rect, name: &str, chosen: &mut usize, all: &[&str]) -> bool {
        let before = *chosen;
        let count = all.len().max(1);
        let pad = self.px(12.0);
        let widths: Vec<f32> = all
            .iter()
            .map(|one| self.width(Role::CONTROL.strong(), one).ceil() + pad * 2.0)
            .collect();
        let together = widths.iter().sum::<f32>() + self.px(4.0);
        let room_for_name = self.width(Role::CONTROL, name) + self.px(40.0);
        let is_short = all.len() <= SEGMENTS && together + room_for_name <= rect.width();
        let own = if is_short {
            together
        } else {
            // the longest value has its room as far as the name can spare it: both may go over two lines
            let longest = widths.iter().fold(0.0_f32, |longest, one| longest.max(*one)) + self.px(20.0);
            (rect.width() * 0.5)
                .min(rect.width() - room_for_name)
                .max(rect.width() * 0.36)
                .max(longest.min(rect.width() * 0.5))
        };
        let (room, clicked, _) = self.named_row(id, rect, name, own, true);
        let (mut back, mut on) = (0, 0);
        if self.focus == Some(id) {
            while self.take_key(NavKey::Left) {
                back += 1;
            }
            while self.take_key(NavKey::Right) {
                on += 1;
            }
        }
        if back + on > 0 {
            *chosen = (*chosen + on + count * back.max(1) - back) % count;
        }
        if is_short {
            let pointer = self.input.pointer.filter(|_| clicked && self.input.released);
            self.segments(id, room, chosen, all, &widths, pointer);
        } else {
            self.selected(id, room, chosen, all, clicked);
        }
        *chosen != before
    }

    fn segments(
        &mut self,
        id: Id,
        room: Rect,
        chosen: &mut usize,
        all: &[&str],
        widths: &[f32],
        pressed: Option<Vec2>,
    ) {
        let ground = room.middle(room.width(), self.px(32.0).min(room.height()));
        self.canvas
            .rect(ground, self.px(6.0), colour(palette::RAISED, 1.0));
        let mark = Id::of(("segments", id));
        if let Some(mark) = self.motion.mark(mark, ground, Along::Row) {
            self.canvas.rect(mark, self.px(4.0), colour(palette::CHOSEN, 1.0));
        }
        let mut row = ground.shrunk(self.px(2.0));
        for (number, (name, width)) in all.iter().zip(widths).enumerate() {
            let place = row.cut_left(*width);
            if pressed.is_some_and(|pointer| place.contains(pointer)) {
                *chosen = number;
            }
            let is_chosen = *chosen == number;
            if is_chosen {
                self.motion.set_mark(mark, ground, place);
            }
            let (role, code) = if is_chosen {
                (Role::CONTROL.strong(), palette::INK)
            } else {
                (Role::CONTROL, palette::SOFT)
            };
            self.write(place, role, code, Align::Centre, name);
        }
    }

    fn selected(&mut self, id: Id, room: Rect, chosen: &mut usize, all: &[&str], pressed: bool) {
        let ground = room.middle(room.width(), self.px(32.0).min(room.height()));
        if let Some(picked) = self.picked(id, ground).filter(|picked| *picked < all.len()) {
            *chosen = picked;
        } else if pressed && all.len() > 1 {
            self.open_list(id, ground, all, *chosen);
        }
        self.canvas
            .rect(ground, self.px(6.0), colour(palette::RAISED, 1.0));
        let mut words = ground;
        words.cut_left(self.px(12.0));
        let sign = words.cut_right(self.px(30.0)).centre();
        let text = all.get(*chosen).copied().unwrap_or("");
        self.name(words, text, palette::INK);
        self.chevron(sign, 4.0, Vec2::Y, palette::QUIET);
    }

    /// Things of which one is chosen, beside each other from the left on one ground, each reached by itself: the parts of a page.
    /// Returns the number of the one just pressed.
    pub fn tabs(&mut self, room: &mut Rect, of: Id, all: &[(Id, &str)], chosen: usize) -> Option<usize> {
        let pad = self.px(14.0);
        let gap = self.px(2.0);
        let widths: Vec<f32> = all
            .iter()
            .map(|(_, name)| self.width(Role::CONTROL.strong(), name).ceil() + pad * 2.0)
            .collect();
        let together = widths.iter().sum::<f32>() + gap * 2.0;
        // on a narrow page they share what there is
        let share = ((room.width() - gap * 2.0) / (together - gap * 2.0).max(1.0)).min(1.0);
        let mut ground = room.cut_top(self.px(crate::ui::ROW));
        ground.max.x = ground.min.x + (together - gap * 2.0) * share + gap * 2.0;
        let round = self.px(6.0);
        self.canvas.rect(ground, round, colour(palette::RAISED, 1.0));
        if let Some(mark) = self.motion.mark(of, ground, Along::Row) {
            self.canvas.rect(mark, self.px(4.0), colour(palette::CHOSEN, 1.0));
        }
        let mut row = ground.shrunk(gap);
        let mut pressed = None;
        for (number, ((id, name), width)) in all.iter().zip(widths).enumerate() {
            let place = row.cut_left(width * share);
            let touch = self.touch(*id, place, false);
            let is_chosen = number == chosen;
            if is_chosen {
                self.motion.set_mark(of, ground, place);
            }
            if touch.focused {
                self.focus_ring(place.shrunk(self.px(2.0)), self.px(4.0));
            }
            if touch.clicked {
                pressed = Some(number);
            }
            let (role, code) = match (is_chosen, touch.hot) {
                (true, _) => (Role::CONTROL.strong(), palette::INK),
                (false, true) => (Role::CONTROL, palette::INK),
                (false, false) => (Role::CONTROL, palette::SOFT),
            };
            self.write(place, role, code, Align::Centre, name);
        }
        pressed
    }

    /// Things below each other of which one is chosen: the parts of a page, at its side. Returns the number of the one just pressed.
    pub fn side_list(
        &mut self,
        room: &mut Rect,
        of: Id,
        all: &[(Id, &str)],
        chosen: Option<usize>,
    ) -> Option<usize> {
        let whole = *room;
        self.mark(of, whole);
        let mut pressed = None;
        for (number, (id, name)) in all.iter().enumerate() {
            let place = room.cut_top(self.px(crate::ui::ROW));
            let touch = self.touch(*id, place, false);
            let is_chosen = chosen == Some(number);
            let round = self.px(6.0);
            if is_chosen {
                self.motion.set_mark(of, whole, place);
            } else if touch.hot {
                self.canvas.rect(place, round, colour(palette::HOVER, 1.0));
            }
            if touch.focused {
                self.focus_ring(place.shrunk(self.px(4.0)), round);
            }
            if touch.clicked {
                pressed = Some(number);
            }
            let (role, code) = if is_chosen {
                (Role::CONTROL.strong(), palette::INK)
            } else {
                (
                    Role::CONTROL,
                    if touch.hot { palette::INK } else { palette::SOFT },
                )
            };
            let mut words = place;
            words.cut_left(self.px(12.0));
            words.cut_right(self.px(8.0));
            self.write(words, role, code, Align::Left, name);
        }
        pressed
    }

    /// The sign which closes a window or takes something away. True when it was pressed.
    pub fn cross(&mut self, id: Id, place: Rect) -> bool {
        let touch = self.touch(id, place, false);
        let round = self.px(6.0);
        if touch.hot {
            self.canvas.rect(place, round, colour(palette::HOVER, 1.0));
        }
        if touch.focused {
            self.focus_ring(place.shrunk(self.px(4.0)), round);
        }
        let (centre, half, width) = (place.centre(), self.px(5.0), self.px(1.6));
        let ink = colour(if touch.hot { palette::INK } else { palette::SOFT }, 1.0);
        for corner in [Vec2::new(half, half), Vec2::new(half, -half)] {
            self.canvas.line(centre - corner, centre + corner, width, ink);
        }
        touch.clicked
    }

    /// A sign which points somewhere: a list below, the way back.
    pub fn chevron(&mut self, centre: Vec2, size: f32, to: Vec2, code: u32) {
        let (size, width) = (self.px(size), self.px(1.6));
        let across = Vec2::new(-to.y, to.x) * size;
        let tip = centre + to * size * 0.5;
        for side in [across, -across] {
            self.canvas
                .line(tip - to * size + side, tip, width, colour(code, 1.0));
        }
    }

    /// The sign of what is done.
    pub fn tick(&mut self, centre: Vec2, size: f32, code: u32, opacity: f32) {
        let (size, width) = (self.px(size), self.px(2.0));
        let ink = colour(code, opacity);
        let corner = centre + Vec2::new(-0.12, 0.32) * size;
        self.canvas
            .line(centre + Vec2::new(-0.46, 0.0) * size, corner, width, ink);
        self.canvas
            .line(corner, centre + Vec2::new(0.48, -0.34) * size, width, ink);
    }

    /// A line to write in. True when the text was changed.
    pub fn text_field(&mut self, id: Id, rect: Rect, hint: &str, text: &mut String, longest: usize) -> bool {
        let touch = self.touch(id, rect, true);
        let radius = self.px(6.0);
        let focused = self.focus == Some(id);
        self.writes[0] |= focused;
        let ground = if focused { palette::HOVER } else { palette::RAISED };
        self.canvas.rect(rect, radius, colour(ground, 1.0));
        if focused {
            let thickness = self.px(1.0).max(1.0);
            self.canvas
                .outline(rect, radius, thickness, colour(palette::INK, 1.0));
        }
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
        let size = self.px(Role::CONTROL.size);
        let room = rect.shrunk(self.px(10.0));
        let start: String = letters.iter().take(caret).collect();
        let to_caret = self.canvas.fonts.width(&start, size, Face::Medium);
        // the end which is written at stays in sight
        let shift = (to_caret - room.width() + self.px(4.0)).max(0.0);
        self.canvas.push(room);
        let foot = rect.centre().y + self.capitals(Role::CONTROL) * 0.5;
        let place = Vec2::new(room.min.x - shift, foot);
        if letters.is_empty() {
            self.canvas.text(
                place,
                size,
                Face::Medium,
                colour(palette::QUIET, 1.0),
                Align::Left,
                hint,
            );
        } else {
            self.canvas.text(
                place,
                size,
                Face::Medium,
                colour(palette::INK, 1.0),
                Align::Left,
                text,
            );
        }
        if focused && (self.motion.is_still() || self.time.fract() < 0.6) {
            let bar = Rect::new(
                room.min.x + to_caret - shift,
                rect.centre().y - size * 0.6,
                self.px(2.0).max(1.0),
                size * 1.2,
            );
            self.canvas.rect(bar, 0.0, colour(palette::INK, 1.0));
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
        let last = self.shown.get(&id).copied().unwrap_or(shift);
        // what the keyboard goes to comes into sight
        if self.by_keyboard
            && self.focus != self.last_focus
            && let Some(spot) = self.last_spots.iter().find(|spot| {
                Some(spot.id) == self.focus
                    && spot.rect.min.x >= window.min.x
                    && spot.rect.max.x <= window.max.x
            })
        {
            let margin = self.px(12.0);
            // where it is in the room, however far that was scrolled
            let (top, bottom) = (
                spot.rect.min.y - window.min.y + last,
                spot.rect.max.y - window.min.y + last,
            );
            shift = shift.min(top - margin).max(bottom + margin - window.height());
        }
        shift = shift.clamp(0.0, most);
        self.scrolls.insert(id, shift);
        let shown = self
            .motion
            .to(Id::of(("scroll", id)), shift, MOVE)
            .clamp(0.0, most)
            .round();
        self.shown.insert(id, shown);
        self.canvas.push(window);
        let bar = self.px(12.0);
        let mut room = Rect {
            min: Vec2::new(window.min.x, window.min.y - shown),
            max: Vec2::new(window.max.x - bar, window.min.y - shown + 1e7),
        };
        let top = room.min.y;
        inside(self, &mut room);
        self.heights.insert(id, room.min.y - top);
        if most > 0.0 {
            let share = window.height() / height;
            let length = (window.height() * share).max(self.px(24.0));
            let at = window.min.y + (window.height() - length) * (shown / most);
            let width = self.px(4.0);
            let mark = Rect::new(window.max.x - width, at, width, length);
            self.canvas.rect(mark, width * 0.5, colour(palette::QUIET, 0.55));
        }
        self.canvas.pop();
    }

    /// Lets a scrolled room begin at its top again.
    pub fn scroll_to_top(&mut self, id: Id) {
        self.scrolls.remove(&id);
    }

    /// How far something is, 0 to 1: a thin line.
    pub fn progress(&mut self, rect: Rect, share: f32) {
        let half = rect.height() * 0.5;
        self.canvas.rect(rect, half, colour(palette::LINE, 1.0));
        let share = if share.is_finite() {
            share.clamp(0.0, 1.0)
        } else {
            0.0
        };
        if share > 0.0 {
            let width = (rect.width() * share).max(rect.height());
            let done = Rect::new(rect.min.x, rect.min.y, width, rect.height());
            self.canvas.rect(done, half, colour(palette::INK, 1.0));
        }
    }

    /// How wide [`Ui::key`] is, pixels.
    pub fn key_width(&self, key: &str) -> f32 {
        (self.width(Role::NOTE.strong(), key) + self.px(14.0))
            .max(self.px(24.0))
            .ceil()
    }

    /// A key as it lies on a keyboard, 24 high, its left top corner at a place. Returns its width.
    pub fn key(&mut self, at: Vec2, key: &str) -> f32 {
        self.key_by(at, key, 1.0)
    }

    /// The same which comes or goes, `part` 0 to 1.
    pub fn key_by(&mut self, at: Vec2, key: &str, part: f32) -> f32 {
        let body = Rect::new(at.x, at.y, self.key_width(key), self.px(24.0));
        if self.canvas.has_halo() {
            // over the picture it is a white one: it is seen on anything, and its letters need no rim
            let cap = body.middle(body.width(), self.px(20.0));
            self.canvas.rect(cap, self.px(4.0), colour(palette::INK, part));
            self.on_ground();
            let ink = colour(palette::GROUND, part);
            self.write_in(cap, Role::NOTE.strong(), ink, Align::Centre, key);
            self.over_picture();
            return body.width();
        }
        let thin = self.px(1.0).max(1.0);
        // its side is seen below its top, as from the chair
        self.canvas
            .rect(body, self.px(5.0), colour(palette::QUIET, 0.9 * part));
        let mut top = body.shrunk(thin);
        top.max.y -= self.px(2.0);
        self.canvas.rect(top, self.px(4.0), colour(palette::CHOSEN, part));
        self.write_in(
            top,
            Role::NOTE.strong(),
            colour(palette::INK, part),
            Align::Centre,
            key,
        );
        body.width()
    }
}
