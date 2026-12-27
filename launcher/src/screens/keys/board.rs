// SPDX-License-Identifier: MPL-2.0
//! The keyboard itself: which keys do something already and which are free, with nothing held or with Shift, Ctrl and Alt. A key pressed
//! on it shows what it does, or is given to the action which waits for one.

use std::collections::HashMap;

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{Context, Div, SharedString, Stateful, div};
use rsz_input::{Chord, Key, Modifiers};
use rsz_launcher_core::settings::keys::Keys;

use super::KeyMap;
use super::lines::clash;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette};
use crate::ui::key::edge;
use crate::ui::letters::Letters as _;
use crate::ui::{ring, silent, tip_view};

/// Where a key is, in widths of a letter key: from the left, from the top, how wide, how high.
type Place = (Key, f32, f32, f32, f32);

/// How wide the whole is, in widths of a letter key.
pub const ACROSS: f32 = 23.1;
/// How high it is.
pub const DOWN: f32 = 6.25;

/// All keys which are drawn: the usual keyboard with 104 keys.
fn places() -> Vec<Place> {
    use Key::*;
    let mut places = Vec::new();
    let mut row = |from: f32, top: f32, keys: &[(Key, f32)]| {
        let mut left = from;
        for (key, wide) in keys {
            places.push((*key, left, top, *wide, 1.0));
            left += wide;
        }
    };
    let single = |keys: &[Key]| keys.iter().map(|key| (*key, 1.0)).collect::<Vec<_>>();
    // their names are longer than a letter
    let wide = |keys: &[Key]| keys.iter().map(|key| (*key, 1.2)).collect::<Vec<_>>();
    row(0.0, 0.0, &[(Escape, 1.0)]);
    row(2.0, 0.0, &single(&[F1, F2, F3, F4]));
    row(6.5, 0.0, &single(&[F5, F6, F7, F8]));
    row(11.0, 0.0, &single(&[F9, F10, F11, F12]));
    row(15.25, 0.0, &wide(&[PrintScreen, ScrollLock, Pause]));
    let digits = [
        Backquote, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0, Minus,
        Equal,
    ];
    row(0.0, 1.25, &single(&digits));
    row(13.0, 1.25, &[(Backspace, 2.0)]);
    row(15.25, 1.25, &wide(&[Insert, Home, PageUp]));
    row(
        19.1,
        1.25,
        &single(&[NumLock, NumDivide, NumMultiply, NumSubtract]),
    );
    row(0.0, 2.25, &[(Tab, 1.5)]);
    row(
        1.5,
        2.25,
        &single(&[Q, W, E, R, T, Y, U, I, O, P, BracketLeft, BracketRight]),
    );
    row(13.5, 2.25, &[(Backslash, 1.5)]);
    row(15.25, 2.25, &wide(&[Delete, End, PageDown]));
    row(19.1, 2.25, &single(&[Num7, Num8, Num9]));
    row(0.0, 3.25, &[(CapsLock, 1.75)]);
    row(
        1.75,
        3.25,
        &single(&[A, S, D, F, G, H, J, K, L, Semicolon, Quote]),
    );
    row(12.75, 3.25, &[(Enter, 2.25)]);
    row(19.1, 3.25, &single(&[Num4, Num5, Num6]));
    row(0.0, 4.25, &[(LeftShift, 2.25)]);
    row(2.25, 4.25, &single(&[Z, X, C, V, B, N, M, Comma, Period, Slash]));
    row(12.25, 4.25, &[(RightShift, 2.75)]);
    row(16.45, 4.25, &[(Up, 1.2)]);
    row(19.1, 4.25, &single(&[Num1, Num2, Num3]));
    let last = [
        (LeftCtrl, 1.5),
        (LeftSuper, 1.0),
        (LeftAlt, 1.5),
        (Space, 5.8),
        (RightAlt, 1.5),
        (RightSuper, 1.0),
        (Menu, 1.2),
        (RightCtrl, 1.5),
    ];
    row(0.0, 5.25, &last);
    row(15.25, 5.25, &wide(&[Left, Down, Right]));
    row(19.1, 5.25, &[(Num0, 2.0), (NumDecimal, 1.0)]);
    // the only two which are higher than the others
    places.push((NumAdd, 22.1, 2.25, 1.0, 2.0));
    places.push((NumEnter, 22.1, 4.25, 1.0, 2.0));
    places
}

/// What is written on a key: shorter than its name, which has to fit into a line of text.
fn sign(key: Key, name: &str) -> String {
    let short = match key {
        Key::Left => "←",
        Key::Right => "→",
        Key::Up => "↑",
        Key::Down => "↓",
        Key::Backspace => "Back",
        Key::Insert => "Ins",
        Key::Delete => "Del",
        Key::PageUp => "PgUp",
        Key::PageDown => "PgDn",
        Key::PrintScreen => "PrSc",
        Key::ScrollLock => "ScLk",
        Key::Pause => "Pause",
        Key::CapsLock => "Caps",
        Key::NumLock => "Num",
        Key::NumEnter => "Ent",
        Key::LeftShift | Key::RightShift => "Shift",
        Key::LeftCtrl | Key::RightCtrl => "Ctrl",
        Key::LeftAlt | Key::RightAlt => "Alt",
        Key::LeftSuper | Key::RightSuper => "Win",
        _ => name.strip_prefix("Num ").unwrap_or(name),
    };
    short.to_owned()
}

/// The modifiers with one of them turned over.
fn turned(mut held: Modifiers, key: Key) -> Modifiers {
    match key {
        Key::LeftShift | Key::RightShift => held.shift = !held.shift,
        Key::LeftCtrl | Key::RightCtrl => held.ctrl = !held.ctrl,
        Key::LeftAlt | Key::RightAlt => held.alt = !held.alt,
        _ => {}
    }
    held
}

/// Whether a modifier key is among those held.
fn is_held(held: Modifiers, key: Key) -> bool {
    match key {
        Key::LeftShift | Key::RightShift => held.shift,
        Key::LeftCtrl | Key::RightCtrl => held.ctrl,
        Key::LeftAlt | Key::RightAlt => held.alt,
        _ => false,
    }
}

impl KeyMap {
    /// The keyboard, with letter keys of this width.
    pub(super) fn board(
        &self,
        keys: &Keys,
        unit: f32,
        held: Modifiers,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = palette(cx);
        let language = look(cx).language;
        let mut does: HashMap<&str, SharedString> = HashMap::new();
        for row in &keys.rows {
            for key in &row.keys {
                // of several the last one is what it does
                does.insert(&key.chord, row.name.text(language).to_owned().into());
            }
        }
        let own: Vec<&str> = self
            .chosen_row()
            .map(|row| row.keys.iter().map(|key| key.chord.as_str()).collect())
            .unwrap_or_default();
        let size = |units: f32| gpui_kit::rems(units * unit / 16.0);
        let caps = places().into_iter().map(|(key, left, top, wide, high)| {
            let chord = Chord::new(key, held);
            let name = chord.to_string();
            let does = does.get(name.as_str()).cloned();
            let is_own = own.contains(&name.as_str()) || self.wanted.key == Some(chord);
            let down = is_held(held, key);
            let clashes = clash(keys, &name).is_some();
            let label = chord.label(match language {
                rsz_launcher_core::text::Language::Polish => rsz_input::Language::Polish,
                rsz_launcher_core::text::Language::English => rsz_input::Language::English,
            });
            let told: SharedString = match &does {
                Some(does) => format!("{label}: {does}").into(),
                None => trf(cx, "keys.free", &[("key", &label)]),
            };
            let (ground, words, lower) = match (is_own || down, does.is_some()) {
                (true, _) => (p.ink, p.ground, p.quiet),
                (false, true) => (p.chosen, p.ink, p.quiet),
                (false, false) => (p.raised, p.quiet, p.line),
            };
            let tip = told.clone();
            let button = Button::new(SharedString::from(format!("key-{}", key.name())))
                .accessibility_label(told)
                // a hundred keys aren't gone through one by one: the list does the same
                .tab_stop(false)
                .size_full()
                .rounded(gpui_kit::rems(4.0 / 16.0))
                .bg(ink(ground))
                .shadow(edge(ink(lower)))
                .text_color(ink(if clashes && !is_own { p.caution } else { words }))
                .note()
                .cursor_pointer()
                .hover(move |style| style.opacity(0.8))
                .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                .tooltip(move |_, cx| tip_view(tip.clone(), cx))
                .on_click(cx.listener(move |keys, _, window, cx| keys.pressed_on_board(key, window, cx)))
                .child(silent(sign(key, key.label(rsz_input::Language::English))));
            div()
                .absolute()
                .left(size(left))
                .top(size(top))
                .w(size(wide))
                .h(size(high))
                .pr(gpui_kit::rems(3.0 / 16.0))
                .pb(gpui_kit::rems(5.0 / 16.0))
                .child(button)
        });
        let caps: Vec<_> = caps.collect();
        div()
            .id("board")
            .role(gpui_kit::Role::Group)
            .aria_label(tr(cx, "keys.board"))
            .relative()
            .flex_none()
            .w(size(ACROSS))
            .h(size(DOWN))
            .children(caps)
    }

    /// A key of the drawn keyboard: a modifier is held or let go; any other is given to the action which waits, or shows what it does.
    fn pressed_on_board(&mut self, key: Key, _: &mut gpui_kit::Window, cx: &mut Context<Self>) {
        if key.is_modifier() {
            self.held = turned(self.held, key);
            cx.notify();
            return;
        }
        let chord = Chord::new(key, self.held);
        if self.waits() {
            self.give(chord, false, cx);
            return;
        }
        self.wanted.key = (self.wanted.key != Some(chord)).then_some(chord);
        self.sort(cx);
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn the_keys_lie_beside_each_other_and_none_twice() {
        let places = places();
        assert_eq!(places.len(), 104);
        let different: HashSet<_> = places.iter().map(|place| place.0).collect();
        assert_eq!(different.len(), places.len());
        for (at, (key, left, top, wide, high)) in places.iter().enumerate() {
            assert!(left + wide <= ACROSS && top + high <= DOWN, "{key:?} is outside");
            for (other, x, y, w, h) in &places[at + 1..] {
                let apart = left + wide <= *x + 0.001
                    || x + w <= *left + 0.001
                    || top + high <= *y + 0.001
                    || y + h <= *top + 0.001;
                assert!(apart, "{key:?} lies on {other:?}");
            }
        }
    }

    #[test]
    fn a_modifier_is_held_until_it_is_pressed_again() {
        let held = turned(Modifiers::NONE, Key::LeftShift);
        assert!(is_held(held, Key::RightShift) && !is_held(held, Key::LeftCtrl));
        assert_eq!(turned(held, Key::RightShift), Modifiers::NONE);
        assert_eq!(turned(held, Key::A), held);
    }
}
