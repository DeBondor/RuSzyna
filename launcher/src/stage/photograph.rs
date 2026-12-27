// SPDX-License-Identifier: MPL-2.0
//! The picture behind the window: a real one of the kind of train which is chosen. Another one comes in over it and settles, and the greys
//! of the interface go with it.

use std::sync::Arc;
use std::time::Instant;

use gpui_kit::prelude::*;
use gpui_kit::{
    App, Asset as _, Bounds, Context, Corners, Div, Hsla, ImgResourceLoader, Pixels, RenderImage, Resource,
    Window, canvas, div, fill, linear_color_stop, linear_gradient, point, px, size,
};
use rsz_launcher_core::launcher::{Request, Response};
use rsz_launcher_core::library::Photo;

use crate::answer;
use crate::ask::ask;
use crate::backend::Backend;
use crate::theme::{Air, ink, palette, u};
use crate::ui::motion::{Spring, since};

/// Seconds until a new picture covers the old one.
const FADE: f32 = 0.36;
/// Seconds until it rests.
const SETTLE: f32 = 0.9;
/// So much larger it comes in.
const LARGER: f32 = 0.03;
/// Seconds for the edges when a page gives the picture another place.
const GLIDE: f32 = 0.42;
/// The sizes a picture is asked for in, along its longer side.
const SIDES: [u32; 4] = [1280, 1600, 1920, 2560];

/// The part of the window with the picture, in lengths of [`u`](crate::theme::u).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    /// Its left edge. Nearer to the middle than that it fades out.
    pub left: f32,
    /// Its foot, where it has become the ground.
    pub foot: f32,
}

struct Layer {
    image: Arc<RenderImage>,
    focus: (f32, f32),
    air: Air,
    age: f32,
}

/// The picture.
pub struct Photograph {
    backend: Arc<dyn Backend>,
    wanted: Option<(Photo, u32)>,
    /// The newest is the last one.
    layers: Vec<Layer>,
    place: Place,
    /// The left edge and the foot, on their way.
    edges: Option<[Spring; 2]>,
    /// The air the old layer left.
    from: Air,
    air: Air,
    last: Option<Instant>,
}

/// Where the train of a picture is to be, as shares of the box: right of the words, and over where the picture becomes the ground.
const SIGHT: (f32, f32) = (0.62, 0.40);
/// How much larger a picture may be than its box for that.
const NEARER: f32 = 1.2;

/// Where a picture of this size goes so that it covers a box, with the spot which matters as near to the middle of the upper part as it can.
fn cover(room: (f32, f32), picture: (f32, f32), focus: (f32, f32), larger: f32) -> [f32; 4] {
    let least = (room.0 / picture.0).max(room.1 / picture.1);
    // the words are on the left, so the train goes to the right of them, as far as the picture lets it
    let wanted = room.0 * SIGHT.0 / (focus.0.max(0.2) * picture.0);
    let scale = wanted.clamp(least, least * NEARER) * (1.0 + larger);
    let (width, height) = (picture.0 * scale, picture.1 * scale);
    let left = (room.0 * SIGHT.0 - focus.0 * width).clamp(room.0 - width, 0.0);
    let top = (room.1 * SIGHT.1 - focus.1 * height).clamp(room.1 - height, 0.0);
    [left, top, width, height]
}

/// Which way the colours of a picture lean, from a thousand of its points. The bytes are blue, green, red and opacity.
fn air_of(bytes: &[u8]) -> Air {
    let points = bytes.len() / 4;
    let step = (points / 1000).max(1);
    let linear = |byte: u8| (f32::from(byte) / 255.0).powi(2);
    let (mut a, mut b, mut count) = (0.0_f32, 0.0_f32, 0.0_f32);
    for point in bytes.chunks_exact(4).step_by(step) {
        let [blue, green, red, _] = *point else { continue };
        let (red, green, blue) = (linear(red), linear(green), linear(blue));
        let l = (0.412 * red + 0.536 * green + 0.052 * blue).cbrt();
        let m = (0.212 * red + 0.681 * green + 0.107 * blue).cbrt();
        let s = (0.088 * red + 0.282 * green + 0.630 * blue).cbrt();
        a += 1.978 * l - 2.429 * m + 0.451 * s;
        b += 0.026 * l + 0.783 * m - 0.809 * s;
        count += 1.0;
    }
    if count == 0.0 {
        return Air::default();
    }
    let (a, b) = (a / count, b / count);
    Air {
        hue: b.atan2(a).to_degrees().rem_euclid(360.0),
        chroma: (a.hypot(b) * 0.45).clamp(0.006, 0.024),
    }
}

/// A cover of the ground which grows from nothing to `most` from one end to the other, without an edge where it begins. The angle is
/// that of a gradient: 180 goes down, 270 to the left.
fn veil(colour: Hsla, most: f32, angle: f32) -> impl IntoElement {
    const STEPS: usize = 6;
    let at = move |step: usize| {
        let part = step as f32 / STEPS as f32;
        colour.opacity(most * part * part * (3.0 - 2.0 * part))
    };
    let down = angle == 180.0 || angle == 0.0;
    let back = angle == 0.0 || angle == 270.0;
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let factor = window.scale_factor();
            let whole = |value: f32| px((value * factor).round() / factor);
            let length = f32::from(if down {
                bounds.size.height
            } else {
                bounds.size.width
            });
            for step in 0..STEPS {
                // the strips meet on whole pixels: two halves of one would be seen as a line
                let place = if back { STEPS - 1 - step } else { step };
                let from = whole(length * place as f32 / STEPS as f32);
                let to = whole(length * (place + 1) as f32 / STEPS as f32);
                let strip = if down {
                    Bounds::new(
                        point(bounds.left(), whole(f32::from(bounds.top())) + from),
                        size(bounds.size.width, to - from),
                    )
                } else {
                    Bounds::new(
                        point(whole(f32::from(bounds.left())) + from, bounds.top()),
                        size(to - from, bounds.size.height),
                    )
                };
                window.paint_quad(fill(
                    strip,
                    linear_gradient(
                        angle,
                        linear_color_stop(at(step), 0.0),
                        linear_color_stop(at(step + 1), 1.0),
                    ),
                ));
            }
        },
    )
    .size_full()
}

impl Photograph {
    /// None yet.
    pub fn new(backend: Arc<dyn Backend>) -> Self {
        Self {
            backend,
            wanted: None,
            layers: Vec::new(),
            place: Place::default(),
            edges: None,
            from: Air::default(),
            air: Air::default(),
            last: None,
        }
    }

    /// Which way the greys lean now.
    pub fn air(&self) -> Air {
        self.air
    }

    /// Where the picture is to be. It goes there from where it is.
    pub fn put(&mut self, place: Place) {
        self.place = place;
    }

    /// Wants this picture, for a window so many pixels wide. The one which is there stays until the new one is.
    pub fn show(&mut self, photo: &Photo, width: f32, cx: &mut Context<Self>) {
        let side = SIDES
            .into_iter()
            .find(|side| *side as f32 >= width)
            .unwrap_or(SIDES[3]);
        let same = |(known, size): &(Photo, u32)| known.path == photo.path && *size >= side;
        if self.wanted.as_ref().is_some_and(same) {
            return;
        }
        self.wanted = Some((photo.clone(), side));
        let request = Request::Picture {
            path: photo.path.clone(),
            side: Some(side),
        };
        let wanted = photo.path.clone();
        ask(&self.backend.clone(), request, cx, move |this, result, cx| {
            let still = |this: &Self| {
                this.wanted
                    .as_ref()
                    .is_some_and(|(photo, _)| photo.path == wanted)
            };
            // a picture which can't be read is no more than one which isn't there
            let Ok(file) = answer!(result, Response::File(file) => file) else {
                return;
            };
            if !still(this) {
                return;
            }
            let load = ImgResourceLoader::load(Resource::Path(file.into()), cx);
            let load = cx.background_spawn(async move {
                let image = load.await.ok()?;
                let air = air_of(image.as_bytes(0)?);
                Some((image, air))
            });
            cx.spawn(async move |this, cx| {
                let Some((image, air)) = load.await else {
                    return;
                };
                let _gone = this.update(cx, |this, cx| {
                    let focus = this.wanted.as_ref().filter(|(photo, _)| photo.path == wanted);
                    if let Some((photo, _)) = focus {
                        let focus = (f32::from(photo.focus.0) / 100.0, f32::from(photo.focus.1) / 100.0);
                        this.take(image, focus, air, cx);
                    }
                });
            })
            .detach();
        });
    }

    fn take(&mut self, image: Arc<RenderImage>, focus: (f32, f32), air: Air, cx: &mut Context<Self>) {
        // whoever goes through the list quickly sees at most two of them
        while self.layers.len() > 1 {
            cx.drop_image(self.layers.remove(0).image, None);
        }
        self.from = self.air;
        self.layers.push(Layer {
            image,
            focus,
            air,
            age: 0.0,
        });
        self.last = None;
        cx.notify();
    }

    /// Goes on by a frame. Whether something still moves.
    fn go_on(&mut self, scale: f32, cx: &mut App) -> bool {
        let step = since(&mut self.last, cx.background_executor().now());
        let still = cx.reduce_motion();
        let goals = [self.place.left * scale, self.place.foot * scale];
        let mut edges = self.edges.unwrap_or(goals.map(Spring::resting));
        let mut moves = false;
        for (edge, goal) in edges.iter_mut().zip(goals) {
            edge.go(goal, GLIDE, step);
            if still || edge.is_at(goal, 0.3) {
                *edge = Spring::resting(goal);
            } else {
                moves = true;
            }
        }
        self.edges = Some(edges);
        if let Some(newest) = self.layers.last_mut() {
            newest.age += step;
            let part = (newest.age / FADE).min(1.0);
            self.air = self.from.towards(newest.air, part);
            moves |= newest.age < if still { FADE } else { SETTLE };
            if part >= 1.0 {
                while self.layers.len() > 1 {
                    cx.drop_image(self.layers.remove(0).image, None);
                }
            }
        }
        moves
    }
}

impl Render for Photograph {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = crate::theme::look(cx).scale;
        if self.go_on(scale, cx) {
            window.request_animation_frame();
        } else {
            self.last = None;
        }
        let ground = ink(palette(cx).ground);
        let [left, foot] = self.edges.unwrap_or_default().map(|edge| edge.at);
        let still = cx.reduce_motion();
        let layers: Vec<Div> = self
            .layers
            .iter()
            .map(|layer| {
                let (image, focus) = (layer.image.clone(), layer.focus);
                let part = (layer.age / SETTLE).min(1.0);
                let larger = if still { 0.0 } else { LARGER * (1.0 - part).powi(3) };
                let seen = (layer.age / FADE).min(1.0);
                div()
                    .absolute()
                    .inset_0()
                    .opacity(seen * seen * (3.0 - 2.0 * seen))
                    .child(
                        canvas(
                            |_, _, _| (),
                            move |room, (), window, _| {
                                let of = image.size(0);
                                let picture = (i32::from(of.width) as f32, i32::from(of.height) as f32);
                                let (width, height) =
                                    (f32::from(room.size.width), f32::from(room.size.height));
                                if picture.0 < 1.0 || picture.1 < 1.0 || height < 1.0 {
                                    return;
                                }
                                let [x, y, w, h] = cover((width, height), picture, focus, larger);
                                let whole: Bounds<Pixels> =
                                    Bounds::new(room.origin + point(px(x), px(y)), size(px(w), px(h)));
                                // a picture the card can't take leaves the ground
                                let _lost =
                                    window.paint_image(room, whole, Corners::default(), image, 0, false);
                            },
                        )
                        .size_full(),
                    )
            })
            .collect();
        let has_left = left > 1.0;
        div()
            .absolute()
            .top_0()
            .right_0()
            .left(px(left))
            .h(px(foot.max(0.0)))
            .overflow_hidden()
            .children(layers)
            // the words of the title bar
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(u(120.0))
                    .child(veil(ground, 0.94, 0.0)),
            )
            // where it becomes the ground
            .child(
                div()
                    .absolute()
                    .bottom_0()
                    .left_0()
                    .right_0()
                    .h(px(foot * 0.62))
                    .child(veil(ground, 1.0, 180.0)),
            )
            .when(has_left, |this| {
                this.child(
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left_0()
                        .w(u(220.0))
                        .child(veil(ground, 1.0, 270.0)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_covers_its_place_and_keeps_the_train_in_it() {
        for room in [(1280.0, 480.0), (1920.0, 700.0), (300.0, 900.0), (760.0, 200.0)] {
            for focus in [(0.0, 0.0), (0.4, 0.62), (1.0, 1.0)] {
                for larger in [0.0, 0.03] {
                    let [x, y, w, h] = cover(room, (1920.0, 1080.0), focus, larger);
                    assert!(x <= 0.01 && y <= 0.01, "{x} {y}");
                    assert!(
                        x + w >= room.0 - 0.01 && y + h >= room.1 - 0.01,
                        "{room:?} {focus:?}"
                    );
                    let train = (x + focus.0 * w, y + focus.1 * h);
                    assert!(
                        (-0.1..=room.0 + 0.1).contains(&train.0) && (-0.1..=room.1 + 0.1).contains(&train.1)
                    );
                }
            }
        }
    }

    #[test]
    fn a_blue_sky_makes_blue_greys() {
        let picture = |red: u8, green: u8, blue: u8| [blue, green, red, 255].repeat(5000);
        let sky = air_of(&picture(120, 160, 220));
        assert!((225.0..285.0).contains(&sky.hue), "{sky:?}");
        let autumn = air_of(&picture(170, 110, 50));
        assert!((40.0..85.0).contains(&autumn.hue), "{autumn:?}");
        assert!(air_of(&picture(128, 128, 128)).chroma < 0.0061);
        assert_eq!(air_of(&[]), Air::default());
    }
}
