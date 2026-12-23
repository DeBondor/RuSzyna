// SPDX-License-Identifier: MPL-2.0
//! Long lists of which only the rows in sight are made, and which are worked with the arrows as with the pointer.

use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, FocusHandle, KeyDownEvent, Role, ScrollStrategy, SharedString,
    UniformListScrollHandle, Window, div, uniform_list,
};

use crate::theme::{ink, palette, u};
use crate::ui::{mark, ring};

/// Where a key leads in a list.
pub fn moved(key: &str, at: Option<usize>, count: usize, page: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let to = match (key, at) {
        ("home", _) => 0,
        ("end", _) => last,
        ("down" | "pagedown", None) => 0,
        ("up" | "pageup", None) => last,
        ("down", Some(at)) => at + 1,
        ("up", Some(at)) => at.saturating_sub(1),
        ("pagedown", Some(at)) => at + page,
        ("pageup", Some(at)) => at.saturating_sub(page),
        _ => return None,
    };
    Some(to.min(last))
}

/// A long list.
pub struct Rows {
    /// Its name in the window.
    pub id: &'static str,
    /// What it holds, for screen readers.
    pub label: SharedString,
    /// How many rows there are.
    pub count: usize,
    /// The row which is chosen.
    pub chosen: Option<usize>,
}

impl Rows {
    /// Draws it. `row` makes the content of a row, `pick` chooses one, and `open` is what Enter does with the chosen one.
    pub fn show(
        self,
        focus: &FocusHandle,
        scroll: &UniformListScrollHandle,
        row: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
        pick: impl Fn(usize, &mut Window, &mut App) + 'static,
        open: impl Fn(usize, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Div {
        let p = palette(cx);
        let (count, chosen) = (self.count, self.chosen);
        let pick = Rc::new(pick);
        let list = uniform_list((self.id, 0_usize), count, {
            let pick = pick.clone();
            move |range, window, cx| {
                range
                    .map(|place| {
                        let (pick, on) = (pick.clone(), chosen == Some(place));
                        div()
                            .id(("row", place))
                            .test_support()
                            .role(Role::ListBoxOption)
                            .aria_selected(on)
                            .aria_position_in_set(place + 1)
                            .aria_size_of_set(count)
                            .w_full()
                            .cursor_pointer()
                            .border_b_1()
                            .border_color(ink(p.rule))
                            .relative()
                            .pl(u(4.0))
                            .when(on, |this| this.bg(ink(p.raised)))
                            .when(!on, |this| this.hover(move |style| style.bg(ink(p.raised))))
                            .on_click(move |_, window, cx| pick(place, window, cx))
                            .child(mark(on, cx))
                            .child(row(place, window, cx))
                    })
                    .collect()
            }
        })
        .track_scroll(scroll)
        .size_full();
        let handle = scroll.clone();
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(
                div()
                    .id(self.id)
                    .test_support()
                    .role(Role::ListBox)
                    .aria_label(self.label)
                    .size_full()
                    .rounded(u(3.0))
                    .track_focus(&focus.clone().tab_stop(true).tab_index(0))
                    .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = event.keystroke.key.as_str();
                        if key == "enter" {
                            if let Some(chosen) = chosen {
                                cx.stop_propagation();
                                open(chosen, window, cx);
                            }
                        } else if let Some(to) = moved(key, chosen, count, 8) {
                            cx.stop_propagation();
                            handle.scroll_to_item(to, ScrollStrategy::Nearest);
                            pick(to, window, cx);
                        }
                    })
                    .child(list),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(gpui_kit::base::Scrollbar::vertical(scroll).id((self.id, 1_usize))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_move_through_a_list() {
        for (key, at, expected) in [
            ("down", None, Some(0)),
            ("down", Some(3), Some(4)),
            ("down", Some(9), Some(9)),
            ("up", Some(0), Some(0)),
            ("up", None, Some(9)),
            ("pagedown", Some(1), Some(9)),
            ("pageup", Some(9), Some(1)),
            ("home", Some(5), Some(0)),
            ("end", None, Some(9)),
            ("a", Some(5), None),
        ] {
            assert_eq!(moved(key, at, 10, 8), expected, "{key} at {at:?}");
        }
        assert_eq!(moved("down", None, 0, 8), None);
    }
}
