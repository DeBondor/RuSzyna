// SPDX-License-Identifier: MPL-2.0
//! Choosing: one of a few, one of many, yes or no, and how much.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::{A11yDisabledExt as _, Button, Popover, Switch, SwitchThumb, SwitchTrack};
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Div, DragMoveEvent, Empty, FocusHandle, KeyDownEvent, MouseButton, MouseDownEvent, Pixels,
    Role, ScrollHandle, SharedString, Stateful, Window, canvas, div, px, relative,
};

use crate::assets::Icon;
use crate::theme::{ink, palette, u};
use crate::ui::{icon, reveal, ring, silent, text};

/// One of a few, side by side, as the positions of a switch. `label` is for screen readers.
pub fn segments<T: Copy + PartialEq + 'static>(
    id: &'static str,
    label: SharedString,
    options: impl IntoIterator<Item = (T, SharedString)>,
    chosen: Option<T>,
    pick: impl Fn(T, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let p = palette(cx);
    let pick = Rc::new(pick);
    let options = options.into_iter().enumerate().map(|(place, (value, name))| {
        let (pick, on) = (pick.clone(), chosen == Some(value));
        Button::new((id, place))
            .role(Role::RadioButton)
            .accessibility_label(name.clone())
            .aria_toggled(if on {
                gpui_kit::Toggled::True
            } else {
                gpui_kit::Toggled::False
            })
            .min_h(u(32.0))
            .px(u(12.0))
            .gap(u(6.0))
            .rounded(u(2.0))
            .cursor_pointer()
            .text_size(u(14.5))
            .line_height(u(19.0))
            .text_color(ink(if on { p.on_sign } else { p.ink }))
            .when(on, |this| {
                this.bg(ink(p.sign)).font_weight(gpui_kit::FontWeight::BOLD)
            })
            .when(!on, |this| this.hover(move |style| style.bg(ink(p.raised))))
            .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
            .on_click(move |_, window, cx| pick(value, window, cx))
            .child(silent(name))
    });
    div()
        .id(id)
        .role(Role::RadioGroup)
        .aria_label(label)
        .flex()
        .flex_wrap()
        .flex_none()
        // in too narrow a place it goes on in a second line
        .max_w_full()
        .gap(u(2.0))
        .p(u(2.0))
        .rounded(u(4.0))
        .border_1()
        .border_color(ink(p.edge))
        .bg(ink(p.card))
        .children(options.collect::<Vec<_>>())
}

/// One of a few large answers with a sentence each.
pub fn answer(
    id: impl Into<gpui_kit::ElementId>,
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
        .px(u(14.0))
        .py(u(11.0))
        .rounded(u(3.0))
        .border_1()
        .border_color(ink(if chosen { p.focus } else { p.edge }))
        .bg(ink(if chosen { p.raised } else { p.card }))
        .cursor_pointer()
        .hover(move |style| style.bg(ink(p.raised)))
        .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
        .child(lamp(chosen, cx).mt(u(2.0)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap(u(2.0))
                .child(
                    div()
                        .text_size(u(16.0))
                        .line_height(u(21.0))
                        .font_weight(gpui_kit::FontWeight::BOLD)
                        .child(silent(name)),
                )
                .child(
                    div()
                        .text_size(u(14.0))
                        .line_height(u(19.0))
                        .text_color(ink(p.faint))
                        .child(silent(about)),
                ),
        )
}

/// The lamp of a choice, lit or dark.
pub fn lamp(lit: bool, cx: &App) -> Div {
    let p = palette(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(u(18.0))
        .rounded_full()
        .border_2()
        .border_color(ink(if lit { p.ink } else { p.edge }))
        .when(lit, |this| {
            this.child(div().size(u(9.0)).rounded_full().bg(ink(p.accent)))
        })
}

/// Yes or no, with its name beside it; the whole row can be pressed.
pub fn switch(
    id: impl Into<gpui_kit::ElementId>,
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
        .gap(u(10.0))
        .rounded(u(3.0))
        .cursor_pointer()
        .text_size(u(15.0))
        .line_height(u(20.0))
        .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
        .on_change(move |on, _, window, cx| change(on, window, cx))
        .child(lever(on, cx))
        .when(!name.is_empty(), |this| {
            this.child(div().flex_1().min_w_0().child(silent(name)))
        })
}

/// The lever of a switch. Its place and the mark on it say whether it is on, not only the colour.
fn lever(on: bool, cx: &App) -> SwitchTrack {
    let p = palette(cx);
    SwitchTrack::new("lever")
        .checked(on)
        .flex()
        .flex_none()
        .items_center()
        .w(u(40.0))
        .h(u(22.0))
        .p(u(2.0))
        .rounded(u(3.0))
        .border_1()
        .border_color(ink(if on { p.accent } else { p.edge }))
        .bg(ink(if on { p.accent } else { p.raised }))
        .when(on, |this| this.justify_end())
        .child(
            SwitchThumb::new(on)
                .flex()
                .items_center()
                .justify_center()
                .w(u(16.0))
                .h(u(16.0))
                .rounded(u(2.0))
                .bg(ink(if on { p.on_accent } else { p.faint }))
                .child(
                    icon(if on { Icon::Check } else { Icon::Minus }, 11.0).text_color(ink(if on {
                        p.accent
                    } else {
                        p.raised
                    })),
                ),
        )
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
        .px(u(10.0))
        .rounded(u(3.0))
        .border_1()
        .border_color(ink(p.edge))
        .bg(ink(p.card))
        .text_size(u(15.0))
        .cursor_pointer()
        .hover(move |style| style.bg(ink(p.raised)))
        .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .line_height(u(20.0))
                .truncate()
                .child(silent(shown)),
        )
        .child(icon(Icon::Down, 14.0).text_color(ink(p.faint)));
    let (pick, chosen) = (Rc::new(pick), chosen.clone());
    Popover::new(id)
        .w_full()
        .offset(px(4.0))
        .trigger(trigger)
        .content(move |_, window, cx| {
            let state = cx.entity();
            let rows = options.into_iter().enumerate().map(|(place, (value, name))| {
                let (pick, state, on) = (pick.clone(), state.clone(), value == chosen);
                Button::new(("option", place))
                    .role(Role::ListBoxOption)
                    .selected(on)
                    .aria_selected(on)
                    .accessibility_label(name.clone())
                    .justify_between()
                    .gap(u(16.0))
                    .min_h(u(32.0))
                    .px(u(10.0))
                    .rounded(u(2.0))
                    .text_size(u(15.0))
                    .line_height(u(20.0))
                    .cursor_pointer()
                    .hover(move |style| style.bg(ink(p.raised)))
                    .focus_visible(move |style| style.bg(ink(p.sign)).text_color(ink(p.on_sign)))
                    .on_click(move |_, window, cx| {
                        pick(&value, window, cx);
                        state.update(cx, |state, cx| state.dismiss(window, cx));
                    })
                    .child(silent(name))
                    .when(on, |this| {
                        this.child(icon(Icon::Check, 14.0).text_color(ink(p.ink)))
                    })
            });
            let most = window.viewport_size().height * 0.6;
            let handle = window.use_keyed_state((id, 1_usize), cx, |_, _| ScrollHandle::new());
            let handle = handle.read(cx).clone();
            reveal(div(), &handle)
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
                .rounded(u(3.0))
                .border_1()
                .border_color(ink(p.edge))
                .bg(ink(p.card))
                .text_color(ink(p.ink))
                .shadow_lg()
                .on_key_down(
                    |event: &KeyDownEvent, window, cx| match event.keystroke.key.as_str() {
                        "down" => window.focus_next(cx),
                        "up" => window.focus_prev(cx),
                        _ => {}
                    },
                )
                .children(rows.collect::<Vec<_>>())
        })
}

struct Pulled(gpui_kit::ElementId);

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
        let id = gpui_kit::ElementId::from(self.id.clone());
        let bar = div()
            .id("bar")
            .relative()
            .flex_1()
            .h(u(24.0))
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .top(u(10.0))
                    .w_full()
                    .h(u(4.0))
                    .rounded(u(1.0))
                    .bg(ink(p.edge)),
            )
            .child(
                div()
                    .absolute()
                    .top(u(10.0))
                    .w(relative(part as f32))
                    .h(u(4.0))
                    .rounded(u(1.0))
                    .bg(ink(p.ink)),
            )
            .child(
                div()
                    .absolute()
                    .top(u(3.0))
                    .left(relative(part as f32))
                    .ml(u(-6.0))
                    .w(u(12.0))
                    .h(u(18.0))
                    .rounded(u(2.0))
                    .border_2()
                    .border_color(ink(p.ink))
                    .bg(ink(p.accent)),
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
            .focus_visible(move |style| ring(style, ink(p.focus), ink(p.card)))
            .flex()
            .items_center()
            .gap(u(12.0))
            .px(u(8.0))
            .rounded(u(3.0))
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
                    .min_w(u(58.0))
                    .text_right()
                    .font_family(crate::assets::MONO)
                    .text_size(u(14.0))
                    .line_height(u(20.0))
                    .child(text(self.shown)),
            )
            // which also tells where it is, for scrolling to it
            .a11y_disabled(false)
    }
}
