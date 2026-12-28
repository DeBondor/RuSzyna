// SPDX-License-Identifier: MPL-2.0
//! The kit the interface is made of: words, buttons, switches, slides, lists and lines to write in. It is drawn anew for every
//! picture: a function says what there is, and gets back what the player did to it. `docs/DESIGN.md` says how it looks.
//!
//! Everything works with the keyboard and a pad alone: Tab and the arrows go from one thing to the next, Enter presses, left and
//! right change a value. What the keyboard is at has a ring.

pub mod canvas;
pub mod font;
pub mod list;
pub mod motion;
pub mod paint;
pub mod theme;
pub mod widgets;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use rsz_core::glam::{Vec2, Vec4};
use rsz_launcher_core::text::{Language, Message};

use canvas::{Align, Canvas, Rect, colour};
use font::CAPITALS;
use motion::{Along, Motion};
pub use theme::{Role, glass, palette};

/// The height of a row with something to use in it, pixels at a scale of 1.
pub const ROW: f32 = 36.0;

/// The room between the edge of a window and what is in it, pixels at a scale of 1.
pub const INSIDE: f32 = 20.0;

/// The room beside the words of a button, pixels at a scale of 1.
pub const PAD: f32 = 16.0;

/// A thing of the interface, the same from picture to picture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Id(u64);

impl Id {
    /// From anything which tells it apart from the others on the screen.
    pub fn of(name: impl Hash) -> Self {
        let mut hasher = DefaultHasher::new();
        name.hash(&mut hasher);
        Self(hasher.finish())
    }
}

/// Keys the interface goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavKey {
    /// The next thing.
    Next,
    /// The one before.
    Before,
    /// Upwards.
    Up,
    /// Downwards.
    Down,
    /// To the left, or less.
    Left,
    /// To the right, or more.
    Right,
    /// Presses.
    Enter,
    /// Back, or out.
    Escape,
    /// A page up.
    PageUp,
    /// A page down.
    PageDown,
    /// The beginning.
    Home,
    /// The end.
    End,
    /// Takes away the letter before.
    Backspace,
    /// Takes away the letter after.
    Delete,
}

/// What the player did since the last picture.
#[derive(Clone, Debug, Default)]
pub struct UiInput {
    /// Where the pointer is, pixels. Nothing when it isn't shown.
    pub pointer: Option<Vec2>,
    /// The left button went down.
    pub pressed: bool,
    /// It is held.
    pub held: bool,
    /// It went up.
    pub released: bool,
    /// Notches of the wheel, up is positive.
    pub wheel: f32,
    /// Keys, in their order.
    pub keys: Vec<NavKey>,
    /// Letters typed.
    pub typed: String,
}

/// A sound the interface makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiSound {
    /// Something was pressed.
    Press,
    /// The keyboard or the pointer went to another thing.
    Move,
}

#[derive(Clone, Copy, Debug)]
struct Spot {
    id: Id,
    rect: Rect,
    /// Left and right are for the thing itself.
    takes_sides: bool,
    /// So are all arrows.
    takes_all: bool,
}

/// The interface.
pub struct Ui {
    /// What it is drawn on.
    pub canvas: Canvas,
    /// What happened since the last picture.
    pub input: UiInput,
    language: Language,
    scale: f32,
    /// How dark the ground under words over the picture is, 0 to 1.
    ground: f32,
    /// How much darker the picture is while a menu lies over it, 0 to 1: not at all where the world goes on.
    pub dim: f32,
    /// What is on its way.
    pub motion: Motion,
    /// The list which is open over everything.
    list: Option<list::List>,
    focus: Option<Id>,
    /// The frame of the focus is only shown once the keyboard was used.
    by_keyboard: bool,
    held: Option<Id>,
    hot: Option<Id>,
    /// The line which is written in, in this picture and in the last one.
    writes: [bool; 2],
    /// The panels of this picture and those of the last one: what lies under them isn't meant by the mouse.
    panels: [Vec<Rect>; 2],
    spots: Vec<Spot>,
    last_spots: Vec<Spot>,
    /// The focus of the last picture.
    last_focus: Option<Id>,
    /// Where scrolled rooms are to be, and where they are.
    scrolls: HashMap<Id, f32>,
    shown: HashMap<Id, f32>,
    heights: HashMap<Id, f32>,
    carets: HashMap<Id, usize>,
    sounds: Vec<UiSound>,
    /// Words to be copied, and the button they were copied with last and when.
    copies: Option<String>,
    copied: Option<(Id, f64)>,
    /// Seconds, for what blinks.
    time: f64,
    pressed_by_key: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            canvas: Canvas::default(),
            dim: 0.0,
            input: UiInput::default(),
            language: Language::Polish,
            scale: 1.0,
            ground: 0.65,
            motion: Motion::default(),
            list: None,
            focus: None,
            by_keyboard: false,
            held: None,
            hot: None,
            writes: [false; 2],
            panels: [Vec::new(), Vec::new()],
            spots: Vec::new(),
            last_spots: Vec::new(),
            last_focus: None,
            scrolls: HashMap::new(),
            shown: HashMap::new(),
            heights: HashMap::new(),
            carets: HashMap::new(),
            sounds: Vec::new(),
            copies: None,
            copied: None,
            time: 0.0,
            pressed_by_key: false,
        }
    }
}

/// What a thing was done to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touch {
    /// Pressed, by the pointer or the keyboard.
    pub clicked: bool,
    /// The pointer is over it.
    pub hot: bool,
    /// The pointer holds it.
    pub held: bool,
    /// The keyboard is at it.
    pub focused: bool,
}

impl Ui {
    /// How it looks and speaks from now on.
    pub fn set_look(&mut self, language: Language, scale: f32, ground: f32) {
        self.language = language;
        self.scale = if scale.is_finite() {
            scale.clamp(0.5, 4.0)
        } else {
            1.0
        };
        self.ground = if ground.is_finite() {
            ground.clamp(0.0, 1.0)
        } else {
            0.65
        };
    }

    /// Begins a picture of so many pixels, some seconds after the last one.
    pub fn begin(&mut self, size: Vec2, input: UiInput, seconds: f64) {
        self.canvas.begin(size);
        self.motion.begin(seconds);
        self.time += seconds;
        self.input = input;
        self.last_spots = std::mem::take(&mut self.spots);
        self.writes = [false, self.writes[0]];
        self.panels.swap(0, 1);
        self.panels[0].clear();
        self.pressed_by_key = false;
        if !self.input.held && !self.input.released {
            self.held = None;
        }
        self.go_by_list();
        self.go_by_keys();
    }

    /// Ends the picture.
    pub fn end(&mut self) {
        self.draw_list();
        self.last_focus = self.focus;
        if self.input.released {
            self.held = None;
        }
        // what isn't there any more can't have the keyboard
        if let Some(focus) = self.focus
            && !self.spots.iter().any(|spot| spot.id == focus)
        {
            self.focus = None;
        }
    }

    fn go_by_keys(&mut self) {
        let keys = std::mem::take(&mut self.input.keys);
        for key in keys {
            let now = self
                .focus
                .and_then(|focus| self.last_spots.iter().position(|spot| spot.id == focus));
            let own = now.map(|now| self.last_spots[now]);
            let count = self.last_spots.len();
            let next = match key {
                NavKey::Next if count > 0 => Some(now.map_or(0, |now| (now + 1) % count)),
                NavKey::Before if count > 0 => Some(now.map_or(count - 1, |now| (now + count - 1) % count)),
                NavKey::Up | NavKey::Down | NavKey::Left | NavKey::Right if count > 0 => {
                    let sideways = matches!(key, NavKey::Left | NavKey::Right);
                    let own_keys = own.is_some_and(|own| own.takes_all || sideways && own.takes_sides);
                    if own_keys {
                        self.input.keys.push(key);
                        None
                    } else {
                        Some(self.beside(now, key))
                    }
                }
                NavKey::Enter if own.is_some() => {
                    self.pressed_by_key = true;
                    None
                }
                other => {
                    self.input.keys.push(other);
                    None
                }
            };
            if let Some(next) = next {
                self.by_keyboard = true;
                let id = self.last_spots.get(next).map(|spot| spot.id);
                if id != self.focus {
                    self.sounds.push(UiSound::Move);
                }
                self.focus = id;
            }
        }
        if self.input.pressed {
            self.by_keyboard = false;
        }
    }

    /// The nearest thing in a direction, or the same when there is none.
    fn beside(&self, now: Option<usize>, key: NavKey) -> usize {
        let Some(now) = now else { return 0 };
        let from = self.last_spots[now].rect;
        let score = |rect: &Rect| {
            let away = rect.centre() - from.centre();
            let overlap = |low: f32, high: f32, own_low: f32, own_high: f32| {
                (low.max(own_low) - high.min(own_high)).max(0.0)
            };
            let (along, across) = match key {
                NavKey::Up => (-away.y, overlap(rect.min.x, rect.max.x, from.min.x, from.max.x)),
                NavKey::Down => (away.y, overlap(rect.min.x, rect.max.x, from.min.x, from.max.x)),
                NavKey::Left => (-away.x, overlap(rect.min.y, rect.max.y, from.min.y, from.max.y)),
                _ => (away.x, overlap(rect.min.y, rect.max.y, from.min.y, from.max.y)),
            };
            (along > 1.0).then_some(along + across * 3.0)
        };
        self.last_spots
            .iter()
            .enumerate()
            .filter(|(index, _)| *index != now)
            .filter_map(|(index, spot)| Some((index, score(&spot.rect)?)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map_or(now, |(index, _)| index)
    }

    /// So many pixels at a scale of 1.
    pub fn px(&self, value: f32) -> f32 {
        value * self.scale
    }

    /// The scale.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// How high what is in a room which is scrolled was in the last picture, pixels.
    pub fn height_of(&self, id: Id) -> Option<f32> {
        self.heights.get(&id).copied()
    }

    /// A text in the player's language.
    pub fn say<'m>(&self, message: &'m Message) -> &'m str {
        message.text(self.language)
    }

    /// The text of a key.
    pub fn tr(&self, key: &str) -> String {
        crate::text::say(key).text(self.language).to_owned()
    }

    /// The language.
    pub fn language(&self) -> Language {
        self.language
    }

    /// Whether a key was pressed which nothing has taken. It is taken by asking.
    pub fn take_key(&mut self, key: NavKey) -> bool {
        match self.input.keys.iter().position(|other| *other == key) {
            Some(place) => {
                self.input.keys.remove(place);
                true
            }
            None => false,
        }
    }

    /// The notches of the wheel which nothing has taken, up being positive. They are taken by asking.
    pub fn take_wheel(&mut self) -> f32 {
        std::mem::take(&mut self.input.wheel)
    }

    /// Whether Enter was pressed while the keyboard is at this: to be asked before it's drawn, since Enter then presses it.
    pub fn take_enter(&mut self, id: Id) -> bool {
        self.focus == Some(id) && std::mem::take(&mut self.pressed_by_key)
    }

    /// Puts the keyboard to something.
    pub fn focus(&mut self, id: Id) {
        self.focus = Some(id);
    }

    /// Whether the keyboard is at anything.
    pub fn has_focus(&self) -> bool {
        self.focus.is_some()
    }

    /// The sounds made since this was asked last.
    pub fn take_sounds(&mut self) -> Vec<UiSound> {
        std::mem::take(&mut self.sounds)
    }

    /// The words the player wants on the clipboard, asked once.
    pub fn take_copies(&mut self) -> Option<String> {
        self.copies.take()
    }

    /// Whether the pointer is over a panel, so that a click isn't meant for the world.
    pub fn is_hot(&self) -> bool {
        self.hot.is_some() || self.held.is_some() || self.list.is_some()
    }

    /// The seconds since the interface began.
    pub fn time(&self) -> f64 {
        self.time
    }

    /// Whether the keyboard is at something, whether it was used or not.
    pub fn is_focused(&self, id: Id) -> bool {
        self.focus == Some(id)
    }

    /// Whether the player goes through the interface by the keyboard now.
    pub fn is_by_keyboard(&self) -> bool {
        self.by_keyboard && self.focus.is_some()
    }

    /// Whether the player writes in a line, so that no letter is a key of the game.
    pub fn is_writing(&self) -> bool {
        self.writes.contains(&true)
    }

    /// The panels of this picture.
    pub fn panels_drawn(&self) -> &[Rect] {
        &self.panels[0]
    }

    /// Whether a panel is at a place, pixels.
    pub fn is_covered(&self, at: Vec2) -> bool {
        self.panels.iter().flatten().any(|panel| panel.contains(at))
    }

    /// Something which can be pressed, in a rectangle.
    pub fn touch(&mut self, id: Id, rect: Rect, takes_sides: bool) -> Touch {
        self.touch_spot(Spot {
            id,
            rect,
            takes_sides,
            takes_all: false,
        })
    }

    /// The same for something which all arrows are for once the keyboard is at it.
    pub fn touch_all(&mut self, id: Id, rect: Rect) -> Touch {
        self.touch_spot(Spot {
            id,
            rect,
            takes_sides: true,
            takes_all: true,
        })
    }

    fn touch_spot(&mut self, spot: Spot) -> Touch {
        let Spot { id, rect, .. } = spot;
        self.spots.push(spot);
        let window = self.canvas.window();
        let hot = self
            .input
            .pointer
            .is_some_and(|pointer| rect.contains(pointer) && window.contains(pointer));
        if hot && self.input.pressed {
            self.held = Some(id);
            self.focus = Some(id);
        }
        let held = self.held == Some(id);
        let mut clicked = held && hot && self.input.released;
        let focused = self.focus == Some(id);
        clicked |= focused && std::mem::take(&mut self.pressed_by_key);
        if clicked {
            self.sounds.push(UiSound::Press);
        }
        if hot && self.hot != Some(id) {
            self.hot = Some(id);
            self.sounds.push(UiSound::Move);
        } else if !hot && self.hot == Some(id) {
            self.hot = None;
        }
        Touch {
            clicked,
            hot,
            held,
            focused: focused && self.by_keyboard,
        }
    }

    /// The ring of what the keyboard is at: two pixels wide and two away.
    pub fn focus_ring(&mut self, rect: Rect, radius: f32) {
        let grow = self.px(4.0);
        let around = Rect {
            min: rect.min - grow,
            max: rect.max + grow,
        };
        let thickness = self.px(2.0);
        self.canvas
            .outline(around, radius + grow, thickness, colour(palette::INK, 1.0));
    }

    /// The words which follow lie over the picture: they get a tight dark rim, wide enough for snow and a white sky. Until
    /// [`Ui::on_ground`].
    pub fn over_picture(&mut self) {
        let dark = 0.5 + 0.77 * self.ground;
        self.canvas.set_halo(self.px(2.0).max(1.4), dark);
    }

    /// The words which follow lie on a ground again.
    pub fn on_ground(&mut self) {
        self.canvas.set_halo(0.0, 0.0);
    }

    /// Ends a page of the menu: what follows is cut off nowhere, and there at once.
    pub fn end_page(&mut self) {
        self.canvas.uncut();
        self.canvas.set_fade(1.0);
    }

    /// A ground over the picture for what floats: a list, words at a control. Returns the room inside of its edge.
    pub fn floating(&mut self, rect: Rect) -> Rect {
        self.panels[0].push(rect);
        let radius = self.px(10.0);
        let below = Rect {
            min: rect.min + Vec2::new(0.0, self.px(4.0)),
            max: rect.max + Vec2::new(0.0, self.px(4.0)),
        };
        self.canvas
            .shadow(below, radius, self.px(16.0), Vec4::new(0.0, 0.0, 0.0, 0.5));
        self.canvas.rect(rect, radius, colour(palette::RAISED, 1.0));
        rect.shrunk(self.px(16.0))
    }

    /// The plain ground of a window or of the panel of the menu, which lets through what `ground` leaves of the picture. Returns the room
    /// inside of its edge.
    pub fn window(&mut self, rect: Rect, ground: f32) -> Rect {
        self.panels[0].push(rect);
        self.canvas
            .rect(rect, self.px(8.0), colour(palette::GROUND, ground));
        rect.shrunk(self.px(INSIDE))
    }

    /// Says that a place is a page or a window of ours: a click there isn't meant for the world.
    pub fn cover(&mut self, rect: Rect) {
        self.panels[0].push(rect);
    }

    /// Words in the middle of the height of a rectangle.
    pub fn write(&mut self, rect: Rect, role: Role, code: u32, align: Align, text: &str) {
        self.write_in(rect, role, colour(code, 1.0), align, text);
    }

    /// The same in any colour.
    pub fn write_in(&mut self, rect: Rect, role: Role, colour: Vec4, align: Align, text: &str) {
        let size = self.px(role.size);
        self.canvas.text_in(rect, size, role.face, colour, align, text);
    }

    /// Words whose foot is at a place. Returns their width.
    pub fn write_at(&mut self, at: Vec2, role: Role, code: u32, align: Align, text: &str) -> f32 {
        let size = self.px(role.size);
        self.canvas
            .text(at, size, role.face, colour(code, 1.0), align, text)
    }

    /// How wide words are, pixels.
    pub fn width(&self, role: Role, text: &str) -> f32 {
        self.canvas.fonts.width(text, self.px(role.size), role.face)
    }

    /// How high the capitals of a role are, pixels.
    pub fn capitals(&self, role: Role) -> f32 {
        self.px(role.size) * CAPITALS
    }

    /// A row of words, cut off the top of a room.
    pub fn row(&mut self, room: &mut Rect, role: Role, code: u32, text: &str) {
        let row = room.cut_top(self.px(role.line));
        self.write(row, role, code, Align::Left, text);
    }

    /// Words over as many rows as they take, cut off the top of a room. Returns their height.
    pub fn words(&mut self, room: &mut Rect, role: Role, code: u32, text: &str) -> f32 {
        self.words_in(room, role, colour(code, 1.0), text)
    }

    /// The same in any colour.
    pub fn words_in(&mut self, room: &mut Rect, role: Role, colour: Vec4, text: &str) -> f32 {
        let size = self.px(role.size);
        let rows = self.canvas.fonts.wrap(text, size, role.face, room.width());
        let line = self.px(role.line).round();
        let before = room.min.y;
        for row in rows {
            let foot = room.min.y + line * 0.5 + size * CAPITALS * 0.5;
            let place = Vec2::new(room.min.x, foot);
            self.canvas
                .text(place, size, role.face, colour, Align::Left, &row);
            room.min.y += line;
        }
        room.min.y - before
    }

    /// How high words are over as many rows as they take, pixels.
    pub fn words_height(&self, role: Role, text: &str, width: f32) -> f32 {
        let rows = self.canvas.fonts.wrap(text, self.px(role.size), role.face, width);
        self.px(role.line).round() * rows.len() as f32
    }

    /// The ground of what is chosen among things below each other, on its way from the last one. To be drawn before them.
    pub fn mark(&mut self, id: Id, room: Rect) {
        let round = self.px(6.0);
        if let Some(mark) = self.motion.mark(id, room, Along::Column) {
            self.canvas.rect(mark, round, colour(palette::CHOSEN, 1.0));
        }
    }

    /// A lamp, burning or not: `lit` from 0 to 1. Only a burning one shines.
    pub fn lamp(&mut self, centre: Vec2, radius: f32, code: u32, lit: f32) {
        if self.canvas.has_halo() {
            // over the picture it needs a rim as the letters do
            let rim = radius + self.px(1.5).max(1.0);
            self.canvas
                .disc(centre, rim, Vec4::new(0.0, 0.004, 0.01, 0.6 * lit));
        }
        if lit > 0.02 {
            let glow = Rect {
                min: centre - radius,
                max: centre + radius,
            };
            self.canvas
                .shadow(glow, radius, radius * 1.1, colour(code, 0.6 * lit));
        }
        self.canvas
            .disc(centre, radius, theme::between(glass::DARK, code, lit));
    }

    /// Whether a lamp which blinks burns now: once a second, as on the line. For who wants less movement it burns on.
    pub fn blink(&self) -> bool {
        self.motion.is_still() || self.time.fract() < 0.5
    }
}

#[cfg(test)]
mod tests;
