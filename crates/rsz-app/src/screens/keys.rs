// SPDX-License-Identifier: MPL-2.0
//! The keys, changed by pressing the new one. What they are and how they clash is the business of `rsz-input`.

use rsz_input::{Action, Answer, Context, InputConfig, KeyChange, KeyLayout, KeyMapper, KeyRow, Mapped};

use crate::screens::{Ask, board};
use crate::text::{plain, say_with};
use crate::ui::canvas::{Align, colour};
use crate::ui::font::Weight;
use crate::ui::widgets::Look;
use crate::ui::{Id, NavKey, ROW, SMALL, TEXT, Ui, palette};

/// What the screen remembers while it is open.
pub struct State {
    mapper: KeyMapper,
    context: Context,
    search: String,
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
            search: String::new(),
            taken: None,
            changed: false,
        }
    }

    /// Whether the next key is one for an action, so that nobody else may have it.
    pub fn waits(&self) -> bool {
        self.mapper.waiting().is_some() && self.taken.is_none()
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
fn question(ui: &mut Ui, state: &mut State, key: &str, holders: &str, leaves: bool) {
    ui.dim(0.5);
    let rect = ui.canvas.whole().middle(ui.px(560.0), ui.px(220.0));
    let mut room = ui.panel(rect);
    let title = ui.tr("keys.taken_title");
    ui.title(&mut room, &title);
    let text = say_with("keys.taken", &[("key", key), ("actions", holders)]);
    let text = ui.say(&text).to_owned();
    ui.paragraph(&mut room, &text, TEXT, palette::INK);
    let mut foot = room.cut_bottom(ui.px(ROW));
    let width = (foot.width() - ui.px(24.0)) / 3.0;
    let mut answer = leaves.then_some(Answer::Leave);
    for (key, own, look) in [
        ("keys.leave", Answer::Leave, Look::Plain),
        ("keys.share", Answer::Share, Look::Plain),
        ("keys.take", Answer::Take, Look::Main),
    ] {
        let rect = foot.cut_left(width);
        foot.cut_left(ui.px(12.0));
        let text = ui.tr(key);
        if ui.button(Id::of(key), rect, &text, look) {
            answer = Some(own);
        }
    }
    if let Some(answer) = answer {
        state.changed |= state.mapper.answer(answer).is_some();
        state.taken = None;
    }
}

/// The screen.
pub fn show(ui: &mut Ui, state: &mut State) -> Option<Ask> {
    ui.dim(0.35);
    let title = ui.tr("keys.title");
    let asks = state.taken.clone();
    // the question lies on top, so it is the first to be left
    let left_open = asks.is_some() && ui.take_key(NavKey::Escape);
    let (mut room, leaves) = board(ui, 940.0, 660.0, &title);
    let own = language(ui);

    let mut top = room.cut_top(ui.px(38.0));
    for (context, key) in [
        (Context::Walking, "keys.walking"),
        (Context::Driving, "keys.driving"),
    ] {
        let rect = top.cut_left(ui.px(150.0));
        top.cut_left(ui.px(10.0));
        let look = if state.context == context {
            Look::Chosen
        } else {
            Look::Plain
        };
        let text = ui.tr(key);
        if ui.button(Id::of(key), rect, &text, look) {
            state.context = context;
            ui.scroll_to_top(Id::of("keys"));
        }
    }
    let hint = ui.tr("keys.search");
    if ui.text_field(Id::of("keys.search"), top, &hint, &mut state.search, 40) {
        ui.scroll_to_top(Id::of("keys"));
    }
    room.cut_top(ui.px(8.0));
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

    let words = bare(&state.search);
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
                room.cut_top(ui.px(8.0));
                let size = ui.px(TEXT);
                let line = room.cut_top(size * 1.7);
                ui.canvas.text_in(
                    line,
                    size,
                    Weight::Bold,
                    colour(palette::ACCENT, 1.0),
                    Align::Left,
                    group,
                );
            }
            let mut line = room.cut_top(ui.px(ROW - 4.0));
            room.cut_top(ui.px(4.0));
            let clear = line.cut_right(ui.px(36.0));
            line.cut_right(ui.px(6.0));
            let button = line.cut_right(ui.px(250.0));
            line.cut_right(ui.px(12.0));
            line.cut_left(ui.px(8.0));
            let size = ui.px(TEXT);
            let ink = if row.clashes.is_empty() {
                palette::INK
            } else {
                palette::CAUTION
            };
            ui.canvas.text_in(
                line,
                size,
                Weight::Regular,
                colour(ink, 1.0),
                Align::Left,
                row.name,
            );
            let waits = waiting == Some(row.action);
            let text = if waits {
                ui.tr("keys.press")
            } else if row.keys.is_empty() {
                "—".to_owned()
            } else {
                row.keys.clone()
            };
            let look = if waits { Look::Chosen } else { Look::Plain };
            if ui.button(Id::of(("key", row.action)), button, &text, look) {
                started = Some(row.action);
            }
            if !row.keys.is_empty() && ui.button(Id::of(("no key", row.action)), clear, "×", Look::Plain) {
                cleared = Some(row.action);
            }
        }
        if rows.is_empty() {
            let text = ui.tr("keys.nothing");
            ui.paragraph(room, &text, SMALL, palette::FAINT);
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
        question(ui, state, &key, &holders, left_open);
    }
    if std::mem::take(&mut state.changed) {
        return Some(Ask::Keys(Box::new(state.mapper.config().clone())));
    }
    leaves.then_some(Ask::Back)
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
        let asked = show(ui, state);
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
