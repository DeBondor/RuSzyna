// SPDX-License-Identifier: MPL-2.0
//! Words over a picture which has no edge near them: the ground they need, which ends in nothing.

use gpui_kit::prelude::*;
use gpui_kit::{Bounds, Hsla, Pixels, canvas, fill, linear_color_stop, linear_gradient, point, px, size};

/// So far across the ground is whole, for words to stand on.
const WHOLE: f32 = 0.3;

/// How much of the ground there is at a part of the way, 0 at the edge it comes from and 1 where it ends.
fn cover(part: f32) -> f32 {
    let left = 1.0 - part.clamp(0.0, 1.0);
    left * left * (3.0 - 2.0 * left)
}

/// The same from the left to the right.
fn across(part: f32) -> f32 {
    cover((part - WHOLE) / (1.0 - WHOLE))
}

/// A cover of the ground over the whole of its place: `most` at the left, and nothing at the right, without a line where it ends. It
/// begins with nothing at the top as well, and has its strength after `rise`.
pub fn shade(colour: Hsla, most: f32, rise: Pixels) -> impl IntoElement {
    const STEPS: usize = 16;
    /// The height of a row of the beginning. Two of them differ by less than an eye sees.
    const ROW: f32 = 4.0;
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let factor = window.scale_factor();
            // the strips meet on whole pixels: two halves of one would be seen as a line
            let at = |step: usize| {
                let place = f32::from(bounds.size.width) * step as f32 / STEPS as f32;
                bounds.left() + px((place * factor).round() / factor)
            };
            let mut row = |top: Pixels, high: Pixels, most: f32| {
                for step in 0..STEPS {
                    let (from, to) = (at(step), at(step + 1));
                    let strip = Bounds::new(point(from, top), size(to - from, high));
                    let part = |step: usize| colour.opacity(most * across(step as f32 / STEPS as f32));
                    window.paint_quad(fill(
                        strip,
                        linear_gradient(
                            90.0,
                            linear_color_stop(part(step), 0.0),
                            linear_color_stop(part(step + 1), 1.0),
                        ),
                    ));
                }
            };
            let rows = (f32::from(rise.min(bounds.size.height)) / ROW).clamp(0.0, 200.0) as usize;
            for place in 0..rows {
                let part = 1.0 - (place as f32 + 0.5) / rows as f32;
                row(bounds.top() + px(ROW * place as f32), px(ROW), most * cover(part));
            }
            let risen = px(ROW * rows as f32);
            row(bounds.top() + risen, bounds.size.height - risen, most);
        },
    )
    .size_full()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ground_ends_in_nothing_and_without_an_edge() {
        assert_eq!((cover(0.0), cover(1.0)), (1.0, 0.0));
        assert_eq!((across(0.0), across(WHOLE), across(1.0)), (1.0, 1.0, 0.0));
        assert!(cover(0.05) > 0.99 && cover(0.95) < 0.01);
        assert!((0..10).all(|step| cover(step as f32 / 10.0) > cover((step + 1) as f32 / 10.0)));
    }
}
