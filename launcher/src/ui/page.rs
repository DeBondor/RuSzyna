// SPDX-License-Identifier: MPL-2.0
//! The two ways a page is laid out. One which tells of something has a board on the left and beside it what was chosen, with its picture.
//! One to work on has its title, its parts below each other on the left, and the work beside them on the plain ground.

use std::hash::Hash;
use std::rc::Rc;

use gpui_kit::base::Button;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, ElementId, Role, ScrollHandle, SharedString, Stateful, Window, div, px,
};

use crate::shell::BAR;
use crate::stage::likeness::HEIGHT;
use crate::stage::photograph::Place;
use crate::theme::{ink, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{Along, Mark, Shape};
use crate::ui::{ring, room, scroll, silent, text};

/// The width of the board.
pub const LIST: f32 = 404.0;
/// With less room than this the board and what is beside it take turns.
pub const TWO: f32 = 940.0;
/// The rail lies so high over the foot of its part.
pub const RAIL: f32 = 14.0;

/// How the height beside a board is shared out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shares {
    /// The words on the picture.
    pub words: f32,
    /// The train on its rail. Nothing in a low window, and on a page without one.
    pub train: f32,
    /// How long a metre of the train is.
    pub metre: f32,
}

/// Shares out a window of this size, whose page has a train or not, and a bar of the height `foot` or nothing at its foot.
pub fn shares((width, height): (f32, f32), train: bool, foot: f32) -> Shares {
    let all = height - BAR - foot;
    let metre = ((width - LIST) / 82.0).clamp(10.0, 17.0);
    let train = if train && height >= 620.0 {
        metre * HEIGHT + RAIL + 4.0
    } else {
        0.0
    };
    Shares {
        words: (all * 0.44 - train * 0.3).clamp(120.0, 420.0),
        train,
        metre,
    }
}

/// Where the picture of a page with a board is, in a window of this size.
pub fn picture(size: (f32, f32), train: bool, foot: f32) -> Place {
    let shares = shares(size, train, foot);
    Place {
        left: if size.0 >= TWO { LIST - 24.0 } else { 0.0 },
        foot: BAR + shares.words + shares.train * 0.7,
    }
}

/// Whether there is room for the board and for what is beside it.
pub fn is_two(window: &Window, cx: &App) -> bool {
    room(window, cx) >= TWO
}

/// How much room is beside the board, or in its place.
pub fn beside(window: &Window, cx: &App) -> f32 {
    room(window, cx) - if is_two(window, cx) { LIST } else { 0.0 }
}

/// Whether the board is shown, and whether what is told beside it is. In a narrow window it is one of them: the second when `looking`.
pub fn seen(looking: bool, window: &Window, cx: &App) -> (bool, bool) {
    let two = is_two(window, cx);
    (two || !looking, two || looking)
}

/// Puts a page together from its board and from what is told beside it, as far as [`seen`] says they are there.
pub fn with_board(list: Option<Div>, told: Option<Div>, window: &Window, cx: &App) -> Div {
    let two = is_two(window, cx);
    div()
        .flex()
        .flex_1()
        .min_h_0()
        .children(list.map(|list| {
            if two {
                list.h_full().min_h_0().flex_none().w(u(LIST))
            } else {
                // over the picture, which would be behind the rows
                list.h_full()
                    .min_h_0()
                    .flex_1()
                    .min_w_0()
                    .bg(ink(palette(cx).ground))
            }
        }))
        .children(told)
}

/// What is told of the chosen one: the words on the picture, the train where there is one, and the rest below, which is scrolled.
pub fn told(
    id: &'static str,
    shares: Shares,
    words: impl IntoElement,
    train: Option<AnyElement>,
    below: impl IntoElement,
    handle: &ScrollHandle,
) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .flex()
                .flex_col()
                .justify_end()
                .flex_none()
                .h(u(shares.words))
                .px(u(32.0))
                .pb(u(8.0))
                .child(words),
        )
        .children(train.map(|train| {
            div()
                .flex_none()
                .w_full()
                .h(u(shares.train))
                .overflow_hidden()
                .child(train)
        }))
        .child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                // with the room a scrolled place keeps for frames and its bar this is under the words
                .pl(u(27.0))
                .pr(u(4.0))
                .child(scroll(id, handle, below)),
        )
}

/// The name of the chosen one on its picture, as large as there is room for, and one line below it.
pub fn name_on_picture(title: SharedString, facts: Option<SharedString>, window: &Window, cx: &App) -> Div {
    let p = palette(cx);
    let large = beside(window, cx) >= 760.0 && crate::ui::height(window, cx) >= 700.0;
    div()
        .flex()
        .flex_col()
        .items_start()
        .child(
            div()
                .id("name-on-picture")
                .role(Role::Heading)
                .aria_level(1)
                .aria_label(title.clone())
                .max_w(u(900.0))
                .when(large, |this| this.board())
                .when(!large, |this| this.title())
                .line_clamp(2)
                // the line is lower than the letters: without this the tails of "ą" and "g" are cut off
                .pb(u(6.0))
                .mb(u(-6.0))
                .child(silent(title)),
        )
        .children(facts.map(|facts| div().lead().pt(u(6.0)).text_color(ink(p.soft)).child(text(facts))))
}

/// A page to work on: its title with what can be done with all of it on the right, and the work below.
pub fn work(title: SharedString, deeds: Option<AnyElement>, content: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .size_full()
        .pt(u(20.0))
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .gap(u(24.0))
                .px(u(40.0))
                .pb(u(20.0))
                .child(crate::ui::title(title))
                .children(deeds),
        )
        .child(div().flex().flex_1().min_h_0().w_full().child(content))
}

type Pick<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;

/// The parts of a page below each other, with the mark of the shown one going from name to name.
#[derive(IntoElement)]
pub struct Parts<T: Copy + Eq + Hash + 'static> {
    id: ElementId,
    label: SharedString,
    parts: Vec<(T, SharedString)>,
    shown: Option<T>,
    pick: Pick<T>,
}

/// The parts of a page, of which one is shown. `label` is for screen readers.
pub fn parts<T: Copy + Eq + Hash + 'static>(
    id: impl Into<ElementId>,
    label: SharedString,
    parts: impl IntoIterator<Item = (T, SharedString)>,
    shown: Option<T>,
    pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> Parts<T> {
    Parts {
        id: id.into(),
        label,
        parts: parts.into_iter().collect(),
        shown,
        pick: Rc::new(pick),
    }
}

impl<T: Copy + Eq + Hash + 'static> RenderOnce for Parts<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let key = ElementId::NamedChild(self.id.clone().into(), "mark".into());
        let mark = window.use_keyed_state(key, cx, |_, _| Mark::<T>::default());
        let mark = mark.read(cx).clone();
        let shape = Shape {
            colour: ink(p.chosen),
            round: px(6.0),
            line: None,
        };
        let shown = self.shown;
        let rows = self.parts.into_iter().enumerate().map(|(place, (value, name))| {
            let (pick, on) = (self.pick.clone(), shown == Some(value));
            Button::new(("part", place))
                .role(Role::Tab)
                .accessibility_label(name.clone())
                .aria_selected(on)
                .relative()
                .w_full()
                .justify_start()
                .h(u(36.0))
                .px(u(12.0))
                .rounded(u(6.0))
                .cursor_pointer()
                .control()
                .text_color(ink(if on { p.ink } else { p.soft }))
                .when(on, |this| this.strong())
                .when(!on, |this| this.hover(move |style| style.text_color(ink(p.ink))))
                .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                .on_click(move |_, window, cx| pick(value, window, cx))
                .child(mark.place(value))
                .child(silent(name))
        });
        let rows: Vec<_> = rows.collect();
        div()
            .id(self.id)
            .role(Role::TabList)
            .aria_label(self.label)
            .relative()
            .flex()
            .flex_col()
            .flex_none()
            .w(u(220.0))
            .child(mark.show(shown, Along::Column, shape))
            .children(rows)
    }
}

/// One thing which can be set or done: its name, a sentence where the name isn't enough, and its control at the right. Rows stand apart by
/// room, not by lines.
pub fn row(
    id: impl Into<ElementId>,
    name: SharedString,
    about: Option<SharedString>,
    control: impl IntoElement,
    cx: &App,
) -> Stateful<Div> {
    let p = palette(cx);
    div()
        .id(id.into())
        .flex()
        .flex_wrap()
        .items_center()
        .justify_between()
        .gap_x(u(32.0))
        .gap_y(u(8.0))
        .min_h(u(52.0))
        .py(u(8.0))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w(u(240.0))
                .max_w(u(560.0))
                .child(div().control().child(text(name)))
                .children(about.map(|about| div().note().text_color(ink(p.soft)).child(text(about)))),
        )
        .child(div().flex().flex_none().items_center().gap(u(8.0)).child(control))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_ends_over_the_foot_of_every_window() {
        for height in [460.0, 600.0, 800.0, 1080.0, 2160.0] {
            for width in [760.0, 1280.0, 2560.0] {
                for (train, foot) in [(true, 76.0), (false, 0.0)] {
                    let place = picture((width, height), train, foot);
                    assert!(place.foot < height - foot - 60.0, "{width} x {height}");
                    assert!(place.left < width * 0.5);
                }
            }
        }
    }

    #[test]
    fn a_train_is_there_only_where_it_has_room() {
        assert_eq!(shares((1280.0, 500.0), true, 0.0).train, 0.0);
        assert_eq!(shares((1280.0, 900.0), false, 0.0).train, 0.0);
        assert!(shares((1280.0, 900.0), true, 0.0).train > 60.0);
        assert!(shares((2560.0, 1400.0), true, 0.0).metre > shares((1024.0, 700.0), true, 0.0).metre);
    }
}
