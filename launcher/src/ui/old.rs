// SPDX-License-Identifier: MPL-2.0
//! What screens which wait for their new look still use. It goes away with the last of them.
#![allow(missing_docs)]

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, SharedString, div};

use crate::theme::{ink, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::text;

pub const MONO: &str = crate::assets::SEMI;

pub fn card(_: &App) -> Div {
    div().flex().flex_col()
}

#[track_caller]
pub fn title(words: impl Into<SharedString>, _: &App) -> Div {
    div()
        .flex()
        .items_center()
        .gap(u(8.0))
        .pb(u(6.0))
        .heading()
        .child(text(words))
}

pub fn head(name: SharedString, _: SharedString, _: &App) -> Div {
    div().flex().flex_none().child(crate::ui::title(name))
}

pub fn mark(on: bool, cx: &App) -> Div {
    div()
        .absolute()
        .left_0()
        .top_0()
        .bottom_0()
        .w(u(4.0))
        .when(on, |this| this.bg(ink(palette(cx).ink)))
}

pub fn large(id: &'static str, words: SharedString, cx: &App) -> gpui_kit::base::Button {
    crate::ui::button(id, crate::ui::Kind::Go, None, words, cx)
}
