// SPDX-License-Identifier: MPL-2.0
//! Vehicles from the side: the picture the game has of them, or a drawing of our own in the same scale.

use std::path::PathBuf;

use gpui_kit::prelude::*;
use gpui_kit::{
    AnyElement, App, Bounds, Hsla, ObjectFit, PathBuilder, Pixels, Window, canvas, div, fill, img, point, px,
    size,
};
use rsz_launcher_core::library::VehicleKind;

use crate::theme::{ink, palette, u};

/// The height of a picture of the side in metres: from the rail to the wire of a lowered pantograph.
pub const HEIGHT: f32 = 5.2;

/// What a vehicle looks like from far away.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Shape {
    /// An electric locomotive.
    Electric,
    /// A diesel locomotive.
    Diesel,
    /// A steam locomotive.
    Steam,
    /// A part of a multiple unit, or a railcar.
    Unit,
    /// A coach.
    Coach,
    /// A wagon for goods.
    #[default]
    Wagon,
}

impl Shape {
    /// The shape of a vehicle of this kind, which takes these loads.
    pub fn of(kind: VehicleKind, loads: &[String]) -> Self {
        use VehicleKind as K;
        match kind {
            K::ElectricLocomotive | K::Tram => Self::Electric,
            K::DieselLocomotive | K::Utility | K::Draisine => Self::Diesel,
            K::SteamLocomotive => Self::Steam,
            K::Railcar | K::ElectricMultipleUnit => Self::Unit,
            _ if loads.is_empty() || loads.iter().any(|load| load.contains("passenger")) => Self::Coach,
            _ => Self::Wagon,
        }
    }
}

struct Pen<'w> {
    window: &'w mut Window,
    /// The left end at the height of the rail.
    origin: gpui_kit::Point<Pixels>,
    scale: f32,
    length: f32,
    turned: bool,
}

impl Pen<'_> {
    /// A box from `x` metres behind the front, `y` metres over the rail.
    fn block(&mut self, x: f32, y: f32, width: f32, height: f32, round: f32, colour: Hsla) {
        let x = if self.turned { self.length - x - width } else { x };
        let at = point(
            self.origin.x + px(x * self.scale),
            self.origin.y - px((y + height) * self.scale),
        );
        let bounds = Bounds::new(at, size(px(width * self.scale), px(height * self.scale)));
        self.window
            .paint_quad(fill(bounds, colour).corner_radii(px(round * self.scale)));
    }

    fn line(&mut self, points: &[(f32, f32)], width: f32, colour: Hsla) {
        let mut path = PathBuilder::stroke(px((width * self.scale).max(1.0)));
        for (place, (x, y)) in points.iter().enumerate() {
            let x = if self.turned { self.length - x } else { *x };
            let at = point(
                self.origin.x + px(x * self.scale),
                self.origin.y - px(y * self.scale),
            );
            if place == 0 {
                path.move_to(at);
            } else {
                path.line_to(at);
            }
        }
        if let Ok(path) = path.build() {
            self.window.paint_path(path, colour);
        }
    }

    fn wheels(&mut self, places: &[f32], radius: f32, colour: Hsla) {
        for x in places {
            self.block(x - radius, 0.0, radius * 2.0, radius * 2.0, radius, colour);
        }
    }

    /// Two bogies under the ends.
    fn bogies(&mut self, colour: Hsla) {
        let out = (self.length * 0.17).min(3.2);
        for middle in [out, self.length - out] {
            self.block(middle - 1.5, 0.45, 3.0, 0.35, 0.05, colour);
            self.wheels(&[middle - 1.1, middle + 1.1], 0.46, colour);
        }
    }
}

struct Colours {
    body: Hsla,
    band: Hsla,
    glass: Hsla,
    under: Hsla,
}

fn draw(shape: Shape, pen: &mut Pen<'_>, colours: &Colours) {
    let length = pen.length;
    let Colours {
        body,
        band,
        glass,
        under,
    } = *colours;
    // buffers and the frame
    pen.block(0.0, 0.85, length, 0.22, 0.05, under);
    let (from, body_length) = (0.45, (length - 0.9).max(1.0));
    let windows = |pen: &mut Pen<'_>, begin: f32, end: f32, step: f32, width: f32| {
        let mut x = begin;
        while x + width <= end {
            pen.block(x, 2.35, width, 0.85, 0.08, glass);
            x += step;
        }
    };
    match shape {
        Shape::Electric => {
            pen.block(from, 1.05, body_length, 2.55, 0.25, body);
            pen.block(from, 1.65, body_length, 0.28, 0.0, band);
            pen.block(from + 0.25, 2.4, 0.9, 0.8, 0.1, glass);
            pen.block(length - 1.6, 2.4, 0.9, 0.8, 0.1, glass);
            windows(pen, length * 0.3, length * 0.7, 1.5, 0.75);
            pen.block(length * 0.2, 3.6, length * 0.6, 0.18, 0.0, under);
            let (front, rear) = (length * 0.24, length * 0.76);
            pen.line(
                &[(front - 0.8, 3.8), (front + 0.8, 4.3), (front - 0.7, 4.75)],
                0.09,
                under,
            );
            pen.line(&[(front - 1.3, 4.78), (front - 0.1, 4.78)], 0.1, under);
            pen.line(
                &[(rear + 0.9, 3.85), (rear - 0.9, 3.95), (rear + 0.7, 4.05)],
                0.09,
                under,
            );
            pen.bogies(under);
        }
        Shape::Diesel => {
            pen.block(from, 1.05, body_length, 1.75, 0.15, body);
            pen.block(from, 1.5, body_length, 0.28, 0.0, band);
            let cab = length * 0.62;
            pen.block(cab, 1.05, 2.6, 2.75, 0.2, body);
            pen.block(cab + 0.3, 2.65, 0.85, 0.75, 0.08, glass);
            pen.block(cab + 1.45, 2.65, 0.85, 0.75, 0.08, glass);
            pen.block(length * 0.25, 2.8, 0.7, 0.4, 0.05, under);
            pen.bogies(under);
        }
        Shape::Steam => {
            pen.block(0.8, 1.6, length * 0.62, 1.6, 0.6, body);
            pen.block(1.3, 3.2, 0.7, 0.95, 0.1, body);
            pen.block(length * 0.36, 3.1, 0.9, 0.55, 0.25, body);
            let cab = length * 0.68;
            pen.block(cab, 1.05, 2.2, 2.75, 0.15, body);
            pen.block(cab + 0.5, 2.5, 1.0, 0.85, 0.08, glass);
            pen.block(cab + 2.4, 1.05, (length - cab - 2.9).max(0.5), 1.9, 0.1, body);
            pen.wheels(&[length * 0.2, length * 0.33, length * 0.46], 0.75, under);
            pen.wheels(&[length * 0.08, length * 0.78, length * 0.92], 0.42, under);
            pen.line(&[(length * 0.2, 0.75), (length * 0.46, 0.75)], 0.14, band);
        }
        Shape::Unit => {
            pen.block(from, 0.95, body_length, 2.8, 0.45, body);
            pen.block(from, 1.45, body_length, 0.28, 0.0, band);
            pen.block(from + 0.15, 2.3, 1.1, 0.95, 0.2, glass);
            windows(pen, 2.4, length - 1.0, 1.7, 1.2);
            pen.block(length * 0.3, 3.75, length * 0.4, 0.18, 0.05, under);
            pen.bogies(under);
        }
        Shape::Coach => {
            pen.block(from, 1.05, body_length, 2.75, 0.3, body);
            pen.block(from, 1.6, body_length, 0.2, 0.0, band);
            windows(pen, 1.9, length - 1.7, 1.75, 1.15);
            pen.block(from + 0.3, 1.2, 0.75, 2.0, 0.05, glass);
            pen.block(length - 1.5, 1.2, 0.75, 2.0, 0.05, glass);
            pen.bogies(under);
        }
        Shape::Wagon => {
            pen.block(from, 1.05, body_length, 1.95, 0.05, body);
            let mut x = from;
            while x < length - 0.6 {
                pen.block(x, 1.05, 0.12, 1.95, 0.0, band);
                x += 1.55;
            }
            pen.block(from, 2.9, body_length, 0.15, 0.0, band);
            pen.bogies(under);
        }
    }
}

/// Our own drawing of a vehicle of this length in metres, with so many pixels for a metre.
pub fn drawing(shape: Shape, length: f32, scale: f32, turned: bool, cx: &App) -> AnyElement {
    let p = palette(cx);
    let light = !crate::theme::look(cx).dark;
    let colours = Colours {
        body: ink(if light { p.sign } else { 0x5f_7f9f }),
        band: ink(p.accent),
        glass: ink(if light { 0xdf_e8ee } else { 0x13_1b24 }),
        under: ink(if light { 0x3a_3f45 } else { 0x9a_a3ac }),
    };
    let length = length.max(3.0);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            // the drawing keeps its scale when the interface is larger
            let scale = f32::from(bounds.size.width) / length;
            let mut pen = Pen {
                window,
                origin: point(bounds.origin.x, bounds.origin.y + bounds.size.height),
                scale,
                length,
                turned,
            };
            draw(shape, &mut pen, &colours);
        },
    )
    .w(u(length * scale))
    .h(u(HEIGHT * scale))
    .into_any_element()
}

/// The picture the game has of a vehicle, or our drawing while there is none.
pub fn side_view(
    picture: Option<PathBuf>,
    shape: Shape,
    length: f32,
    scale: f32,
    turned: bool,
    cx: &App,
) -> AnyElement {
    let Some(picture) = picture else {
        return drawing(shape, length, scale, turned, cx);
    };
    // the pictures of the game are thirty pixels high and as long as the vehicle; they aren't mirrored for a turned one, as the
    // letters on it would be
    div()
        .flex()
        .items_end()
        .w(u(length.max(3.0) * scale))
        .h(u(HEIGHT * scale))
        .child(
            img(picture)
                .w_full()
                .h(u(HEIGHT * scale))
                .object_fit(ObjectFit::Contain),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vehicles_have_a_shape() {
        let coal = ["coal".to_owned()];
        assert_eq!(Shape::of(VehicleKind::Carriage, &[]), Shape::Coach);
        assert_eq!(Shape::of(VehicleKind::Carriage, &coal), Shape::Wagon);
        assert_eq!(
            Shape::of(VehicleKind::Carriage, &["passengers".to_owned()]),
            Shape::Coach
        );
        assert_eq!(Shape::of(VehicleKind::ElectricLocomotive, &coal), Shape::Electric);
        assert_eq!(Shape::of(VehicleKind::Unknown, &coal), Shape::Wagon);
    }
}
