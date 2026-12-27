// SPDX-License-Identifier: MPL-2.0
//! Keys as they are on a keyboard.

use gpui_kit::prelude::*;
use gpui_kit::{App, BoxShadow, Div, Hsla, SharedString, div, point, px};

use crate::theme::{ink, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::text;

/// The lower edge of a key: it is what makes a plain square one.
pub fn edge(colour: Hsla) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: colour,
        offset: point(px(0.0), px(2.0)),
        blur_radius: px(0.0),
        spread_radius: px(0.0),
        inset: false,
    }]
}

/// One key with what is written on it.
#[track_caller]
pub fn cap(label: impl Into<SharedString>, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(u(24.0))
        .min_w(u(24.0))
        .px(u(7.0))
        .rounded(u(4.0))
        .bg(ink(p.chosen))
        .shadow(edge(ink(p.quiet)))
        .data()
        .text_color(ink(p.ink))
        .child(text(label))
}

/// The keys of a combination, as `Shift + Num +` names them.
pub fn split(label: &str) -> impl Iterator<Item = &str> {
    label.split(" + ")
}

/// A combination: its keys beside each other.
pub fn caps(label: &str, cx: &App) -> Div {
    let keys = split(label).enumerate();
    let keys: Vec<_> = keys
        .map(|(place, key)| div().id(("key", place)).child(cap(key.to_owned(), cx)))
        .collect();
    div().flex().flex_none().items_center().gap(u(3.0)).children(keys)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_combination_comes_apart_and_a_plus_stays_whole() {
        assert_eq!(
            split("Ctrl + Shift + A").collect::<Vec<_>>(),
            ["Ctrl", "Shift", "A"]
        );
        assert_eq!(split("Shift + Num +").collect::<Vec<_>>(), ["Shift", "Num +"]);
        assert_eq!(split("F4").collect::<Vec<_>>(), ["F4"]);
    }
}
