// SPDX-License-Identifier: MPL-2.0
//! The kit the interface is made of: panels, buttons, switches, sliders, lists and lines to write in. It is drawn anew for every
//! picture: a function says what there is, and gets back what the player did to it.
//!
//! Everything works with the keyboard alone: Tab and the arrows go from one thing to the next, Enter presses, left and right change
//! a value. What the keyboard is at has a frame.

pub mod canvas;
pub mod font;
pub mod paint;
pub mod widgets;

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use rsz_core::glam::{Vec2, Vec4};
use rsz_launcher_core::text::{Language, Message};

use canvas::{Align, Canvas, Rect, colour};
use font::Weight;

/// The colours: dusk at a station, as in the launcher. One accent, the yellow of the poster with departures.
pub mod palette {
    /// What panels lie on.
    pub const PAPER: u32 = 0x11_151a;
    /// A panel.
    pub const CARD: u32 = 0x1a_2029;
    /// Under the pointer.
    pub const RAISED: u32 = 0x25_2d38;
    /// Text.
    pub const INK: u32 = 0xf3_edde;
    /// Text which matters less.
    pub const FAINT: u32 = 0xb6_b2a7;
    /// Thin lines.
    pub const RULE: u32 = 0x33_3d49;
    /// The edge of what can be used.
    pub const EDGE: u32 = 0x75_818f;
    /// The enamel of signs.
    pub const SIGN: u32 = 0x15_2a41;
    /// "Go here".
    pub const ACCENT: u32 = 0xf4_c430;
    /// The accent under the pointer.
    pub const ACCENT_RAISED: u32 = 0xff_d75e;
    /// Text on the accent.
    pub const ON_ACCENT: u32 = 0x1a_1d21;
    /// A fault.
    pub const STOP: u32 = 0xff_8f80;
    /// A warning.
    pub const CAUTION: u32 = 0xff_b45c;
    /// All is well.
    pub const CLEAR: u32 = 0x83_d79c;
}

/// The size of plain text at a scale of 1, pixels.
pub const TEXT: f32 = 17.0;
/// Of titles.
pub const TITLE: f32 = 30.0;
/// Of small print.
pub const SMALL: f32 = 14.0;
/// The height of a row with something to use in it.
pub const ROW: f32 = 40.0;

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
    /// How dark the ground of the panels is, 0 to 1.
    ground: f32,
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
    scrolls: HashMap<Id, f32>,
    heights: HashMap<Id, f32>,
    carets: HashMap<Id, usize>,
    sounds: Vec<UiSound>,
    /// Seconds, for what blinks.
    time: f64,
    pressed_by_key: bool,
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            canvas: Canvas::default(),
            input: UiInput::default(),
            language: Language::Polish,
            scale: 1.0,
            ground: 0.65,
            focus: None,
            by_keyboard: false,
            held: None,
            hot: None,
            writes: [false; 2],
            panels: [Vec::new(), Vec::new()],
            spots: Vec::new(),
            last_spots: Vec::new(),
            scrolls: HashMap::new(),
            heights: HashMap::new(),
            carets: HashMap::new(),
            sounds: Vec::new(),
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
        self.go_by_keys();
    }

    /// Ends the picture.
    pub fn end(&mut self) {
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

    /// Whether the pointer is over a panel, so that a click isn't meant for the world.
    pub fn is_hot(&self) -> bool {
        self.hot.is_some() || self.held.is_some()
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

    /// The frame of what the keyboard is at.
    pub fn focus_frame(&mut self, rect: Rect, radius: f32) {
        let grow = self.px(3.0);
        let around = Rect {
            min: rect.min - grow,
            max: rect.max + grow,
        };
        let thickness = self.px(2.0);
        self.canvas
            .outline(around, radius + grow, thickness, colour(palette::ACCENT, 1.0));
    }

    /// The ground of numbers and words beside the picture, which are read and not worked.
    pub fn sheet(&mut self, rect: Rect) {
        let (radius, ground) = (self.px(8.0), self.ground);
        self.canvas
            .rect(rect, radius, colour(palette::PAPER, 0.58 + 0.38 * ground));
        self.canvas
            .outline(rect, radius, self.px(1.0).max(1.0), colour(palette::RULE, 0.55));
    }

    /// A panel over the picture. Returns the room inside of its edge.
    pub fn panel(&mut self, rect: Rect) -> Rect {
        self.panels[0].push(rect);
        let radius = self.px(10.0);
        let soft = self.px(18.0);
        let ground = self.ground;
        self.canvas
            .shadow(rect, radius, soft, Vec4::new(0.0, 0.0, 0.0, 0.35 + 0.25 * ground));
        // even the clearest ground leaves the text readable over a bright sky
        self.canvas
            .rect(rect, radius, colour(palette::PAPER, 0.64 + 0.34 * ground));
        self.canvas
            .outline(rect, radius, self.px(1.0).max(1.0), colour(palette::RULE, 0.9));
        rect.shrunk(self.px(20.0))
    }

    /// Covers the whole picture, for a menu.
    pub fn dim(&mut self, opacity: f32) {
        let whole = self.canvas.whole();
        self.canvas
            .rect(whole, 0.0, Vec4::new(0.02, 0.03, 0.045, opacity));
    }

    /// A row of text at the top of a room, which it cuts off.
    pub fn title(&mut self, room: &mut Rect, text: &str) {
        let size = self.px(TITLE);
        let row = room.cut_top(size * 1.3);
        self.canvas.text_in(
            row,
            size,
            Weight::Bold,
            colour(palette::INK, 1.0),
            Align::Left,
            text,
        );
        // a line under it, as on the signs at a platform
        let line = room.cut_top(self.px(3.0));
        let mark = Rect::new(line.min.x, line.min.y, self.px(56.0), line.height());
        self.canvas
            .rect(mark, line.height() * 0.5, colour(palette::ACCENT, 1.0));
        room.cut_top(self.px(16.0));
    }

    /// A row of plain text, cut off the top of a room.
    pub fn label(&mut self, room: &mut Rect, text: &str, code: u32) {
        let size = self.px(TEXT);
        let row = room.cut_top(size * 1.5);
        self.canvas
            .text_in(row, size, Weight::Regular, colour(code, 1.0), Align::Left, text);
    }

    /// Text over as many rows as it takes. Returns its height.
    pub fn paragraph(&mut self, room: &mut Rect, text: &str, size: f32, code: u32) -> f32 {
        let size = self.px(size);
        let rows = self.canvas.fonts.wrap(text, size, Weight::Regular, room.width());
        let line = self.canvas.fonts.line(size) * 1.1;
        let before = room.min.y;
        for row in rows {
            let place = Vec2::new(room.min.x, room.min.y + size * 0.95);
            self.canvas
                .text(place, size, Weight::Regular, colour(code, 1.0), Align::Left, &row);
            room.min.y += line;
        }
        room.min.y - before
    }
}

#[cfg(test)]
mod tests;
