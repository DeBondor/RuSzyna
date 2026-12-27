// SPDX-License-Identifier: MPL-2.0
//! Vehicles beside each other on their tracks: a long list with several of them in a row, of which only the rows in sight are made.

use std::rc::Rc;

use gpui_kit::base::{Scrollbar, TestSupportExt as _};
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Div, FocusHandle, KeyDownEvent, Role, ScrollStrategy, SharedString,
    UniformListScrollHandle, Window, div, relative, uniform_list,
};

use crate::theme::{ink, palette, u};
use crate::ui::ring;

/// Where a key leads from one of them, with so many in a row.
pub fn moved(key: &str, at: Option<usize>, count: usize, columns: usize) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let Some(at) = at else {
        return matches!(key, "home" | "down" | "right" | "pagedown")
            .then_some(0)
            .or((key == "end").then_some(last));
    };
    let columns = columns.max(1);
    let to = match key {
        "home" => 0,
        "end" => last,
        "right" => at + 1,
        "left" => at.saturating_sub(1),
        // below the last full row there may be nothing
        "down" if at / columns < last / columns => at + columns,
        "up" if at >= columns => at - columns,
        "pagedown" => at + columns * 4,
        "pageup" => at.saturating_sub(columns * 4),
        "down" | "up" => at,
        _ => return None,
    };
    Some(to.min(last))
}

/// Tracks with something on them.
pub struct Yard {
    /// Its name in the window.
    pub id: &'static str,
    /// What it holds, for screen readers.
    pub label: SharedString,
    /// How many there are.
    pub count: usize,
    /// So many stand in a row.
    pub columns: usize,
    /// The one the keyboard is at.
    pub at: Option<usize>,
}

impl Yard {
    /// Draws it. `one` makes what stands at a place, `go` takes the keyboard there, and `take` is what a click and Enter do.
    pub fn show(
        self,
        focus: &FocusHandle,
        scroll: &UniformListScrollHandle,
        one: impl Fn(usize, &mut Window, &mut App) -> AnyElement + 'static,
        go: impl Fn(usize, &mut Window, &mut App) + 'static,
        take: impl Fn(usize, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> Div {
        let p = palette(cx);
        let (count, columns, at) = (self.count, self.columns.max(1), self.at);
        let take = Rc::new(take);
        let list = uniform_list((self.id, 0_usize), count.div_ceil(columns), {
            let take = take.clone();
            move |range, window, cx| {
                let rows = range.map(|row| {
                    let places = row * columns..((row + 1) * columns).min(count);
                    let stand = places.map(|place| {
                        let take = take.clone();
                        div()
                            .id(("stand", place))
                            .test_support()
                            .role(Role::ListBoxOption)
                            .aria_selected(at == Some(place))
                            .aria_position_in_set(place + 1)
                            .aria_size_of_set(count)
                            .flex_none()
                            .w(relative(1.0 / columns as f32))
                            .rounded(u(6.0))
                            .cursor_pointer()
                            .when(at == Some(place), |this| this.bg(ink(p.chosen)))
                            .when(at != Some(place), |this| {
                                this.hover(move |style| style.bg(ink(p.hover)))
                            })
                            .on_click(move |_, window, cx| take(place, window, cx))
                            .child(one(place, window, cx))
                    });
                    div()
                        .id(("track", row))
                        .flex()
                        .w_full()
                        .children(stand.collect::<Vec<_>>())
                });
                rows.collect()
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
                    .rounded(u(6.0))
                    .track_focus(&focus.clone().tab_stop(true).tab_index(0))
                    .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = event.keystroke.key.as_str();
                        if key == "enter" {
                            if let Some(at) = at {
                                cx.stop_propagation();
                                take(at, window, cx);
                            }
                        } else if let Some(to) = moved(key, at, count, columns) {
                            cx.stop_propagation();
                            handle.scroll_to_item(to / columns, ScrollStrategy::Nearest);
                            go(to, window, cx);
                        }
                    })
                    .child(list),
            )
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .child(Scrollbar::vertical(scroll).id((self.id, 1_usize))),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::moved;

    #[test]
    fn the_arrows_go_along_the_tracks() {
        let go = |key: &str, at| moved(key, at, 11, 4);
        assert_eq!(go("right", None), Some(0));
        assert_eq!(go("end", None), Some(10));
        assert_eq!((go("right", Some(3)), go("right", Some(10))), (Some(4), Some(10)));
        assert_eq!((go("left", Some(4)), go("left", Some(0))), (Some(3), Some(0)));
        assert_eq!((go("up", Some(9)), go("up", Some(2))), (Some(5), Some(2)));
        // the last row is short
        assert_eq!((go("down", Some(7)), go("down", Some(8))), (Some(10), Some(8)));
        assert_eq!((go("pageup", Some(10)), go("x", Some(1))), (Some(0), None));
        assert_eq!(moved("down", Some(0), 0, 4), None);
    }
}
