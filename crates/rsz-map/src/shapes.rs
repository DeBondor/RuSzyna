// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map.cpp (path_painter)
//! What a program has to draw: lines, areas and texts, in pixels from the upper left corner, in their order.
//!
//! Every shape has a [`Role`] and no colour of its own. The colours of [`Role::colour`] are only a help beside the widths, the
//! dashes and the forms, so a picture in one colour says the same.

use rsz_core::glam::{DVec2, Vec2};

use crate::plan::View;
use crate::signals::Aspect;

/// What a shape stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[allow(missing_docs)]
pub enum Role {
    /// The background, also around symbols so that they stand out from the lines under them.
    Paper,
    Water,
    Road,
    Platform,
    Wire,
    DeadWire,
    /// A track nothing is known of.
    Track,
    /// The way a switch is set to.
    Set,
    /// The tracks around a train, as the switches are set.
    Ahead,
    Occupied,
    /// A route somebody has set for a train.
    Route,
    /// What the mouse is on, or what an order would set.
    Highlight,
    Stop,
    Go,
    Shunting,
    Vehicle,
    Warning,
    /// Texts.
    Ink,
    /// Texts and marks of less weight.
    FaintInk,
}

/// Dark, as the maps in a cab, or light.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Theme {
    #[default]
    Dark,
    Light,
}

impl Role {
    /// Red, green and blue.
    pub fn colour(self, theme: Theme) -> [u8; 3] {
        let (dark, light) = match self {
            Role::Paper => (0x16181c, 0xfbfaf7),
            Role::Water => (0x1e3a52, 0xc3dcee),
            Role::Road => (0x3a3a38, 0xdedbd2),
            Role::Platform => (0x4c4a5e, 0xc9c4d8),
            Role::Wire => (0x8aa0ab, 0x7b8e97),
            Role::DeadWire => (0xa06a3c, 0xb0703a),
            Role::Track => (0x9a9a94, 0x7d7c76),
            Role::Set => (0xe4e3dc, 0x24231f),
            Role::Ahead => (0xd9a520, 0x9a6c00),
            Role::Occupied => (0xe8574e, 0xc42f28),
            Role::Route => (0x2cc4c4, 0x00747a),
            Role::Highlight => (0x4f9be8, 0x1f69bd),
            Role::Stop => (0xe8574e, 0xc42f28),
            Role::Go => (0x2fae66, 0x0c7a3d),
            Role::Shunting => (0x9db4ff, 0x4257b5),
            Role::Vehicle => (0xffffff, 0x0b0b0b),
            Role::Warning => (0xffb43a, 0xa85a00),
            Role::Ink => (0xf4f3ee, 0x14130f),
            Role::FaintInk => (0xb2b0a6, 0x5d5b54),
        };
        let value: u32 = match theme {
            Theme::Dark => dark,
            Theme::Light => light,
        };
        let [_, red, green, blue] = value.to_be_bytes();
        [red, green, blue]
    }
}

/// On which side of its point a text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum Align {
    Left,
    Middle,
    Right,
}

/// Something to draw.
#[derive(Clone, Debug, PartialEq)]
pub enum Shape {
    /// A line through the points.
    Line {
        /// Pixels.
        points: Vec<[f32; 2]>,
        /// What it stands for.
        role: Role,
        /// Pixels.
        width: f32,
        /// Drawn and left out in turn, pixels. None: all of it.
        dash: Option<[f32; 2]>,
    },
    /// A convex area.
    Area {
        /// Its corners in their order, pixels.
        points: Vec<[f32; 2]>,
        /// What it stands for.
        role: Role,
    },
    /// A line of text.
    Text {
        /// What it says.
        text: String,
        /// The middle of its height, and its left end, middle or right end, pixels.
        at: [f32; 2],
        /// The height of a line, pixels.
        size: f32,
        /// Which end `at` is.
        align: Align,
        /// What it stands for.
        role: Role,
    },
}

/// The width of a text of a height, about. Fonts differ; this keeps labels off each other.
pub(crate) fn text_width(text: &str, size: f32) -> f32 {
    0.58 * size * text.chars().count() as f32
}

/// A rectangle of pixels: left, top, right, bottom.
type Box = [f32; 4];

fn overlap(a: &Box, b: &Box) -> bool {
    a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3]
}

/// Collects the shapes of a picture.
#[derive(Debug, Default)]
pub(crate) struct Sheet {
    pub shapes: Vec<Shape>,
    pub size: [f32; 2],
    /// Where there is a text already, sorted into rows so that there are few to look at.
    taken: Vec<Box>,
}

/// Pixels beyond the edges a line may reach and still be seen.
pub(crate) const MARGIN: f32 = 12.0;
/// The points kept of a line are this far apart, pixels.
const STEP: f32 = 1.0;
/// The most texts of a picture; more can't be read.
const MOST_TEXTS: usize = 600;

impl Sheet {
    pub fn new(size: [f32; 2]) -> Self {
        Self {
            size,
            ..Self::default()
        }
    }

    /// Whether a rectangle around two points is out of the picture.
    fn is_off(&self, a: Vec2, b: Vec2) -> bool {
        let (low, high) = (a.min(b), a.max(b));
        high.x < -MARGIN || high.y < -MARGIN || low.x > self.size[0] + MARGIN || low.y > self.size[1] + MARGIN
    }

    /// A line of the plan. What is out of the picture is left out, and so are points nearer than a pixel to the last one.
    pub fn plan_line(
        &mut self,
        view: &View,
        points: &[DVec2],
        role: Role,
        width: f32,
        dash: Option<[f32; 2]>,
    ) {
        let pixels = points.iter().map(|point| Vec2::from(view.to_picture(*point)));
        self.line(pixels, role, width, dash);
    }

    /// The same of pixels.
    pub fn line(
        &mut self,
        points: impl IntoIterator<Item = Vec2>,
        role: Role,
        width: f32,
        dash: Option<[f32; 2]>,
    ) {
        let mut run: Vec<[f32; 2]> = Vec::new();
        let mut last: Option<Vec2> = None;
        for to in points {
            let Some(from) = last.replace(to) else { continue };
            if self.is_off(from, to) || !from.is_finite() || !to.is_finite() {
                self.end_run(&mut run, from, role, width, dash);
                continue;
            }
            let [from, to] = clipped(from, to, self.size);
            if run.is_empty() {
                run.push(from.into());
            }
            if run
                .last()
                .is_none_or(|kept| Vec2::from(*kept).distance(to) >= STEP)
            {
                run.push(to.into());
            }
        }
        if let Some(last) = last {
            self.end_run(&mut run, last, role, width, dash);
        }
    }

    fn end_run(
        &mut self,
        run: &mut Vec<[f32; 2]>,
        last: Vec2,
        role: Role,
        width: f32,
        dash: Option<[f32; 2]>,
    ) {
        // the last point stays, near or not
        let edge = Vec2::from(self.size) + MARGIN;
        let last = last.clamp(Vec2::splat(-MARGIN).min(edge), edge);
        if let Some(kept) = run.last().map(|kept| Vec2::from(*kept))
            && kept.distance(last) > 0.01
            && kept.distance(last) < STEP
        {
            run.push(last.into());
        }
        let points = std::mem::take(run);
        if points.len() > 1 {
            self.shapes.push(Shape::Line {
                points,
                role,
                width,
                dash,
            });
        }
    }

    pub fn area(&mut self, points: impl IntoIterator<Item = Vec2>, role: Role) {
        let points: Vec<[f32; 2]> = points.into_iter().map(Into::into).collect();
        let sound = points.iter().flatten().all(|part| part.is_finite());
        if points.len() > 2 && sound {
            self.shapes.push(Shape::Area { points, role });
        }
    }

    /// An area with a rim of the paper around it.
    pub fn mark(&mut self, points: &[Vec2], role: Role) {
        let middle = points.iter().sum::<Vec2>() / points.len().max(1) as f32;
        let grown = |point: &Vec2| *point + (*point - middle).normalize_or_zero() * 2.0;
        self.area(points.iter().map(grown), Role::Paper);
        self.area(points.iter().copied(), role);
    }

    /// The outline of an area, filled with the paper.
    pub fn ring(&mut self, points: &[Vec2], role: Role, width: f32) {
        self.area(points.iter().copied(), Role::Paper);
        self.line(points.iter().chain(points.first()).copied(), role, width, None);
    }

    /// A text wherever it is.
    pub fn text(&mut self, text: impl Into<String>, at: Vec2, size: f32, align: Align, role: Role) {
        self.shapes.push(Shape::Text {
            text: text.into(),
            at: at.into(),
            size,
            align,
            role,
        });
    }

    /// A text at the first of the places where it lies on no other one and in the picture. False: there was none.
    pub fn label(&mut self, text: &str, places: &[(Vec2, Align)], size: f32, role: Role) -> bool {
        if text.is_empty() || self.taken.len() >= MOST_TEXTS {
            return false;
        }
        let width = text_width(text, size);
        for (at, align) in places {
            let left = match align {
                Align::Left => at.x,
                Align::Middle => at.x - 0.5 * width,
                Align::Right => at.x - width,
            };
            let taken = [
                left - 2.0,
                at.y - 0.55 * size,
                left + width + 2.0,
                at.y + 0.55 * size,
            ];
            let inside =
                taken[0] >= 0.0 && taken[1] >= 0.0 && taken[2] <= self.size[0] && taken[3] <= self.size[1];
            if inside && !self.taken.iter().any(|other| overlap(other, &taken)) {
                self.taken.push(taken);
                self.text(text, *at, size, *align, role);
                return true;
            }
        }
        false
    }

    /// Whether nothing is kept clear around a place.
    pub fn is_clear(&self, at: Vec2, reach: f32) -> bool {
        let own = [at.x - reach, at.y - reach, at.x + reach, at.y + reach];
        !self.taken.iter().any(|other| overlap(other, &own))
    }

    /// Keeps texts away from a place.
    pub fn keep_clear(&mut self, at: Vec2, reach: f32) {
        self.taken
            .push([at.x - reach, at.y - reach, at.x + reach, at.y + reach]);
    }

    /// What a signal shows: a bar across means stop, an arrow means go, a bar before the tip of the arrow that the next one is at
    /// stop. Those for shunting are hollow, and have no bar. `way` is the unit vector trains go.
    pub fn signal(&mut self, at: Vec2, way: Vec2, aspect: Aspect, size: f32) {
        let across = Vec2::new(-way.y, way.x);
        let point = |ahead: f32, aside: f32| at + (way * ahead + across * aside) * size;
        let square = [
            point(-0.5, -0.5),
            point(0.3, -0.5),
            point(0.3, 0.5),
            point(-0.5, 0.5),
        ];
        let arrow = [point(-0.5, -0.55), point(0.65, 0.0), point(-0.5, 0.55)];
        let bar = [
            point(0.62, -0.85),
            point(0.95, -0.85),
            point(0.95, 0.85),
            point(0.62, 0.85),
        ];
        let rim = (0.18 * size).clamp(1.0, 2.0);
        match aspect {
            Aspect::Stop => {
                self.mark(&bar, Role::Stop);
                self.mark(&square, Role::Stop);
            }
            Aspect::StopThenGo => {
                self.mark(&bar, Role::Stop);
                self.ring(&square, Role::Stop, rim);
            }
            Aspect::Go { to_stop, .. } => {
                self.mark(&arrow, Role::Go);
                if to_stop {
                    self.mark(&bar, Role::Go);
                }
            }
            Aspect::ShuntingStop => self.ring(&square, Role::Shunting, rim),
            Aspect::Shunting => self.ring(&arrow, Role::Shunting, rim),
            Aspect::Crossing { speed } => {
                let diamond = [
                    point(-0.6, 0.0),
                    point(0.0, -0.6),
                    point(0.6, 0.0),
                    point(0.0, 0.6),
                ];
                match speed {
                    None => self.mark(&diamond, Role::Go),
                    Some(_) => {
                        self.mark(&bar, Role::Warning);
                        self.mark(&diamond, Role::Warning);
                    }
                }
            }
            Aspect::Unknown => {
                let diamond = [
                    point(-0.5, 0.0),
                    point(0.0, -0.5),
                    point(0.5, 0.0),
                    point(0.0, 0.5),
                ];
                self.ring(&diamond, Role::FaintInk, rim);
            }
        }
    }
}

/// The part of a stretch near the picture, so that no point is millions of pixels away.
pub(crate) fn clipped(from: Vec2, to: Vec2, size: [f32; 2]) -> [Vec2; 2] {
    let (mut start, mut end) = (0.0_f32, 1.0_f32);
    let way = to - from;
    for (from, way, size) in [(from.x, way.x, size[0]), (from.y, way.y, size[1])] {
        if way == 0.0 {
            continue;
        }
        let (one, other) = ((-MARGIN - from) / way, (size + MARGIN - from) / way);
        start = start.max(one.min(other));
        end = end.min(one.max(other));
    }
    if start > end {
        [from, from]
    } else {
        [from + way * start, from + way * end]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(sheet: &Sheet) -> Vec<&[[f32; 2]]> {
        let line = |shape: &'_ Shape| matches!(shape, Shape::Line { .. });
        sheet
            .shapes
            .iter()
            .filter(|shape| line(shape))
            .map(|shape| match shape {
                Shape::Line { points, .. } => &**points,
                _ => &[],
            })
            .collect()
    }

    #[test]
    fn a_line_loses_near_points_and_ends_at_the_edge() {
        let mut sheet = Sheet::new([100.0, 100.0]);
        sheet.line(
            (0..1000).map(|x| Vec2::new(x as f32 * 0.25, 50.0)),
            Role::Track,
            1.0,
            None,
        );
        let [line] = lines(&sheet)[..] else {
            panic!("one line")
        };
        assert!(line.len() < 120 && line[0] == [0.0, 50.0] && line[line.len() - 1][0] <= 112.0);
        // it comes back into the picture as another line
        let mut sheet = Sheet::new([100.0, 100.0]);
        let there = [[10.0, 10.0], [10.0, 400.0], [90.0, 400.0], [90.0, 10.0]].map(Vec2::from);
        sheet.line(there, Role::Track, 1.0, None);
        let whole: Vec<Vec<[f32; 2]>> = lines(&sheet)
            .iter()
            .map(|line| line.iter().map(|point| point.map(f32::round)).collect())
            .collect();
        assert_eq!(
            whole,
            [[[10.0, 10.0], [10.0, 112.0]], [[90.0, 112.0], [90.0, 10.0]]]
        );
    }

    #[test]
    fn a_stretch_of_a_million_pixels_is_cut() {
        let mut sheet = Sheet::new([100.0, 100.0]);
        sheet.line(
            [Vec2::new(-1e7, 50.0), Vec2::new(1e7, 50.0)],
            Role::Track,
            1.0,
            None,
        );
        sheet.line(
            [Vec2::new(-1e7, 50.0), Vec2::new(50.0, 1e7)],
            Role::Track,
            1.0,
            None,
        );
        sheet.line(
            [Vec2::NAN, Vec2::ZERO, Vec2::new(5.0, 0.0)],
            Role::Track,
            1.0,
            None,
        );
        for point in lines(&sheet).concat() {
            assert!(
                point.iter().all(|part| (-13.0..=113.0).contains(part)),
                "{point:?}"
            );
        }
        assert_eq!(lines(&sheet).len(), 2);
    }

    #[test]
    fn labels_stay_off_each_other() {
        let mut sheet = Sheet::new([200.0, 100.0]);
        let at = |x: f32, y: f32| (Vec2::new(x, y), Align::Left);
        assert!(sheet.label("Testowo", &[at(10.0, 50.0)], 14.0, Role::Ink));
        assert!(!sheet.label("Testowo", &[at(20.0, 52.0)], 14.0, Role::Ink));
        assert!(sheet.label("Testowo", &[at(20.0, 52.0), at(20.0, 80.0)], 14.0, Role::Ink));
        assert!(
            !sheet.label("Testowo", &[at(190.0, 20.0)], 14.0, Role::Ink),
            "it doesn't fit"
        );
        assert!(!sheet.label("", &[at(1.0, 20.0)], 14.0, Role::Ink));
    }

    #[test]
    fn aspects_differ_without_their_colours() {
        let aspects = [
            Aspect::Stop,
            Aspect::StopThenGo,
            Aspect::Go {
                speed: None,
                to_stop: false,
            },
            Aspect::Go {
                speed: None,
                to_stop: true,
            },
            Aspect::ShuntingStop,
            Aspect::Shunting,
            Aspect::Crossing { speed: None },
            Aspect::Crossing { speed: Some(20.0) },
            Aspect::Unknown,
        ];
        let form = |aspect| {
            let mut sheet = Sheet::new([100.0, 100.0]);
            sheet.signal(Vec2::splat(50.0), Vec2::X, aspect, 9.0);
            let area = |shape: Shape| match shape {
                Shape::Area { points, role } => (points, role == Role::Paper),
                Shape::Line { points, .. } => (points, false),
                Shape::Text { .. } => panic!("no text"),
            };
            sheet.shapes.into_iter().map(area).collect::<Vec<_>>()
        };
        for (at, one) in aspects.iter().enumerate() {
            for other in &aspects[at + 1..] {
                assert_ne!(form(*one), form(*other), "{one:?} {other:?}");
            }
        }
    }
}
