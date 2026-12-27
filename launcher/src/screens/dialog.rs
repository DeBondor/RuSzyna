// SPDX-License-Identifier: MPL-2.0
//! What lies over the window and waits for the player: a question, a text to read, and what happened when the game ended badly.

mod document;

use std::path::Path;

use gpui_kit::base::{Button, Dialog as Frame};
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Div, Entity, FocusHandle, Role, ScrollHandle, SharedString, Window, div};
use rsz_launcher_core::play::Ended;
use rsz_launcher_core::run::SafeMode;

use self::document::{Part, columns, parts};
use crate::desk::{Deed, Desk, Dialog, Screen};
use crate::format::duration;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{MOVE, appeared};
use crate::ui::{Kind, any, button, floating, height, scroll, silent, text};

/// So much of the window is seen darker behind a dialog.
const BEHIND: f32 = 0.55;
/// So far below its place a dialog comes from.
const BELOW: f32 = 8.0;
/// Only so much of a text is laid out as anybody reads.
const LONGEST: usize = 60_000;

/// Which buttons of a dialog have the keyboard first, and where its text is scrolled to.
struct Held {
    frame: FocusHandle,
    first: FocusHandle,
    scroll: ScrollHandle,
}

fn sheet(width: f32, window: &Window, cx: &App) -> Div {
    let room = window.viewport_size();
    floating(cx)
        .w(u(width))
        .max_w(room.width * 0.94)
        .max_h(room.height * 0.9)
        .gap(u(16.0))
        .p(u(24.0))
}

fn name(words: SharedString) -> impl IntoElement {
    div()
        .id("name-of-the-dialog")
        .role(Role::Heading)
        .aria_level(2)
        .aria_label(words.clone())
        .flex_none()
        .heading()
        .child(silent(words))
}

/// The buttons under the text: what is done first, then the ways out.
fn deeds() -> Div {
    div().flex().flex_none().flex_wrap().gap(u(8.0)).pt(u(8.0))
}

fn put_away(desk: &Entity<Desk>, cx: &mut App) {
    desk.update(cx, |desk, cx| {
        desk.dialog = None;
        cx.notify();
    });
}

fn closes(desk: &Entity<Desk>, button: Button) -> Button {
    let desk = desk.clone();
    button.on_click(move |_, _, cx| put_away(&desk, cx))
}

/// The beginning of a text, as far as it is shown.
fn beginning(words: &str) -> String {
    match words.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}\n…", words.get(..end).unwrap_or_default()),
        None => words.to_owned(),
    }
}

/// The parts of a document below each other.
fn laid_out(words: &str, cx: &App) -> Div {
    let p = palette(cx);
    let mut before = false;
    let rows = parts(words).into_iter().enumerate().map(|(place, part)| {
        let row = div().id(("part", place));
        let item = matches!(part, Part::Item(..));
        // the lines of a list are nearer to each other than paragraphs
        let gap = match &part {
            _ if place == 0 => 0.0,
            Part::Heading(_) => 24.0,
            Part::Item(..) if before => 4.0,
            _ => 10.0,
        };
        before = item;
        let row = row.pt(u(gap));
        match part {
            Part::Heading(words) => row
                .role(Role::Heading)
                .aria_level(3)
                .aria_label(words.clone())
                .lead()
                .strong()
                .child(silent(words)),
            Part::Paragraph(words) => row.prose().child(text(words)),
            Part::Item(number, words) => row
                .flex()
                .prose()
                .child(
                    div()
                        .flex_none()
                        .w(u(28.0))
                        .text_color(ink(p.quiet))
                        .child(silent(
                            number.map_or_else(|| "–".to_owned(), |number| format!("{number}.")),
                        )),
                )
                .child(div().flex_1().min_w_0().child(text(words))),
            Part::Table(words) if let Some(columns) = columns(&words) => {
                let columns = columns.into_iter().map(|cells| {
                    let cells = cells
                        .into_iter()
                        .map(|cell| div().whitespace_nowrap().child(text(cell)));
                    div().flex().flex_col().children(cells)
                });
                row.data().flex().gap(u(32.0)).overflow_hidden().children(columns)
            }
            Part::Table(words) => row
                .data()
                .whitespace_nowrap()
                .overflow_hidden()
                .child(text(words)),
        }
    });
    div().flex().flex_col().children(rows.collect::<Vec<_>>())
}

/// The lines of a log, a report or a command exactly as they are.
fn as_it_is(words: &str) -> Div {
    div().data().child(text(beginning(words)))
}

/// A text to read. A document is set for reading, everything else keeps its lines.
fn read(
    desk: &Entity<Desk>,
    title: &SharedString,
    words: &SharedString,
    file: Option<&Path>,
    held: &Held,
    window: &Window,
    cx: &App,
) -> Div {
    let content = match file {
        Some(_) => laid_out(&beginning(words), cx),
        None => as_it_is(words),
    };
    let open = file.map(Path::to_owned).map(|file| {
        button("open-file", Kind::Quiet, None, tr(cx, "read.open"), cx)
            .on_click(move |_, _, cx| cx.open_with_system(&file))
    });
    let most = height(window, cx) * 0.9 - 200.0;
    // prose is at most 720 wide, and beside it is the room for the bar; a few short words need less
    let short = words.len() < 2_000 && words.lines().all(|line| line.chars().count() <= 60);
    sheet(if short { 560.0 } else { 787.0 }, window, cx)
        .child(name(title.clone()))
        .child(
            div()
                .flex()
                .flex_1()
                .min_h(u(60.0))
                .max_h(u(most.max(120.0)))
                .ml(u(-5.0))
                .child(scroll("page", &held.scroll, content)),
        )
        .child(
            deeds()
                .child(closes(
                    desk,
                    button("close", Kind::Go, None, tr(cx, "close"), cx).track_focus(&held.first),
                ))
                .children(open),
        )
}

/// A question. The word for yes says what is done, and what takes something away isn't under the Enter key at once.
fn ask(
    desk: &Entity<Desk>,
    (title, body, yes): (&SharedString, &SharedString, &SharedString),
    grave: bool,
    deed: &Deed,
    held: &Held,
    window: &Window,
    cx: &App,
) -> Div {
    let (deed, of) = (deed.clone(), desk.clone());
    let kind = if grave { Kind::Grave } else { Kind::Go };
    let yes = button("yes", kind, None, yes.clone(), cx)
        .when(!grave, |this| this.track_focus(&held.first))
        .on_click(move |_, window, cx| {
            put_away(&of, cx);
            deed(window, cx);
        });
    let no =
        button("no", Kind::Quiet, None, tr(cx, "no"), cx).when(grave, |this| this.track_focus(&held.first));
    let paragraphs = body.split("\n\n").enumerate().map(|(place, words)| {
        div()
            .id(("paragraph", place))
            .prose()
            .child(text(words.to_owned()))
    });
    let paragraphs: Vec<_> = paragraphs.collect();
    sheet(480.0, window, cx)
        .child(name(title.clone()))
        .child(
            div()
                .id("question")
                .flex()
                .flex_col()
                .min_h_0()
                .gap(u(10.0))
                .overflow_y_scroll()
                .children(paragraphs),
        )
        .child(deeds().child(yes).child(closes(desk, no)))
}

fn ended(desk: &Entity<Desk>, ended: &Ended, held: &Held, window: &Window, cx: &App) -> Div {
    let message = ended.crash.as_ref().map(|crash| crash.message.trim());
    let message = message.filter(|message| !message.is_empty());
    let safer = ended.safe_mode != SafeMode::Off;
    let (help, of) = (desk.clone(), desk.clone());
    let again = tr(cx, if safer { "ended.again.safe" } else { "ended.again" });
    let again = button("drive-again", Kind::Go, None, again, cx)
        .track_focus(&held.first)
        .on_click(move |_, _, cx| {
            put_away(&of, cx);
            of.update(cx, |desk, cx| {
                if let Some((mut start, scenery, train)) = desk.begun.clone() {
                    start.safe_mode = desk.choice.safe_mode;
                    desk.play(start, scenery, train, cx);
                }
            });
        });
    let help = button("to-help", Kind::Plain, None, tr(cx, "ended.help"), cx).on_click(move |_, _, cx| {
        put_away(&help, cx);
        help.update(cx, |desk, cx| desk.go(Screen::Help, cx));
    });
    let about = trf(cx, "ended.about", &[("time", &duration(ended.seconds))]);
    // what happened, in the words of the game below it, and then what is next
    let language = look(cx).language;
    let causes = ended.notices.iter().map(|notice| notice.message.text(language));
    let causes = causes.map(|words| div().prose().child(text(words.to_owned())));
    // its own words are in one language and for whoever mends it: only where nothing says it better
    let exactly = message
        .filter(|_| ended.notices.is_empty())
        .map(|message| as_it_is(message).text_color(ink(palette(cx).soft)));
    let next = if safer {
        format!("{about} {}", tr(cx, "ended.safe"))
    } else {
        about.into()
    };
    let told = div()
        .flex()
        .flex_col()
        .gap(u(10.0))
        .children(causes.collect::<Vec<_>>())
        .children(exactly)
        .child(div().prose().child(text(next)));
    sheet(560.0, window, cx)
        .child(name(tr(cx, "ended.title")))
        .child(
            div()
                .id("what-happened")
                .min_h_0()
                .overflow_y_scroll()
                .child(told),
        )
        .child(deeds().child(again).child(help).child(closes(
            desk,
            button("close", Kind::Quiet, None, tr(cx, "close"), cx),
        )))
}

/// Tells one dialog from the next, so that each comes in by itself.
fn key(of: &Dialog) -> SharedString {
    match of {
        Dialog::Ask { title, body, .. } => format!("ask {title} {body}").into(),
        Dialog::Read { title, text, .. } => format!("read {title} {}", text.len()).into(),
        Dialog::Ended(how) => format!("ended {}", how.seconds).into(),
    }
}

/// What waits for the player, if anything does.
pub fn dialog(desk: &Entity<Desk>, window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    let of = desk.read(cx).dialog.clone()?;
    let key = key(&of);
    let held = window.use_keyed_state(key.clone(), cx, |_, cx| Held {
        frame: cx.focus_handle(),
        first: cx.focus_handle(),
        scroll: ScrollHandle::new(),
    });
    let held = held.read(cx);
    let held = Held {
        frame: held.frame.clone(),
        first: held.first.clone(),
        scroll: held.scroll.clone(),
    };
    let (label, content) = match &of {
        Dialog::Ask {
            title,
            body,
            yes,
            grave,
            deed,
        } => {
            let content = ask(desk, (title, body, yes), *grave, deed, &held, window, cx);
            (title.clone(), content)
        }
        Dialog::Read { title, text, file } => (
            title.clone(),
            read(desk, title, text, file.as_deref(), &held, window, cx),
        ),
        Dialog::Ended(how) => (tr(cx, "ended.title"), ended(desk, how, &held, window, cx)),
    };
    // the keyboard goes into the dialog and stays there
    if !held.frame.contains_focused(window, cx) {
        held.first.focus(window, cx);
    }
    let here = appeared(SharedString::from(format!("come {key}")), MOVE, window, cx);
    let below = if cx.reduce_motion() {
        0.0
    } else {
        BELOW * (1.0 - here)
    };
    let away = desk.clone();
    let dialog = Frame::new(cx)
        .open(true)
        .focus_handle(held.frame)
        .accessibility_label(label)
        .on_open_change(move |open, _, _, cx| {
            if !open {
                put_away(&away, cx);
            }
        })
        .backdrop(div().size_full().bg(gpui_kit::black().opacity(BEHIND * here)))
        .popup(any(content.relative().top(u(below)).opacity(here).occlude()));
    Some(dialog.into_any_element())
}
