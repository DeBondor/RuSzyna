// SPDX-License-Identifier: MPL-2.0
//! What the launcher says for a few seconds, and what is seen while files are held over the window.

use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Div, Entity, ExternalPaths, Role, Window, div};
use rsz_launcher_core::text::Level;

use crate::assets::Icon;
use crate::desk::Desk;
use crate::shell::Shell;
use crate::text::tr;
use crate::theme::{ink, palette, u, veil};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{MOVE, appeared};
use crate::ui::states::level;
use crate::ui::{floating, icon, icon_button, silent, text};

/// The words of the launcher, the newest at the foot.
pub fn notes(desk: &Entity<Desk>, window: &mut Window, cx: &mut Context<Shell>) -> impl IntoElement + use<> {
    let toasts = desk.read(cx).toasts.clone();
    let still = cx.reduce_motion();
    let notes: Vec<_> = toasts
        .into_iter()
        .map(|toast| {
            let (sign, colour, name) = level(toast.level, cx);
            let (id, of) = (toast.id, desk.clone());
            let here = appeared(("note-came", id), MOVE, window, cx);
            floating(cx)
                .id(("note", id))
                .occlude()
                .when(toast.level == Level::Fault, |this| this.role(Role::Alert))
                .relative()
                .top(u(if still { 0.0 } else { 12.0 * (1.0 - here) }))
                .opacity(here)
                .flex_row()
                .items_start()
                .gap(u(10.0))
                .pl(u(14.0))
                .pr(u(8.0))
                .py(u(8.0))
                .child(
                    div()
                        .id("level")
                        .role(Role::Image)
                        .aria_label(name)
                        .flex_none()
                        .pt(u(9.0))
                        .child(icon(sign, 18.0).text_color(ink(colour))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .py(u(8.0))
                        .control()
                        .child(text(toast.text)),
                )
                .child(
                    icon_button("put-away", Icon::Close, tr(cx, "close"), cx)
                        .on_click(move |_, _, cx| of.update(cx, |desk, cx| desk.put_away(id, cx))),
                )
        })
        .collect();
    div()
        .id("notes")
        .role(Role::Status)
        .absolute()
        .bottom(u(20.0))
        .right(u(20.0))
        .w(u(380.0))
        .max_w_full()
        .flex()
        .flex_col()
        .gap(u(8.0))
        .children(notes)
}

/// What is seen while files are held over the window.
pub fn landing(cx: &App) -> Div {
    let p = palette(cx);
    div()
        .absolute()
        .inset_0()
        .flex()
        .flex_col()
        .justify_end()
        .gap(u(8.0))
        .p(u(48.0))
        .opacity(0.0)
        .group_drag_over::<ExternalPaths>("window", |style| style.opacity(1.0))
        .bg(veil(p.ground, 0.9))
        .child(div().board().child(silent(tr(cx, "drop.here"))))
        .child(
            div()
                .max_w(u(560.0))
                .lead()
                .text_color(ink(p.soft))
                .child(silent(tr(cx, "drop.about"))),
        )
}
