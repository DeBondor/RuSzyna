// SPDX-License-Identifier: MPL-2.0
//! The schematic view of a station as shapes.

use rsz_core::glam::{DVec2, Vec2};
use rsz_track::MapMarks;

use super::{Piece, Schematic};
use crate::dispatch::{RouteLook, RoutePart, stretch};
use crate::draw::{AHEAD_DASH, OCCUPIED_WIDTH, SET_WIDTH, TRACK_WIDTH};
use crate::lines::joined;
use crate::map::{Live, Map};
use crate::shapes::{Align, Role, Shape, Sheet};

/// Around the tracks, columns and levels.
const EDGE: [f32; 2] = [0.6, 0.9];
/// The most pixels between two levels.
const WIDEST: f32 = 56.0;

/// Where columns and levels are in the picture.
struct Scale {
    /// Pixels in a column and in a level.
    unit: Vec2,
    origin: Vec2,
}

impl Scale {
    fn at(&self, point: [f32; 2]) -> Vec2 {
        self.origin + Vec2::from(point) * self.unit
    }
}

impl Schematic {
    fn scale(&self, size: [f32; 2]) -> Scale {
        let [low, high] = self.levels;
        // two lines of text at the top
        let head = (0.12 * size[1]).clamp(12.0, 26.0);
        let room = Vec2::new(size[0], size[1] - head).max(Vec2::ONE);
        let levels = high - low + 2.0 * EDGE[1];
        let unit = Vec2::new(
            room.x / (self.columns + 2.0 * EDGE[0]),
            (room.y / levels).min(WIDEST),
        );
        let top = head + 0.5 * (room.y - unit.y * levels);
        Scale {
            unit,
            origin: Vec2::new(EDGE[0] * unit.x, top + (EDGE[1] - low) * unit.y),
        }
    }

    /// Where a place of the picture is in pixels: the column and the level, as [`Schematic::at`] gives them.
    pub fn to_picture(&self, size: [f32; 2], at: [f32; 2]) -> [f32; 2] {
        self.scale(size).at(at).into()
    }

    /// The signal or the switch nearest to a pixel, by its place in the lists of the map.
    pub fn under(
        &self,
        map: &Map,
        size: [f32; 2],
        pixel: [f32; 2],
        reach: f32,
    ) -> Option<crate::under::Thing> {
        let scale = self.scale(size);
        let pixel = Vec2::from(pixel);
        let signals = self.signals.iter().map(|signal| {
            let (at, _) = signal_place(&scale, signal);
            (at.distance(pixel), crate::under::Thing::Signal(signal.signal))
        });
        let switches = map.switches().iter().enumerate().filter_map(|(at, switch)| {
            let piece = self.pieces.get(*self.places.get(&rsz_track::MapPath {
                track: switch.track,
                path: 0,
            })?)?;
            Some((
                scale.at(*piece.points.first()?).distance(pixel),
                crate::under::Thing::Switch(at),
            ))
        });
        let nearest = signals
            .chain(switches)
            .filter(|(away, _)| *away <= reach)
            .min_by(|a, b| a.0.total_cmp(&b.0));
        nearest.map(|(_, thing)| thing)
    }

    /// The station in a picture of a size in pixels. It can be read down to about 300 by 100.
    pub fn draw(&self, map: &Map, live: &Live<'_>, marks: &MapMarks, size: [f32; 2]) -> Vec<Shape> {
        let mut sheet = Sheet::new(size);
        if !(size[0] >= 40.0 && size[1] >= 40.0 && size[0].is_finite() && size[1].is_finite()) {
            return Vec::new();
        }
        let scale = self.scale(size);
        let sign = (0.22 * scale.unit.min_element()).clamp(3.0, 9.0);
        let text = (0.3 * scale.unit.y).clamp(9.0, 13.0);

        for platform in &self.platforms {
            let [left, right] = platform.columns.map(|column| scale.at([column, platform.level]));
            let high = Vec2::Y * (0.17 * scale.unit.y).max(1.5);
            let right = right.max(left + Vec2::X * 3.0);
            sheet.area(
                [left - high, right - high, right + high, left + high],
                Role::Platform,
            );
        }
        // thinner in a small picture, where the levels are near each other
        let thin = (scale.unit.y / 26.0).clamp(0.6, 1.3);
        draw_pieces(
            &mut sheet,
            &scale,
            &mut self.pieces.iter(),
            Role::Track,
            TRACK_WIDTH * thin.max(0.8),
            None,
        );
        let dispatched = live.dispatched();
        for route in &dispatched.routes {
            self.draw_route(&mut sheet, live, &scale, &route.parts, RouteLook::of(route), thin);
        }
        let mut lines = |pieces: &mut dyn Iterator<Item = &Piece>, role, width: f32, dash| {
            draw_pieces(&mut sheet, &scale, pieces, role, width, dash);
        };
        let of = |paths: &[rsz_track::MapPath]| -> Vec<&Piece> {
            paths
                .iter()
                .filter_map(|path| self.pieces.get(*self.places.get(path)?))
                .collect()
        };
        lines(
            &mut of(&marks.around).into_iter(),
            Role::Ahead,
            SET_WIDTH * thin,
            Some(AHEAD_DASH.map(|part| part * thin)),
        );
        lines(&mut of(&marks.set).into_iter(), Role::Set, SET_WIDTH * thin, None);
        lines(
            &mut of(&marks.occupied).into_iter(),
            Role::Occupied,
            OCCUPIED_WIDTH * thin,
            None,
        );
        if let Some(proposed) = &dispatched.proposed {
            let look = RouteLook::Proposed {
                allowed: proposed.allowed,
            };
            self.draw_route(&mut sheet, live, &scale, &proposed.parts, look, thin);
        }
        self.draw_gaps(&mut sheet, live, &scale, thin);

        for signal in &self.signals {
            let Some(known) = map.signals().get(signal.signal) else {
                continue;
            };
            let (at, way) = signal_place(&scale, signal);
            let size = if live.aspect(known).is_for_shunting() {
                0.75 * sign
            } else {
                sign
            };
            if sheet.is_clear(at, 0.6 * size) {
                sheet.signal(at, way, live.aspect(known), size);
                sheet.keep_clear(at, size);
            }
        }
        let name = map
            .stations()
            .get(self.station)
            .map(|station| station.caption.as_str())
            .unwrap_or_default();
        let middle = (Vec2::new(0.5 * size[0], 0.75 * text + 2.0), Align::Middle);
        sheet.label(name, &[middle], 1.25 * text, Role::Ink);
        // of several tracks to one station the name is there once
        let mut named: Vec<(usize, bool)> = Vec::new();
        for neighbour in &self.neighbours {
            let at = scale.at(neighbour.at);
            let way = if neighbour.to_right { Vec2::X } else { Vec2::NEG_X };
            let tip = at + way * (EDGE[0] * scale.unit.x).min(14.0);
            sheet.line([at, tip], Role::Track, SET_WIDTH * thin, Some([3.0, 3.0]));
            let Some(station) = neighbour
                .station
                .filter(|station| !named.contains(&(*station, neighbour.to_right)))
            else {
                continue;
            };
            named.push((station, neighbour.to_right));
            let name = map
                .stations()
                .get(station)
                .map(|station| station.caption.as_str())
                .unwrap_or_default();
            let (name, x, align) = match neighbour.to_right {
                true => (format!("{name} >"), size[0] - 4.0, Align::Right),
                false => (format!("< {name}"), 4.0, Align::Left),
            };
            let up = 0.45 * scale.unit.y + 0.4 * text;
            let places =
                [at.y - up, at.y + up, 0.75 * text + 2.0, size[1] - text].map(|y| (Vec2::new(x, y), align));
            sheet.label(&name, &places, text, Role::FaintInk);
        }
        self.draw_trains(&mut sheet, live, &scale, text, thin);
        sheet.shapes
    }

    /// A route as far as it is in the picture.
    fn draw_route(
        &self,
        sheet: &mut Sheet,
        live: &Live<'_>,
        scale: &Scale,
        parts: &[RoutePart],
        look: RouteLook,
        thin: f32,
    ) {
        let mut lines: Vec<Vec<DVec2>> = Vec::new();
        for part in parts {
            let track = live.network.track(part.path.track);
            let piece = self.places.get(&part.path).and_then(|at| self.pieces.get(*at));
            let (Some(piece), Some(track)) = (piece, track) else {
                continue;
            };
            let long = track.path(part.path.path).length().max(1e-6);
            let [first, last] = piece.part;
            let shown = |along: f64| (along / long - first) / (last - first).max(1e-9);
            let points: Vec<DVec2> = (piece.points.iter())
                .map(|point| DVec2::from(point.map(f64::from)))
                .collect();
            let points = stretch(&points, shown(part.from), shown(part.to));
            let Some(start) = points.first() else { continue };
            match lines.last_mut() {
                Some(line) if line.last().is_some_and(|last| last.distance(*start) < 0.05) => {
                    line.extend(&points[1..]);
                }
                _ => lines.push(points),
            }
        }
        for line in lines {
            let pixels = line.iter().map(|point| scale.at(point.as_vec2().into()));
            sheet.route(&pixels.collect::<Vec<_>>(), look, thin.max(0.8));
        }
    }

    /// The way a switch isn't set to begins with a gap at its points, so that the way is seen without a colour.
    fn draw_gaps(&self, sheet: &mut Sheet, live: &Live<'_>, scale: &Scale, thin: f32) {
        for piece in &self.pieces {
            let is_switch = live
                .network
                .track(piece.path.track)
                .is_some_and(|track| track.kind == rsz_scenery::TrackKind::Switch);
            if !is_switch {
                continue;
            }
            let state = live.switch(piece.path.track);
            let [first, second, ..] = piece.points[..] else {
                continue;
            };
            let (from, to) = (scale.at(first), scale.at(second));
            let way = (to - from).normalize_or_zero();
            if state.set != piece.path.path {
                let long = (0.3 * scale.unit.x).clamp(3.0, 12.0).min(0.6 * from.distance(to));
                sheet.line(
                    [from + way * 1.5 * thin, from + way * long],
                    Role::Paper,
                    4.0 * thin,
                    None,
                );
            } else if state.run_through {
                sheet.label("!", &[(from - Vec2::Y * 9.0, Align::Middle)], 12.0, Role::Warning);
            }
        }
    }

    fn draw_trains(&self, sheet: &mut Sheet, live: &Live<'_>, scale: &Scale, text: f32, thin: f32) {
        for vehicle in live.vehicles.iter().filter(|vehicle| vehicle.label.is_some()) {
            let spot = live
                .network
                .nearest(vehicle.position, 5.0, |track| track.way == rsz_scenery::Way::Rail);
            let Some(spot) = spot else { continue };
            let path = rsz_track::MapPath {
                track: spot.track,
                path: spot.path,
            };
            let Some(at) = self.at(live.network, path, spot.distance) else {
                continue;
            };
            let at = scale.at(at);
            let long = (0.35 * scale.unit.x).clamp(6.0, 16.0);
            let high = 3.0 * thin.max(0.8);
            let corners = [[-1.0, -1.0], [1.0, -1.0], [1.0, 1.0], [-1.0, 1.0]]
                .map(|[x, y]| at + Vec2::new(x * long * 0.5, y * high));
            sheet.mark(&corners, Role::Vehicle);
            let up = 0.5 * scale.unit.y;
            let places = [
                (at - Vec2::Y * up, Align::Middle),
                (at + Vec2::Y * up, Align::Middle),
                (at + Vec2::X * long, Align::Left),
            ];
            sheet.label(
                vehicle.label.as_deref().unwrap_or_default(),
                &places,
                text,
                Role::Ink,
            );
        }
    }
}

/// Pieces as lines, those which go on into each other in one.
fn draw_pieces(
    sheet: &mut Sheet,
    scale: &Scale,
    pieces: &mut dyn Iterator<Item = &Piece>,
    role: Role,
    width: f32,
    dash: Option<[f32; 2]>,
) {
    let cell = |point: [f32; 2]| point.map(|part| (part * 1000.0).round() as i64);
    for points in joined(pieces.map(|piece| piece.points.clone()).collect(), cell) {
        sheet.line(points.into_iter().map(|point| scale.at(point)), role, width, dash);
    }
}

/// Where the sign of a signal is, on the right of the track for its trains, and the way they go.
fn signal_place(scale: &Scale, signal: &super::SchematicSignal) -> (Vec2, Vec2) {
    let way = if signal.to_right { Vec2::X } else { Vec2::NEG_X };
    let aside = Vec2::new(-way.y, way.x) * (0.27 * scale.unit.y).max(4.0);
    (scale.at(signal.at) + aside, way)
}
