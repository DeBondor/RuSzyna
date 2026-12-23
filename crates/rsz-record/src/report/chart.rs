// SPDX-License-Identifier: MPL-2.0
//! The picture of the speed along the way, as SVG in the page.

use std::fmt::Write;

use super::Report;
use super::html::escape;
use crate::drive::TracePoint;

const WIDTH: f64 = 900.0;
const HEIGHT: f64 = 260.0;
const LEFT: f64 = 44.0;
const RIGHT: f64 = 12.0;
const TOP: f64 = 10.0;
const BOTTOM: f64 = 30.0;
/// The columns which tell their numbers under the pointer.
const COLUMNS: usize = 120;

/// The step of an axis with about five marks: 1, 2 or 5 times a power of ten.
fn step(most: f64) -> f64 {
    let rough = (most / 5.0).max(1e-3);
    let power = 10_f64.powf(rough.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0].map(|times| times * power);
    steps.into_iter().find(|step| *step >= rough).unwrap_or(rough)
}

impl Report<'_> {
    /// Nothing for a drive which has no way to show.
    pub(super) fn chart(&self) -> String {
        let points = self.log.trace.points();
        let (Some(first), Some(last)) = (points.first(), points.last()) else {
            return String::new();
        };
        let length = last.km - first.km;
        if points.len() < 3 || length < 0.05 {
            return String::new();
        }
        let speeds = points.iter().map(|point| f64::from(point.speed_kmh));
        let fastest = speeds.fold(10.0, f64::max);
        // a limit far above what was driven would press the drive flat
        let limits = points.iter().filter_map(|point| point.limit_kmh).map(f64::from);
        let top = fastest.max(limits.fold(0.0, f64::max).min(fastest * 1.6));
        let speed_step = step(top);
        let top = (top / speed_step).ceil() * speed_step;
        let x = |km: f64| LEFT + (km - first.km) / length * (WIDTH - LEFT - RIGHT);
        let y = |speed: f64| TOP + (1.0 - (speed / top).min(1.0)) * (HEIGHT - TOP - BOTTOM);
        let bottom = y(0.0);

        let title = escape(&self.say("report.chart"));
        let mut svg = format!(
            "<figure>\n<figcaption><b>{title}</b> <span class=\"key\"><i class=\"speed\"></i>{} [km/h]</span> \
             <span class=\"key\"><i class=\"limit\"></i>{} [km/h]</span></figcaption>\n\
             <svg viewBox=\"0 0 {WIDTH} {HEIGHT}\" role=\"img\" aria-label=\"{title}\">\n",
            escape(&self.say("report.speed")),
            escape(&self.say("report.limit")),
        );
        // writing into a text can't fail
        let mut out = |text: std::fmt::Arguments<'_>| _ = svg.write_fmt(text);
        let digits = |step: f64| {
            if step >= 1.0 {
                0
            } else if step >= 0.1 {
                1
            } else {
                2
            }
        };
        for mark in 0..=(top / speed_step).round() as u32 {
            let speed = f64::from(mark) * speed_step;
            let at = y(speed);
            let label = self.number(speed, digits(speed_step));
            let end = WIDTH - RIGHT;
            out(format_args!(
                "<path class=\"grid\" d=\"M{LEFT} {at:.1}H{end}\"/><text x=\"{:.1}\" y=\"{:.1}\" class=\"y\">{label}</text>\n",
                LEFT - 6.0,
                at + 4.0
            ));
        }
        let km_step = step(length);
        let mut mark = (first.km / km_step).ceil();
        while mark * km_step <= last.km {
            let km = mark * km_step;
            // the last one has the unit
            let unit = if (mark + 1.0) * km_step > last.km {
                " km"
            } else {
                ""
            };
            let label = self.number(km, digits(km_step));
            out(format_args!(
                "<text x=\"{:.1}\" y=\"{:.1}\" class=\"x\">{label}{unit}</text>\n",
                x(km),
                bottom + 18.0
            ));
            mark += 1.0;
        }
        let mut limit = String::new();
        let mut before: Option<f32> = None;
        for point in points {
            if let Some(now) = point.limit_kmh {
                let (at, high) = (x(point.km), y(f64::from(now)));
                // a limit changes at once, not little by little
                match before {
                    Some(before) if before == now => {}
                    Some(_) => _ = write!(limit, "H{at:.1}V{high:.1}"),
                    None => _ = write!(limit, "M{at:.1} {high:.1}"),
                }
            } else if before.is_some() {
                _ = write!(limit, "H{:.1}", x(point.km));
            }
            before = point.limit_kmh;
        }
        if before.is_some() {
            _ = write!(limit, "H{:.1}", x(last.km));
        }
        out(format_args!("<path class=\"limit\" d=\"{limit}\"/>\n"));
        let line: Vec<_> = points
            .iter()
            .map(|point| format!("{:.1} {:.1}", x(point.km), y(f64::from(point.speed_kmh))))
            .collect();
        out(format_args!(
            "<path class=\"speed\" d=\"M{}\"/>\n",
            line.join("L")
        ));

        // what a pointer over the picture tells: no script is needed for it
        let every = points.len().div_ceil(COLUMNS);
        let columns: Vec<&TracePoint> = points.iter().step_by(every).collect();
        for (index, point) in columns.iter().enumerate() {
            let from = x(point.km);
            let to = columns.get(index + 1).map_or(WIDTH - RIGHT, |next| x(next.km));
            let mut said = format!(
                "{} km: {} km/h",
                self.number(point.km, 1),
                self.number(f64::from(point.speed_kmh), 0)
            );
            if let Some(limit) = point.limit_kmh {
                let name = self.say("report.limit").to_lowercase();
                _ = write!(said, ", {name} {} km/h", self.number(f64::from(limit), 0));
            }
            let (width, height) = ((to - from).max(0.0), bottom - TOP);
            out(format_args!(
                "<rect class=\"hit\" x=\"{from:.1}\" y=\"{TOP}\" width=\"{width:.1}\" height=\"{height:.1}\"><title>{}</title></rect>\n",
                escape(&said)
            ));
        }
        svg.push_str("</svg>\n</figure>\n");
        svg
    }
}
