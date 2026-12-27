// SPDX-License-Identifier: MPL-2.0
//! What a screen shows when it has nothing to show yet, or nothing at all, and what the launcher has to say.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, App, Div, SharedString, Stateful, Window, div, relative};
use rsz_launcher_core::text::{Level, Message, Notice};

use crate::assets::Icon;
use crate::desk::Progress;
use crate::text::tr;
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::moved;
use crate::ui::{faint, heading, icon, text};

/// The icon, the colour and the word of a level.
pub fn level(level: Level, cx: &App) -> (Icon, u32, SharedString) {
    let p = palette(cx);
    match level {
        Level::Note => (Icon::Note, p.soft, tr(cx, "level.note")),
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
        .gap(u(10.0))
        .prose()
        .child(
            div()
                .id("level")
                .role(gpui_kit::Role::Image)
                .aria_label(name)
                .flex_none()
                .pt(u(2.0))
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

fn beginning(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .items_start()
        .gap(u(12.0))
        .p(u(24.0))
}

/// Nothing is here yet: what will be, and the one way to get it.
pub fn empty(
    name: impl Into<SharedString>,
    about: impl Into<SharedString>,
    deed: Option<Button>,
    cx: &App,
) -> Stateful<Div> {
    beginning("empty")
        .child(heading(name))
        .child(
            div()
                .max_w(u(460.0))
                .prose()
                .text_color(ink(palette(cx).soft))
                .child(text(about)),
        )
        .children(deed.map(|deed| div().pt(u(8.0)).child(deed)))
}

/// It didn't work, why, and the way to try again.
pub fn failed(message: &Message, again: Option<Button>, cx: &App) -> Stateful<Div> {
    let words = message.text(look(cx).language).to_owned();
    beginning("failed")
        .role(gpui_kit::Role::Alert)
        .child(notice(Level::Fault, words, cx).max_w(u(560.0)))
        .children(again)
}

/// It is on its way.
pub fn waiting(words: SharedString, progress: Option<&Progress>, cx: &App) -> Stateful<Div> {
    beginning("waiting").child(div().w_full().max_w(u(420.0)).child(bar(words, progress, cx)))
}

/// A line which fills, or on which something runs when nobody knows how long it takes, with what is being done over it.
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
        .relative()
        .w_full()
        .h(u(2.0))
        .rounded_full()
        .bg(ink(p.line))
        .overflow_hidden();
    let fill = || div().h_full().rounded_full().bg(ink(p.ink));
    let track = match part {
        Some(part) => track.value(part * 100.0).child(Filled(part)),
        None => {
            let run = Animation::new(std::time::Duration::from_millis(1400)).repeat();
            let slide = |cart: Div, at: f32| cart.left(relative(at * 1.25 - 0.25));
            let cart = fill().absolute().w(relative(0.25));
            track
                .indeterminate(true)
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
                .control()
                .child(div().min_w_0().truncate().child(text(words)))
                .children(count.map(|count| div().flex_none().data().child(text(count)))),
        )
        .child(track)
        .child(faint(item.unwrap_or_default(), cx).h(u(18.0)).truncate())
}

/// The part which is done. It goes to a new one instead of jumping there.
#[derive(IntoElement)]
struct Filled(f32);

impl RenderOnce for Filled {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let part = moved("filled", self.0, window, cx);
        div()
            .h_full()
            .w(relative(part.max(0.01)))
            .rounded_full()
            .bg(ink(palette(cx).ink))
    }
}
