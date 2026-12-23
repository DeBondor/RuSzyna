// SPDX-License-Identifier: MPL-2.0
//! Signals of the line, drawn as they stand beside it.

use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{Animation, AnimationExt as _, AnyElement, BoxShadow, Div, div, point, px};

use crate::logic::learn::Light;
use crate::theme::{ink, u};

/// The colours of the glass, which are the same in both themes: the head of a signal is black by day and by night.
fn colour(light: Light) -> u32 {
    match light {
        Light::Dark => 0x2b_2f35,
        Light::Red => 0xff_4a3d,
        Light::Green | Light::GreenBlinking => 0x3d_e58a,
        Light::Orange | Light::OrangeBlinking => 0xff_a62b,
        Light::White | Light::WhiteBlinking => 0xf8_f6ee,
        Light::Blue => 0x4a_a3ff,
    }
}

/// Whether the lamp blinks.
pub fn blinks(light: Light) -> bool {
    matches!(
        light,
        Light::GreenBlinking | Light::OrangeBlinking | Light::WhiteBlinking
    )
}

fn lamp(place: usize, light: Light, size: f32) -> AnyElement {
    let lit = light != Light::Dark;
    let glass = div()
        .size(u(size))
        .rounded_full()
        .bg(ink(colour(light)))
        .when(lit, |this| {
            this.shadow(vec![BoxShadow {
                color: ink(colour(light)).opacity(0.55),
                offset: point(px(0.0), px(0.0)),
                blur_radius: px(9.0),
                spread_radius: px(1.0),
                inset: false,
            }])
        });
    if blinks(light) {
        // once a second, as on the line; it stands still when the player wants nothing to move
        let blink = Animation::new(Duration::from_millis(1000)).repeat();
        glass
            .with_animation(("lamp", place), blink, |glass, at| {
                glass.opacity(if at < 0.5 { 1.0 } else { 0.12 })
            })
            .into_any_element()
    } else {
        glass.into_any_element()
    }
}

/// The head of a signal with its lamps, on its post.
pub fn signal(lights: &[Light], size: f32) -> Div {
    let lamps = lights
        .iter()
        .enumerate()
        .map(|(place, light)| lamp(place, *light, size));
    div()
        .flex()
        .flex_col()
        .flex_none()
        .items_center()
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(u(size * 0.35))
                .px(u(size * 0.4))
                .py(u(size * 0.5))
                .rounded(u(size * 0.9))
                .border_1()
                .border_color(ink(0x6b_737c))
                .bg(ink(0x10_1318))
                .children(lamps),
        )
        .child(div().w(u(size * 0.3)).h(u(size * 1.4)).bg(ink(0x6b_737c)))
}
