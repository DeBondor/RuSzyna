// SPDX-License-Identifier: MPL-2.0
//! Long lists of which only the rows in sight are made, and which are worked with the arrows as with the pointer.

use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Canvas, ContentMask, Div, ElementId, Entity, FocusHandle, KeyDownEvent, Role,
    ScrollStrategy, SharedString, UniformListScrollHandle, Window, canvas, div, fill, point, px, size,
    uniform_list,
};

use crate::theme::{ink, palette, u};
use crate::ui::motion::{Spring, since};
use crate::ui::ring;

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
    /// Which rows are headings, if some are. They can't be chosen, and the arrows go past them.
    pub heading: Option<Heading>,
}

/// Whether a row is a heading.
pub type Heading = Rc<dyn Fn(usize) -> bool>;

/// The nearest row which can be chosen on the way from `at` to `to`, or beyond it when there is none between them.
fn past_headings(at: Option<usize>, to: usize, count: usize, heading: &Heading) -> Option<usize> {
    let down = at.is_none_or(|at| to >= at);
    let on = |down: bool| -> Option<usize> {
        let mut place = to;
        while place < count && heading(place) {
            place = if down { place + 1 } else { place.checked_sub(1)? };
        }
        (place < count).then_some(place)
    };
    on(down).or_else(|| on(!down))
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
        let heading = self.heading.unwrap_or_else(|| Rc::new(|_| false));
        // the ground of the chosen row goes from row to row, under all of them
        let ground = Ground {
            id: self.id,
            count,
            chosen,
            scroll: scroll.clone(),
        };
        let pick = Rc::new(pick);
        let list = uniform_list((self.id, 0_usize), count, {
            let (pick, heading) = (pick.clone(), heading.clone());
            move |range, window, cx| {
                range
                    .map(|place| {
                        if heading(place) {
                            return div()
                                .id(("row", place))
                                .test_support()
                                .role(Role::Heading)
                                .aria_level(2)
                                .w_full()
                                .child(row(place, window, cx));
                        }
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
                            .rounded(u(6.0))
                            .when(!on, |this| this.hover(move |style| style.bg(ink(p.hover))))
                            .on_click(move |_, window, cx| pick(place, window, cx))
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
                    .rounded(u(6.0))
                    .track_focus(&focus.clone().tab_stop(true).tab_index(0))
                    .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let key = event.keystroke.key.as_str();
                        if key == "enter" {
                            if let Some(chosen) = chosen {
                                cx.stop_propagation();
                                open(chosen, window, cx);
                            }
                        } else if let Some(to) = moved(key, chosen, count, 8)
                            && let Some(to) = past_headings(chosen, to, count, &heading)
                        {
                            cx.stop_propagation();
                            handle.scroll_to_item(to, ScrollStrategy::Nearest);
                            pick(to, window, cx);
                        }
                    })
                    .child(ground)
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

/// The ground of the chosen row. It is kept by the numbers of the rows, so that it stays with them when the list is scrolled.
#[derive(IntoElement)]
struct Ground {
    id: &'static str,
    count: usize,
    chosen: Option<usize>,
    scroll: UniformListScrollHandle,
}

/// The upper and the lower edge, in rows, and when they were moved.
#[derive(Default)]
struct Edges(Option<(Spring, Spring)>, Option<std::time::Instant>);

impl Edges {
    /// Goes on towards a row. Gives the edges and whether they are still under way.
    fn go(&mut self, row: usize, still: bool, now: std::time::Instant) -> (f32, f32, bool) {
        let (top, bottom) = (row as f32, row as f32 + 1.0);
        let there = (Spring::resting(top), Spring::resting(bottom));
        let (mut upper, mut lower) = self.0.unwrap_or(there);
        let step = since(&mut self.1, now);
        // whoever holds an arrow key flies through the list: the ground stays near
        if (upper.at - top).abs() > 12.0 {
            let side = (upper.at - top).signum() * 12.0;
            (upper.at, lower.at) = (top + side, bottom + side);
        }
        let down = top > upper.at;
        let (ahead, behind) = (0.16, 0.26);
        upper.go(top, if down { behind } else { ahead }, step);
        lower.go(bottom, if down { ahead } else { behind }, step);
        let rests = still || (upper.is_at(top, 0.004) && lower.is_at(bottom, 0.004));
        if rests {
            (upper, lower) = there;
        }
        self.0 = Some((upper, lower));
        (upper.at, lower.at, !rests)
    }
}

impl RenderOnce for Ground {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = ElementId::NamedChild(ElementId::from(self.id).into(), "ground".into());
        let edges: Entity<Edges> = window.use_keyed_state(key, cx, |_, _| Edges::default());
        let (count, chosen, scroll, colour) = (self.count, self.chosen, self.scroll, ink(palette(cx).chosen));
        let drawn: Canvas<()> = canvas(
            |_, _, _| (),
            move |place, (), window, cx| {
                let Some(row) = chosen else {
                    return edges.update(cx, |edges, _| edges.0 = None);
                };
                let state = scroll.0.borrow();
                let Some(height) = state
                    .last_item_size
                    .map(|size| size.contents.height / count.max(1) as f32)
                else {
                    return;
                };
                let offset = state.base_handle.offset().y;
                let (still, now) = (cx.reduce_motion(), cx.background_executor().now());
                let (top, bottom, moves) = edges.update(cx, |edges, _| edges.go(row, still, now));
                if moves {
                    window.request_animation_frame();
                }
                let from = place.top() + offset + height * top;
                let bounds = Bounds::new(
                    point(place.left(), from),
                    size(place.size.width, height * (bottom - top)),
                );
                window.with_content_mask(Some(ContentMask { bounds: place }), |window| {
                    window.paint_quad(fill(bounds, colour).corner_radii(px(6.0)));
                });
            },
        );
        drawn.absolute().inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arrows_go_past_headings() {
        let heading: Heading = Rc::new(|place| matches!(place, 0 | 3 | 4));
        let to = |at, to| past_headings(at, to, 6, &heading);
        assert_eq!(to(None, 0), Some(1));
        assert_eq!(to(Some(2), 3), Some(5));
        assert_eq!(to(Some(5), 4), Some(2));
        // over the first one there is nothing
        assert_eq!(to(Some(1), 0), Some(1));
        assert_eq!(past_headings(None, 0, 2, &(Rc::new(|_| true) as Heading)), None);
    }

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

    #[test]
    fn the_ground_goes_to_the_chosen_row() {
        use std::time::{Duration, Instant};
        let (mut edges, now) = (Edges::default(), Instant::now());
        assert_eq!(edges.go(3, false, now), (3.0, 4.0, false));
        let at = |step: u64| now + Duration::from_millis(16 * step);
        let (top, bottom, moves) = {
            edges.go(6, false, at(1));
            edges.go(6, false, at(2))
        };
        assert!(moves && top > 3.0 && bottom < 7.0);
        // the edge ahead is the quicker one
        assert!(bottom - 4.0 > top - 3.0, "{top} {bottom}");
        let last = (3..60).map(|step| edges.go(6, false, at(step))).last();
        assert_eq!(last, Some((6.0, 7.0, false)));
        // far away it begins near the goal, and without movement it is there at once
        assert!(edges.go(300, false, at(61)).0 >= 288.0);
        assert_eq!(edges.go(0, true, at(62)), (0.0, 1.0, false));
    }
}
