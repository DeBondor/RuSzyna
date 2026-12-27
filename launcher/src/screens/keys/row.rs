// SPDX-License-Identifier: MPL-2.0
//! An action and its keys in one row, in which also the new key is pressed and it is said when another action has it.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, Role, SharedString, div};
use rsz_input::Chord;
use rsz_launcher_core::settings::keys::{KeyChange, KeyRow};

use super::lines::{Fate, Line, fate, fitting};
use super::{At, Capture, KeyMap};
use crate::assets::Icon;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::key::caps;
use crate::ui::letters::Letters as _;
use crate::ui::{Kind, any, button, icon_button, ring, silent, text, tip_view};

/// How high each row is.
const ROW: f32 = 44.0;
/// So many letters of keys fit beside the name.
const LETTERS: usize = 34;

impl KeyMap {
    /// A line of the list.
    pub(super) fn row(&self, line: usize, cx: &mut Context<Self>) -> AnyElement {
        let language = look(cx).language;
        let row = match self.lines.get(line) {
            Some(Line::Heading(name)) => {
                let name = name.text(language).to_owned();
                let name = div().heading().child(silent(name));
                return any(div()
                    .flex()
                    .items_end()
                    .h(u(ROW))
                    .px(u(12.0))
                    .pb(u(6.0))
                    .child(name));
            }
            Some(Line::Action(at)) => self.keys().and_then(|keys| keys.rows.get(*at)),
            None => None,
        };
        let Some(row) = row else {
            return any(div().h(u(ROW)));
        };
        let chosen = self.chosen.as_deref() == Some(&row.action);
        let capture = self
            .capture
            .as_ref()
            .filter(|capture| capture.action == row.action);
        let p = palette(cx);
        let about = self.about(row, chosen, capture, cx);
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .control()
                    .truncate()
                    .child(text(row.name.text(language).to_owned())),
            )
            .children(about.map(|(words, matters)| {
                let colour = ink(if matters { p.caution } else { p.soft });
                div().note().truncate().text_color(colour).child(text(words))
            }));
        let right = match capture {
            Some(capture) => self.capturing(capture, cx),
            None if chosen => self.own_keys(row, cx),
            None => self.only_keys(row, cx),
        };
        any(div()
            .flex()
            .items_center()
            .gap(u(16.0))
            .h(u(ROW))
            .pl(u(12.0))
            .pr(u(6.0))
            .child(words)
            .child(right))
    }

    /// What stands under the name, if there is anything to say just now, and whether it matters.
    fn about(
        &self,
        row: &KeyRow,
        chosen: bool,
        capture: Option<&Capture>,
        cx: &Context<Self>,
    ) -> Option<(SharedString, bool)> {
        let language = look(cx).language;
        match capture.map(|capture| &capture.at) {
            Some(At::Listening) => return Some((tr(cx, "keys.press.about"), false)),
            Some(At::Which(..)) => return Some((tr(cx, "keys.which"), false)),
            Some(At::Taken(_, message)) => return Some((message.text(language).to_owned().into(), true)),
            Some(At::Unknown) => return Some((tr(cx, "keys.unknown"), true)),
            None => {}
        }
        match fate(self.keys()?, row) {
            Some(Fate::Loses(collision, winner)) => {
                let values = [
                    ("key", collision.key.label.text(language)),
                    ("action", winner.text(language)),
                ];
                Some((trf(cx, "keys.loses", &values), true))
            }
            Some(Fate::Wins(collision)) => {
                let others = collision.actions.iter().filter(|action| **action != row.name);
                let others: Vec<_> = others.map(|action| action.text(language)).collect();
                let values = [
                    ("key", collision.key.label.text(language)),
                    ("action", &others.join(", ")),
                ];
                Some((trf(cx, "keys.wins", &values), true))
            }
            None => {
                let help = row.help.text(language);
                (chosen && !help.is_empty()).then(|| (help.to_owned().into(), false))
            }
        }
    }

    /// The sign which brings an action back to the keys of the layout.
    fn undo(&self, row: &KeyRow, cx: &mut Context<Self>) -> Option<Button> {
        let action = row.action.clone();
        let words = trf(cx, "keys.reset", &[("name", row.name.text(look(cx).language))]);
        row.changed.then(|| {
            icon_button("reset-key", Icon::Undo, words, cx).on_click(cx.listener(move |keys, _, _, cx| {
                let action = action.clone();
                keys.change(KeyChange::Reset { action }, cx);
            }))
        })
    }

    /// The keys of an action which isn't chosen: only to be read.
    fn only_keys(&self, row: &KeyRow, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let labels: Vec<_> = row.keys.iter().map(|key| key.label.text(language)).collect();
        let fit = fitting(&labels, LETTERS);
        let more = labels.len() - fit;
        let colour = ink(palette(cx).quiet);
        let quiet = |words: SharedString| div().note().text_color(colour).child(text(words));
        let shown = labels.iter().take(fit).enumerate();
        let shown: Vec<_> = shown
            .map(|(place, label)| div().id(("cap", place)).child(caps(label, cx)))
            .collect();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(12.0))
            .pr(u(6.0))
            .children(self.undo(row, cx))
            .children(shown)
            .when(more > 0, |this| this.child(quiet(format!("+{more}").into())))
            .when(labels.is_empty(), |this| this.child(quiet(tr(cx, "keys.none"))))
    }

    /// The keys of the chosen action: each can be changed for another one or taken away, and one can be added.
    fn own_keys(&self, row: &KeyRow, cx: &mut Context<Self>) -> Div {
        let language = look(cx).language;
        let p = palette(cx);
        let keys = row.keys.iter().enumerate().map(|(place, key)| {
            let label = key.label.text(language).to_owned();
            let other = trf(cx, "keys.change", &[("key", &label)]);
            let away = trf(cx, "keys.remove", &[("key", &label)]);
            let (action, chord) = (row.action.clone(), key.chord.clone());
            let (of_away, chord_away) = (action.clone(), chord.clone());
            let tip = other.clone();
            div()
                .id(("own", place))
                .flex()
                .items_center()
                .child(
                    Button::new("other")
                        .accessibility_label(other)
                        .rounded(u(4.0))
                        .cursor_pointer()
                        .hover(|style| style.opacity(0.75))
                        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                        .tooltip(move |_, cx| tip_view(tip.clone(), cx))
                        .on_click(cx.listener(move |keys, _, window, cx| {
                            keys.list.0.focus(window, cx);
                            keys.listen(action.clone(), Some(chord.clone()), cx);
                        }))
                        .child(caps(&label, cx)),
                )
                .child(icon_button("away", Icon::Close, away, cx).on_click(cx.listener(
                    move |keys, _, _, cx| {
                        let change = KeyChange::Remove {
                            action: of_away.clone(),
                            chord: chord_away.clone(),
                        };
                        keys.change(change, cx);
                    },
                )))
        });
        let keys: Vec<_> = keys.collect();
        let action = row.action.clone();
        let add = button("add-key", Kind::Quiet, None, tr(cx, "keys.add"), cx).on_click(cx.listener(
            move |keys, _, window, cx| {
                keys.list.0.focus(window, cx);
                keys.listen(action.clone(), None, cx);
            },
        ));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(4.0))
            .children(self.undo(row, cx))
            .children(keys)
            .child(add)
    }

    /// A key which can be pressed on the screen.
    fn offered(&self, id: &'static str, chord: Chord, cx: &mut Context<Self>) -> Button {
        let p = palette(cx);
        let label = chord.label(match look(cx).language {
            rsz_launcher_core::text::Language::Polish => rsz_input::Language::Polish,
            rsz_launcher_core::text::Language::English => rsz_input::Language::English,
        });
        Button::new(id)
            .accessibility_label(label.clone())
            .rounded(u(4.0))
            .cursor_pointer()
            .hover(|style| style.opacity(0.75))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
            .on_click(cx.listener(move |keys, _, _, cx| keys.give(chord, false, cx)))
            .child(caps(&label, cx))
    }

    /// The new key on its way.
    fn capturing(&self, capture: &Capture, cx: &mut Context<Self>) -> Div {
        let cancel = button("cancel", Kind::Quiet, None, tr(cx, "cancel"), cx)
            .on_click(cx.listener(|keys, _, _, cx| keys.stop(cx)));
        let row = div().flex().flex_none().items_center().gap(u(12.0));
        match &capture.at {
            At::Listening | At::Unknown => row
                .child(
                    div()
                        .id("listening")
                        .role(Role::Status)
                        .control()
                        .strong()
                        .child(text(tr(cx, "keys.press"))),
                )
                .child(cancel),
            At::Which(chord, keypad) => row
                .child(self.offered("main-key", *chord, cx))
                .child(self.offered("keypad-key", *keypad, cx))
                .child(cancel),
            At::Taken(chord, _) => {
                let chord = *chord;
                let (action, instead) = (capture.action.clone(), capture.instead.clone());
                row.child(
                    button("take-key", Kind::Plain, None, tr(cx, "keys.take_away"), cx)
                        .on_click(cx.listener(move |keys, _, _, cx| keys.give(chord, true, cx))),
                )
                .child(
                    button("press-again", Kind::Quiet, None, tr(cx, "keys.other"), cx).on_click(
                        cx.listener(move |keys, _, _, cx| keys.listen(action.clone(), instead.clone(), cx)),
                    ),
                )
                .child(cancel)
            }
        }
    }
}
