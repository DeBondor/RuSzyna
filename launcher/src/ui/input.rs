// SPDX-License-Identifier: MPL-2.0
//! Fields to type into.

use gpui_kit::Focusable as _;
use gpui_kit::base::input::{InputAccessibility, InputBase, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, MouseButton, SharedString, Window};

use crate::assets::Icon;
use crate::theme::{ink, palette, u};
use crate::ui::icon;
use crate::ui::letters::Letters as _;

/// The state of a field with the name screen readers say.
pub fn field_state<V>(
    label: SharedString,
    value: &str,
    window: &mut Window,
    cx: &mut Context<V>,
) -> Entity<InputState> {
    let value = value.to_owned();
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).default_value(value);
        name(&mut state, label);
        state
    })
}

/// The state of a field to search with, which Escape empties.
pub fn search_state<V>(label: SharedString, window: &mut Window, cx: &mut Context<V>) -> Entity<InputState> {
    let state = field_state(label, "", window, cx);
    state.update(cx, |state, _| state.set_clean_on_escape(true));
    state
}

/// Gives a field its name again, as after the language has changed.
pub fn name(state: &mut InputState, label: SharedString) {
    state.set_accessibility(InputAccessibility::new(Some(gpui_kit::Role::TextInput)).with_label(Some(label)));
}

/// The line around a field which has the keyboard.
fn line_around(colour: gpui_kit::Hsla) -> gpui_kit::BoxShadow {
    gpui_kit::BoxShadow {
        color: colour,
        offset: gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(0.0)),
        blur_radius: gpui_kit::px(0.0),
        spread_radius: gpui_kit::px(1.5),
        inset: false,
    }
}

/// A field with an icon before the text. The words in it while it is empty are those of the state.
pub fn field(
    id: &'static str,
    sign: Option<Icon>,
    state: &Entity<InputState>,
    window: &Window,
    cx: &App,
) -> InputBase {
    let p = palette(cx);
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let of = state.clone();
    InputBase::new(id)
        .semantic_owner(state.entity_id())
        // also the icon and the edge lead into the field
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !of.read(cx).focus_handle(cx).is_focused(window) {
                cx.stop_propagation();
                window.prevent_default();
                of.update(cx, |state, cx| state.focus(window, cx));
            }
        })
        .focused(focused)
        .flex()
        .items_center()
        .gap(u(8.0))
        .h(u(36.0))
        .px(u(12.0))
        .rounded(u(6.0))
        .bg(ink(if focused { p.hover } else { p.raised }))
        .text_color(ink(p.ink))
        .control()
        .when(focused, |this| this.shadow(vec![line_around(ink(p.ink))]))
        .children(sign.map(|sign| icon(sign, 16.0).text_color(ink(p.quiet))))
        .child(gpui_kit::div().flex_1().min_w_0().child(state.clone()))
}

/// A field in a bar at the foot of a page: what it is, and below it what was typed.
pub fn captioned(
    id: &'static str,
    label: SharedString,
    state: &Entity<InputState>,
    window: &Window,
    cx: &App,
) -> InputBase {
    let p = palette(cx);
    let focused = state.read(cx).focus_handle(cx).is_focused(window);
    let of = state.clone();
    InputBase::new(id)
        .semantic_owner(state.entity_id())
        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
            if !of.read(cx).focus_handle(cx).is_focused(window) {
                cx.stop_propagation();
                window.prevent_default();
                of.update(cx, |state, cx| state.focus(window, cx));
            }
        })
        .focused(focused)
        .flex()
        .flex_col()
        .justify_center()
        .w_full()
        .h(u(52.0))
        .px(u(12.0))
        .rounded(u(6.0))
        .text_color(ink(p.ink))
        .hover(move |style| style.bg(ink(p.hover)))
        .when(focused, |this| {
            let style = this.bg(ink(p.hover));
            style.shadow(vec![line_around(ink(p.ink))])
        })
        .child(
            gpui_kit::div()
                .note()
                .text_color(ink(p.quiet))
                .child(crate::ui::silent(label)),
        )
        .child(gpui_kit::div().w_full().h(u(20.0)).data().child(state.clone()))
}
