// SPDX-License-Identifier: MPL-2.0
//! The rows of the help. One line says what it is about, and the rest opens below it.

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, Context, Div, ElementId, SharedString, Window, div};

use super::Help;
use crate::assets::Icon;
use crate::theme::{ink, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{MOVE, appeared};
use crate::ui::{icon, ring, silent, text};

/// Which row it is, for as long as the page is there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(super) enum Which {
    /// Something which was found, by its words.
    Finding(String),
    /// What the game wrote down when it stopped.
    Note,
    /// Something which goes wrong often.
    Trouble(super::troubles::Trouble),
    /// The report of a crash, by its id.
    Crash(String),
}

/// What a row says while it is shut.
pub(super) struct Line {
    pub(super) which: Which,
    pub(super) id: ElementId,
    /// Before the words, where there is something to tell by a sign.
    pub(super) sign: Option<AnyElement>,
    pub(super) name: SharedString,
    /// A second line, smaller.
    pub(super) about: Option<SharedString>,
}

/// How far the words of a row stand from its edge when there is a sign before them.
const INDENT: f32 = 30.0;

/// The first sentence of what was found, and the rest of it. A full stop inside of a number, a path or an address ends nothing.
pub(super) fn first_sentence(words: &str) -> (&str, Option<&str>) {
    let end = words.char_indices().find(|(at, letter)| {
        let after = words.get(at + letter.len_utf8()..).unwrap_or_default();
        let mut next = after.chars();
        matches!(letter, '.' | '!' | '?')
            && next.next() == Some(' ')
            && next.next().is_some_and(char::is_uppercase)
    });
    match end {
        Some((at, letter)) => {
            let (first, rest) = words.split_at(at + letter.len_utf8());
            (first, Some(rest.trim_start()))
        }
        None => (words, None),
    }
}

impl Help {
    /// Whether a row is open: as the player left it, or else as it is `at_first`.
    pub(super) fn is_open(&self, which: &Which, at_first: bool) -> bool {
        self.turned.get(which).copied().unwrap_or(at_first)
    }

    /// A row, and below it what it opens to. One which has nothing more to say is no button.
    pub(super) fn opening(
        &self,
        line: Line,
        at_first: bool,
        more: Option<AnyElement>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = palette(cx);
        let open = more.is_some() && self.is_open(&line.which, at_first);
        let indent = if line.sign.is_some() { INDENT } else { 0.0 };
        let words = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .items_start()
            .text_left()
            .child(div().control().max_w_full().child(silent(line.name.clone())))
            .children(line.about.clone().map(|about| {
                div()
                    .note()
                    .max_w_full()
                    .text_color(ink(p.soft))
                    .child(silent(about))
            }));
        let sign = line
            .sign
            .map(|sign| div().flex().flex_none().w(u(INDENT)).child(sign));
        let Some(more) = more else {
            return div()
                .flex()
                .items_center()
                .min_h(u(52.0))
                .py(u(8.0))
                .children(sign)
                .child(div().flex_1().min_w_0().control().child(text(line.name)));
        };
        let label = match &line.about {
            Some(about) => SharedString::from(format!("{}, {about}", line.name)),
            None => line.name.clone(),
        };
        let which = line.which;
        // it comes in from above by a few points, and only when the player opened it
        let part = if open && self.turned.contains_key(&which) && !cx.reduce_motion() {
            appeared((line.id.clone(), "more"), MOVE, window, cx)
        } else {
            1.0
        };
        let row = Button::new(line.id)
            .accessibility_label(label)
            .aria_expanded(open)
            .w_full()
            .justify_start()
            .min_h(u(52.0))
            .py(u(8.0))
            .px(u(12.0))
            .rounded(u(6.0))
            .cursor_pointer()
            .hover(move |style| style.bg(ink(p.hover)))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
            .on_click(cx.listener(move |help, _, _, cx| {
                help.turned.insert(which.clone(), !open);
                cx.notify();
            }))
            .children(sign)
            .child(words)
            .child(
                div()
                    .flex_none()
                    .pl(u(16.0))
                    .child(icon(if open { Icon::Down } else { Icon::Right }, 18.0).text_color(ink(p.quiet))),
            );
        div()
            .flex()
            .flex_col()
            // the words of all rows stand below the heading, and the ground of the chosen one around them
            .mx(u(-12.0))
            .child(row)
            .when(open, |this| {
                this.child(
                    div()
                        .relative()
                        .top(u(-6.0 * (1.0 - part)))
                        .opacity(part)
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(u(12.0))
                        .pl(u(12.0 + indent))
                        .pr(u(46.0))
                        .pt(u(6.0))
                        .pb(u(20.0))
                        .child(more),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::first_sentence;

    #[test]
    fn the_first_sentence_stands_in_the_row() {
        assert_eq!(first_sentence("Wszystko gra."), ("Wszystko gra.", None));
        assert_eq!(
            first_sentence("Są dwie karty. Gra powinna używać pierwszej. Sprawdź."),
            ("Są dwie karty.", Some("Gra powinna używać pierwszej. Sprawdź."))
        );
    }

    #[test]
    fn a_stop_inside_of_a_number_or_a_path_ends_nothing() {
        let words = "Na dysku z D:\\gra.v2 jest 1.5 GiB. Większe dodatki się nie zmieszczą.";
        let first = "Na dysku z D:\\gra.v2 jest 1.5 GiB.";
        assert_eq!(first_sentence(words).0, first);
        assert_eq!(first_sentence("Zob. np. www.example.org").1, None);
        assert_eq!(first_sentence(""), ("", None));
    }
}
