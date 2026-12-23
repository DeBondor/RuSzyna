// SPDX-License-Identifier: MPL-2.0
//! The strip of the route as shapes: names and signals over the line of the track, the limits and the gradients under it.

use rsz_core::glam::Vec2;

use super::{Strip, StripEnd, StripItem, StripThing};
use crate::map::Map;
use crate::shapes::{Align, Role, Shape, Sheet, text_width};
use crate::signals::Aspect;
use crate::text::{Label, Language};

/// The lowest strip which can be read, pixels.
const LOWEST: f32 = 110.0;
/// The speed whose bar is as high as its row, km/h.
const FASTEST: f64 = 160.0;

/// Where the rows of the strip are, from the top, as parts of its height.
mod row {
    pub const NAMES: f32 = 0.08;
    pub const SIGNALS: f32 = 0.22;
    pub const TRACK: f32 = 0.38;
    pub const DISTANCES: f32 = 0.50;
    pub const LIMITS: [f32; 2] = [0.66, 0.80];
    pub const HEIGHTS: [f32; 2] = [0.86, 0.97];
}

/// A distance as a person says it.
fn distance_text(metres: f64) -> String {
    if metres < 1000.0 {
        format!("{} m", metres.round())
    } else {
        format!("{:.1} km", metres / 1000.0)
    }
}

/// A round distance for the marks of a scale: 1, 2 or 5 of something.
fn round_step(least: f64) -> f64 {
    let power = 10_f64.powi(least.max(1.0).log10().floor() as i32);
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|part| part * power)
        .find(|step| *step >= least)
        .unwrap_or(10.0 * power)
}

impl Strip {
    /// The strip in a picture of a size in pixels, the train at its left end. Signs which would lie on each other give way to those
    /// which come first; [`Strip::items`] has all of them.
    pub fn draw(&self, map: &Map, size: [f32; 2], language: Language) -> Vec<Shape> {
        let mut sheet = Sheet::new(size);
        let [width, height] = size;
        if !(width >= 60.0 && height >= 40.0 && width.is_finite() && height.is_finite()) {
            return Vec::new();
        }
        let scale = (height / LOWEST).clamp(0.7, 2.0);
        let text = 10.0 * scale;
        let edge = 14.0 * scale;
        let length = self.length.max(1.0);
        let x = |at: f64| edge + (width - 2.0 * edge) * (at / length) as f32;
        let y = |part: f32| height * part;

        self.draw_limits(&mut sheet, &x, height, text, language);
        self.draw_heights(&mut sheet, &x, height, text);

        let rail = y(row::TRACK);
        let mut taken = self
            .items
            .iter()
            .filter(|item| item.thing == StripThing::Occupied);
        sheet.line(
            [Vec2::new(edge, rail), Vec2::new(x(length), rail)],
            Role::Set,
            3.0 * scale,
            None,
        );
        if let Some(item) = taken.next() {
            // the rest of the route is behind that train
            sheet.line(
                [Vec2::new(x(item.at), rail), Vec2::new(x(length), rail)],
                Role::Occupied,
                6.0 * scale,
                None,
            );
            let label = Label::new("map.strip.occupied").render(language);
            sheet.label(
                &label,
                &[(Vec2::new(x(item.at) + 3.0, y(row::DISTANCES)), Align::Left)],
                text,
                Role::Ink,
            );
        }
        // the train
        let head = Vec2::new(edge, rail);
        let corner = |x: f32, y: f32| head + Vec2::new(x, y) * scale;
        sheet.mark(
            &[
                corner(-9.0, -6.0),
                corner(0.0, -6.0),
                corner(6.0, 0.0),
                corner(0.0, 6.0),
                corner(-9.0, 6.0),
            ],
            Role::Vehicle,
        );
        if self.end == StripEnd::Track {
            let end = Vec2::new(x(length), rail);
            sheet.line(
                [end - Vec2::Y * 9.0 * scale, end + Vec2::Y * 9.0 * scale],
                Role::Warning,
                3.0 * scale,
                None,
            );
            let label = Label::new("map.strip.end").render(language);
            sheet.label(
                &label,
                &[(end + Vec2::new(4.0, 15.0 * scale), Align::Right)],
                text,
                Role::Ink,
            );
        }

        for item in &self.items {
            self.draw_item(&mut sheet, map, item, x(item.at), height, scale);
        }

        let step = round_step(f64::from(90.0 * scale / (width - 2.0 * edge)) * length);
        let mut at = step;
        while at <= length {
            let place = Vec2::new(x(at), rail);
            sheet.line(
                [place + Vec2::Y * 3.0 * scale, place + Vec2::Y * 7.0 * scale],
                Role::FaintInk,
                1.0,
                None,
            );
            let under = Vec2::new(place.x, y(row::DISTANCES));
            sheet.label(
                &distance_text(at),
                &[(under, Align::Middle)],
                0.9 * text,
                Role::FaintInk,
            );
            at += step;
        }
        sheet.shapes
    }

    fn draw_item(&self, sheet: &mut Sheet, map: &Map, item: &StripItem, x: f32, height: f32, scale: f32) {
        let rail = height * row::TRACK;
        let text = 10.0 * scale;
        match item.thing {
            StripThing::Signal { aspect, .. } => {
                let at = Vec2::new(x, height * row::SIGNALS);
                let size = 7.0 * scale;
                // signs which would hide the one before them are left out
                if !sheet.is_clear(at, size) {
                    return;
                }
                sheet.line([at, Vec2::new(x, rail)], Role::FaintInk, 1.0, None);
                sheet.signal(at, Vec2::X, aspect, size);
                sheet.keep_clear(at, size);
                if let Aspect::Go {
                    speed: Some(speed), ..
                } = aspect
                {
                    sheet.label(
                        &format!("{speed}"),
                        &[(at + Vec2::new(1.4 * size, 0.0), Align::Left)],
                        text,
                        Role::Ink,
                    );
                }
            }
            StripThing::Stop { station, .. } => {
                let half = 5.0 * scale;
                let square = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
                    .map(|corner| Vec2::new(x, rail) + Vec2::from(corner) * half);
                sheet.mark(&square, Role::Ink);
                let name = map
                    .stations()
                    .get(station)
                    .map(|station| station.caption.as_str())
                    .unwrap_or_default();
                let at = Vec2::new(x, height * row::NAMES);
                let wide = 0.5 * text_width(name, 1.2 * text);
                let places = [
                    (at, Align::Middle),
                    (at - Vec2::X * wide, Align::Left),
                    (at + Vec2::X * wide, Align::Right),
                ];
                let places = places.map(|(at, align)| match align {
                    // near an edge the name begins or ends at the station
                    Align::Left => (Vec2::new(x - half, at.y), Align::Left),
                    Align::Right => (Vec2::new(x + half, at.y), Align::Right),
                    Align::Middle => (at, align),
                });
                if sheet.label(name, &places, 1.2 * text, Role::Ink) {
                    sheet.line(
                        [
                            Vec2::new(x, height * row::NAMES + 0.7 * text),
                            Vec2::new(x, rail - half),
                        ],
                        Role::FaintInk,
                        1.0,
                        Some([2.0, 3.0]),
                    );
                }
            }
            StripThing::Switch { diverging, trailing } => {
                // a fork: the way which isn't taken goes away from the line
                let way = if trailing { -1.0 } else { 1.0 };
                let role = if diverging { Role::Ahead } else { Role::Track };
                let end = Vec2::new(x + way * 7.0 * scale, rail + 7.0 * scale);
                sheet.line([Vec2::new(x, rail), end], role, 2.0 * scale, None);
            }
            StripThing::Post(_) | StripThing::Occupied | StripThing::Limit(_) => {}
        }
    }

    fn draw_limits(
        &self,
        sheet: &mut Sheet,
        x: &impl Fn(f64) -> f32,
        height: f32,
        text: f32,
        language: Language,
    ) {
        let [top, bottom] = row::LIMITS.map(|part| height * part);
        for span in &self.limits {
            let (left, right) = (x(span.from), x(span.to));
            // a gap of the paper between two of them
            let right = (right - 1.5).max(left + 0.5);
            // where there is no limit there is no bar
            let part = span.value.map_or(0.0, |speed| (speed / FASTEST).clamp(0.08, 1.0)) as f32;
            let level = bottom - (bottom - top) * part;
            let role = if span.value == Some(0.0) {
                Role::Stop
            } else {
                Role::Platform
            };
            if span.value.is_some() {
                sheet.area(
                    [
                        Vec2::new(left, level),
                        Vec2::new(right, level),
                        Vec2::new(right, bottom),
                        Vec2::new(left, bottom),
                    ],
                    role,
                );
                sheet.line(
                    [Vec2::new(left, level), Vec2::new(right, level)],
                    Role::Set,
                    1.5,
                    None,
                );
            }
            let label = match span.value {
                Some(speed) => format!("{speed}"),
                None => Label::new("map.strip.no_limit").render(language),
            };
            if text_width(&label, text) + 4.0 < right - left {
                let at = Vec2::new(0.5 * (left + right), level - 0.75 * text);
                sheet.label(&label, &[(at, Align::Middle)], text, Role::Ink);
            }
        }
    }

    fn draw_heights(&self, sheet: &mut Sheet, x: &impl Fn(f64) -> f32, height: f32, text: f32) {
        let [top, bottom] = row::HEIGHTS.map(|part| height * part);
        let (low, high) = self
            .heights
            .iter()
            .fold((f64::MAX, f64::MIN), |(low, high), [_, at]| {
                (low.min(*at), high.max(*at))
            });
        // a flat line isn't blown up to a mountain
        let range = (high - low).max(self.length * 0.004).max(1.0);
        let y = |at: f64| bottom - (bottom - top) * ((at - low) / range) as f32;
        sheet.line(
            self.heights.iter().map(|[at, up]| Vec2::new(x(*at), y(*up))),
            Role::Set,
            1.5,
            None,
        );
        for span in &self.gradients {
            let label = format!("{:+.1}\u{2030}", span.value);
            if span.value.abs() < 0.5 || x(span.to) - x(span.from) < text_width(&label, 0.9 * text) + 6.0 {
                continue;
            }
            let middle = 0.5 * (span.from + span.to);
            let here = self
                .heights
                .iter()
                .min_by(|a, b| (a[0] - middle).abs().total_cmp(&(b[0] - middle).abs()));
            let line = here.map_or(bottom, |[_, up]| y(*up));
            let places = [-0.8, 0.9].map(|off| (Vec2::new(x(middle), line + off * text), Align::Middle));
            sheet.label(&label, &places, 0.9 * text, Role::FaintInk);
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_track::wayside::RoutePlace;

    use super::*;
    use crate::testing::{LINE, World};

    #[test]
    fn a_strip_shows_the_station_the_signal_and_the_limits() {
        let world = World::read(LINE);
        let map = world.map();
        let place = RoutePlace {
            track: world.track("t1"),
            path: None,
            distance: 0.0,
            forwards: true,
        };
        let strip = map.strip(&world.live(&[]), place, 1000.0, &[]);
        let shapes = strip.draw(&map, [900.0, 140.0], Language::English);
        let texts: Vec<&str> = shapes
            .iter()
            .filter_map(|shape| match shape {
                Shape::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        for text in [
            "Górna Łąka",
            "60",
            "100",
            "no limit",
            "50 m",
            "End of track",
            "+20.0\u{2030}",
        ] {
            assert!(texts.contains(&text), "{text} in {texts:?}");
        }
        assert!(
            shapes
                .iter()
                .any(|shape| matches!(shape, Shape::Area { role: Role::Stop, .. }))
        );
        for size in [[0.0, 0.0], [f32::NAN, 100.0], [61.0, 41.0], [1e7, 1e7]] {
            strip.draw(&map, size, Language::Polish);
        }
    }

    #[test]
    fn steps_and_distances_are_round() {
        assert_eq!(
            [0.0, 3.0, 12.0, 60.0, 1200.0, 5000.0].map(round_step),
            [1.0, 5.0, 20.0, 100.0, 2000.0, 5000.0]
        );
        assert_eq!(
            [12.4, 999.0, 1000.0, 12_340.0].map(distance_text),
            ["12 m", "999 m", "1.0 km", "12.3 km"]
        );
    }
}
