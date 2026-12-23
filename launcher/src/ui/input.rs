// SPDX-License-Identifier: MPL-2.0
//! Fields to type into.

use gpui_kit::Focusable as _;
use gpui_kit::base::input::{InputAccessibility, InputBase, InputState};
use gpui_kit::prelude::*;
use gpui_kit::{App, Context, Entity, MouseButton, SharedString, Window};

use crate::assets::Icon;
use crate::theme::{ink, palette, u};
use crate::ui::icon;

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
        .px(u(10.0))
        .rounded(u(3.0))
        .border_1()
        .border_color(ink(if focused { p.focus } else { p.edge }))
        .when(focused, |this| {
            let line = gpui_kit::BoxShadow {
                color: ink(p.focus),
                offset: gpui_kit::point(gpui_kit::px(0.0), gpui_kit::px(0.0)),
                blur_radius: gpui_kit::px(0.0),
                spread_radius: gpui_kit::px(1.0),
                inset: false,
            };
            this.shadow(vec![line])
        })
        .bg(ink(p.card))
        .text_color(ink(p.ink))
        .text_size(u(15.0))
        .line_height(u(20.0))
        .children(sign.map(|sign| icon(sign, 17.0).text_color(ink(p.faint))))
        .child(gpui_kit::div().flex_1().min_w_0().child(state.clone()))
}
