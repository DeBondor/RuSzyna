// SPDX-License-Identifier: MPL-2.0
//! Choosing: one of a few, one of many, yes or no, and how much.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::{A11yDisabledExt as _, Button, Popover, Switch, SwitchThumb, SwitchTrack};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Div, DragMoveEvent, ElementId, Empty, FocusHandle, Focusable as _, KeyDownEvent,
    MouseButton, MouseDownEvent, Pixels, Role, ScrollHandle, SharedString, Window, canvas, div, px, relative,
};

use crate::assets::Icon;
use crate::theme::{ink, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{Along, Mark, Shape, moved};
use crate::ui::{floating, icon, reveal, ring, silent, text};

type Pick<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
type PickOne<T> = Rc<dyn Fn(&T, &mut Window, &mut App)>;

/// One of a few, side by side. The mark of the chosen one goes from word to word.
#[derive(IntoElement)]
pub struct Segments<T: Copy + PartialEq + 'static> {
    id: ElementId,
    label: SharedString,
    options: Vec<(T, SharedString)>,
    chosen: Option<T>,
    pick: Pick<T>,
    across: bool,
}

impl<T: Copy + PartialEq + 'static> Segments<T> {
    /// They share out the whole width of their place.
    pub fn across(mut self) -> Self {
        self.across = true;
        self
    }
}

/// One of a few, side by side. `label` is for screen readers.
pub fn segments<T: Copy + PartialEq + 'static>(
    id: impl Into<ElementId>,
    label: SharedString,
    options: impl IntoIterator<Item = (T, SharedString)>,
    chosen: Option<T>,
    pick: impl Fn(T, &mut Window, &mut App) + 'static,
    _: &App,
) -> Segments<T> {
    Segments {
        id: id.into(),
        label,
        options: options.into_iter().collect(),
        chosen,
        pick: Rc::new(pick),
        across: false,
    }
}

impl<T: Copy + PartialEq + 'static> RenderOnce for Segments<T> {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let key = ElementId::NamedChild(self.id.clone().into(), "mark".into());
        let mark = window.use_keyed_state(key, cx, |_, _| Mark::<usize>::default());
        let mark = mark.read(cx).clone();
        let at = self
            .options
            .iter()
            .position(|(value, _)| self.chosen == Some(*value));
        let shape = Shape {
            colour: ink(p.chosen),
            round: px(4.0),
            line: None,
        };
        let options = self
            .options
            .into_iter()
            .enumerate()
            .map(|(place, (value, name))| {
                let (pick, on) = (self.pick.clone(), at == Some(place));
                Button::new(("option", place))
                    .role(Role::RadioButton)
                    .accessibility_label(name.clone())
                    .aria_toggled(if on {
                        gpui_kit::Toggled::True
                    } else {
                        gpui_kit::Toggled::False
                    })
                    .relative()
                    .min_h(u(32.0))
                    .when(self.across, |this| this.flex_grow(1.0).px(u(8.0)))
                    .when(!self.across, |this| this.px(u(12.0)))
                    .rounded(u(4.0))
                    .cursor_pointer()
                    .control()
                    .text_color(ink(if on { p.ink } else { p.soft }))
                    .when(on, |this| this.strong())
                    .when(!on, |this| this.hover(move |style| style.text_color(ink(p.ink))))
                    .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                    .on_click(move |_, window, cx| pick(value, window, cx))
                    .child(mark.place(place))
                    .child(silent(name))
            });
        let options: Vec<_> = options.collect();
        div()
            .id(self.id)
            .role(Role::RadioGroup)
            .aria_label(self.label)
            .relative()
            .flex()
            .flex_wrap()
            .flex_none()
            .when(self.across, |this| this.w_full())
            // in too narrow a place it goes on in a second line
            .max_w_full()
            .p(u(2.0))
            .rounded(u(6.0))
            .bg(ink(p.raised))
            .child(mark.show(at, Along::Row, shape))
            .children(options)
    }
}

/// One of a few answers below each other, with a sentence each.
pub fn answer(
    id: impl Into<ElementId>,
    name: SharedString,
    about: SharedString,
    chosen: bool,
    cx: &App,
) -> Button {
    let p = palette(cx);
    Button::new(id)
        .role(Role::RadioButton)
        .accessibility_label(format!("{name}. {about}"))
        .aria_toggled(if chosen {
            gpui_kit::Toggled::True
        } else {
            gpui_kit::Toggled::False
        })
        .w_full()
        .justify_start()
        .items_start()
        .gap(u(12.0))
        .px(u(12.0))
        .py(u(10.0))
        .rounded(u(6.0))
        .when(chosen, |this| this.bg(ink(p.chosen)))
        .when(!chosen, |this| this.hover(move |style| style.bg(ink(p.hover))))
        .cursor_pointer()
        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
        .child(dot(chosen, cx).mt(u(1.0)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(div().control().strong().child(silent(name)))
                .when(!about.is_empty(), |this| {
                    this.child(div().prose().text_color(ink(p.soft)).child(silent(about)))
                }),
        )
}

/// The dot of a choice, filled or empty.
pub fn dot(chosen: bool, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(18.0))
        .rounded_full()
        .border_2()
        .border_color(ink(if chosen { p.ink } else { p.quiet }))
        .when(chosen, |this| {
            this.child(div().size(u(8.0)).rounded_full().bg(ink(p.ink)))
        })
}

/// Yes or no, with its name beside it; the whole row can be pressed.
pub fn switch(
    id: impl Into<ElementId>,
    name: SharedString,
    on: bool,
    change: impl Fn(bool, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Switch {
    let p = palette(cx);
    Switch::new(id)
        .checked(on)
        .accessibility_label(name.clone())
        .flex()
        .items_center()
        .gap(u(12.0))
        .min_h(u(36.0))
        .rounded(u(6.0))
        .cursor_pointer()
        .control()
        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
        .on_change(move |on, _, window, cx| change(on, window, cx))
        .child(Lever(on))
        .when(!name.is_empty(), |this| {
            this.child(div().flex_1().min_w_0().child(silent(name)))
        })
}

/// The lever of a switch. Its place says whether it is on, not only the brightness.
#[derive(IntoElement)]
struct Lever(bool);

impl RenderOnce for Lever {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let p = palette(cx);
        let on = self.0;
        let at = moved("lever-at", if on { 1.0 } else { 0.0 }, window, cx);
        SwitchTrack::new("lever")
            .checked(on)
            .relative()
            .flex_none()
            .w(u(36.0))
            .h(u(20.0))
            .rounded_full()
            .bg(ink(if on { p.ink } else { p.chosen }))
            .when(!on, |this| this.border_1().border_color(ink(p.quiet)))
            .child(
                SwitchThumb::new(on)
                    .absolute()
                    .top(u(if on { 3.0 } else { 2.0 }))
                    .left(u(if on { 3.0 } else { 2.0 } + 16.0 * at))
                    .size(u(14.0))
                    .rounded_full()
                    .bg(ink(if on { p.ground } else { p.quiet })),
            )
    }
}

/// One of many: a button which opens a list.
pub fn select<T: Clone + PartialEq + 'static>(
    id: &'static str,
    label: SharedString,
    options: Vec<(T, SharedString)>,
    chosen: &T,
    pick: impl Fn(&T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Popover {
    select_or_follow(id, label, options, chosen, true, pick, cx)
}

/// As [`select`], for what may follow something else. While it does, and is not the player's `own`, it stands back: softer words at the
/// right edge and no ground, so that among many of them those which were chosen are seen.
pub fn select_or_follow<T: Clone + PartialEq + 'static>(
    id: &'static str,
    label: SharedString,
    options: Vec<(T, SharedString)>,
    chosen: &T,
    own: bool,
    pick: impl Fn(&T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Popover {
    let p = palette(cx);
    let shown = options.iter().find(|(value, _)| value == chosen);
    let shown = shown.map(|(_, name)| name.clone()).unwrap_or_default();
    let trigger = Button::new((id, 0_usize))
        .role(Role::ComboBox)
        .accessibility_label(label.clone())
        .aria_value(shown.clone())
        .w_full()
        .justify_between()
        .gap(u(8.0))
        .h(u(36.0))
        .pl(u(12.0))
        .pr(u(10.0))
        .rounded(u(6.0))
        .when(own, |this| this.bg(ink(p.raised)))
        .when(!own, |this| this.text_color(ink(p.soft)))
        .control()
        .cursor_pointer()
        .hover(move |style| style.bg(ink(p.hover)))
        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .when(!own, |this| this.text_right())
                .child(silent(shown)),
        )
        .child(icon(Icon::Down, 14.0).text_color(ink(p.quiet)));
    opening(
        id,
        label,
        options,
        chosen.clone(),
        Rc::new(pick),
        Popover::new(id).w_full().offset(px(4.0)).trigger(trigger),
    )
}

/// What can be chosen in a bar at the foot of a page: its list opens upwards.
pub struct Upwards<T> {
    /// Its name in the window.
    pub id: &'static str,
    /// What it is, which stands small over the value.
    pub label: SharedString,
    /// All there is.
    pub options: Vec<(T, SharedString)>,
    /// What holds.
    pub chosen: T,
}

/// One of many in a bar at the foot of a page: what it is, and below it what was chosen.
pub fn upwards<T: Clone + PartialEq + 'static>(
    of: Upwards<T>,
    pick: impl Fn(&T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Popover {
    let p = palette(cx);
    let Upwards {
        id,
        label,
        options,
        chosen,
    } = of;
    let shown = options.iter().find(|(value, _)| *value == chosen);
    let shown = shown.map(|(_, name)| name.clone()).unwrap_or_default();
    let trigger = Button::new((id, 0_usize))
        .role(Role::ComboBox)
        .accessibility_label(label.clone())
        .aria_value(shown.clone())
        .w_full()
        .justify_start()
        .h(u(52.0))
        .px(u(12.0))
        .rounded(u(6.0))
        .cursor_pointer()
        .hover(move |style| style.bg(ink(p.hover)))
        .focus_visible(move |style| ring(style, ink(p.ink), ink(p.raised)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .items_start()
                .child(div().note().text_color(ink(p.quiet)).child(silent(label.clone())))
                .child(
                    div()
                        .flex()
                        .w_full()
                        .items_center()
                        .gap(u(6.0))
                        .control()
                        .child(div().min_w_0().truncate().child(silent(shown)))
                        .child(icon(Icon::Up, 12.0).text_color(ink(p.quiet))),
                ),
        );
    let popover = Popover::new(id)
        .w_full()
        .anchor(gpui_kit::Anchor::BottomLeft)
        .offset(px(8.0))
        .trigger(trigger);
    opening(id, label, options, chosen, Rc::new(pick), popover)
}

/// Gives a popover the list one chooses from.
fn opening<T: Clone + PartialEq + 'static>(
    id: &'static str,
    label: SharedString,
    options: Vec<(T, SharedString)>,
    chosen: T,
    pick: PickOne<T>,
    popover: Popover,
) -> Popover {
    popover.content(move |_, window, cx| {
        let p = palette(cx);
        let state = cx.entity();
        // the keyboard goes to what holds, so that the arrows begin there
        let holds = window.use_keyed_state((id, 2_usize), cx, |_, cx| cx.focus_handle());
        let holds = holds.read(cx).clone();
        if state.read(cx).focus_handle(cx).is_focused(window) {
            holds.focus(window, cx);
        }
        let begin = options
            .iter()
            .position(|(value, _)| *value == chosen)
            .unwrap_or(0);
        let rows = options.into_iter().enumerate().map(|(place, (value, name))| {
            let (pick, state, on) = (pick.clone(), state.clone(), value == chosen);
            Button::new(("option", place))
                .role(Role::ListBoxOption)
                .selected(on)
                .aria_selected(on)
                .accessibility_label(name.clone())
                .justify_between()
                .gap(u(16.0))
                .min_h(u(36.0))
                .px(u(12.0))
                .rounded(u(6.0))
                .control()
                .when(on, |this| this.strong())
                .cursor_pointer()
                .hover(move |style| style.bg(ink(p.hover)))
                .focus_visible(move |style| style.bg(ink(p.chosen)))
                .when(place == begin, |this| this.track_focus(&holds))
                .on_click(move |_, window, cx| {
                    pick(&value, window, cx);
                    state.update(cx, |state, cx| state.dismiss(window, cx));
                })
                .child(silent(name))
                .when(on, |this| {
                    this.child(icon(Icon::Check, 16.0).text_color(ink(p.ink)))
                })
        });
        let most = window.viewport_size().height * 0.6;
        let handle = window.use_keyed_state((id, 1_usize), cx, |_, _| ScrollHandle::new());
        let handle = handle.read(cx).clone();
        let list = reveal(div(), &handle)
            .id("options")
            .role(Role::ListBox)
            .aria_label(label)
            .flex()
            .flex_col()
            .min_w(u(200.0))
            .max_h(most)
            .overflow_y_scroll()
            .track_scroll(&handle)
            .p(u(4.0))
            .on_key_down(
                |event: &KeyDownEvent, window, cx| match event.keystroke.key.as_str() {
                    "down" => window.focus_next(cx),
                    "up" => window.focus_prev(cx),
                    _ => {}
                },
            )
            .children(rows.collect::<Vec<_>>());
        floating(cx).child(list)
    })
}

/// One of a few below each other, each a row with a dot.
pub fn options<T: Copy + PartialEq + 'static>(
    id: &'static str,
    label: SharedString,
    options: impl IntoIterator<Item = (T, SharedString)>,
    chosen: T,
    cx: &App,
    pick: impl Fn(T, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let p = palette(cx);
    let pick = Rc::new(pick);
    let rows = options.into_iter().enumerate().map(|(place, (value, name))| {
        let (pick, on) = (pick.clone(), value == chosen);
        Button::new((id, place))
            .role(Role::RadioButton)
            .accessibility_label(name.clone())
            .aria_toggled(if on {
                gpui_kit::Toggled::True
            } else {
                gpui_kit::Toggled::False
            })
            .w_full()
            .justify_start()
            .gap(u(10.0))
            .h(u(32.0))
            .px(u(8.0))
            .rounded(u(6.0))
            .control()
            .cursor_pointer()
            .hover(move |style| style.bg(ink(p.hover)))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.raised)))
            .on_click(move |_, window, cx| pick(value, window, cx))
            .child(dot(on, cx))
            .child(silent(name))
    });
    div()
        .id(id)
        .role(Role::RadioGroup)
        .aria_label(label)
        .flex()
        .flex_col()
        .mx(u(-8.0))
        .children(rows.collect::<Vec<_>>())
}

struct Pulled(ElementId);

/// How much of something: a bar one can pull, press and move with the arrows, with the value beside it.
pub struct Amount {
    /// Its name in the window.
    pub id: SharedString,
    /// What it is, for screen readers.
    pub label: SharedString,
    /// How much it is.
    pub value: f64,
    /// The least and the most there can be.
    pub range: (f64, f64),
    /// The value as the player reads it.
    pub shown: SharedString,
}

impl Amount {
    /// Draws it. `step` gives the next value up or down, `change` takes a new one.
    pub fn show(
        self,
        focus: &FocusHandle,
        step: impl Fn(f64, bool) -> f64 + 'static,
        change: impl Fn(f64, &mut Window, &mut App) + 'static,
        cx: &App,
    ) -> impl IntoElement {
        let p = palette(cx);
        let (least, most) = self.range;
        let value = self.value;
        let part = if most > least {
            ((value - least) / (most - least)).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let (step, change) = (Rc::new(step), Rc::new(change));
        let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        // a place on the bar as a value on the raster of the steps
        let at = {
            let step = step.clone();
            move |bounds: Bounds<Pixels>, x: Pixels| {
                let part = f64::from((x - bounds.origin.x) / bounds.size.width.max(px(1.0))).clamp(0.0, 1.0);
                let wanted = least + part * (most - least);
                let (down, up) = (step(wanted, false), step(wanted, true));
                if wanted - down < up - wanted { down } else { up }
            }
        };
        let id = ElementId::from(self.id.clone());
        let line = |length: f32, colour| {
            div()
                .absolute()
                .top(u(11.0))
                .left_0()
                .w(relative(length))
                .h(u(2.0))
                .rounded_full()
                .bg(ink(colour))
        };
        let bar = div()
            .id("bar")
            .relative()
            .flex_1()
            .h(u(24.0))
            .cursor_pointer()
            .child(line(1.0, p.quiet).opacity(0.6))
            .child(line(part as f32, p.ink))
            .child(
                div()
                    .absolute()
                    .top(u(5.0))
                    .left(relative(part as f32))
                    .ml(u(-7.0))
                    .size(u(14.0))
                    .rounded_full()
                    .bg(ink(p.ink)),
            )
            .child({
                let bounds = bounds.clone();
                canvas(move |place, _, _| bounds.set(place), |_, (), _, _| ())
                    .absolute()
                    .size_full()
            })
            .on_mouse_down(MouseButton::Left, {
                let (at, change) = (at.clone(), change.clone());
                move |event: &MouseDownEvent, window, cx| {
                    change(at(bounds.get(), event.position.x), window, cx)
                }
            })
            .on_drag(Pulled(id.clone()), |_, _, _, cx| cx.new(|_| Empty))
            .on_drag_move({
                let (id, change) = (id.clone(), change.clone());
                move |event: &DragMoveEvent<Pulled>, window, cx| {
                    if event.drag(cx).0 == id {
                        let next = at(event.bounds, event.event.position.x);
                        if (next - value).abs() > f64::EPSILON {
                            change(next, window, cx);
                        }
                    }
                }
            });
        div()
            .id(id)
            .role(Role::Slider)
            .aria_label(self.label)
            .aria_value(self.shown.clone())
            .aria_numeric_value(value)
            .aria_min_numeric_value(least)
            .aria_max_numeric_value(most)
            .track_focus(&focus.clone().tab_stop(true).tab_index(0))
            .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
            .flex()
            .items_center()
            .gap(u(12.0))
            .px(u(8.0))
            .min_h(u(36.0))
            .rounded(u(6.0))
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let next = match event.keystroke.key.as_str() {
                    "left" | "down" => step(value, false),
                    "right" | "up" => step(value, true),
                    "home" => least,
                    "end" => most,
                    _ => return,
                };
                cx.stop_propagation();
                change(next, window, cx);
            })
            .child(bar)
            .child(
                div()
                    .flex_none()
                    .min_w(u(56.0))
                    .text_right()
                    .data()
                    .child(text(self.shown)),
            )
            // which also tells where it is, for scrolling to it
            .a11y_disabled(false)
    }
}
