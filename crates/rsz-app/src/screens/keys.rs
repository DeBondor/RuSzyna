// SPDX-License-Identifier: MPL-2.0
//! The keys, changed by pressing the new one. What they are and how they clash is the business of `rsz-input`.

use rsz_input::{Action, Answer, Context, InputConfig, KeyChange, KeyLayout, KeyMapper, KeyRow, Mapped};

use crate::screens::Ask;
use crate::text::{plain, say_with};
use crate::ui::canvas::{Align, Rect, colour};
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, Role, Ui, palette};

/// What the screen remembers while it is open.
pub struct State {
    mapper: KeyMapper,
    context: Context,
    /// The question about it is left.
    left_open: bool,
    /// The key which is taken, and by whom.
    taken: Option<(String, String)>,
    changed: bool,
}

fn language(ui: &Ui) -> rsz_input::Language {
    match ui.language() {
        rsz_launcher_core::text::Language::Polish => rsz_input::Language::Polish,
        rsz_launcher_core::text::Language::English => rsz_input::Language::English,
    }
}

/// A text as it is compared in a search: small letters without marks.
pub(super) fn bare(text: &str) -> String {
    let letter = |letter: char| match letter {
        'ą' => 'a',
        'ć' => 'c',
        'ę' => 'e',
        'ł' => 'l',
        'ń' => 'n',
        'ó' => 'o',
        'ś' => 's',
        'ź' | 'ż' => 'z',
        other => other,
    };
    text.to_lowercase().chars().map(letter).collect()
}

impl State {
    /// Begins with the keys there are.
    pub fn new(config: InputConfig) -> Self {
        Self {
            mapper: KeyMapper::new(config),
            context: Context::Walking,
            left_open: false,
            taken: None,
            changed: false,
        }
    }

    /// Whether the next key is one for an action, so that nobody else may have it.
    pub fn waits(&self) -> bool {
        self.mapper.waiting().is_some() && self.taken.is_none()
    }

    /// Before the page around it is drawn: the question about a key lies on top, so it is the first to be left.
    pub fn before(&mut self, ui: &mut Ui) {
        self.left_open = self.taken.is_some() && ui.take_key(NavKey::Escape);
    }

    /// A key while [`State::waits`].
    pub fn key(&mut self, key: rsz_input::Key, pressed: bool, language: rsz_input::Language) {
        match self.mapper.key(key, pressed) {
            Some(Mapped::Done(_)) => self.changed = true,
            Some(Mapped::Taken { chord, holders }) => {
                let names: Vec<&str> = holders.iter().map(|action| action.text(language).name).collect();
                self.taken = Some((chord.label(language), names.join(", ")));
            }
            Some(Mapped::Cancelled) | None => {}
        }
    }
}

/// The question about a key which is taken.
fn question(ui: &mut Ui, page: Rect, state: &mut State, key: &str, holders: &str) {
    let title = ui.tr("keys.taken_title");
    let text = say_with("keys.taken", &[("key", key), ("actions", holders)]);
    let text = ui.say(&text).to_owned();
    let width = ui.px(420.0).min(page.width());
    let inner = width - ui.px(32.0);
    let high = ui.px(32.0 + Role::HEADING.line + 8.0 + 20.0 + ROW * 2.0 + 8.0)
        + ui.words_height(Role::TEXT, &text, inner);
    let mut room = ui.floating(page.middle(width, high));
    ui.row(&mut room, Role::HEADING, palette::INK, &title);
    room.cut_top(ui.px(8.0));
    ui.words(&mut room, Role::TEXT, palette::SOFT, &text);
    room.cut_top(ui.px(20.0));
    let mut answer = std::mem::take(&mut state.left_open).then_some(Answer::Leave);
    let all = [
        ("keys.take", Answer::Take, Look::Main),
        ("keys.share", Answer::Share, Look::Plain),
        ("keys.leave", Answer::Leave, Look::Quiet),
    ];
    let names = all.each_ref().map(|(key, ..)| ui.tr(key));
    let buttons: Vec<(Id, &str, Look)> = all
        .iter()
        .zip(&names)
        .map(|((key, _, look), name)| (Id::of(key), name.as_str(), *look))
        .collect();
    if let Some((_, own, _)) = ui.buttons(&mut room, &buttons).and_then(|number| all.get(number)) {
        answer = Some(*own);
    }
    if let Some(answer) = answer {
        state.changed |= state.mapper.answer(answer).is_some();
        state.taken = None;
    }
}

/// An action with its keys as they lie on the keyboard. Pressed, it waits for another key; the sign at its end takes the keys away.
fn key_row(ui: &mut Ui, line: Rect, row: &KeyRow, waits: bool, cleared: &mut Option<Action>) -> bool {
    let mut room = line;
    let clear = room.cut_right(ui.px(ROW));
    let touch = ui.touch(Id::of(("key", row.action)), room, false);
    let round = ui.px(6.0);
    if waits {
        ui.canvas.rect(room, round, colour(palette::CHOSEN, 1.0));
    } else if touch.hot {
        ui.canvas.rect(room, round, colour(palette::HOVER, 1.0));
    }
    if touch.focused {
        ui.focus_ring(room.shrunk(ui.px(4.0)), round);
    }
    let mut words = room;
    words.cut_left(ui.px(12.0));
    words.cut_right(ui.px(12.0));
    if waits || row.keys.is_empty() {
        let text = if waits {
            ui.tr("keys.press")
        } else {
            "–".to_owned()
        };
        let place = words.cut_right(ui.width(Role::CONTROL, &text) + 1.0);
        ui.write(place, Role::CONTROL, palette::SOFT, Align::Right, &text);
    } else {
        // those which don't fit any more are left out from the end
        let own = language(ui);
        let most = words.width() * 0.6;
        let mut keys: Vec<String> = row.chords.iter().map(|chord| chord.label(own)).collect();
        let gap = ui.px(6.0);
        let wide = |ui: &Ui, keys: &[String]| -> f32 { keys.iter().map(|key| ui.key_width(key) + gap).sum() };
        while keys.len() > 1 && wide(ui, &keys) > most {
            keys.pop();
        }
        for key in keys.iter().rev() {
            let place = words.cut_right(ui.key_width(key));
            let top = place.centre().y - ui.px(12.0);
            ui.key(rsz_core::glam::Vec2::new(place.min.x, top), key);
            words.cut_right(gap);
        }
    }
    words.cut_right(ui.px(12.0));
    let mut code = palette::INK;
    if !row.clashes.is_empty() {
        code = palette::CAUTION;
    }
    ui.name(words, row.name, code);
    let id = Id::of(("no key", row.action));
    // a cross in every row says nothing: it comes to the row the player is at
    let is_near = touch.focused || ui.is_focused(id) || ui.input.pointer.is_some_and(|at| line.contains(at));
    if is_near && !row.keys.is_empty() && ui.cross(id, clear) {
        *cleared = Some(row.action);
    }
    touch.clicked
}

/// The part of the settings. `search` is what is looked for.
pub fn show(ui: &mut Ui, room: Rect, state: &mut State, search: &str) -> Option<Ask> {
    let asks = state.taken.clone();
    let page = room;
    let mut room = room;
    let own = language(ui);

    let contexts = [
        (Context::Walking, "keys.walking"),
        (Context::Driving, "keys.driving"),
    ];
    let names = contexts.map(|(_, key)| ui.tr(key));
    let tabs: Vec<(Id, &str)> = contexts
        .iter()
        .zip(&names)
        .map(|((_, key), name)| (Id::of(key), name.as_str()))
        .collect();
    let chosen = contexts.iter().position(|(context, _)| *context == state.context);
    let mut top = room.cut_top(ui.px(ROW));
    if let Some((context, _)) = ui
        .tabs(&mut top, Id::of("keys contexts"), &tabs, chosen.unwrap_or(0))
        .and_then(|number| contexts.get(number))
    {
        state.context = *context;
        ui.scroll_to_top(Id::of("keys"));
    }
    room.cut_top(ui.px(10.0));
    // the rows are wider than their words, which begin where those over them do
    room.min.x -= ui.px(12.0);
    let row = room.cut_top(ui.px(ROW));
    let layouts = KeyLayout::ALL;
    let names: Vec<&str> = layouts.iter().map(|layout| layout.text(own).name).collect();
    let now = state.mapper.config().layout();
    let mut chosen = layouts.iter().position(|layout| *layout == now).unwrap_or(0);
    let name = ui.tr("keys.layout");
    if ui.choice(Id::of("keys.layout"), row, &name, &mut chosen, &names) {
        let mut config = state.mapper.config().clone();
        config.set_layout(layouts[chosen]);
        state.mapper = KeyMapper::new(config);
        state.changed = true;
    }
    room.cut_top(ui.px(8.0));

    let words = bare(search);
    let fits = |row: &KeyRow| {
        let all = bare(&format!("{} {} {}", row.name, row.group, row.keys));
        words.split_whitespace().all(|word| all.contains(word))
    };
    let rows: Vec<KeyRow> = state
        .mapper
        .rows(state.context, own)
        .into_iter()
        .filter(fits)
        .collect();
    let waiting = state.mapper.waiting().map(|(_, action)| action);
    let mut started: Option<Action> = None;
    let mut cleared: Option<Action> = None;
    ui.scroll(Id::of("keys"), room, |ui, room| {
        let mut group = "";
        for row in &rows {
            if row.group != group {
                group = row.group;
                let mut head = *room;
                head.cut_left(ui.px(12.0));
                crate::screens::page::group(ui, &mut head, group);
                room.cut_top(head.min.y - room.min.y);
            }
            let line = room.cut_top(ui.px(ROW));
            let waits = waiting == Some(row.action);
            if key_row(ui, line, row, waits, &mut cleared) {
                started = Some(row.action);
            }
        }
        if rows.is_empty() {
            let text = ui.tr("keys.nothing");
            room.cut_left(ui.px(12.0));
            ui.words(room, Role::TEXT, palette::SOFT, &text);
        }
    });
    if let Some(action) = started
        && let Err(error) = state.mapper.start(state.context, action, KeyChange::Replace)
    {
        tracing::warn!("{}: {error}", plain(action.name()));
    }
    if let Some(action) = cleared {
        state.changed |= state.mapper.clear(state.context, action).is_ok();
    }
    if let Some((key, holders)) = asks {
        question(ui, page, state, &key, &holders);
    }
    if std::mem::take(&mut state.changed) {
        return Some(Ask::Keys(Box::new(state.mapper.config().clone())));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::UiInput;
    use rsz_core::glam::Vec2;
    use rsz_input::{Key, PlayerAction};

    fn frame(ui: &mut Ui, state: &mut State, keys: &[NavKey]) -> Option<Ask> {
        let input = UiInput {
            keys: keys.to_vec(),
            ..UiInput::default()
        };
        ui.begin(Vec2::new(1280.0, 720.0), input, 0.016);
        state.before(ui);
        let asked = show(ui, Rect::new(28.0, 28.0, 484.0, 600.0), state, "");
        ui.end();
        asked
    }

    #[test]
    fn a_key_is_changed_by_pressing_another() {
        let (mut ui, mut state) = (Ui::default(), State::new(InputConfig::default()));
        let action = Action::from(PlayerAction::Jump);
        frame(&mut ui, &mut state, &[]);
        ui.focus(Id::of(("key", action)));
        frame(&mut ui, &mut state, &[NavKey::Enter]);
        assert!(state.waits());
        let own = rsz_input::Language::English;
        state.key(Key::J, true, own);
        state.key(Key::J, false, own);
        let Some(Ask::Keys(config)) = frame(&mut ui, &mut state, &[]) else {
            panic!("the keys are other ones now")
        };
        let chords = config.keys(Context::Walking).chords(action);
        assert_eq!(chords.iter().map(ToString::to_string).collect::<Vec<_>>(), ["j"]);
    }

    #[test]
    fn a_key_which_is_taken_is_asked_about() {
        let (mut ui, mut state) = (Ui::default(), State::new(InputConfig::default()));
        let action = Action::from(PlayerAction::Jump);
        state
            .mapper
            .start(Context::Walking, action, KeyChange::Replace)
            .expect("a key can jump");
        let own = rsz_input::Language::English;
        state.key(Key::W, true, own);
        state.key(Key::W, false, own);
        assert!(state.taken.is_some() && !state.waits());
        frame(&mut ui, &mut state, &[]);
        assert_eq!(frame(&mut ui, &mut state, &[NavKey::Escape]), None);
        assert!(state.taken.is_none(), "left as it was");
    }

    #[test]
    fn a_search_needs_no_marks() {
        assert_eq!(bare("Usiądź WŁĄCZ"), "usiadz wlacz");
    }
}
