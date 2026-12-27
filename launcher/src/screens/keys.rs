// SPDX-License-Identifier: MPL-2.0
//! The keys of the game: which key does what, and how to give an action another one by pressing it.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, Context, Div, Entity, FocusHandle, FontWeight, Role, ScrollHandle, Subscription,
    UniformListScrollHandle, Window, div,
};
use rsz_input::Chord;
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::settings::keys::{KeyChange, KeyRow, Keys, Place};
use rsz_launcher_core::text::{Language, Level, Message};

use crate::answer;
use crate::ask::ask;
use crate::assets::Icon;
use crate::desk::Desk;
use crate::load::{Load, Turn};
use crate::logic::settings::{chord, on_keypad};
use crate::screens::learn::cap;
use crate::text::{tr, trf, trn};
use crate::theme::{ink, look, palette, u};
use crate::ui::choice::{Amount, segments, select, switch};
use crate::ui::input::{field, name, search_state};
use crate::ui::old::title;
use crate::ui::rows::Rows;
use crate::ui::states::{empty, failed, notice, waiting};
use crate::ui::{Kind, any, badge, button, faint, icon_button, room, scroll, text, wrap};

/// The least and the most the mouse turns the view, 1 being usual.
const MOUSE: (f64, f64) = (0.1, 5.0);

/// A new key for an action, on its way.
#[derive(Clone, Debug, PartialEq)]
enum Capture {
    /// The next key which is pressed is taken.
    Listening { action: String },
    /// It was pressed. `keypad` is the same on the numeric keypad, if there is one.
    Pressed {
        action: String,
        chord: Chord,
        keypad: Option<Chord>,
        on_keypad: bool,
        /// Something else has it already.
        taken: Option<Message>,
    },
    /// A key the game doesn't know.
    Unknown { action: String },
}

/// How many keys of an action stand in its row, so that they leave room for its name. The rest is told beside the list.
fn fitting(labels: &[&str]) -> usize {
    const ROOM: usize = 26;
    let mut taken = 0;
    let fit = labels.iter().take_while(|label| {
        taken += label.chars().count() + 1;
        taken <= ROOM
    });
    fit.count().max(labels.len().min(1))
}

/// The keys of the game.
pub struct KeyMap {
    desk: Entity<Desk>,
    place: Place,
    search: Entity<InputState>,
    keys: Load<Box<Keys>>,
    chosen: Option<String>,
    /// With little room the layout and the mouse stand in the place of the list.
    more: bool,
    capture: Option<Capture>,
    listening: Option<Subscription>,
    mouse: FocusHandle,
    list: (FocusHandle, UniformListScrollHandle),
    side: ScrollHandle,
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
                    keys.load(cx);
                }
            }),
        ];
        let mut keys = Self {
            desk,
            place: Place::Driving,
            search,
            keys: Load::Waiting,
            chosen: None,
            more: false,
            capture: None,
            listening: None,
            mouse: cx.focus_handle(),
            list: (cx.focus_handle(), UniformListScrollHandle::new()),
            side: ScrollHandle::new(),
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

    /// Asks for the keys, those which fit the search.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let turn = self.turn.anew();
        let request = Request::Keys {
            place: self.place,
            search: self.search.read(cx).value().trim().to_owned(),
        };
        ask(
            &self.desk.read(cx).backend(),
            request,
            cx,
            move |keys, result, cx| {
                if keys.turn.is(turn) {
                    keys.keys = answer!(result, Response::Keys(keys) => keys).into();
                    cx.notify();
                }
            },
        );
    }

    fn change(&mut self, change: KeyChange, cx: &mut Context<Self>) {
        let request = Request::ChangeKeys {
            place: self.place,
            change,
        };
        ask(&self.desk.read(cx).backend(), request, cx, |keys, result, cx| {
            match answer!(result, Response::Keys(keys) => keys) {
                Ok(_) => {
                    keys.stop(cx);
                    // the answer has all keys, and the list only those of the search
                    keys.load(cx);
                }
                Err(message) if message.key == "keys.taken" => {
                    if let Some(Capture::Pressed { taken, .. }) = &mut keys.capture {
                        *taken = Some(message);
                    }
                }
                Err(message) => keys.desk.update(cx, |desk, cx| desk.tell_failure(&message, cx)),
            }
            cx.notify();
        });
    }

    /// Takes the next key, whatever it is: also those which move through the window.
    fn listen(&mut self, action: String, cx: &mut Context<Self>) {
        self.capture = Some(Capture::Listening { action });
        let this = cx.entity().downgrade();
        self.listening = Some(cx.intercept_keystrokes(move |event, _, cx| {
            let stroke = event.keystroke.clone();
            cx.stop_propagation();
            let _gone = this.update(cx, |keys, cx| {
                let Some(Capture::Listening { action }) = keys.capture.clone() else {
                    return;
                };
                let pressed = &stroke.modifiers;
                keys.capture = Some(
                    match chord(&stroke.key, pressed.control, pressed.shift, pressed.alt) {
                        Some(chord) => Capture::Pressed {
                            action,
                            chord,
                            keypad: on_keypad(chord),
                            on_keypad: false,
                            taken: None,
                        },
                        None => Capture::Unknown { action },
                    },
                );
                keys.listening = None;
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn stop(&mut self, cx: &mut Context<Self>) {
        self.capture = None;
        self.listening = None;
        cx.notify();
    }

    fn take_pressed(&mut self, take: bool, cx: &mut Context<Self>) {
        let Some(Capture::Pressed {
            action,
            chord,
            keypad,
            on_keypad,
            ..
        }) = self.capture.clone()
        else {
            return;
        };
        let chord = if on_keypad { keypad.unwrap_or(chord) } else { chord };
        let change = KeyChange::Add {
            action,
            chord: chord.to_string(),
            take,
        };
        self.change(change, cx);
    }

    fn row(&self, place: usize, cx: &mut Context<Self>) -> AnyElement {
        let language = look(cx).language;
        let p = palette(cx);
        let Some(row) = self.keys.ready().and_then(|keys| keys.rows.get(place)) else {
            return any(div());
        };
        let labels: Vec<_> = row.keys.iter().map(|key| key.label.text(language)).collect();
        let shown = fitting(&labels);
        let caps = labels
            .iter()
            .take(shown)
            .enumerate()
            .map(|(place, label)| div().id(("cap", place)).child(cap((*label).to_owned(), cx)));
        let caps: Vec<_> = caps.collect();
        let more = labels.len() - shown;
        let none = caps.is_empty();
        any(div()
            .flex()
            .items_center()
            .gap(u(8.0))
            .h(u(48.0))
            .px(u(10.0))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(u(15.0))
                            .line_height(u(20.0))
                            .truncate()
                            .child(text(row.name.text(language).to_owned())),
                    )
                    .child(
                        faint(row.group.text(language).to_owned(), cx)
                            .truncate()
                            .text_size(u(12.5))
                            .line_height(u(16.0)),
                    ),
            )
            .when(row.changed, |this| {
                this.child(badge(tr(cx, "keys.changed"), p.soft))
            })
            .children(caps)
            .when(more > 0, |this| this.child(faint(format!("+{more}"), cx)))
            .when(none, |this| this.child(faint(tr(cx, "keys.none"), cx))))
    }

    fn capturing(&self, capture: &Capture, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let p = palette(cx);
        let action = match capture {
            Capture::Listening { action } | Capture::Unknown { action } | Capture::Pressed { action, .. } => {
                action.clone()
            }
        };
        let cancel = button("cancel", Kind::Plain, None, tr(cx, "cancel"), cx)
            .on_click(cx.listener(|keys, _, _, cx| keys.stop(cx)));
        let again = button("press-again", Kind::Plain, None, tr(cx, "keys.other"), cx)
            .on_click(cx.listener(move |keys, _, _, cx| keys.listen(action.clone(), cx)));
        let frame = div()
            .flex()
            .flex_col()
            .gap(u(10.0))
            .p(u(12.0))
            .rounded(u(3.0))
            .border_2()
            .border_color(ink(p.ink))
            .bg(ink(p.raised));
        match capture {
            Capture::Listening { .. } => frame
                .child(
                    div()
                        .id("listening")
                        .role(Role::Status)
                        .text_size(u(17.0))
                        .line_height(u(23.0))
                        .font_weight(FontWeight::BOLD)
                        .child(text(tr(cx, "keys.press"))),
                )
                .child(faint(tr(cx, "keys.press.about"), cx))
                .child(div().flex().child(cancel)),
            Capture::Unknown { .. } => frame
                .child(notice(Level::Warning, tr(cx, "keys.unknown"), cx))
                .child(wrap(8.0).child(again).child(cancel)),
            Capture::Pressed {
                chord,
                keypad,
                on_keypad,
                taken,
                ..
            } => {
                let shown = if *on_keypad {
                    keypad.unwrap_or(*chord)
                } else {
                    *chord
                };
                let this = cx.entity();
                let is_taken = taken.is_some();
                frame
                    .child(
                        div()
                            .flex()
                            .child(cap(shown.to_string(), cx).text_size(u(19.0)).line_height(u(28.0))),
                    )
                    .when(keypad.is_some(), |parent| {
                        parent.child(switch(
                            "keypad",
                            tr(cx, "keys.keypad"),
                            *on_keypad,
                            move |on, _, cx| {
                                this.update(cx, |keys, cx| {
                                    if let Some(Capture::Pressed { on_keypad, taken, .. }) = &mut keys.capture
                                    {
                                        *on_keypad = on;
                                        *taken = None;
                                    }
                                    cx.notify();
                                });
                            },
                            cx,
                        ))
                    })
                    .children(
                        taken
                            .as_ref()
                            .map(|taken| notice(Level::Warning, taken.text(language).to_owned(), cx)),
                    )
                    .child(
                        wrap(8.0)
                            .child(
                                button(
                                    "take-key",
                                    Kind::Go,
                                    None,
                                    tr(cx, if is_taken { "keys.take_away" } else { "keys.use" }),
                                    cx,
                                )
                                .on_click(cx.listener(move |keys, _, _, cx| keys.take_pressed(is_taken, cx))),
                            )
                            .child(again)
                            .child(cancel),
                    )
            }
        }
    }

    fn one(&self, row: &KeyRow, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let (to_add, to_reset) = (row.action.clone(), row.action.clone());
        let keys: Vec<_> = row
            .keys
            .iter()
            .enumerate()
            .map(|(place, key)| {
                let label = key.label.text(language).to_owned();
                let (action, chord) = (row.action.clone(), key.chord.clone());
                div()
                    .id(("one", place))
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .child(cap(label.clone(), cx))
                    .child(
                        icon_button(
                            "away",
                            Icon::Close,
                            trf(cx, "keys.remove", &[("key", &label)]),
                            cx,
                        )
                        .on_click(cx.listener(move |keys, _, _, cx| {
                            let change = KeyChange::Remove {
                                action: action.clone(),
                                chord: chord.clone(),
                            };
                            keys.change(change, cx);
                        })),
                    )
            })
            .collect();
        let none = keys.is_empty();
        let capture = self.capture.clone();
        div()
            .flex()
            .flex_col()
            .gap(u(10.0))
            .child(title(row.name.text(language).to_owned(), cx))
            .child(faint(row.help.text(language).to_owned(), cx))
            .when(none, |this| this.child(faint(tr(cx, "keys.none"), cx)))
            .children(keys)
            .map(|this| match capture {
                Some(capture) => this.child(self.capturing(&capture, cx)),
                None => this.child(
                    wrap(8.0)
                        .child(
                            button("add-key", Kind::Plain, Some(Icon::Plus), tr(cx, "keys.add"), cx)
                                .on_click(cx.listener(move |keys, _, _, cx| keys.listen(to_add.clone(), cx))),
                        )
                        .when(row.changed, |this| {
                            this.child(
                                button(
                                    "reset-key",
                                    Kind::Plain,
                                    Some(Icon::Undo),
                                    tr(cx, "keys.reset"),
                                    cx,
                                )
                                .on_click(cx.listener(
                                    move |keys, _, _, cx| {
                                        let action = to_reset.clone();
                                        keys.change(KeyChange::Reset { action }, cx);
                                    },
                                )),
                            )
                        }),
                ),
            })
    }

    /// The layout, the mouse and keys wanted by several, when no action is chosen.
    fn all(&self, keys: &Keys, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let (sensitivity, inverted) = (keys.mouse_sensitivity, keys.mouse_inverted);
        let (of_layout, of_mouse, of_inverted) = (cx.entity(), cx.entity(), cx.entity());
        let layouts = keys
            .layouts
            .iter()
            .map(|layout| (layout.id.clone(), layout.name.text(language).to_owned().into()))
            .collect();
        let help = keys
            .layouts
            .iter()
            .find(|layout| layout.id == keys.layout)
            .map(|layout| layout.help.text(language).to_owned());
        let collisions: Vec<_> = keys
            .collisions
            .iter()
            .enumerate()
            .map(|(place, collision)| {
                let actions: Vec<_> = collision
                    .actions
                    .iter()
                    .map(|action| action.text(language))
                    .collect();
                div()
                    .id(("collision", place))
                    .flex()
                    .items_center()
                    .gap(u(8.0))
                    .child(cap(collision.key.label.text(language).to_owned(), cx))
                    .child(faint(actions.join(" / "), cx).flex_1().min_w_0())
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(u(10.0))
            .child(title(tr(cx, "keys.layout"), cx))
            .child(select(
                "layout",
                tr(cx, "keys.layout"),
                layouts,
                &keys.layout,
                move |layout, _, cx| {
                    let layout = layout.clone();
                    of_layout.update(cx, |keys, cx| keys.ask_layout(layout, cx));
                },
                cx,
            ))
            .children(help.map(|help| faint(help, cx)))
            .child(title(tr(cx, "keys.mouse"), cx))
            .child(
                Amount {
                    id: "mouse".into(),
                    label: tr(cx, "keys.sensitivity"),
                    value: sensitivity,
                    range: MOUSE,
                    shown: crate::format::percent(sensitivity, language).into(),
                }
                .show(
                    &self.mouse,
                    |value, up| {
                        let steps = value * 10.0;
                        let steps = if up {
                            (steps + 1e-6).floor() + 1.0
                        } else {
                            (steps - 1e-6).ceil() - 1.0
                        };
                        (steps / 10.0).clamp(MOUSE.0, MOUSE.1)
                    },
                    move |sensitivity, _, cx| {
                        of_mouse.update(cx, |keys, cx| {
                            if let Some(keys) = keys.keys.ready_mut() {
                                keys.mouse_sensitivity = sensitivity;
                            }
                            keys.change(
                                KeyChange::Mouse {
                                    sensitivity,
                                    inverted,
                                },
                                cx,
                            );
                        });
                    },
                    cx,
                ),
            )
            .child(switch(
                "inverted",
                tr(cx, "keys.inverted"),
                inverted,
                move |inverted, _, cx| {
                    of_inverted.update(cx, |keys, cx| {
                        keys.change(
                            KeyChange::Mouse {
                                sensitivity,
                                inverted,
                            },
                            cx,
                        )
                    });
                },
                cx,
            ))
            .when(!collisions.is_empty(), |this| {
                this.child(title(tr(cx, "keys.collisions"), cx))
                    .child(faint(tr(cx, "keys.collisions.about"), cx))
                    .children(collisions)
            })
            .child(faint(tr(cx, "keys.how"), cx))
    }

    /// Another layout takes away what the player has set, so it is asked for.
    fn ask_layout(&mut self, layout: String, cx: &mut Context<Self>) {
        let words = (
            tr(cx, "keys.layout.title"),
            tr(cx, "keys.layout.body"),
            tr(cx, "keys.layout.yes"),
        );
        let this = cx.entity().downgrade();
        self.desk.update(cx, |desk, cx| {
            desk.question(
                words,
                true,
                move |_, cx| {
                    let layout = layout.clone();
                    let _gone = this.update(cx, |keys, cx| keys.change(KeyChange::Layout { layout }, cx));
                },
                cx,
            );
        });
    }

    fn choose(&mut self, place: usize, cx: &mut Context<Self>) {
        self.chosen = self
            .keys
            .ready()
            .and_then(|keys| keys.rows.get(place))
            .map(|row| row.action.clone());
        self.side.set_offset(gpui_kit::Point::default());
        self.stop(cx);
    }
}

impl Render for KeyMap {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.language != look(cx).language {
            self.name_fields(window, cx);
        }
        let p = palette(cx);
        let wide = room(window, cx) >= 1200.0;
        let frame = div().flex().flex_col().flex_1().min_h_0().size_full();
        let keys = match &self.keys {
            Load::Waiting => return frame.child(waiting(tr(cx, "settings.reading"), None, cx)),
            Load::Failed(message) => {
                let again = button("again", Kind::Plain, Some(Icon::Reload), tr(cx, "again"), cx)
                    .on_click(cx.listener(|keys, _, _, cx| keys.load(cx)));
                return frame.child(failed(message, Some(again), cx));
            }
            Load::Ready(keys) => keys.clone(),
        };
        let chosen = self
            .chosen
            .as_ref()
            .and_then(|chosen| keys.rows.iter().position(|row| row.action == *chosen));
        let whole = !wide && (chosen.is_some() || self.more);
        let this = cx.entity();
        let places = segments(
            "place",
            tr(cx, "keys.place"),
            [
                (Place::Driving, tr(cx, "keys.driving")),
                (Place::Walking, tr(cx, "keys.walking")),
            ],
            Some(self.place),
            move |place, _, cx| {
                this.update(cx, |keys, cx| {
                    keys.place = place;
                    keys.chosen = None;
                    keys.load(cx);
                });
            },
            cx,
        );
        let list = if keys.rows.is_empty() {
            any(empty(
                tr(cx, "keys.nothing"),
                tr(cx, "keys.nothing.about"),
                None,
                cx,
            ))
        } else {
            let (of_row, of_pick, of_open) = (cx.entity(), cx.entity(), cx.entity());
            let rows = Rows {
                id: "actions",
                label: tr(cx, "settings.keys"),
                count: keys.rows.len(),
                chosen,
                heading: None,
            };
            any(rows.show(
                &self.list.0,
                &self.list.1,
                move |place, _, cx| of_row.update(cx, |keys, cx| keys.row(place, cx)),
                move |place, _, cx| of_pick.update(cx, |keys, cx| keys.choose(place, cx)),
                move |place, _, cx| {
                    of_open.update(cx, |keys, cx| {
                        keys.choose(place, cx);
                        if let Some(action) = keys.chosen.clone() {
                            keys.listen(action, cx);
                        }
                    });
                },
                cx,
            ))
        };
        let back = button("back", Kind::Quiet, Some(Icon::Left), tr(cx, "keys.back"), cx).on_click(
            cx.listener(|keys, _, _, cx| {
                keys.chosen = None;
                keys.more = false;
                keys.stop(cx);
            }),
        );
        let side = match chosen.and_then(|chosen| keys.rows.get(chosen)) {
            Some(row) => div()
                .flex()
                .flex_col()
                .gap(u(10.0))
                .child(div().flex().child(back))
                .child(self.one(row, cx)),
            None => div()
                .flex()
                .flex_col()
                .gap(u(10.0))
                .when(whole, |this| this.child(div().flex().child(back)))
                .child(self.all(&keys, cx)),
        };
        let side = (wide || whole).then(|| scroll("keys-side", &self.side, side.p(u(12.0))));
        // with little room the layout and the mouse have a page of their own
        let more = (!wide && !whole).then(|| {
            button(
                "layout-and-mouse",
                Kind::Plain,
                Some(Icon::Settings),
                tr(cx, "keys.more"),
                cx,
            )
            .on_click(cx.listener(|keys, _, _, cx| {
                keys.more = true;
                cx.notify();
            }))
        });
        frame
            .when(!whole, |this| {
                this.child(
                    div()
                        .flex()
                        .flex_none()
                        .flex_wrap()
                        .items_center()
                        .gap(u(10.0))
                        .p(u(10.0))
                        .border_b_1()
                        .border_color(ink(p.line))
                        .child(places)
                        .child(div().flex_1().min_w(u(180.0)).child(field(
                            "search-keys",
                            Some(Icon::Key),
                            &self.search,
                            window,
                            cx,
                        )))
                        .children(more)
                        .child(faint(trn(cx, "count.actions", keys.rows.len()), cx)),
                )
            })
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .when(!whole, |this| {
                        this.child(div().flex().flex_col().flex_1().min_w_0().h_full().child(list))
                    })
                    .children(side.map(|side| {
                        let column = div().flex().flex_col().h_full().child(side);
                        if whole {
                            column.flex_1().min_w_0()
                        } else {
                            column
                                .flex_none()
                                .w(u(350.0))
                                .border_l_1()
                                .border_color(ink(p.line))
                        }
                    })),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_leave_room_for_the_name() {
        assert_eq!(fitting(&[]), 0);
        assert_eq!(fitting(&["F4"]), 1);
        assert_eq!(fitting(&["Num +", "Kółko myszy w górę"]), 2);
        assert_eq!(fitting(&["Shift + Num +", "Shift + Kółko myszy w górę"]), 1);
        assert_eq!(fitting(&["Ctrl + Shift + Alt + Page Down and more"]), 1);
    }
}
