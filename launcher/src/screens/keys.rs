// SPDX-License-Identifier: MPL-2.0
//! The keys of the game: a list of what can be done with its keys, in which the new key is pressed right in the row, and the keyboard
//! itself, on which it is seen what is free.

mod board;
mod lines;
mod row;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, FocusHandle, KeyDownEvent, ModifiersChangedEvent, ScrollStrategy,
    Subscription, UniformListScrollHandle, Window, div,
};
use rsz_input::{Chord, Modifiers};
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::settings::keys::{KeyChange, KeyRow, Keys, Place};
use rsz_launcher_core::text::{Language, Message};

use self::lines::{Line as Listed, Wanted, lines, words};
use crate::answer;
use crate::ask::{Line, ask};
use crate::assets::Icon;
use crate::desk::Desk;
use crate::load::{Load, Turn};
use crate::logic::settings::{chord, on_keypad};
use crate::text::{tr, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{Amount, segments, select, switch};
use crate::ui::input::{field, name, search_state};
use crate::ui::key::caps;
use crate::ui::letters::Letters as _;
use crate::ui::page::{is_two, row as page_row};
use crate::ui::rows::Rows;
use crate::ui::states::{empty, failed, waiting};
use crate::ui::{Kind, any, button, height, icon_button, room, silent, wrap};

/// The least and the most the mouse turns the view, 1 being usual.
const MOUSE: (f64, f64) = (0.1, 5.0);

/// What is shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    /// The keys at the controls or on foot.
    Keys(Place),
    /// How the mouse turns the view.
    Mouse,
}

/// The keys of one place, and what each action is found by.
#[derive(Default)]
struct Loaded {
    keys: Load<Box<Keys>>,
    words: Vec<String>,
}

/// A new key for an action, on its way.
#[derive(Clone, Debug, PartialEq)]
struct Capture {
    action: String,
    /// The key it takes the place of.
    instead: Option<String>,
    at: At,
}

/// How far a new key has come.
#[derive(Clone, Debug, PartialEq)]
enum At {
    /// The next key which is pressed is taken.
    Listening,
    /// The key was pressed, and nobody can tell from that whether it was the one on the numeric keypad.
    Which(Chord, Chord),
    /// Something else has it already.
    Taken(Chord, Message),
    /// A key the game doesn't know. The next one is taken.
    Unknown,
}

/// The keys of the game.
pub struct KeyMap {
    desk: Entity<Desk>,
    shown: Shown,
    search: Entity<InputState>,
    driving: Loaded,
    walking: Loaded,
    wanted: Wanted,
    lines: Vec<Listed>,
    chosen: Option<String>,
    capture: Option<Capture>,
    listening: Option<Subscription>,
    /// The modifiers which were pressed on the drawn keyboard.
    held: Modifiers,
    mouse: FocusHandle,
    list: (FocusHandle, UniformListScrollHandle),
    line: Line,
    turn: Turn,
    language: Language,
    _watching: Vec<Subscription>,
}

impl KeyMap {
    /// Asks for the keys.
    pub fn new(desk: Entity<Desk>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let search = search_state(tr(cx, "keys.search"), window, cx);
        let watching = vec![
            cx.observe(&desk, |_, _, cx| cx.notify()),
            cx.subscribe(&search, |keys, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    keys.wanted.typed = keys.search.read(cx).value().trim().to_owned();
                    keys.sort(cx);
                }
            }),
        ];
        let mut keys = Self {
            desk,
            shown: Shown::Keys(Place::Driving),
            search,
            driving: Loaded::default(),
            walking: Loaded::default(),
            wanted: Wanted::default(),
            lines: Vec::new(),
            chosen: None,
            capture: None,
            listening: None,
            held: Modifiers::NONE,
            mouse: cx.focus_handle(),
            list: (cx.focus_handle(), UniformListScrollHandle::new()),
            line: Line::default(),
            turn: Turn::default(),
            language: look(cx).language,
            _watching: watching,
        };
        keys.name_fields(window, cx);
        keys.load(cx);
        keys
    }

    fn name_fields(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.language = look(cx).language;
        let (label, words) = (tr(cx, "keys.search"), tr(cx, "keys.search.words"));
        self.search.update(cx, |state, cx| {
            name(state, label);
            state.set_placeholder(words, window, cx);
        });
    }

    /// The place whose keys are shown; the mouse has those of the cab.
    fn place(&self) -> Place {
        match self.shown {
            Shown::Keys(place) => place,
            Shown::Mouse => Place::Driving,
        }
    }

    fn loaded(&self, place: Place) -> &Loaded {
        match place {
            Place::Driving => &self.driving,
            Place::Walking => &self.walking,
        }
    }

    fn keys(&self) -> Option<&Keys> {
        self.loaded(self.place()).keys.ready().map(|keys| &**keys)
    }

    /// The row of the chosen action.
    fn chosen_row(&self) -> Option<&KeyRow> {
        let chosen = self.chosen.as_ref()?;
        self.keys()?.rows.iter().find(|row| row.action == *chosen)
    }

    /// Asks for all keys. They are searched here, so that the list follows each letter.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let turn = self.turn.anew();
        for place in [Place::Driving, Place::Walking] {
            let search = String::new();
            let request = Request::Keys { place, search };
            let backend = self.desk.read(cx).backend();
            ask(&backend, request, cx, move |keys, result, cx| {
                if keys.turn.is(turn) {
                    let result = answer!(result, Response::Keys(keys) => keys);
                    keys.take(place, result.into(), cx);
                }
            });
        }
    }

    fn take(&mut self, place: Place, keys: Load<Box<Keys>>, cx: &mut Context<Self>) {
        let words = keys.ready().map(|keys| keys.rows.iter().map(words).collect());
        let words = words.unwrap_or_default();
        let loaded = Loaded { keys, words };
        match place {
            Place::Driving => self.driving = loaded,
            Place::Walking => self.walking = loaded,
        }
        self.sort(cx);
    }

    /// Makes the lines of the list anew.
    fn sort(&mut self, cx: &mut Context<Self>) {
        let loaded = self.loaded(self.place());
        let keys = loaded.keys.ready();
        let lines = keys.map(|keys| lines(keys, &loaded.words, &self.wanted));
        self.lines = lines.unwrap_or_default();
        cx.notify();
    }

    /// The actions which fit a search over all settings.
    pub(super) fn found(&self, typed: &str) -> Vec<(Place, KeyRow)> {
        let wanted = Wanted {
            typed: typed.to_owned(),
            ..Wanted::default()
        };
        let mut found = Vec::new();
        for place in [Place::Driving, Place::Walking] {
            let loaded = self.loaded(place);
            let Some(keys) = loaded.keys.ready() else {
                continue;
            };
            let rows = lines(keys, &loaded.words, &wanted).into_iter();
            found.extend(rows.filter_map(|line| match line {
                Listed::Action(at) => Some((place, keys.rows.get(at)?.clone())),
                Listed::Heading(_) => None,
            }));
        }
        found
    }

    /// Shows an action in the whole list.
    pub(super) fn show(&mut self, place: Place, action: String, window: &mut Window, cx: &mut Context<Self>) {
        self.stop(cx);
        self.shown = Shown::Keys(place);
        self.search
            .update(cx, |state, cx| state.set_value("", window, cx));
        self.wanted = Wanted::default();
        self.sort(cx);
        let rows = self.keys().map_or(&[][..], |keys| &keys.rows);
        let is_it = |line: &Listed| match line {
            Listed::Action(at) => rows.get(*at).is_some_and(|row| row.action == action),
            Listed::Heading(_) => false,
        };
        if let Some(at) = self.lines.iter().position(is_it) {
            self.list.1.scroll_to_item(at, ScrollStrategy::Center);
        }
        self.chosen = Some(action);
        self.list.0.focus(window, cx);
    }

    fn change(&mut self, change: KeyChange, cx: &mut Context<Self>) {
        let place = self.place();
        let request = Request::ChangeKeys { place, change };
        if let Some(request) = self.line.take(request) {
            self.send(request, cx);
        }
    }

    fn send(&mut self, request: Request, cx: &mut Context<Self>) {
        let backend = self.desk.read(cx).backend();
        let (of, given) = match &request {
            Request::ChangeKeys { place, change } => (*place, given(change)),
            _ => return,
        };
        ask(&backend, request, cx, move |keys, result, cx| {
            let next = keys.line.after();
            let last = next.is_none();
            if let Some(next) = next {
                keys.send(next, cx);
            }
            match answer!(result, Response::Keys(keys) => keys) {
                Ok(all) => {
                    if given.is_some() {
                        keys.arrived(cx);
                    }
                    if last {
                        keys.take(of, Load::Ready(all), cx);
                        // the layout and the mouse are the same in both places
                        keys.load(cx);
                    }
                }
                Err(message) if message.key == "keys.taken" => {
                    if let (Some(capture), Some(chord)) = (&mut keys.capture, given) {
                        capture.at = At::Taken(chord, message);
                        keys.listening = None;
                    }
                }
                Err(message) => {
                    keys.stop(cx);
                    keys.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx));
                    keys.load(cx);
                }
            }
            cx.notify();
        });
    }

    /// The new key was taken. The one it takes the place of goes.
    fn arrived(&mut self, cx: &mut Context<Self>) {
        let capture = self.capture.take();
        self.listening = None;
        self.held = Modifiers::NONE;
        let Some(Capture {
            action,
            instead: Some(chord),
            ..
        }) = capture
        else {
            return;
        };
        self.change(KeyChange::Remove { action, chord }, cx);
    }

    /// Takes the next key, whatever it is: also those which move through the window. Escape leaves; it can be given on the drawn keyboard.
    fn listen(&mut self, action: String, instead: Option<String>, cx: &mut Context<Self>) {
        self.capture = Some(Capture {
            action,
            instead,
            at: At::Listening,
        });
        let this = cx.entity().downgrade();
        self.listening = Some(cx.intercept_keystrokes(move |event, _, cx| {
            let stroke = event.keystroke.clone();
            cx.stop_propagation();
            let _gone = this.update(cx, |keys, cx| {
                let pressed = &stroke.modifiers;
                if stroke.key == "escape" && !pressed.modified() {
                    keys.stop(cx);
                    return;
                }
                let chord = chord(&stroke.key, pressed.control, pressed.shift, pressed.alt);
                match chord {
                    Some(chord) => match on_keypad(chord) {
                        Some(keypad) => {
                            keys.listening = None;
                            keys.reached(At::Which(chord, keypad), cx);
                        }
                        None => keys.give(chord, false, cx),
                    },
                    None => keys.reached(At::Unknown, cx),
                }
            });
        }));
        cx.notify();
    }

    fn reached(&mut self, at: At, cx: &mut Context<Self>) {
        if let Some(capture) = &mut self.capture {
            capture.at = at;
        }
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.capture = None;
        self.listening = None;
        self.held = Modifiers::NONE;
        cx.notify();
    }

    /// Whether an action waits for its key.
    fn waits(&self) -> bool {
        self.capture.is_some()
    }

    /// Gives a key to the action which waits for one. `take` says that it may be taken away from another.
    fn give(&mut self, chord: Chord, take: bool, cx: &mut Context<Self>) {
        let Some(capture) = &self.capture else {
            return;
        };
        let change = KeyChange::Add {
            action: capture.action.clone(),
            chord: chord.to_string(),
            take,
        };
        self.change(change, cx);
    }

    /// Another layout takes away what the player has set, so it is asked for.
    fn ask_layout(&mut self, layout: String, cx: &mut Context<Self>) {
        let language = look(cx).language;
        let help = self.keys().and_then(|keys| {
            let layout = keys.layouts.iter().find(|one| one.id == layout)?;
            Some(layout.help.text(language).to_owned())
        });
        let body = format!("{} {}", help.unwrap_or_default(), tr(cx, "keys.layout.body"));
        let words = (
            tr(cx, "keys.layout.title"),
            body.trim().to_owned().into(),
            tr(cx, "keys.layout.yes"),
        );
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            let deed = move |_: &mut Window, cx: &mut App| {
                let layout = layout.clone();
                let _gone = this.update(cx, |keys, cx| keys.change(KeyChange::Layout { layout }, cx));
            };
            desk.question(words, true, deed, cx);
        });
    }

    fn choose(&mut self, line: usize, cx: &mut Context<Self>) {
        let action = match self.lines.get(line) {
            Some(Listed::Action(at)) => self.keys().and_then(|keys| keys.rows.get(*at)),
            _ => None,
        };
        let action = action.map(|row| row.action.clone());
        if action.is_some() && action != self.chosen {
            self.chosen = action;
            self.stop(cx);
        }
    }

    /// Enter on a row: what the row asks for just now.
    fn open(&mut self, line: usize, cx: &mut Context<Self>) {
        self.choose(line, cx);
        match self.capture.as_ref().map(|capture| capture.at.clone()) {
            Some(At::Taken(chord, _)) => self.give(chord, true, cx),
            Some(At::Which(chord, _)) => self.give(chord, false, cx),
            _ => {
                if let Some(action) = self.chosen.clone() {
                    self.listen(action, None, cx);
                }
            }
        }
    }

    /// What is over the list: where the keys work, the search, those wanted by several, and the layout.
    fn head(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let this = cx.entity();
        let places = segments(
            "place",
            tr(cx, "keys.place"),
            [
                (Shown::Keys(Place::Driving), tr(cx, "keys.driving")),
                (Shown::Keys(Place::Walking), tr(cx, "keys.walking")),
                (Shown::Mouse, tr(cx, "keys.mouse")),
            ],
            Some(self.shown),
            move |shown, _, cx| {
                this.update(cx, |keys, cx| {
                    keys.shown = shown;
                    keys.chosen = None;
                    keys.wanted.key = None;
                    keys.wanted.clashes = false;
                    keys.list.1.scroll_to_item(0, ScrollStrategy::Top);
                    keys.stop(cx);
                    keys.sort(cx);
                });
            },
            cx,
        );
        let head = wrap(12.0).child(places);
        let Some(keys) = self.keys().filter(|_| self.shown != Shown::Mouse) else {
            return head;
        };
        let search = field("search-keys", Some(Icon::Search), &self.search, window, cx);
        let count = keys.collisions.len();
        let clashes = (count > 0).then(|| {
            let kind = if self.wanted.clashes {
                Kind::Plain
            } else {
                Kind::Quiet
            };
            button("clashes", kind, None, trn(cx, "keys.clashes", count), cx)
                .aria_toggled(if self.wanted.clashes {
                    gpui_kit::Toggled::True
                } else {
                    gpui_kit::Toggled::False
                })
                .on_click(cx.listener(|keys, _, _, cx| {
                    keys.wanted.clashes = !keys.wanted.clashes;
                    keys.sort(cx);
                }))
        });
        let layouts = keys.layouts.iter().map(|layout| {
            let name = layout.name.text(language).to_owned();
            (layout.id.clone(), name.into())
        });
        let of_layout = cx.entity();
        let now = keys.layout.clone();
        let layout = select(
            "layout",
            tr(cx, "keys.layout"),
            layouts.collect(),
            &keys.layout,
            move |layout, _, cx| {
                if *layout != now {
                    let layout = layout.clone();
                    of_layout.update(cx, |keys, cx| keys.ask_layout(layout, cx));
                }
            },
            cx,
        );
        let layout = div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .child(
                div()
                    .control()
                    .text_color(ink(palette(cx).soft))
                    .child(silent(tr(cx, "keys.layout"))),
            )
            .child(div().w(u(170.0)).child(layout));
        head.child(div().flex_1().min_w(u(180.0)).max_w(u(280.0)).child(search))
            .children(clashes)
            .child(div().flex_1())
            .child(layout)
    }

    /// How the mouse turns the view.
    fn mouse(&self, keys: &Keys, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let (sensitivity, inverted) = (keys.mouse_sensitivity, keys.mouse_inverted);
        let (of_mouse, of_inverted) = (cx.entity(), cx.entity());
        let step = |value: f64, up: bool| {
            let steps = value * 10.0;
            let steps = if up {
                (steps + 1e-6).floor() + 1.0
            } else {
                (steps - 1e-6).ceil() - 1.0
            };
            (steps / 10.0).clamp(MOUSE.0, MOUSE.1)
        };
        let change = |sensitivity, inverted| KeyChange::Mouse {
            sensitivity,
            inverted,
        };
        let speed = Amount {
            id: "mouse".into(),
            label: tr(cx, "keys.sensitivity"),
            value: sensitivity,
            range: MOUSE,
            shown: crate::format::percent(sensitivity, language).into(),
        };
        let speed = speed.show(
            &self.mouse,
            step,
            move |sensitivity, _, cx| {
                of_mouse.update(cx, |keys, cx| {
                    // it follows the pointer, and not the file
                    if let Some(keys) = keys.driving.keys.ready_mut() {
                        keys.mouse_sensitivity = sensitivity;
                    }
                    keys.change(change(sensitivity, inverted), cx);
                });
            },
            cx,
        );
        let turned = switch(
            "inverted",
            "".into(),
            inverted,
            move |inverted, _, cx| {
                of_inverted.update(cx, |keys, cx| keys.change(change(sensitivity, inverted), cx));
            },
            cx,
        );
        let turned = turned.accessibility_label(tr(cx, "keys.inverted"));
        div()
            .flex()
            .flex_col()
            .max_w(u(772.0))
            // under the names of the actions
            .pl(u(12.0))
            .child(page_row(
                "row-speed",
                tr(cx, "keys.sensitivity"),
                None,
                div().w(u(264.0)).child(speed),
                cx,
            ))
            .child(page_row(
                "row-inverted",
                tr(cx, "keys.inverted"),
                None,
                turned,
                cx,
            ))
    }

    /// The actions, or a word on why there are none.
    fn list(&self, cx: &mut Context<Self>) -> AnyElement {
        if self.lines.is_empty() {
            let free = self.wanted.key.filter(|_| self.wanted.typed.is_empty());
            let words = match free {
                Some(_) => (tr(cx, "keys.is_free"), tr(cx, "keys.is_free.about")),
                None => (tr(cx, "keys.nothing"), tr(cx, "keys.nothing.about")),
            };
            return any(div().ml(u(-12.0)).child(empty(words.0, words.1, None, cx)));
        }
        let rows = self.keys().map_or(&[][..], |keys| &keys.rows);
        let chosen = self.chosen.as_ref().and_then(|chosen| {
            let is_it = |line: &Listed| match line {
                Listed::Action(at) => rows.get(*at).is_some_and(|row| row.action == *chosen),
                Listed::Heading(_) => false,
            };
            self.lines.iter().position(is_it)
        });
        let (of_row, of_pick, of_open, of_heading) =
            (cx.entity(), cx.entity(), cx.entity(), self.lines.clone());
        let rows = Rows {
            id: "actions",
            label: tr(cx, "settings.keys"),
            count: self.lines.len(),
            chosen,
            heading: Some(std::rc::Rc::new(move |line| {
                matches!(of_heading.get(line), Some(Listed::Heading(_)))
            })),
        };
        any(rows.show(
            &self.list.0,
            &self.list.1,
            move |line, _, cx| of_row.update(cx, |keys, cx| keys.row(line, cx)),
            move |line, _, cx| of_pick.update(cx, |keys, cx| keys.choose(line, cx)),
            move |line, _, cx| of_open.update(cx, |keys, cx| keys.open(line, cx)),
            cx,
        ))
    }
}

/// The key a change gives to an action.
fn given(change: &KeyChange) -> Option<Chord> {
    match change {
        KeyChange::Add { chord, .. } => chord.parse().ok(),
        _ => None,
    }
}

impl Render for KeyMap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
        }
        let frame = div()
            .id("keys")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .size_full()
            .gap(u(16.0))
            .pt(u(5.0))
            .pl(u(5.0))
            .pr(u(32.0));
        let keys = match &self.loaded(self.place()).keys {
            Load::Waiting => return frame.child(waiting(tr(cx, "settings.reading"), None, cx)),
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, None, tr(cx, "again"), cx)
                    .on_click(cx.listener(|keys, _, _, cx| keys.load(cx)));
                return frame.child(failed(message, Some(again), cx));
            }
            Load::Ready(keys) => keys.clone(),
        };
        let frame = frame.child(self.head(window, cx));
        if self.shown == Shown::Mouse {
            return frame.child(self.mouse(&keys, cx));
        }
        // the keyboard is drawn where the list keeps enough room for itself
        let wide = room(window, cx) - if is_two(window, cx) { 292.0 } else { 23.0 } - 40.0;
        let high = height(window, cx);
        let unit = (wide / board::ACROSS)
            .min((high - 420.0) / board::DOWN / 1.2)
            .min(38.0);
        let real = window.modifiers();
        let held = Modifiers {
            shift: self.held.shift || real.shift,
            ctrl: self.held.ctrl || real.control,
            alt: self.held.alt || real.alt,
        };
        let board = (unit >= 27.0).then(|| self.board(&keys, unit, held, cx));
        let only = self.wanted.key.map(|key| {
            let label = key.label(match look(cx).language {
                Language::Polish => rsz_input::Language::Polish,
                Language::English => rsz_input::Language::English,
            });
            let all = icon_button("all-keys", Icon::Close, tr(cx, "keys.back"), cx).on_click(cx.listener(
                |keys, _, _, cx| {
                    keys.wanted.key = None;
                    keys.sort(cx);
                },
            ));
            div()
                .flex()
                .items_center()
                .gap(u(8.0))
                .pl(u(12.0))
                .child(div().control().child(silent(tr(cx, "keys.only"))))
                .child(caps(&label, cx))
                .child(all)
        });
        frame
            // the layer of the keyboard follows the keys which are really held
            .on_modifiers_changed(cx.listener(|_, _: &ModifiersChangedEvent, _, cx| cx.notify()))
            .on_key_down(cx.listener(|keys, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" && (keys.waits() || keys.wanted.key.is_some()) {
                    cx.stop_propagation();
                    keys.wanted.key = None;
                    keys.stop(cx);
                    keys.sort(cx);
                }
            }))
            .children(board)
            .children(only)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .pb(u(16.0))
                    .child(self.list(cx)),
            )
    }
}
