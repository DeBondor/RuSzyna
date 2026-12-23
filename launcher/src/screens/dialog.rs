// SPDX-License-Identifier: MPL-2.0
//! What lies over the window and waits for the player.

use std::path::Path;

use gpui_kit::base::Dialog as Frame;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Entity, FontWeight, SharedString, Window, div};
use rsz_launcher_core::play::Ended;
use rsz_launcher_core::run::SafeMode;
use rsz_launcher_core::text::Level;

use crate::assets::Icon;
use crate::desk::{Desk, Dialog, Screen};
use crate::format::duration;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u, veil};
use crate::ui::states::{notice, notices};
use crate::ui::{Kind, any, button, faint, text};

fn sheet(width: f32, window: &Window, cx: &App) -> Div {
    let p = palette(cx);
    let room = window.viewport_size();
    div()
        .flex()
        .flex_col()
        .w(u(width))
        .max_w(room.width * 0.92)
        .max_h(room.height * 0.88)
        .gap(u(14.0))
        .p(u(22.0))
        .rounded(u(4.0))
        .border_1()
        .border_color(ink(p.edge))
        .bg(ink(p.card))
        .text_color(ink(p.ink))
        .shadow_xl()
}

fn name(words: SharedString) -> Div {
    div()
        .text_size(u(20.0))
        .line_height(u(26.0))
        .font_weight(FontWeight::BOLD)
        .child(text(words))
}

fn close(desk: &Entity<Desk>) -> impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut App) + 'static {
    let desk = desk.clone();
    move |_, _, cx| put_away(&desk, cx)
}

fn put_away(desk: &Entity<Desk>, cx: &mut App) {
    desk.update(cx, |desk, cx| {
        desk.dialog = None;
        cx.notify();
    });
}

/// A long text in a frame of its own, exactly as it is. Only so much of it is laid out as anybody reads.
pub fn page(id: &'static str, words: &SharedString, height: f32, cx: &App) -> AnyElement {
    const LONGEST: usize = 60_000;
    let p = palette(cx);
    let shown = match words.char_indices().nth(LONGEST) {
        Some((end, _)) => SharedString::from(format!("{}\n…", &words[..end])),
        None => words.clone(),
    };
    any(div()
        .id(id)
        .track_focus(&cx.focus_handle().tab_stop(true))
        .overflow_y_scroll()
        .max_h(u(height))
        .p(u(12.0))
        .rounded(u(3.0))
        .border_1()
        .border_color(ink(p.rule))
        .bg(ink(p.raised))
        .text_size(u(14.0))
        .line_height(u(20.0))
        .child(text(shown)))
}

/// The page of a file or a text in a dialog.
fn read(
    desk: &Entity<Desk>,
    title: &SharedString,
    words: &SharedString,
    file: Option<&Path>,
    window: &Window,
    cx: &App,
) -> Div {
    let file = file.map(Path::to_owned);
    let open = file.map(|file| {
        button(
            "open-file",
            Kind::Plain,
            Some(Icon::Outside),
            tr(cx, "read.open"),
            cx,
        )
        .on_click(move |_, _, cx| cx.open_with_system(&file))
    });
    let height = f32::from(window.viewport_size().height) / look(cx).scale * 0.6;
    sheet(780.0, window, cx)
        .child(name(title.clone()))
        .child(page("page", words, height, cx))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(u(10.0))
                .children(open)
                .child(button("close", Kind::Go, None, tr(cx, "close"), cx).on_click(close(desk))),
        )
}

fn ended(desk: &Entity<Desk>, ended: &Ended, window: &Window, cx: &App) -> Div {
    let crash = ended.crash.as_ref();
    let message = crash
        .map(|crash| crash.message.trim().to_owned())
        .filter(|message| !message.is_empty());
    let safer = ended.safe_mode != SafeMode::Off;
    let help = desk.clone();
    let again = desk.clone();
    sheet(620.0, window, cx)
        .child(name(tr(cx, "ended.title")))
        .child(div().text_size(u(15.0)).line_height(u(21.0)).child(text(trf(
            cx,
            "ended.about",
            &[("time", &duration(ended.seconds))],
        ))))
        .children(message.map(|message| page("crash", &message.into(), 130.0, cx)))
        .children(notices("ended-notices", &ended.notices, cx))
        .when(safer, |this| {
            this.child(notice(Level::Note, tr(cx, "ended.safe"), cx))
        })
        .child(faint(tr(cx, "ended.report"), cx))
        .child(
            div()
                .flex()
                .flex_wrap()
                .justify_end()
                .gap(u(10.0))
                .child(button("close", Kind::Plain, None, tr(cx, "close"), cx).on_click(close(desk)))
                .child(
                    button("to-help", Kind::Plain, Some(Icon::Help), tr(cx, "ended.help"), cx).on_click(
                        move |_, _, cx| {
                            put_away(&help, cx);
                            help.update(cx, |desk, cx| desk.go(Screen::Help, cx));
                        },
                    ),
                )
                .child(
                    button("drive-again", Kind::Go, Some(Icon::Go), tr(cx, "ended.again"), cx).on_click(
                        move |_, _, cx| {
                            put_away(&again, cx);
                            again.update(cx, |desk, cx| {
                                if let Some(last) = desk.memory.last.clone() {
                                    let mut start = last.start;
                                    start.safe_mode = desk.choice.safe_mode;
                                    desk.play(start, last.scenery, last.train, cx);
                                }
                            });
                        },
                    ),
                ),
        )
}

/// What waits for the player, if anything does.
pub fn dialog(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let of = desk.read(cx).dialog.clone()?;
    let p = palette(cx);
    let (label, content) = match &of {
        Dialog::Ask {
            title,
            body,
            yes,
            grave,
            deed,
        } => {
            let (deed, desk_of_deed) = (deed.clone(), desk.clone());
            let kind = if *grave { Kind::Grave } else { Kind::Go };
            let content = sheet(520.0, window, cx)
                .child(name(title.clone()))
                .child(
                    div()
                        .text_size(u(15.5))
                        .line_height(u(22.0))
                        .child(text(body.clone())),
                )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .justify_end()
                        .gap(u(10.0))
                        .child(button("no", Kind::Plain, None, tr(cx, "no"), cx).on_click(close(desk)))
                        .child(
                            button("yes", kind, None, yes.clone(), cx).on_click(move |_, window, cx| {
                                put_away(&desk_of_deed, cx);
                                deed(window, cx);
                            }),
                        ),
                );
            (title.clone(), content)
        }
        Dialog::Read { title, text, file } => (
            title.clone(),
            read(desk, title, text, file.as_deref(), window, cx),
        ),
        Dialog::Ended(how) => (tr(cx, "ended.title"), ended(desk, how, window, cx)),
    };
    let away = desk.clone();
    let frame = window
        .use_keyed_state("dialog-focus", cx, |_, cx| cx.focus_handle())
        .read(cx)
        .clone();
    if !frame.contains_focused(window, cx) {
        frame.focus(window, cx);
    }
    let dialog = Frame::new(cx)
        .open(true)
        .focus_handle(frame)
        .accessibility_label(label)
        .on_open_change(move |open, _, _, cx| {
            if !open {
                put_away(&away, cx);
            }
        })
        .backdrop(div().size_full().bg(veil(p.paper, 0.75)))
        .popup(content.occlude().font_family(crate::assets::SANS));
    Some(dialog.into_any_element())
}
