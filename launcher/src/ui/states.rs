// SPDX-License-Identifier: MPL-2.0
//! What a screen shows when it has nothing to show yet, or nothing at all, and what the launcher has to say.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, App, Div, SharedString, Stateful, div, relative};
use rsz_launcher_core::text::{Level, Message, Notice};

use crate::assets::Icon;
use crate::desk::Progress;
use crate::text::tr;
use crate::theme::{ink, look, palette, u};
use crate::ui::{faint, icon, text};

/// The icon, the colour and the word of a level.
pub fn level(level: Level, cx: &App) -> (Icon, u32, SharedString) {
    let p = palette(cx);
    match level {
        Level::Note => (Icon::Note, p.note, tr(cx, "level.note")),
        Level::Warning => (Icon::Warning, p.caution, tr(cx, "level.warning")),
        Level::Fault => (Icon::Fault, p.stop, tr(cx, "level.fault")),
    }
}

/// Something the player should know: a sign, whose shape and name tell as much as its colour, and the words.
#[track_caller]
pub fn notice(of: Level, words: impl Into<SharedString>, cx: &App) -> Div {
    let (sign, colour, name) = level(of, cx);
    div()
        .flex()
        .items_start()
        // never wider than its place, also where the others stand at the start of a line
        .max_w_full()
        .gap(u(8.0))
        .text_size(u(14.5))
        .line_height(u(20.0))
        .child(
            div()
                .id("level")
                .role(gpui_kit::Role::Image)
                .aria_label(name)
                .flex_none()
                .pt(u(1.0))
                .child(icon(sign, 18.0).text_color(ink(colour))),
        )
        .child(div().flex_1().min_w_0().child(text(words)))
}

/// What the launcher reported, each with an id of its own.
pub fn notices(id: &'static str, all: &[Notice], cx: &App) -> Option<Stateful<Div>> {
    if all.is_empty() {
        return None;
    }
    let language = look(cx).language;
    let rows = all.iter().enumerate().map(|(place, one)| {
        let words = one.message.text(language).to_owned();
        div().id(("notice", place)).child(notice(one.level, words, cx))
    });
    Some(div().id(id).flex().flex_col().gap(u(8.0)).children(rows))
}

fn middle(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .items_center()
        .justify_center()
        .gap(u(12.0))
        .p(u(24.0))
}

/// Nothing is here, and what one can do about it.
pub fn empty(
    sign: Icon,
    name: SharedString,
    about: SharedString,
    deed: Option<Button>,
    cx: &App,
) -> Stateful<Div> {
    let p = palette(cx);
    middle("empty")
        .child(icon(sign, 40.0).text_color(ink(p.edge)))
        .child(
            div()
                .text_size(u(19.0))
                .line_height(u(25.0))
                .font_weight(gpui_kit::FontWeight::BOLD)
                .text_center()
                .child(text(name)),
        )
        .child(faint(about, cx).max_w(u(460.0)).text_center())
        .children(deed)
}

/// It didn't work, why, and the way to try again.
pub fn failed(message: &Message, again: Option<Button>, cx: &App) -> Stateful<Div> {
    let p = palette(cx);
    middle("failed")
        .role(gpui_kit::Role::Alert)
        .child(icon(Icon::Fault, 40.0).text_color(ink(p.stop)))
        .child(
            div()
                .max_w(u(520.0))
                .text_size(u(16.0))
                .line_height(u(23.0))
                .text_center()
                .child(text(message.text(look(cx).language).to_owned())),
        )
        .children(again)
}

/// It is on its way.
pub fn waiting(words: SharedString, progress: Option<&Progress>, cx: &App) -> Stateful<Div> {
    middle("waiting").child(
        div()
            .w(relative(0.8))
            .max_w(u(420.0))
            .child(bar(words, progress, cx)),
    )
}

/// A bar which fills, or runs when nobody knows how long it takes, with what is being done over it.
pub fn bar(words: SharedString, progress: Option<&Progress>, cx: &App) -> Div {
    let p = palette(cx);
    let language = look(cx).language;
    let told = progress
        .map(|progress| progress.text.text(language))
        .filter(|told| !told.is_empty());
    let words = told.map_or(words, |told| told.to_owned().into());
    let part = progress.and_then(Progress::part);
    let count = part.map(|part| crate::format::percent(part.into(), language));
    let item = progress
        .map(|progress| progress.item.clone())
        .filter(|item| !item.is_empty());
    let track = gpui_kit::base::Progress::new("bar")
        .accessibility_label(words.clone())
        .w_full()
        .h(u(8.0))
        .rounded(u(1.0))
        .border_1()
        .border_color(ink(p.edge))
        .bg(ink(p.raised))
        .overflow_hidden();
    let fill = || div().h_full().bg(ink(p.accent));
    let track = match part {
        Some(part) => track
            .value(part * 100.0)
            .child(fill().w(relative(part.max(0.01)))),
        None => {
            let run = Animation::new(std::time::Duration::from_millis(1600)).repeat();
            let slide = |cart: Div, at: f32| cart.left(relative(at * 1.25 - 0.25));
            let cart = fill().absolute().w(relative(0.25));
            track
                .indeterminate(true)
                .relative()
                .child(cart.with_animation("run", run, slide))
        }
    };
    div()
        .flex()
        .flex_col()
        .gap(u(8.0))
        .child(
            div()
                .flex()
                .justify_between()
                .gap(u(12.0))
                .text_size(u(15.0))
                .line_height(u(20.0))
                .child(div().min_w_0().truncate().child(text(words)))
                .children(count.map(|count| {
                    div()
                        .flex_none()
                        .font_family(crate::assets::MONO)
                        .child(text(count))
                })),
        )
        .child(track)
        .child(faint(item.unwrap_or_default(), cx).h(u(19.0)).truncate())
}
