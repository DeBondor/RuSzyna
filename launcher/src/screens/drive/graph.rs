// SPDX-License-Identifier: MPL-2.0
//! The timetable of a duty, with the line of the train through time beside it, as the people who plan trains draw it.

use std::time::Duration;

use gpui_kit::prelude::*;
use gpui_kit::{App, Bounds, Div, PathBuilder, Role, Window, canvas, div, fill, point, px, relative, size};
use rsz_scenery::timetable::{Clock, Timetable, station_caption};

use crate::format;
use crate::logic::course::{Point, course, grid};
use crate::logic::prose::station;
use crate::text::{tr, trf};
use crate::theme::{ink, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::appeared;
use crate::ui::{faint, heading, text};

/// The height of a station.
const ROW: f32 = 28.0;
/// How long the line of the train takes to its last station.
const DRAWN: Duration = Duration::from_millis(420);
/// The share of the lane before the first and behind the last time.
const EDGE: f32 = 0.02;

/// Where a time is in the lane, 0 to 1.
fn along(time: f32, points: &[Point]) -> f32 {
    let from = points.first().map_or(0.0, |point| point.arrives);
    let to = points.last().map_or(1.0, |point| point.leaves);
    EDGE + (time - from) / (to - from).max(0.1) * (1.0 - 2.0 * EDGE)
}

/// The line of the train over the rows of its stations, drawn as far as `drawn`, 0 to 1.
fn lane(points: Vec<Point>, times: Vec<f32>, drawn: f32, cx: &App) -> impl IntoElement {
    let p = palette(cx);
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let row = f32::from(bounds.size.height) / points.len().max(1) as f32;
            let at = |time: f32, place: usize| {
                point(
                    bounds.left() + bounds.size.width * along(time, &points),
                    bounds.top() + px((place as f32 + 0.5) * row),
                )
            };
            for time in &times {
                let x = bounds.left() + bounds.size.width * along(*time, &points);
                let line = Bounds::new(point(x, bounds.top()), size(px(1.0), bounds.size.height));
                window.paint_quad(fill(line, ink(p.line)));
            }
            let end = bounds.left() + bounds.size.width * drawn;
            let mut path = PathBuilder::stroke(px(2.0));
            let mut last = None;
            // a corner where it comes and one where it goes; the line ends where the drawing has got to
            let corners = points
                .iter()
                .enumerate()
                .flat_map(|(place, one)| [at(one.arrives, place), at(one.leaves, place)]);
            for corner in corners {
                match last {
                    None => path.move_to(corner),
                    Some(before) if corner.x > end => {
                        let before: gpui_kit::Point<gpui_kit::Pixels> = before;
                        let part = (end - before.x) / (corner.x - before.x).max(px(0.01));
                        if part > 0.0 {
                            path.line_to(point(end, before.y + (corner.y - before.y) * part));
                        }
                        break;
                    }
                    Some(_) => path.line_to(corner),
                }
                last = Some(corner);
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, ink(p.ink));
            }
            for (place, one) in points.iter().enumerate().filter(|(_, one)| one.stops) {
                let middle = at(one.leaves, place);
                if middle.x <= end {
                    let radius = px(3.5);
                    let dot = Bounds::new(
                        point(middle.x - radius, middle.y - radius),
                        size(radius * 2.0, radius * 2.0),
                    );
                    window.paint_quad(fill(dot, ink(p.ink)).corner_radii(radius));
                }
            }
        },
    )
    .size_full()
}

fn time(clock: Option<Clock>) -> String {
    clock.map_or_else(String::new, |at| format::clock(at.hour.into(), at.minute as i64))
}

/// The timetable and its graph. Nothing for a train without one.
pub fn graph(name: &str, table: &Timetable, window: &mut Window, cx: &mut App) -> Option<Div> {
    let p = palette(cx);
    let part = || {
        div()
            .flex()
            .flex_col()
            .gap(u(4.0))
            .child(heading(tr(cx, "timetable.label")))
    };
    if let Some(speed) = table.speed_limit {
        let words = trf(cx, "timetable.speed", &[("speed", &format!("{speed:.0}"))]);
        return Some(part().child(faint(words, cx)));
    }
    if table.stops.is_empty() {
        return None;
    }
    let points = course(table);
    let part = part();
    let drawn = appeared(
        gpui_kit::SharedString::from(format!("graph-{name}")),
        DRAWN,
        window,
        cx,
    );
    let count = table.stops.len();
    let cell = |words: String, strong: bool| {
        div()
            .flex_none()
            .w(u(50.0))
            .data()
            .when(strong, |this| this.strong())
            .child(text(words))
    };
    let rows = table.stops.iter().enumerate().map(|(place, stop)| {
        let stops = place == 0 || place + 1 == count || stop.arrival.is_some();
        div()
            .id(("stop", place))
            .role(Role::Row)
            .flex()
            .items_center()
            .h(u(ROW))
            .text_color(ink(if stops { p.ink } else { p.quiet }))
            .child(div().id("a").child(cell(time(stop.arrival), false)))
            .child(div().id("d").child(cell(time(stop.departure), stops)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .pl(u(8.0))
                    .data()
                    .truncate()
                    .child(text(station(&station_caption(&stop.station.written)))),
            )
    });
    let table = div()
        .id("timetable")
        .role(Role::Table)
        .aria_label(tr(cx, "timetable.label"))
        .flex()
        .flex_col()
        .flex_none()
        .w(u(292.0))
        .children(rows.collect::<Vec<_>>());
    let Some(points) = points else {
        return Some(part.child(table));
    };
    let ends = (points.first()?.arrives, points.last()?.leaves);
    let times = grid(ends.0, ends.1, 7);
    let hours = times.iter().map(|time| {
        let minutes = time.round() as i64;
        div()
            .id(("hour", minutes.unsigned_abs() as usize))
            .absolute()
            .left(relative(along(*time, &points)))
            // the hour stands over the middle of its line
            .ml(u(-20.0))
            .w(u(40.0))
            .text_center()
            .note()
            .text_color(ink(p.quiet))
            .child(text(format::clock(minutes / 60 % 24, minutes % 60)))
    });
    let hours = div().relative().h(u(18.0)).children(hours.collect::<Vec<_>>());
    let lane = lane(points, times, drawn, cx);
    Some(
        part.child(
            div()
                .flex()
                .child(div().flex_none().w(u(292.0)))
                .child(div().flex_1().min_w_0().child(hours)),
        )
        .child(
            div().flex().child(table).child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .child(div().absolute().inset_0().child(lane)),
            ),
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_begins_and_ends_inside_the_lane() {
        let point = |arrives, leaves| Point {
            arrives,
            leaves,
            stops: true,
        };
        let points = [point(360.0, 362.0), point(380.0, 381.0), point(400.0, 420.0)];
        assert!((along(360.0, &points) - EDGE).abs() < 1e-6);
        assert!((along(420.0, &points) - (1.0 - EDGE)).abs() < 1e-6);
        assert!(along(390.0, &points) > 0.4 && along(390.0, &points) < 0.6);
        // a train which is only there
        assert!(along(5.0, &[point(5.0, 5.0)]).is_finite());
    }
}
