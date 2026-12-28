// SPDX-License-Identifier: MPL-2.0
//! What is said in writing. A new line lies over the picture for a while and goes; whoever writes sees all that was said.

use rsz_launcher_core::text::Language;
use rsz_net::message::ChatScope;
use rsz_net::roles::Permission;

use super::{ChatLine, SessionScene};
use crate::screens::Ask;
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::motion::MOVE;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, Role as Letters, Ui, palette};

/// A line stays over the picture so long, and is going for the last of it \[s\].
const STAYS: f64 = 9.0;
const GOES: f64 = 1.0;
/// So many lines are shown there.
const LINES: usize = 5;
/// The longest line somebody may write.
const LONGEST: usize = 200;
/// The letters of all lines, and what is between two of them.
const LETTERS: Letters = Letters::CONTROL;
const BETWEEN: f32 = 4.0;
/// Between what was said and the ground for writing.
const OVER_GROUND: f32 = 14.0;
/// To whom one can write.
const SCOPES: [ChatScope; 4] = [
    ChatScope::Everybody,
    ChatScope::Near,
    ChatScope::Crew,
    ChatScope::Radio,
];

/// What the chat remembers.
#[derive(Clone, Debug, Default)]
pub struct State {
    /// What is being written, and to whom.
    line: String,
    scope: usize,
    /// The number of the last line which came.
    heard: u64,
    /// The lines which came a short while ago, by their numbers, and when \[s of the interface\].
    fresh: Vec<(u64, f64)>,
    /// How far the player has gone back through what was said, pixels.
    back: f32,
    /// The lines as they are broken into rows, and for which language, width and size of the letters.
    broken: Vec<Broken>,
    broken_for: Option<(Language, f32, f32)>,
}

/// A line broken into rows.
#[derive(Clone, Debug)]
struct Broken {
    number: u64,
    rows: Vec<String>,
    code: u32,
}

impl State {
    /// Notes which lines are new, and forgets those which were there for long enough.
    fn hear(&mut self, chat: &[ChatLine], now: f64) {
        let new = chat.iter().filter(|line| line.number > self.heard);
        self.fresh.extend(new.map(|line| (line.number, now)));
        self.heard = chat.last().map_or(self.heard, |line| line.number.max(self.heard));
        self.fresh.retain(|(_, since)| now - since < STAYS);
    }

    /// How clearly a line is seen while nobody writes, 0 to 1.
    fn opacity(&self, number: u64, now: f64) -> f32 {
        let since = self.fresh.iter().find(|(fresh, _)| *fresh == number);
        since.map_or(0.0, |(_, since)| {
            ((STAYS - (now - since)) / GOES).clamp(0.0, 1.0) as f32
        })
    }

    /// Breaks the lines into rows which weren't yet. Returns how high those are which came, pixels.
    fn break_up(&mut self, ui: &Ui, chat: &[ChatLine], width: f32) -> f32 {
        let size = ui.px(LETTERS.size);
        let wanted = Some((ui.language(), width, size));
        if self.broken_for != wanted {
            self.broken_for = wanted;
            self.broken.clear();
        }
        let first = chat.first().map_or(u64::MAX, |line| line.number);
        self.broken.retain(|line| line.number >= first);
        let last = self.broken.last().map(|line| line.number);
        let mut came = 0.0;
        for line in chat.iter().filter(|line| Some(line.number) > last) {
            let (words, code) = line_of(ui, line);
            let line = Broken {
                number: line.number,
                rows: ui.canvas.fonts.wrap(&words, size, LETTERS.face, width),
                code,
            };
            if last.is_some() {
                came += line.height(ui);
            }
            self.broken.push(line);
        }
        came
    }
}

impl Broken {
    /// How high it is with what is between it and the next, pixels.
    fn height(&self, ui: &Ui) -> f32 {
        ui.px(LETTERS.line) * self.rows.len() as f32 + ui.px(BETWEEN)
    }
}

fn scope_key(scope: ChatScope) -> &'static str {
    match scope {
        ChatScope::Everybody => "session.chat.all",
        ChatScope::Near => "session.chat.near",
        ChatScope::Crew => "session.chat.crew",
        ChatScope::Radio => "session.chat.radio",
    }
}

/// How a line reads.
fn line_of(ui: &Ui, line: &ChatLine) -> (String, u32) {
    let words = ui.say(&line.text);
    match &line.from {
        None => (words.to_owned(), palette::SOFT),
        Some((_, name)) if line.scope == ChatScope::Everybody => (format!("{name}: {words}"), palette::INK),
        Some((_, name)) => (
            format!("{name} ({}): {words}", ui.tr(scope_key(line.scope))),
            palette::INK,
        ),
    }
}

/// Lines, the last one at the foot of the room or `back` pixels under it. A row fades where it leaves the room.
fn lines(ui: &mut Ui, room: Rect, shown: &[(&Broken, f32)], back: f32) {
    let (high, under) = (ui.px(LETTERS.line), ui.px(OVER_GROUND));
    let mut foot = room.max.y + back;
    ui.over_picture();
    for (line, opacity) in shown.iter().rev() {
        let top = foot - high * line.rows.len() as f32;
        for (number, row) in line.rows.iter().enumerate() {
            let place = Rect::new(room.min.x, top + high * number as f32, room.width(), high);
            let inside =
                (1.0 - (room.min.y - place.min.y) / high).min(1.0 - (place.max.y - room.max.y) / under);
            let seen = opacity * inside.clamp(0.0, 1.0);
            if seen > 0.0 {
                ui.write_in(place, LETTERS, colour(line.code, seen), Align::Left, row);
            }
        }
        foot = top - ui.px(BETWEEN);
        if foot < room.min.y - high {
            break;
        }
    }
    ui.on_ground();
}

/// In the lower left corner, across from what a driver goes by, at most so high.
fn room(ui: &Ui, high: f32) -> Rect {
    let whole = ui.canvas.whole();
    let margin = ui.px(crate::screens::aid::MARGIN);
    let width = ui.px(380.0).min(whole.width() - margin * 2.0);
    let height = ui.px(high).min(whole.height() * 0.6);
    Rect::new(whole.min.x + margin, whole.max.y - margin - height, width, height)
}

/// The same without what the bar beside the lines takes.
fn beside_bar(ui: &Ui, mut room: Rect) -> Rect {
    room.max.x -= ui.px(12.0);
    room
}

/// The lines which came a short while ago, over the picture. Whoever `writes` sees them in the window for it.
pub fn fresh(ui: &mut Ui, state: &mut State, scene: &SessionScene, writes: bool) {
    let now = ui.time();
    state.hear(&scene.chat, now);
    if writes {
        return;
    }
    state.back = 0.0;
    if state.fresh.is_empty() {
        return;
    }
    let room = room(ui, 380.0);
    let room = beside_bar(ui, room);
    state.break_up(ui, &scene.chat, room.width());
    let shown: Vec<(&Broken, f32)> = state
        .broken
        .iter()
        .map(|line| (line, state.opacity(line.number, now)))
        .filter(|(_, opacity)| *opacity > 0.0)
        .collect();
    let first = shown.len().saturating_sub(LINES);
    lines(ui, room, &shown[first..], 0.0);
}

/// All that was said, from the last line back as far as the player goes with the wheel or the keys.
fn all(ui: &mut Ui, state: &mut State, scene: &SessionScene, whole: Rect) {
    let room = beside_bar(ui, whole);
    let came = state.break_up(ui, &scene.chat, room.width());
    if state.back > 0.0 {
        // what is read stays where it is
        state.back += came;
    }
    state.back += ui.take_wheel() * ui.px(60.0);
    for (key, by) in [(NavKey::PageUp, 0.9), (NavKey::PageDown, -0.9)] {
        while ui.take_key(key) {
            state.back += room.height() * by;
        }
    }
    let height: f32 = state.broken.iter().map(|line| line.height(ui)).sum();
    let most = (height - ui.px(BETWEEN) - room.height()).max(0.0);
    state.back = state.back.clamp(0.0, most);
    // with another line it is another way: it mustn't glide for what came
    let way = Id::of(("chat back", state.broken.last().map_or(0, |line| line.number)));
    let back = ui.motion.to(way, state.back, MOVE).clamp(0.0, most).round();
    let shown: Vec<(&Broken, f32)> = state.broken.iter().map(|line| (line, 1.0)).collect();
    lines(ui, room, &shown, back);
    if most > 0.0 {
        let width = ui.px(4.0);
        let length = (room.height() * room.height() / height).max(ui.px(24.0));
        let top = room.min.y + (room.height() - length) * (1.0 - back / most);
        let mark = Rect::new(whole.max.x - width, top, width, length);
        ui.canvas.rect(mark, width * 0.5, colour(palette::QUIET, 0.55));
    }
}

/// The line for writing to the others, with what was said before.
pub fn chat(ui: &mut Ui, state: &mut State, scene: &SessionScene) -> Option<Ask> {
    let mut room = room(ui, 560.0);
    let ground = room.cut_bottom(ui.px(ROW * 2.0 + 6.0 + 24.0));
    room.cut_bottom(ui.px(OVER_GROUND));
    ui.floating(ground);
    let mut inner = ground.shrunk(ui.px(12.0));
    let to = inner.cut_top(ui.px(ROW));
    inner.cut_top(ui.px(6.0));
    let mut row = inner;
    all(ui, state, scene, room);
    let names = SCOPES.map(|scope| ui.tr(scope_key(scope)));
    let name = ui.tr("session.chat.to");
    ui.choice(
        Id::of("session.chat.to"),
        to,
        &name,
        &mut state.scope,
        &names.each_ref().map(String::as_str),
    );
    if !scene.may(Permission::Chat) {
        let words = ui.tr("session.chat.not_allowed");
        row.cut_left(ui.px(12.0));
        ui.write(row, Letters::CONTROL, palette::SOFT, Align::Left, &words);
        return ui.take_key(NavKey::Escape).then_some(Ask::Back);
    }
    let words = ui.tr("session.chat.send");
    let send = row.cut_right(ui.button_width(&words));
    row.cut_right(ui.px(8.0));
    let field = Id::of("session.chat.line");
    if !ui.has_focus() {
        ui.focus(field);
    }
    // before the field, which keeps every key to itself
    let done = ui.take_enter(field) || ui.take_key(NavKey::Enter);
    let leaves = ui.take_key(NavKey::Escape);
    let hint = ui.tr("session.chat.hint");
    ui.text_field(field, row, &hint, &mut state.line, LONGEST);
    let sends = ui.button(Id::of("session.chat.send"), send, &words, Look::Main) || done;
    if leaves {
        return Some(Ask::Back);
    }
    if !sends {
        return None;
    }
    let line = std::mem::take(&mut state.line);
    if line.trim().is_empty() {
        return Some(Ask::Back);
    }
    Some(Ask::Say(
        SCOPES[state.scope.min(SCOPES.len() - 1)],
        line.trim().to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    use crate::ui::UiInput;
    use rsz_core::PlayerId;
    use rsz_core::glam::Vec2;
    use rsz_launcher_core::text::Message;
    use rsz_net::roles::Permissions;

    const SIZE: Vec2 = Vec2::new(1920.0, 1080.0);
    const FRAME: f64 = 0.1;

    fn ui() -> Ui {
        let mut ui = Ui::default();
        ui.set_look(Language::Polish, 1.0, 0.65);
        ui
    }

    fn scene(count: u64) -> SessionScene {
        let mut scene = SessionScene {
            permissions: Permissions::ALL,
            ..SessionScene::default()
        };
        for number in 1..=count {
            say(&mut scene, number);
        }
        scene
    }

    fn say(scene: &mut SessionScene, number: u64) {
        Arc::make_mut(&mut scene.chat).push(ChatLine {
            number,
            from: Some((PlayerId(1), "Ann".into())),
            scope: ChatScope::Everybody,
            text: Message::plain(format!("line {number}")),
        });
    }

    /// The numbers of the lines which are seen while nobody writes, after so many seconds of pictures.
    fn seen(ui: &mut Ui, state: &mut State, scene: &SessionScene, seconds: f64) -> Vec<u64> {
        let mut drawn = 0;
        for _ in 0..(seconds / FRAME).round() as usize {
            ui.begin(SIZE, UiInput::default(), FRAME);
            fresh(ui, state, scene, false);
            drawn = ui.canvas.quads.len();
            ui.end();
        }
        let now = ui.time();
        let clear = |line: &&ChatLine| state.opacity(line.number, now) > 0.0;
        let seen: Vec<u64> = scene.chat.iter().filter(clear).map(|line| line.number).collect();
        assert_eq!(drawn > 0, !seen.is_empty(), "the picture shows {seen:?}");
        seen
    }

    /// One picture of the window for writing.
    fn write(ui: &mut Ui, state: &mut State, scene: &SessionScene, input: UiInput) -> Option<Ask> {
        ui.begin(SIZE, input, FRAME);
        fresh(ui, state, scene, true);
        let asked = chat(ui, state, scene);
        ui.end();
        asked
    }

    #[test]
    fn a_line_goes_after_a_while_and_stays_away() {
        let (mut ui, mut state, mut scene) = (ui(), State::default(), scene(3));
        assert_eq!(seen(&mut ui, &mut state, &scene, 1.0), [1, 2, 3]);
        assert_eq!(seen(&mut ui, &mut state, &scene, STAYS), [0; 0]);
        // for good, and not until the next picture
        assert_eq!(seen(&mut ui, &mut state, &scene, STAYS * 2.0), [0; 0]);
        // and a new line comes alone, without the old ones
        say(&mut scene, 4);
        assert_eq!(seen(&mut ui, &mut state, &scene, 1.0), [4]);
        assert_eq!(seen(&mut ui, &mut state, &scene, STAYS), [0; 0]);
    }

    #[test]
    fn each_line_has_its_own_time_and_fades_at_the_end_of_it() {
        let (mut ui, mut state, mut scene) = (ui(), State::default(), scene(1));
        seen(&mut ui, &mut state, &scene, STAYS - 0.4);
        say(&mut scene, 2);
        assert_eq!(seen(&mut ui, &mut state, &scene, 0.1), [1, 2]);
        let now = ui.time();
        assert!((0.1..0.7).contains(&state.opacity(1, now)));
        assert!((state.opacity(2, now) - 1.0).abs() < 1e-6);
        assert_eq!(seen(&mut ui, &mut state, &scene, 1.0), [2]);
    }

    #[test]
    fn whoever_writes_sees_all_that_was_said_however_long_ago() {
        let (mut ui, mut state, scene) = (ui(), State::default(), scene(100));
        assert_eq!(seen(&mut ui, &mut state, &scene, STAYS + 1.0), [0; 0]);
        write(&mut ui, &mut state, &scene, UiInput::default());
        assert_eq!(state.broken.len(), 100);
        let quads = ui.canvas.quads.len();
        assert!(quads > 100, "the last lines are there: {quads}");
        // the wheel goes back to the first line and no further
        let wheel = |notches: f32| UiInput {
            wheel: notches,
            ..UiInput::default()
        };
        write(&mut ui, &mut state, &scene, wheel(1.0));
        assert_eq!(state.back, 60.0);
        write(&mut ui, &mut state, &scene, wheel(1e4));
        let most = state.back;
        let height: f32 = state.broken.iter().map(|line| line.height(&ui)).sum();
        assert!(most > 60.0 && most < height, "{most} of {height}");
        write(&mut ui, &mut state, &scene, wheel(1.0));
        assert_eq!(state.back, most);
        // the keys go on from there
        let down = UiInput {
            keys: vec![NavKey::PageDown],
            ..UiInput::default()
        };
        write(&mut ui, &mut state, &scene, down);
        assert!(state.back < most);
        write(&mut ui, &mut state, &scene, wheel(-1e4));
        assert_eq!(state.back, 0.0);
        // out of the window nothing of it stays, and it begins at the last line again
        write(&mut ui, &mut state, &scene, wheel(3.0));
        assert_eq!(seen(&mut ui, &mut state, &scene, 0.1), [0; 0]);
        assert_eq!(state.back, 0.0);
    }

    #[test]
    fn what_is_read_stays_where_it_is_when_a_line_comes() {
        let (mut ui, mut state, mut scene) = (ui(), State::default(), scene(100));
        write(&mut ui, &mut state, &scene, UiInput::default());
        say(&mut scene, 101);
        write(&mut ui, &mut state, &scene, UiInput::default());
        assert_eq!(state.back, 0.0, "at the end the new line is seen");
        let up = UiInput {
            wheel: 5.0,
            ..UiInput::default()
        };
        write(&mut ui, &mut state, &scene, up);
        let before = state.back;
        say(&mut scene, 102);
        write(&mut ui, &mut state, &scene, UiInput::default());
        let line = state.broken.last().map(|line| line.height(&ui));
        assert_eq!(Some(state.back - before), line);
    }

    #[test]
    fn a_line_is_sent_and_an_empty_one_closes_the_window() {
        let (mut ui, mut state, scene) = (ui(), State::default(), scene(1));
        write(&mut ui, &mut state, &scene, UiInput::default());
        let typed = UiInput {
            typed: "cześć".into(),
            ..UiInput::default()
        };
        assert_eq!(write(&mut ui, &mut state, &scene, typed), None);
        let done = UiInput {
            keys: vec![NavKey::Enter],
            ..UiInput::default()
        };
        let said = write(&mut ui, &mut state, &scene, done.clone());
        assert_eq!(said, Some(Ask::Say(ChatScope::Everybody, "cześć".into())));
        assert_eq!(write(&mut ui, &mut state, &scene, done), Some(Ask::Back));
    }
}
