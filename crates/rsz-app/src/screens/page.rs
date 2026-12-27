// SPDX-License-Identifier: MPL-2.0
//! What the pages of the menu have in common: they are in one narrow panel at the left edge, which grows and shrinks from one page to the
//! next and keeps its place, and have the way back at their top. And the windows of a drive, at the right edge.

use rsz_core::glam::{Vec2, Vec4};

use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::motion::{GLIDE, MOVE, PAGE};
use crate::ui::widgets::Look;
use crate::ui::{INSIDE, Id, NavKey, ROW, Role, Ui, palette};

/// How much of the picture the ground of the menu's panel covers. The card mixes light, not the numbers of colours: this is what looks
/// like the 92 % of the design, over a white sky too.
const PANEL: f32 = 0.985;
/// How far from the edges of the picture the panel and the windows are, pixels at a scale of 1.
pub const MARGIN: f32 = 28.0;
/// The widest window of a drive.
pub const WINDOW: f32 = 420.0;
/// The panel takes at most this share of the width,
const MOST: f32 = 0.6;
/// unless everything is enlarged so much that nothing would fit into it: then it may be so wide, pixels at a scale of 1.
const LEAST: f32 = 600.0;
/// The highest page.
const HIGHEST: f32 = 760.0;
/// The height of a way to go.
const WAY: f32 = 32.0;
/// The room under the title of a page.
const UNDER: f32 = 10.0;

/// Draws the panel for words which are `width` wide at a scale of 1 with the edges, and `high` pixels high without them. Returns the room for
/// them. What is drawn afterwards is cut off at its edges: the game ends that with [`Ui::end_page`].
fn panel(ui: &mut Ui, width: f32, high: f32) -> Rect {
    let whole = ui.canvas.whole();
    ui.on_ground();
    // the ground stays while one page takes the place of another
    let part = ui.motion.appeared(Id::of("page ground"), MOVE);
    if ui.dim > 0.0 {
        ui.canvas
            .rect(whole, 0.0, Vec4::new(0.0, 0.0, 0.0, ui.dim * part));
    }
    let margin = ui.px(MARGIN).min(whole.width() * 0.03);
    let width = ui
        .px(width)
        .min((whole.width() * MOST).max(ui.px(LEAST)))
        .min(whole.width() - margin * 2.0);
    let most = whole.height() - margin * 2.0;
    // a height nobody knows yet is known in the next picture; until then the panel stays as high as it was
    let high = (high + ui.px(INSIDE) * 2.0).min(if high.is_nan() { f32::NAN } else { most });
    let wide_now = ui.motion.to(Id::of("panel width"), width, GLIDE);
    let high_now = ui.motion.to(Id::of("panel height"), high, GLIDE);
    let high = if high.is_nan() { most } else { high };
    let high_now = if high_now.is_nan() { high } else { high_now };
    let place = |width: f32, high: f32| {
        let top = (whole.centre().y - high * 0.5).max(margin);
        Rect::new(margin, top.round(), width, high)
    };
    ui.canvas.set_fade(part);
    let now = place(wide_now, high_now);
    ui.window(now, PANEL);
    ui.canvas.push(now);
    place(width, high).shrunk(ui.px(INSIDE))
}

/// Where the panel ends at the right now, pixels.
pub fn right_edge(ui: &mut Ui) -> f32 {
    let whole = ui.canvas.whole().width();
    let width = ui.motion.to(Id::of("panel width"), f32::NAN, GLIDE);
    let width = if width.is_nan() { ui.px(340.0) } else { width };
    ui.px(MARGIN).min(whole * 0.03) + width
}

/// The height of what is scrolled on a page. Not a number as long as it wasn't drawn yet.
pub fn scrolled(ui: &Ui, id: Id) -> f32 {
    ui.height_of(id).unwrap_or(f32::NAN)
}

/// Lets the words of a page come in.
fn come_in(ui: &mut Ui, title: &str) {
    let part = ui.motion.appeared(Id::of(("page", title)), PAGE);
    ui.canvas.set_fade(part);
}

/// The height of a page as high as the window lets it be.
pub fn tall(ui: &Ui) -> f32 {
    ui.px(HIGHEST - INSIDE * 2.0 - ROW - UNDER)
}

/// A page with its title and the way back before it, `width` wide at a scale of 1, whose words under the title are `high` pixels high.
/// Returns the room for them, and whether it is to be left.
pub fn page(ui: &mut Ui, width: f32, high: f32, title: &str) -> (Rect, bool) {
    let mut room = panel(ui, width, high + ui.px(ROW + UNDER));
    come_in(ui, title);
    let mut row = room.cut_top(ui.px(ROW));
    room.cut_top(ui.px(UNDER));
    let mut place = row;
    // the sign stands where the words of the page begin, and its ground reaches out
    place.min.x -= ui.px(10.0);
    let place = Rect::new(place.min.x, place.min.y, ui.px(ROW), place.height());
    let touch = ui.touch(Id::of(("back", title)), place, false);
    if touch.hot {
        ui.canvas.rect(place, ui.px(6.0), colour(palette::HOVER, 1.0));
    }
    if touch.focused {
        ui.focus_ring(place.shrunk(ui.px(2.0)), ui.px(6.0));
    }
    let code = if touch.hot { palette::INK } else { palette::SOFT };
    ui.chevron(place.centre(), 5.5, Vec2::NEG_X, code);
    row.min.x = place.max.x + ui.px(4.0);
    ui.write(row, Role::HEADING, palette::INK, Align::Left, title);
    (room, touch.clicked || ui.take_key(NavKey::Escape))
}

/// The panel of the pause without a title, for words `high` pixels high.
pub fn pause_panel(ui: &mut Ui, width: f32, high: f32, name: &str) -> Rect {
    let room = panel(ui, width, high);
    come_in(ui, name);
    room
}

/// How high so many ways to go are, pixels.
pub fn ways_height(ui: &Ui, count: usize) -> f32 {
    ui.px(WAY) * count as f32
}

/// The width of the words in a panel so wide, pixels.
pub fn words_width(ui: &Ui, width: f32) -> f32 {
    let whole = ui.canvas.whole().width();
    let margin = ui.px(MARGIN).min(whole * 0.03);
    let width = ui.px(width).min((whole * MOST).max(ui.px(LEAST)));
    width.min(whole - margin * 2.0) - ui.px(INSIDE) * 2.0
}

/// A page which asks something, or says why it goes no further: a title, a sentence, and room for the ways to go below, `below` pixels
/// high.
pub fn question(ui: &mut Ui, title: &str, text: &str, below: f32) -> Rect {
    question_wide(ui, 340.0, title, text, below)
}

/// The same, `width` wide.
pub fn question_wide(ui: &mut Ui, width: f32, title: &str, text: &str, below: f32) -> Rect {
    let wide = words_width(ui, width);
    let mut high = ui.words_height(Role::HEADING, title, wide) + ui.px(12.0) + below;
    if !text.is_empty() {
        high += ui.px(6.0) + ui.words_height(Role::TEXT, text, wide);
    }
    let mut room = panel(ui, width, high);
    come_in(ui, title);
    ui.words(&mut room, Role::HEADING, palette::INK, title);
    if !text.is_empty() {
        room.cut_top(ui.px(6.0));
        ui.words(&mut room, Role::TEXT, palette::SOFT, text);
    }
    room.cut_top(ui.px(12.0));
    room
}

/// The ways to go under a question, one below the other. Returns the number of the one gone.
pub fn ways(ui: &mut Ui, room: &mut Rect, all: &[(Id, &str)]) -> Option<usize> {
    let of = Id::of("ways");
    let mut whole = *room;
    // the mark is wider than the words, which begin where those over them do
    whole.min.x -= ui.px(12.0);
    ui.mark(of, whole);
    let mut gone = None;
    for (number, (id, text)) in all.iter().enumerate() {
        if way(ui, room, of, whole, *id, text) {
            gone = Some(number);
        }
    }
    if let Some((first, _)) = all.first()
        && !ui.has_focus()
    {
        ui.focus(*first);
    }
    gone
}

/// One of the ways to go, as wide as the panel, with the mark `of` a room.
pub fn way(ui: &mut Ui, room: &mut Rect, of: Id, whole: Rect, id: Id, text: &str) -> bool {
    let mut row = room.cut_top(ui.px(WAY));
    row.min.x -= ui.px(12.0);
    row.max.x += ui.px(12.0);
    ui.way(of, whole, id, row, text)
}

/// The height of a heading with the room around it, pixels at a scale of 1.
pub const GROUP: f32 = 18.0 + Role::CONTROL.line + 6.0;

/// The heading of a group on a page, with the room over it.
pub fn group(ui: &mut Ui, room: &mut Rect, text: &str) {
    room.cut_top(ui.px(GROUP - Role::CONTROL.line - 6.0));
    ui.row(room, Role::CONTROL.strong(), palette::INK, text);
    room.cut_top(ui.px(6.0));
}

/// Draws something between rows whose grounds are wider than their words, so that its own words begin where theirs do.
pub fn inset<T>(ui: &mut Ui, room: &mut Rect, draw: impl FnOnce(&mut Ui, &mut Rect) -> T) -> T {
    let mut inner = *room;
    inner.cut_left(ui.px(12.0));
    let drawn = draw(ui, &mut inner);
    room.cut_top(inner.min.y - room.min.y);
    drawn
}

/// A thing of a list: its name, a note below it, and at the right what can be done with it.
pub struct Entry<'a> {
    /// What it is.
    pub name: &'a str,
    /// How it is.
    pub note: &'a str,
    /// The colour of the note.
    pub code: u32,
    /// Nothing can be done with it now, so it stands back.
    pub quiet: bool,
    /// Its buttons are only seen while the player is at it, and its words end before them then: in a long list the same words in each
    /// row say nothing. Whether the keyboard is at it; nothing for buttons which are always there.
    pub shy: Option<bool>,
    /// What can be done.
    pub all: &'a [(Id, &'a str, Look)],
}

impl Entry<'_> {
    /// How wide its buttons are, with the room before them.
    fn buttons(&self, ui: &Ui) -> f32 {
        let gap = ui.px(8.0);
        let all = self.all.iter().map(|(_, text, _)| ui.button_width(text) + gap);
        let sum: f32 = all.sum();
        if sum > 0.0 { sum + ui.px(8.0) } else { 0.0 }
    }

    /// The width of its words, and whether the buttons need a row of their own.
    fn words(&self, ui: &Ui, width: f32) -> (f32, bool) {
        let buttons = self.buttons(ui);
        if self.shy.is_some() {
            return (width, false);
        }
        let is_below = buttons > width * 0.62;
        (if is_below { width } else { width - buttons }, is_below)
    }

    /// How high it is in a list so wide, with the room around it.
    pub fn height(&self, ui: &Ui, width: f32) -> f32 {
        let (words, is_below) = self.words(ui, width);
        let mut high = ui.words_height(Role::CONTROL.strong(), self.name, words);
        if !self.note.is_empty() {
            high += ui.px(1.0) + ui.words_height(Role::NOTE, self.note, words);
        }
        if is_below {
            high += ui.px(ROW + 8.0);
        }
        high.max(ui.px(ROW)) + ui.px(14.0)
    }

    fn is_near(&self, ui: &Ui, room: Rect, high: f32) -> bool {
        let mut own = room;
        let own = own.cut_top(high);
        ui.input.pointer.is_some_and(|pointer| own.contains(pointer))
    }

    /// Draws it. Returns the number of what is to be done.
    pub fn show(&self, ui: &mut Ui, room: &mut Rect) -> Option<usize> {
        let width = room.width();
        let (words, is_below) = self.words(ui, width);
        let high = self.height(ui, width);
        let is_near = self.is_near(ui, *room, high);
        let mut row = room.cut_top(high);
        row.cut_top(ui.px(7.0));
        row.cut_bottom(ui.px(7.0));
        let mut place = if is_below { row.cut_bottom(ui.px(ROW)) } else { row };
        if !is_below {
            place.min.x = place.max.x - self.buttons(ui) + ui.px(16.0);
            place = place.middle(place.width(), ui.px(ROW));
        }
        if is_below {
            row.cut_bottom(ui.px(8.0));
        }
        row.max.x = row.min.x + words;
        let role = Role::CONTROL.strong();
        let mut needs = ui.words_height(role, self.name, words);
        if !self.note.is_empty() {
            needs += ui.px(1.0) + ui.words_height(Role::NOTE, self.note, words);
        }
        row.cut_top(((row.height() - needs) * 0.5).max(0.0));
        let code = if self.quiet { palette::SOFT } else { palette::INK };
        let is_at = is_near || self.shy == Some(true) || self.all.iter().any(|(id, ..)| ui.is_focused(*id));
        let is_short = self.shy.is_some() && is_at;
        if is_short {
            row.max.x -= self.buttons(ui);
        }
        words_or_short(ui, &mut row, (role, code), self.name, words, is_short);
        if !self.note.is_empty() {
            row.cut_top(ui.px(1.0));
            words_or_short(ui, &mut row, (Role::NOTE, self.code), self.note, words, is_short);
        }
        let mut pressed = None;
        for (number, (id, text, look)) in self.all.iter().enumerate() {
            let own = place.cut_left(ui.button_width(text));
            place.cut_left(ui.px(8.0));
            if self.shy.is_some() && !is_at {
                continue;
            }
            if ui.button(*id, own, text, *look) {
                pressed = Some(number);
            }
        }
        pressed
    }
}

/// Writes words which take as much height as they do in a room `whole` wide, however narrow the room is now: what doesn't fit is left out.
fn words_or_short(ui: &mut Ui, room: &mut Rect, look: (Role, u32), text: &str, whole: f32, is_short: bool) {
    let (role, code) = look;
    let high = ui.words_height(role, text, whole);
    let mut own = room.cut_top(high);
    if is_short && ui.words_height(role, text, own.width()) > high + 0.5 {
        let size = ui.px(role.size);
        let short = ui.canvas.fonts.fit(text, size, role.face, own.width());
        ui.words(&mut own, role, code, &short);
    } else {
        ui.words(&mut own, role, code, text);
    }
}

/// Numbers beside each other, each with what it is below it. Those which don't fit any more go on in the next row.
pub fn numbers(ui: &mut Ui, room: &mut Rect, all: &[(String, String)]) {
    let (gap, high) = (ui.px(32.0), ui.px(Role::HEADING.line + Role::NOTE.line + 14.0));
    let role = Role::HEADING;
    let mut row = room.cut_top(high);
    for (value, name) in all {
        let width = ui.width(role, value).max(ui.width(Role::NOTE, name)).ceil() + 1.0;
        if row.width() < width {
            row = room.cut_top(high);
        }
        let mut place = row.cut_left(width);
        row.cut_left(gap);
        ui.row(&mut place, role, palette::INK, value);
        ui.row(&mut place, Role::NOTE, palette::SOFT, name);
    }
}

/// A row of a table: a name, and at the right its value, with a lamp before it where it is a state.
pub fn table_row(ui: &mut Ui, room: &mut Rect, name: &str, value: &str, lamp: Option<u32>) {
    let role = Role::DATA;
    let taken = ui.width(role, value).ceil() + 1.0;
    let words = (room.width() - taken - ui.px(36.0)).max(ui.px(60.0));
    let high = ui.words_height(Role::CONTROL, name, words) + ui.px(12.0);
    let mut row = room.cut_top(high);
    let thin = ui.px(1.0).max(1.0);
    let line = row.cut_bottom(thin);
    ui.canvas.rect(line, 0.0, colour(palette::LINE, 1.0));
    let mut place = row.cut_right(taken);
    place.cut_top(ui.px(6.0));
    let place = place.cut_top(ui.px(role.line));
    ui.write(place, role, palette::INK, Align::Right, value);
    if let Some(code) = lamp {
        let at = Vec2::new(place.min.x - ui.px(12.0), place.centre().y);
        ui.lamp(at, ui.px(4.5), code, 1.0);
    }
    row.cut_top(ui.px(6.0));
    row.max.x = row.min.x + words;
    ui.words(&mut row, Role::CONTROL, palette::INK, name);
}

/// A window of a drive at the right edge, `width` wide at a scale of 1, whose words are `high` pixels high under its title. It ends over
/// what stands in the lower corner, whose top is `foot`. Returns the room under the title and whether it is to be closed.
pub fn window(ui: &mut Ui, width: f32, high: f32, foot: f32, title: &str) -> (Rect, bool) {
    let whole = ui.canvas.whole();
    let margin = ui.px(MARGIN).min(whole.width() * 0.03);
    let lowest = foot.min(whole.max.y - margin) - if foot < whole.max.y { ui.px(16.0) } else { 0.0 };
    let width = ui.px(width).min(whole.width() - margin * 2.0);
    // with too little room it takes what there is
    let most = if lowest - margin < ui.px(260.0) {
        whole.height() - margin * 2.0
    } else {
        lowest - margin
    };
    let high = (high + ui.px(AROUND)).min(most);
    window_in(
        ui,
        Rect::new(whole.max.x - margin - width, margin, width, high),
        title,
    )
}

/// What a window needs around its words, pixels at a scale of 1.
pub const AROUND: f32 = INSIDE * 2.0 + ROW + UNDER;

/// The same in a place of the picture.
pub fn window_in(ui: &mut Ui, rect: Rect, title: &str) -> (Rect, bool) {
    let part = ui.motion.appeared(Id::of(("window", title)), MOVE);
    ui.canvas.set_fade(part);
    ui.on_ground();
    let mut room = ui.window(rect, 1.0);
    let mut head = room.cut_top(ui.px(ROW));
    room.cut_top(ui.px(UNDER));
    let side = ui.px(ROW);
    let mut place = head.cut_right(side);
    // its sign ends where the words do
    place.min.x += ui.px(12.0);
    place.max.x += ui.px(12.0);
    head.cut_right(ui.px(12.0));
    let closes = ui.cross(Id::of(("back", title)), place);
    ui.write(head, Role::HEADING, palette::INK, Align::Left, title);
    (room, closes || ui.take_key(NavKey::Escape))
}
