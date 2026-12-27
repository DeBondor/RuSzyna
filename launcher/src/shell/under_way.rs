// SPDX-License-Identifier: MPL-2.0
//! What is under way: the game is getting ready, or it runs, perhaps with others on their way into it.

use gpui_kit::prelude::*;
use gpui_kit::{App, Div, Entity, div};

use crate::assets::Icon;
use crate::desk::{Desk, Game};
use crate::text::tr;
use crate::theme::{ink, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::states::bar;
use crate::ui::{Kind, button, lamp, text};

/// One line about the game. Empty when there is none.
pub fn under_way(desk: &Entity<Desk>, cx: &App) -> Div {
    let p = palette(cx);
    let line = div().flex().items_center().gap(u(14.0)).min_h(u(36.0)).w_full();
    match &desk.read(cx).game {
        Game::None => line,
        Game::Starting(progress) => line.child(div().flex_1().min_w_0().child(bar(
            tr(cx, "game.starting"),
            progress.as_ref(),
            cx,
        ))),
        Game::Running { invitation, .. } => {
            let code = invitation
                .as_ref()
                .map(|found| found.code.clone().unwrap_or_else(|| found.link.clone()));
            let words = if code.is_some() {
                "game.open"
            } else {
                "game.running"
            };
            line.child(lamp(p.clear, 1.0))
                .child(div().min_w_0().control().child(text(tr(cx, words))))
                .children(code.map(|code| {
                    div()
                        .max_w(u(320.0))
                        .truncate()
                        .heading()
                        .text_color(ink(p.ink))
                        .child(text(code))
                }))
                .child(div().flex_1())
                .children(invitation.as_ref().map(|found| {
                    let (of, link) = (desk.clone(), found.link.clone());
                    button(
                        "copy-link",
                        Kind::Plain,
                        Some(Icon::Copy),
                        tr(cx, "game.copy"),
                        cx,
                    )
                    .on_click(move |_, _, cx| of.update(cx, |desk, cx| desk.copy(&link, cx)))
                }))
        }
    }
}
