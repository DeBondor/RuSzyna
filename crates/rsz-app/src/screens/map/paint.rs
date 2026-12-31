// SPDX-License-Identifier: MPL-2.0
//! The shapes of `rsz-map` on the canvas, and the marks the window puts over them.

use rsz_core::glam::{Vec2, Vec4};
use rsz_map::{Shape, Theme, View, plan};

use crate::ui::canvas::{Align, Canvas, Rect, colour};
use crate::ui::font::Face;
use crate::ui::{Role, Ui, palette};

/// The colour of what a shape stands for.
pub(super) fn role(role: rsz_map::Role) -> Vec4 {
    let [r, g, b] = role.colour(Theme::Dark).map(|part| f32::from(part) / 255.0);
    Vec4::new(r, g, b, 1.0)
}

/// A line of points with gaps of a pattern.
fn dashed(canvas: &mut Canvas, points: &[Vec2], width: f32, ink: Vec4, [on, off]: [f32; 2]) {
    let period = (on + off).max(1.0);
    let mut along = 0.0_f32;
    for pair in points.windows(2) {
        let (from, to) = (pair[0], pair[1]);
        let long = from.distance(to);
        // a line far longer than any picture has been cut before
        if long <= 0.0 || !long.is_finite() || long > 1e5 {
            continue;
        }
        let way = (to - from) / long;
        let mut at = 0.0;
        while at < long {
            let phase = (along + at).rem_euclid(period);
            let (is_on, rest) = if phase < on {
                (true, on - phase)
            } else {
                (false, period - phase)
            };
            // never less than a hair, or the rounding would keep it here for good
            let step = rest.max(0.01).min(long - at).max(0.01);
            if is_on {
                canvas.line(from + way * at, from + way * (at + step).min(long), width, ink);
            }
            at += step;
        }
        along = (along + long).rem_euclid(period);
    }
}

/// Draws the shapes of `rsz-map` with their corner at `origin`.
pub(super) fn paint(canvas: &mut Canvas, shapes: &[Shape], origin: Vec2) {
    for shape in shapes {
        match shape {
            Shape::Line {
                points,
                role: own,
                width,
                dash,
            } => {
                let points: Vec<Vec2> = points.iter().map(|point| origin + Vec2::from(*point)).collect();
                match dash {
                    Some(dash) => dashed(canvas, &points, *width, role(*own), *dash),
                    None => {
                        for pair in points.windows(2) {
                            canvas.line(pair[0], pair[1], *width, role(*own));
                        }
                    }
                }
            }
            Shape::Area { points, role: own } => {
                let points: Vec<Vec2> = points.iter().map(|point| origin + Vec2::from(*point)).collect();
                canvas.area(&points, role(*own));
            }
            Shape::Text {
                text,
                at,
                size,
                align,
                role: own,
            } => {
                let size = size / 1.05;
                let at = origin + Vec2::new(at[0], at[1] + size * 0.345);
                let align = match align {
                    rsz_map::Align::Left => Align::Left,
                    rsz_map::Align::Middle => Align::Centre,
                    rsz_map::Align::Right => Align::Right,
                };
                // a rim of the paper keeps a text off the lines under it
                let rim = Vec4::new(0.09, 0.095, 0.11, 0.85);
                for shift in [
                    Vec2::new(1.0, 0.0),
                    Vec2::new(-1.0, 0.0),
                    Vec2::new(0.0, 1.0),
                    Vec2::new(0.0, -1.0),
                ] {
                    canvas.text(at + shift, size, Face::Sans, rim, align, text);
                }
                canvas.text(at, size, Face::Sans, role(*own), align, text);
            }
        }
    }
}

/// The same shape, so many times as large.
pub(super) fn enlarge(shape: &mut Shape, scale: f32) {
    let grow = |point: &mut [f32; 2]| *point = point.map(|part| part * scale);
    match shape {
        Shape::Line {
            points, width, dash, ..
        } => {
            points.iter_mut().for_each(grow);
            *width *= scale;
            *dash = dash.map(|dash| dash.map(|part| part * scale));
        }
        Shape::Area { points, .. } => points.iter_mut().for_each(grow),
        Shape::Text { at, size, .. } => {
            grow(at);
            *size *= scale;
        }
    }
}

/// The player on the map: an arrow the way their vehicle points, or a disc.
pub(super) fn me_mark(ui: &mut Ui, at: Vec2, front: Option<rsz_core::glam::DVec3>, view: &View) {
    let size = ui.px(8.0);
    let ink = colour(palette::INK, 1.0);
    let rim = Vec4::new(0.05, 0.06, 0.08, 1.0);
    let way = front.map(|front| {
        let ahead = view.to_picture(view.centre + plan(front) * view.scale * 100.0);
        let from = view.to_picture(view.centre);
        (Vec2::from(ahead) - Vec2::from(from)).normalize_or_zero()
    });
    match way.filter(|way| *way != Vec2::ZERO) {
        Some(way) => {
            let across = Vec2::new(-way.y, way.x);
            let corners = |size: f32| {
                [
                    at + way * size * 1.5,
                    at - way * size + across * size,
                    at - way * size - across * size,
                ]
            };
            ui.canvas.area(&corners(size * 1.35), rim);
            ui.canvas.area(&corners(size), ink);
        }
        None => {
            ui.canvas.disc(at, size * 1.1, rim);
            ui.canvas.disc(at, size * 0.75, ink);
        }
    }
}

/// How long a round number of metres is.
pub(super) fn scale_bar(ui: &mut Ui, area: Rect, scale: f64) {
    let most = f64::from(ui.px(150.0)) * scale;
    let mut metres = 1.0;
    'found: loop {
        for step in [1.0, 2.0, 5.0] {
            if metres * step * 2.0 > most || metres > 1e6 {
                metres *= step;
                break 'found;
            }
        }
        metres *= 10.0;
    }
    let long = (metres / scale) as f32;
    let foot = area.max - ui.px(16.0);
    let ink = colour(palette::INK, 0.9);
    let from = Vec2::new(foot.x - long, foot.y);
    ui.canvas.line(from, foot, ui.px(2.0), ink);
    for end in [from, foot] {
        ui.canvas.line(end, end - Vec2::Y * ui.px(6.0), ui.px(2.0), ink);
    }
    let text = if metres >= 1000.0 {
        format!("{:.0} km", metres / 1000.0)
    } else {
        format!("{metres:.0} m")
    };
    let at = Vec2::new(foot.x - long * 0.5, foot.y - ui.px(8.0));
    ui.write_at(at, Role::NOTE, palette::INK, Align::Centre, &text);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dashed_line_has_its_gaps_and_an_end() {
        let mut canvas = Canvas::default();
        canvas.begin(Vec2::new(200.0, 100.0));
        let points = [Vec2::new(0.0, 50.0), Vec2::new(100.0, 50.0)];
        dashed(&mut canvas, &points, 2.0, Vec4::ONE, [10.0, 10.0]);
        assert_eq!(canvas.quads.len(), 5);
        canvas.quads.clear();
        // round a corner the pattern goes on
        let points = [points[0], Vec2::new(5.0, 50.0), Vec2::new(5.0, 90.0)];
        dashed(&mut canvas, &points, 2.0, Vec4::ONE, [10.0, 10.0]);
        assert_eq!(canvas.quads.len(), 4);
        let odd = [Vec2::new(f32::NAN, 0.0), Vec2::ZERO, Vec2::ZERO];
        dashed(&mut canvas, &odd, 2.0, Vec4::ONE, [0.0, 0.0]);
        assert_eq!(canvas.quads.len(), 4);
    }
}
