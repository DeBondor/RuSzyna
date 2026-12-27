// SPDX-License-Identifier: MPL-2.0
//! The picture of a drive: the speed along the way, drawn from the first station to the last, the limit as steps, the stops under it, and
//! what went wrong at its place. Whoever points at it, or goes along it with the arrows, reads the values there.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::base::TestSupportExt as _;
use gpui_kit::prelude::*;
use gpui_kit::{
    App, Bounds, Div, FocusHandle, Hsla, KeyDownEvent, MouseMoveEvent, PathBuilder, Pixels, Point, Role,
    SharedString, Window, canvas, div, fill, point, px, relative, size,
};

use crate::format;
use crate::logic::log::{Chart, Reading, labels};
use crate::text::{tr, trf};
use crate::theme::{ink, look, palette, u};
use crate::ui::letters::Letters as _;
use crate::ui::motion::{DRAW, appeared};
use crate::ui::{ring, silent, text};

/// The height of the picture.
const HEIGHT: f32 = 208.0;
/// The height of a row of names under it.
const NAMES: f32 = 18.0;
/// The width of the numbers at the left of it.
const NUMBERS: f32 = 36.0;
/// About so wide is a letter of a name.
const LETTER: f32 = 7.0;
/// So near to a mark the pointer means it.
const NEAR: f32 = 9.0;
/// How far an arrow goes along the picture, and how far with Shift.
const STEP: (f32, f32) = (0.005, 0.05);

/// Something which went wrong, for its mark.
#[derive(Clone, Debug)]
pub struct Fault {
    /// Where, 0 to 1.
    pub at: f32,
    /// It was a danger.
    pub grave: bool,
    /// It in words.
    pub words: SharedString,
}

/// What is drawn.
pub struct Picture {
    /// Tells it from the picture of another drive, which is drawn anew.
    pub name: SharedString,
    /// The lines.
    pub chart: Rc<Chart>,
    /// The stops: where, 0 to 1, and their names.
    pub stops: Vec<(f32, String)>,
    /// What went wrong.
    pub faults: Vec<Fault>,
    /// The place which is read.
    pub pointed: Option<f32>,
    /// What stands over the picture while nothing is read.
    pub about: SharedString,
    /// How wide it is.
    pub width: f32,
}

fn place(bounds: Bounds<Pixels>, (x, y): (f32, f32)) -> Point<Pixels> {
    point(
        bounds.origin.x + bounds.size.width * x,
        bounds.origin.y + bounds.size.height * y,
    )
}

/// The part of a line up to `end`, which is cut in the middle of a piece where it has to be.
fn until(points: &[(f32, f32)], end: f32) -> Vec<(f32, f32)> {
    let mut part = Vec::with_capacity(points.len());
    for (x, y) in points.iter().copied() {
        if x <= end {
            part.push((x, y));
            continue;
        }
        if let Some((before, height)) = part.last().copied() {
            let share = (end - before) / (x - before).max(1e-6);
            part.push((end, height + (y - height) * share));
        }
        break;
    }
    part
}

fn line(window: &mut Window, bounds: Bounds<Pixels>, width: f32, points: &[(f32, f32)], colour: Hsla) {
    let [first, rest @ ..] = points else { return };
    if rest.is_empty() {
        return;
    }
    let mut path = PathBuilder::stroke(px(width));
    path.move_to(place(bounds, *first));
    for one in rest {
        path.line_to(place(bounds, *one));
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, colour);
    }
}

/// The ground below the speed.
fn area(window: &mut Window, bounds: Bounds<Pixels>, points: &[(f32, f32)], colour: Hsla) {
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

fn dot(window: &mut Window, middle: Point<Pixels>, radius: f32, colour: Hsla) {
    let radius = px(radius);
    let round = Bounds::new(
        point(middle.x - radius, middle.y - radius),
        size(radius * 2.0, radius * 2.0),
    );
    window.paint_quad(fill(round, colour).corner_radii(radius));
}

/// A reading in words: where, how fast, how fast it may be, and what went wrong there.
fn words(read: &Reading, faults: &[Fault], width: f32, cx: &App) -> SharedString {
    let language = look(cx).language;
    let mut parts = vec![
        format::with_unit(read.km, 1, "km", language),
        format::with_unit(read.speed.into(), 0, "km/h", language),
    ];
    parts.extend(read.limit.map(|limit| {
        let limit = format::decimal(limit.into(), 0, language);
        trf(cx, "log.chart.limited", &[("speed", &limit)]).to_string()
    }));
    let near = |fault: &&Fault| (fault.at - read.at).abs() * width <= NEAR;
    parts.extend(faults.iter().filter(near).map(|fault| fault.words.to_string()));
    parts.join(" · ").into()
}

/// Draws it. `point` is told the place which is read, or nothing when the pointer goes away.
pub fn show(
    of: Picture,
    focus: &FocusHandle,
    pointed: impl Fn(Option<f32>, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Div {
    let look = look(cx);
    let p = palette(cx);
    let drawn = if cx.reduce_motion() {
        1.0
    } else {
        appeared(SharedString::from(format!("speed-{}", of.name)), DRAW, window, cx)
    };
    let chart = of.chart.clone();
    let width = of.width - NUMBERS;
    let read = of.pointed.and_then(|at| chart.read(at));
    let told = read.map(|read| words(&read, &of.faults, width, cx));
    let whole = trf(
        cx,
        "log.chart.words",
        &[
            ("way", &format::kilometres(chart.way, look.language)),
            ("speed", &format::decimal(chart.fastest.into(), 0, look.language)),
        ],
    );
    let label = told.clone().unwrap_or(whole);

    let bounds: Rc<Cell<Bounds<Pixels>>> = window
        .use_keyed_state("speed-place", cx, |_, _| Rc::new(Cell::new(Bounds::default())))
        .read(cx)
        .clone();
    let (of_pointer, pointed) = (bounds.clone(), Rc::new(pointed));
    let (of_keys, at) = (pointed.clone(), of.pointed);

    let picture = canvas(
        {
            let bounds = bounds.clone();
            move |place, _, _| bounds.set(place)
        },
        {
            let (chart, scale) = (chart.clone(), look.scale);
            let stops: Vec<f32> = of.stops.iter().map(|(at, _)| *at).collect();
            let faults = of.faults.clone();
            move |bounds, (), window, _| {
                let hair = |at: f32| {
                    let left = bounds.left() + bounds.size.width * at;
                    Bounds::new(point(left, bounds.top()), size(px(1.0), bounds.size.height))
                };
                let mut speed = 0.0;
                while speed < chart.top {
                    speed += chart.step;
                    let top = bounds.top() + bounds.size.height * (1.0 - speed / chart.top);
                    let rule = Bounds::new(point(bounds.left(), top), size(bounds.size.width, px(1.0)));
                    window.paint_quad(fill(rule, ink(p.line)));
                }
                let way = until(&chart.speed, drawn);
                area(window, bounds, &way, ink(p.raised));
                for at in &stops {
                    window.paint_quad(fill(hair(*at), ink(p.line)));
                }
                for piece in &chart.limits {
                    line(window, bounds, 1.5 * scale, &until(piece, drawn), ink(p.quiet));
                }
                line(window, bounds, 2.0 * scale, &way, ink(p.ink));
                for piece in &chart.over {
                    line(window, bounds, 2.5 * scale, &until(piece, drawn), ink(p.stop));
                }
                for fault in faults.iter().filter(|fault| fault.at <= drawn) {
                    let Some(read) = chart.read(fault.at) else {
                        continue;
                    };
                    let middle = place(bounds, (fault.at, read.height));
                    dot(window, middle, 7.0 * scale, ink(p.ground));
                    let colour = if fault.grave { p.stop } else { p.caution };
                    dot(window, middle, 4.5 * scale, ink(colour));
                }
                let base = Bounds::new(
                    point(bounds.left(), bounds.bottom() - px(1.0)),
                    size(bounds.size.width, px(1.0)),
                );
                window.paint_quad(fill(base, ink(p.quiet)));
                if let Some(read) = read {
                    window.paint_quad(fill(hair(read.at), ink(p.soft)));
                    dot(
                        window,
                        place(bounds, (read.at, read.height)),
                        3.5 * scale,
                        ink(p.ink),
                    );
                }
            }
        },
    )
    .size_full();

    // the numbers stand beside their lines, where no curve goes through them
    let mut numbers = Vec::new();
    let mut speed = chart.step;
    while speed <= chart.top + 0.5 {
        numbers.push(
            div()
                .absolute()
                .left_0()
                .top(relative(1.0 - speed / chart.top))
                .mt(u(-9.0))
                .note()
                .text_color(ink(p.quiet))
                .child(silent(format!("{speed:.0}"))),
        );
        speed += chart.step;
    }

    let wide = |name: &str| name.chars().count() as f32 * LETTER;
    let middles: Vec<_> = of
        .stops
        .iter()
        .map(|(at, name)| (at * width, wide(name)))
        .collect();
    let places = labels(&middles, width);
    let rows = places.iter().flatten().map(|(_, row)| row + 1).max().unwrap_or(0);
    let names = of.stops.iter().zip(&places).zip(&middles).enumerate().filter_map(
        |(number, (((_, name), place), (middle, wide)))| {
            let (left, row) = (*place)?;
            // a name which is moved away from its place still touches it
            let shift = (middle - wide / 2.0 - left).abs() > 1.0;
            Some(
                div()
                    .id(("station", number))
                    .absolute()
                    .top(u(row as f32 * NAMES))
                    .left(u(left))
                    .w(u(*wide))
                    .whitespace_nowrap()
                    .when(!shift, |this| this.text_center())
                    .when(shift && left > 0.0, |this| this.text_right())
                    .note()
                    .text_color(ink(p.soft))
                    .child(text(name.clone())),
            )
        },
    );
    let names: Vec<_> = names.collect();

    let key = |colour: u32, name: &'static str| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(u(8.0))
            .child(div().w(u(16.0)).h(u(2.0)).bg(ink(colour)))
            .child(silent(tr(cx, name)))
    };
    let has_limits = !chart.limits.is_empty();
    let reads = told.is_some();
    div()
        .flex()
        .flex_col()
        .w_full()
        .gap(u(8.0))
        .child(
            div()
                .flex()
                .items_center()
                .gap(u(20.0))
                .h(u(20.0))
                .note()
                .text_color(ink(p.soft))
                .child(key(p.ink, "log.chart.speed"))
                .when(has_limits, |this| this.child(key(p.quiet, "log.chart.limit")))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_right()
                        .truncate()
                        .data()
                        .when(reads, |this| this.text_color(ink(p.ink)))
                        .child(text(told.unwrap_or(of.about))),
                ),
        )
        .child(
            div().relative().pl(u(NUMBERS)).children(numbers).child(
                div()
                    .id("speed-picture")
                    .role(Role::Image)
                    .aria_label(label)
                    .test_support()
                    .relative()
                    .w_full()
                    .h(u(HEIGHT))
                    .track_focus(&focus.clone().tab_stop(true).tab_index(0))
                    .focus_visible(move |style| ring(style, ink(p.ink), ink(p.ground)))
                    .on_mouse_move(move |event: &MouseMoveEvent, window, cx| {
                        let place = of_pointer.get();
                        let at = (event.position.x - place.left()) / place.size.width.max(px(1.0));
                        pointed(Some(at.clamp(0.0, 1.0)), window, cx);
                    })
                    .on_hover({
                        let pointed = of_keys.clone();
                        move |over, window, cx| {
                            if !over {
                                pointed(None, window, cx);
                            }
                        }
                    })
                    .on_key_down(move |event: &KeyDownEvent, window, cx| {
                        let far = if event.keystroke.modifiers.shift {
                            STEP.1
                        } else {
                            STEP.0
                        };
                        let from = at.unwrap_or(0.0);
                        let to = match event.keystroke.key.as_str() {
                            "right" => from + far,
                            "left" => from - far,
                            "home" => 0.0,
                            "end" => 1.0,
                            _ => return,
                        };
                        cx.stop_propagation();
                        of_keys(Some(to.clamp(0.0, 1.0)), window, cx);
                    })
                    .child(picture),
            ),
        )
        .when(rows > 0, |this| {
            this.child(
                div()
                    .relative()
                    .ml(u(NUMBERS))
                    .h(u(rows as f32 * NAMES))
                    .children(names),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_drawn_as_far_as_it_has_come() {
        let points = [(0.0, 1.0), (0.5, 0.0), (1.0, 1.0)];
        assert_eq!(until(&points, 1.0), points);
        assert_eq!(until(&points, 0.75), [(0.0, 1.0), (0.5, 0.0), (0.75, 0.5)]);
        assert!(until(&points[1..], 0.2).is_empty(), "it hasn't begun yet");
    }
}
