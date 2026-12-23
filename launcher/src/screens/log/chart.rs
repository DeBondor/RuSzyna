// SPDX-License-Identifier: MPL-2.0
//! The picture of a drive: the speed along the way as a line, and the limit as steps above it.

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Div, Hsla, PathBuilder, Pixels, Point, Role, Window, canvas, div, point, px};

use crate::assets::MONO;
use crate::format;
use crate::logic::log::Chart;
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::text;

fn place(bounds: Bounds<Pixels>, (x, y): (f32, f32)) -> Point<Pixels> {
    point(
        bounds.origin.x + bounds.size.width * x,
        bounds.origin.y + bounds.size.height * y,
    )
}

fn draw_line(window: &mut Window, bounds: Bounds<Pixels>, width: f32, points: &[(f32, f32)], colour: Hsla) {
    let [first, rest @ ..] = points else { return };
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(place(bounds, *first));
    for one in rest {
        path.line_to(place(bounds, *one));
    }
    // a line of one point has nothing to draw
    if let Some(path) = path.build().ok().filter(|_| !rest.is_empty()) {
        window.paint_path(path, colour);
    }
}

/// Fills what is below the line.
fn draw_area(window: &mut Window, bounds: Bounds<Pixels>, points: &[(f32, f32)], colour: Hsla) {
    let (Some(first), Some(last)) = (points.first(), points.last()) else {
        return;
    };
    let mut path = PathBuilder::fill();
    path.move_to(place(bounds, (first.0, 1.0)));
    for one in points {
        path.line_to(place(bounds, *one));
    }
    path.line_to(place(bounds, (last.0, 1.0)));
    path.close();
    if let Ok(path) = path.build() {
        window.paint_path(path, colour);
    }
}

/// Draws it, with the numbers beside it.
pub fn show(chart: Chart, cx: &App) -> Div {
    let look = look(cx);
    let p = palette(cx);
    let number = |words: String| {
        div()
            .font_family(MONO)
            .text_size(u(12.5))
            .line_height(u(16.0))
            .text_color(ink(p.faint))
            .child(text(words))
    };
    let way = format::kilometres(chart.way, look.language);
    let words = trf(
        cx,
        "log.chart.words",
        &[
            ("way", &way),
            ("speed", &format::decimal(chart.fastest.into(), 0, look.language)),
        ],
    );
    let (speed_ink, ground, limit_ink, rule) = (ink(p.ink), ink(p.raised), ink(p.stop), ink(p.rule));
    let top = format!("{:.0} km/h", chart.top);
    let (thick, has_limits) = (look.scale, !chart.limits.is_empty());
    let picture = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            for part in [0.0, 0.5] {
                draw_line(window, bounds, thick, &[(0.0, part), (1.0, part)], rule);
            }
            draw_area(window, bounds, &chart.speed, ground);
            for piece in &chart.limits {
                draw_line(window, bounds, 1.5 * thick, piece, limit_ink);
            }
            draw_line(window, bounds, 2.0 * thick, &chart.speed, speed_ink);
        },
    )
    .size_full();
    let key = |colour, name| {
        div()
            .flex()
            .items_center()
            .gap(u(5.0))
            .child(div().w(u(14.0)).h(u(3.0)).bg(colour))
            .child(
                div()
                    .text_size(u(13.0))
                    .line_height(u(17.0))
                    .text_color(ink(p.faint))
                    .child(text(tr(cx, name))),
            )
    };
    div()
        .flex()
        .flex_col()
        .gap(u(4.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(14.0))
                .child(number(top).flex_1())
                .child(key(speed_ink, "log.chart.speed"))
                .when(has_limits, |this| this.child(key(limit_ink, "log.chart.limit"))),
        )
        .child(
            div()
                .id("speed-picture")
                .role(Role::Image)
                .aria_label(words)
                .w_full()
                .h(u(110.0))
                .border_b_1()
                .border_color(ink(p.edge))
                .child(picture)
                .test_support(),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .child(number("0".to_owned()))
                .child(number(way)),
        )
}
