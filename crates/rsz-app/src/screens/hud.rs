// SPDX-License-Identifier: MPL-2.0
//! What lies over the picture while one plays, small and at its edges: in the lower right corner what a driver goes by, in the upper right
//! one the time and the next stop, in the upper left one what a beginner is to do; at the top in the middle a word which goes away by
//! itself, and at a thing in the picture the key for it. The window stays free: `docs/DESIGN.md` says how much all of it may cover.

use rsz_core::glam::{Vec2, Vec4};
use rsz_launcher_core::text::Message;

use crate::play::Seen;
use crate::screens::aid::MARGIN;
use crate::screens::levers::Moved;
use crate::screens::panels::Panels;
use crate::screens::{Menu, aid, page, steps, timetable};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::motion::MOVE;
use crate::ui::{Id, Role, Ui, palette};
use crate::world::running::facts::Facts;
use crate::world::scene::{DrivingScene, Looked, Usable};

/// Seconds a word stays at least,
const TOAST: f64 = 4.0;
/// and for each letter: as long as one reads.
const LETTER: f64 = 0.075;
/// So many wait at most until those before them are gone.
const WAIT: usize = 5;
/// The widest row of words, and the least room for them beside the columns, pixels at a scale of 1.
const WIDEST: f32 = 560.0;
const LEAST: f32 = 300.0;
/// What stands at an edge goes no further into the picture than this share of its width: the middle is for the line.
const EDGE: f32 = 0.2;
/// The name of the duty is there for so long at the beginning of a drive, seconds.
pub const DUTY: f64 = 6.0;

/// A word to the player.
#[derive(Clone, Debug)]
struct Toast {
    text: Message,
    left: f64,
}

/// The word which is shown now, and those which wait for it to go.
#[derive(Clone, Debug, Default)]
pub struct Toasts(Vec<Toast>);

impl Toasts {
    /// Adds a word. The same one again only stays longer.
    pub fn say(&mut self, text: Message) {
        let letters = text.pl.chars().count().max(text.en.chars().count());
        let left = TOAST.max(1.0 + letters as f64 * LETTER);
        if let Some(same) = self.0.iter_mut().find(|toast| toast.text == text) {
            same.left = left;
            return;
        }
        self.0.push(Toast { text, left });
        if self.0.len() > WAIT + 1 {
            // the one which is read now stays, and the oldest of the others is no news any more
            self.0.remove(1);
        }
    }

    /// Adds something which is spoken.
    pub fn caption(&mut self, text: String) {
        self.say(Message::plain(text));
    }

    /// Lets time pass.
    pub fn pass(&mut self, seconds: f64) {
        if let Some(first) = self.0.first_mut() {
            first.left -= seconds;
            if first.left <= 0.0 {
                self.0.remove(0);
            }
        }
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
    /// What can be used now, with the keys for it.
    pub usable: Option<(Use, String)>,
    /// The middle of the picture is marked: one looks for something with it.
    pub dot: bool,
    /// What is looked at.
    pub looked: Option<&'h Looked>,
    /// A control has its words beside the middle of the picture.
    pub marks: bool,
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
    /// The step ticked off.
    pub steps: &'h steps::State,
    /// What to do next, if the player wants to be told.
    pub shown: Option<steps::Shown<'h>>,
    /// The player rides in a vehicle, driving it or not.
    pub aboard: bool,
    /// The key for the doors and the signal to go, for who may work them now.
    pub conducts: Option<String>,
    /// The second of the world the picture shows.
    pub moment: f64,
    /// The control which does it in the picture.
    pub mark: Option<Seen>,
    /// The handle which was moved last.
    pub moved: &'h Moved,
    /// The name of the duty and what there is to say of it, as long as they are shown, with the seconds left.
    pub duty: Option<(&'h str, &'h str, f64)>,
    /// The second of the day.
    pub now: f64,
    /// A window or a board which is open over them.
    pub covered: Option<Menu>,
}

/// Draws it. Returns the room it leaves, for [`words`] and for a window.
pub fn show(ui: &mut Ui, hud: &Hud<'_>) -> Free {
    let whole = ui.canvas.whole();
    let centre = whole.centre();
    ui.over_picture();
    if hud.dot {
        ui.canvas.disc(centre, ui.px(3.4), Vec4::new(0.0, 0.0, 0.0, 0.45));
        ui.canvas.disc(centre, ui.px(2.0), colour(palette::INK, 0.9));
    }
    if let Some(mark) = hud.panel.mark
        && let Some(name) = hud.panel.shown.as_ref().and_then(|shown| shown.now.marked())
    {
        match mark {
            Seen::At(at) => steps::ring(ui, at * whole.max, &name),
            Seen::Towards(way) => steps::arrow(ui, way, &name),
        }
    }
    let free = panels(ui, &hud.panel);
    if let Some((usable, key)) = &hud.usable {
        let text = ui.tr(match usable {
            Use::Thing(Usable::Seat) => "use.sit",
            Use::Thing(Usable::StandUp) => "use.stand",
            Use::Thing(Usable::Door { open: true }) => "use.close",
            Use::Thing(Usable::Door { open: false }) => "use.open",
            Use::Vehicle => "use.vehicle",
        });
        // below the mark there are the words of a control
        let down = if hud.marks { -34.0 } else { 14.0 };
        let at = centre + Vec2::new(ui.px(22.0), ui.px(down));
        with_key(ui, at, key, &text);
    }
    if let Some(looked) = hud.looked {
        named(ui, looked);
    }
    numbers(ui, &hud.numbers, free.under);
    ui.on_ground();
    free
}

/// A key with what it does, its left top corner at a place in the picture.
fn with_key(ui: &mut Ui, at: Vec2, key: &str, text: &str) {
    let gap = ui.px(8.0);
    let high = ui.px(24.0);
    let taken = ui.key_width(key) + gap;
    let width = taken + ui.width(Role::CONTROL, text) + 1.0;
    let mut row = Rect::new(at.x, at.y, width, high);
    let part = ui.motion.appeared(Id::of(("with key", text)), MOVE);
    ui.key_by(row.min, key, part);
    row.cut_left(taken);
    ui.write_in(row, Role::CONTROL, colour(palette::INK, part), Align::Left, text);
}

/// The name of what is looked at and what there is to say of it, over the lower edge.
fn named(ui: &mut Ui, looked: &Looked) {
    let whole = ui.canvas.whole();
    let name = ui.say(&looked.name).to_owned();
    let facts: Vec<String> = looked.facts.iter().map(|fact| ui.say(fact).to_owned()).collect();
    let widths = facts.iter().map(|fact| ui.width(Role::NOTE.strong(), fact));
    let width = widths.fold(ui.width(Role::HEADING, &name), f32::max);
    let high = ui.px(Role::HEADING.line + Role::NOTE.line * facts.len() as f32);
    let top = whole.max.y - ui.px(MARGIN) - high;
    let mut room = Rect::new(whole.centre().x - width * 0.5, top, width, high);
    let part = ui.motion.appeared(Id::of(("named", &name)), MOVE);
    let row = room.cut_top(ui.px(Role::HEADING.line));
    let ink = colour(palette::INK, part);
    // measured already: the last pixel mustn't cost a letter
    ui.write_in(row.shrunk(-1.0), Role::HEADING, ink, Align::Centre, &name);
    for fact in &facts {
        let row = room.cut_top(ui.px(Role::NOTE.line));
        ui.write_in(row.shrunk(-1.0), Role::NOTE.strong(), ink, Align::Centre, fact);
    }
}

/// The times of the frames, for who looks for what costs them.
fn numbers(ui: &mut Ui, lines: &[String], top: f32) {
    if lines.is_empty() {
        return;
    }
    let role = Role {
        size: Role::NOTE.size,
        line: Role::NOTE.line,
        ..Role::DATA
    };
    let right = ui.canvas.whole().max.x - ui.px(MARGIN);
    let width = lines.iter().map(|line| ui.width(role, line)).fold(0.0, f32::max);
    let high = ui.px(role.line) * lines.len() as f32;
    let mut room = Rect::new(right - width, top, width, high);
    for line in lines {
        let row = room.cut_top(ui.px(role.line));
        ui.write(row.shrunk(-1.0), role, palette::INK, Align::Right, line);
    }
}

/// Where what lies at the edges leaves room.
#[derive(Clone, Copy, Debug)]
pub struct Free {
    /// Between the corners at the top of the picture, from left to right.
    top: [f32; 2],
    /// From here on to the right the words have room under the corners.
    left: f32,
    /// Under what stands at the top at the right.
    under: f32,
    /// Where the notes of a session begin: their right end and their top.
    pub notes: Vec2,
    /// Over what stands in the lower right corner, or in the lower left one on the map.
    pub foot: f32,
}

impl Free {
    /// Nothing is there.
    pub fn all(ui: &Ui) -> Self {
        let whole = ui.canvas.whole();
        Self {
            top: [whole.min.x, whole.max.x],
            left: whole.min.x,
            under: ui.px(MARGIN),
            notes: Vec2::new(whole.max.x - ui.px(MARGIN), ui.px(MARGIN)),
            foot: whole.max.y,
        }
    }
}

/// How wide what stands at the left and the right edge may be, pixels.
pub fn column(ui: &Ui) -> f32 {
    let wide = ui.canvas.whole().width() * EDGE - ui.px(MARGIN);
    wide.clamp(ui.px(200.0), ui.px(340.0)).floor()
}

/// What belongs to a drive. What a window or a page covers isn't drawn, and what stays stands beside it.
fn panels(ui: &mut Ui, panel: &Panel<'_>) -> Free {
    let whole = ui.canvas.whole();
    let margin = ui.px(MARGIN);
    let column = column(ui);
    let mut free = Free::all(ui);
    let is_map = panel.covered == Some(Menu::Map);
    let is_at_right = panel.covered.is_some_and(|menu| menu.is_window() && !is_map);
    let is_at_left = panel
        .covered
        .is_some_and(|menu| !menu.is_window() && menu != Menu::Chat);
    if is_map {
        // the map leaves the foot of its left column to what a driver goes by
        ui.on_ground();
        ui.canvas.rect(whole, 0.0, colour(palette::GROUND, 1.0));
    }
    if let Some(driving) = panel.driving {
        let shown = aid::Shown {
            panels: panel.panels,
            driving,
            facts: panel.facts,
            moment: panel.moment,
            moved: panel.moved,
            right: if is_map {
                margin + ui.px(aid::WIDTH)
            } else {
                whole.max.x - margin
            },
        };
        free.foot = aid::show(ui, &shown).unwrap_or(free.foot);
    }
    let service = panel.facts.service.as_deref();
    if !is_map && !is_at_right && panel.aboard {
        let lowest = free.foot.min(whole.max.y - margin) - ui.px(12.0);
        let amount = panel.panels.timetable;
        if let Some(rect) = timetable::show(ui, amount, service, panel.now, (margin, lowest), column) {
            free.top[1] = rect.min.x;
            free.under = rect.max.y + ui.px(16.0);
        }
        if let Some(key) = &panel.conducts {
            let text = ui.tr("conductor.title");
            let width = ui.key_width(key) + ui.px(9.0) + ui.width(Role::CONTROL, &text);
            let at = Vec2::new(whole.max.x - margin - width, free.under);
            with_key(ui, at, key, &text);
            free.under += ui.px(36.0);
        }
    }
    if is_map {
        // under what the map has at its top
        free.top = [0.0; 2];
        free.left = margin + ui.px(aid::WIDTH);
        free.under = ui.px(84.0);
    } else if is_at_left {
        free.left = page::right_edge(ui);
        free.top[0] = free.left;
    } else {
        let mut top = margin;
        if let Some((name, line, left)) = panel.duty {
            top = duty(ui, name, line, left, top);
        }
        if let Some(shown) = &panel.shown {
            top = steps::show(ui, panel.steps, shown, top, column);
        }
        if top > margin {
            free.top[0] = margin + column;
        }
    }
    if is_at_right {
        free.top[1] = whole.max.x - margin - ui.px(page::WINDOW);
        free.notes.x = free.top[1] - ui.px(20.0);
    }
    free.notes.y = free.under;
    free
}

/// What is driven today, at the beginning of a drive. Returns where the next thing under it goes.
fn duty(ui: &mut Ui, name: &str, line: &str, left: f64, top: f32) -> f32 {
    let part = ui.motion.appeared(Id::of("duty"), MOVE);
    let part = part.min((left / 0.4).clamp(0.0, 1.0) as f32);
    let width = ui.canvas.whole().width() * 0.5;
    let mut room = Rect::new(ui.px(MARGIN), top, width, 1e5);
    ui.words_in(&mut room, Role::HEADING, colour(palette::INK, part), name);
    if !line.is_empty() {
        ui.words_in(&mut room, Role::CONTROL, colour(palette::INK, part), line);
    }
    room.min.y + ui.px(16.0)
}

/// The word to the player, over everything else, at the top in the middle: one at a time.
pub fn words(ui: &mut Ui, toasts: &Toasts, free: &Free) {
    let Some(toast) = toasts.0.first() else { return };
    let whole = ui.canvas.whole();
    let gap = ui.px(28.0);
    let (from, to) = (free.top[0] + gap, free.top[1] - gap);
    let half = ui.px(WIDEST * 0.5);
    // in the middle of the picture as far as the corners let it be, else under them
    let (centre, widest, top) = if to - from >= ui.px(LEAST) {
        let half = half.min((to - from) * 0.5);
        let centre = whole.centre().x.clamp(from + half, to - half);
        (centre, half * 2.0, ui.px(MARGIN))
    } else {
        let (from, to) = (free.left + gap, whole.max.x - gap);
        let widest = (half * 2.0).min(to - from);
        ((from + to) * 0.5, widest, free.under.max(ui.px(MARGIN)))
    };
    let role = Role::CONTROL.strong();
    let (size, line) = (ui.px(role.size), ui.px(role.line));
    let text = ui.say(&toast.text).to_owned();
    let rows = ui.canvas.fonts.wrap(&text, size, role.face, widest);
    let came = ui.motion.appeared(Id::of(("said", &text)), MOVE);
    let part = came.min((toast.left / f64::from(MOVE)).clamp(0.0, 1.0) as f32);
    ui.over_picture();
    let mut room = Rect::new(centre - widest * 0.5, top, widest, line * rows.len() as f32);
    for row in &rows {
        let place = room.cut_top(line);
        // measured already: the last pixel mustn't cost a letter
        ui.write_in(
            place.shrunk(-1.0),
            role,
            colour(palette::INK, part),
            Align::Centre,
            row,
        );
    }
    ui.on_ground();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::game::scale_for;
    use crate::screens::panels::Amount;
    use crate::text::plain;
    use crate::world::running::facts::ahead::{AheadFacts, Lamps, Signal, Step};
    use crate::world::running::facts::aid::AidFacts;
    use rsz_launcher_core::text::Language;

    #[test]
    fn one_word_is_shown_at_a_time_and_the_others_wait() {
        let mut toasts = Toasts::default();
        toasts.say(plain("a"));
        toasts.pass(3.0);
        toasts.say(plain("a"));
        assert_eq!(toasts.0.len(), 1);
        toasts.pass(3.0);
        assert!(!toasts.is_empty());
        toasts.pass(1.5);
        assert!(toasts.is_empty());
        for number in 0..20 {
            toasts.say(plain(number.to_string()));
        }
        assert_eq!(toasts.0.len(), WAIT + 1);
        assert_eq!(toasts.0[0].text.en, "0", "it is being read");
        // the next one has all of its time once it is there
        toasts.pass(4.1);
        assert_eq!((toasts.0[0].text.en.as_str(), toasts.0[0].left), ("15", TOAST));
    }

    #[test]
    fn what_is_spoken_stays_as_long_as_one_reads_it() {
        let mut toasts = Toasts::default();
        toasts.caption("a".repeat(200));
        toasts.pass(14.0);
        assert!(!toasts.is_empty());
    }

    fn driving() -> (DrivingScene, Facts) {
        let driving = DrivingScene {
            speed: 43.0,
            limit: Some(60.0),
            next: Some((40.0, 1200.0)),
            brake_positions: Some([-1.0, 6.0, 0.0]),
            ..DrivingScene::default()
        };
        let ahead = AheadFacts {
            reach: 4000.0,
            limits: vec![
                Step {
                    at: 0.0,
                    speed: Some(60.0),
                },
                Step {
                    at: 1200.0,
                    speed: Some(40.0),
                },
            ],
            signals: vec![Signal {
                at: 700.0,
                lamps: Lamps::of("SetVelocity", [60.0, 40.0]).expect("it shows something"),
            }],
            ..AheadFacts::default()
        };
        let facts = Facts {
            aid: Some(Arc::new(AidFacts::default())),
            ahead: Some(Arc::new(ahead)),
            service: Some(Arc::new(timetable::example())),
            ..Facts::default()
        };
        (driving, facts)
    }

    /// The share of the picture which is covered, and what of it lies in the window: in the middle over the lower fifth.
    fn covered(size: Vec2, panels: &Panels) -> (f32, Vec<Rect>) {
        let (driving, facts) = driving();
        let mut ui = Ui::default();
        ui.set_look(Language::Polish, scale_for(size, 1.0), 0.65);
        ui.begin(size, Default::default(), 0.0);
        ui.motion.arrive();
        let steps = steps::State::default();
        let hud = Hud {
            usable: None,
            dot: false,
            looked: None,
            marks: false,
            numbers: Vec::new(),
            panel: Panel {
                panels,
                driving: Some(&driving),
                facts: &facts,
                steps: &steps,
                shown: None,
                aboard: true,
                conducts: None,
                moment: 0.0,
                mark: None,
                moved: &Moved::default(),
                duty: None,
                now: 36_420.0,
                covered: None,
            },
        };
        show(&mut ui, &hud);
        assert!(ui.canvas.cut.is_empty(), "{:?}", ui.canvas.cut);
        // counted on squares of four pixels, so that what lies over something else isn't counted twice
        let cells = (size / 4.0).ceil().as_uvec2();
        let mut taken = vec![false; (cells.x * cells.y) as usize];
        let window = Rect {
            min: Vec2::new(size.x * 0.2, 0.0),
            max: Vec2::new(size.x * 0.8, size.y * 0.8),
        };
        let mut inside = Vec::new();
        for rect in ui.canvas.drawn() {
            let common = rect.common(&window);
            if common.width() > 0.0 && common.height() > 0.0 {
                inside.push(rect);
            }
            let from = (rect.min / 4.0).floor().max(Vec2::ZERO).as_uvec2();
            let to = (rect.max / 4.0).ceil().max(Vec2::ZERO).as_uvec2().min(cells);
            for y in from.y..to.y {
                for x in from.x..to.x {
                    taken[(y * cells.x + x) as usize] = true;
                }
            }
        }
        let count = taken.iter().filter(|taken| **taken).count();
        assert!(count > 100, "something is drawn");
        (count as f32 / taken.len() as f32, inside)
    }

    #[test]
    fn at_rest_the_window_stays_free() {
        for size in [[1920.0, 1080.0], [1280.0, 720.0]].map(Vec2::from) {
            let (share, inside) = covered(size, &Panels::default());
            assert!(share < 0.05, "{share} of {size}");
            assert!(inside.is_empty(), "{size}: {inside:?}");
            // the whole timetable is no rest, so the measure sees it
            let open = Panels {
                timetable: Amount::Full,
                ..Panels::default()
            };
            assert!(covered(size, &open).0 > share);
        }
    }
}
