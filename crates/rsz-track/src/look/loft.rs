// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Segment.cpp
//! Profiles laid along a path, planed off to lines on both sides.

use rsz_core::glam::{DVec2, DVec3, Vec2, dvec2};

use super::Mesh;
use super::cap;
use super::knots::{self, mix};
use super::shape::Point;
use super::world::World;
use crate::mesh::Vertex;

/// How far ahead and behind the direction of the path and of the limits is taken.
const CHORD: f64 = 0.001;
/// The most rings of one span.
const MOST_RINGS: usize = 20_000;

/// How a profile is laid. Distances out are from the gauge face.
pub(super) struct Span<'a> {
    pub track: usize,
    pub path: usize,
    /// 1: the right rail, -1: the left one.
    pub side: f64,
    pub from: f64,
    pub to: f64,
    /// How far out it is laid.
    pub offsets: &'a [DVec2],
    /// How far out it reaches, and from how far in.
    pub extents: &'a [DVec2],
    pub inner: &'a [DVec2],
    /// How far the head is lowered, above `neck`.
    pub drops: &'a [DVec2],
    /// How far the foot is raised, as a line of metres; the web is shorter by as much.
    pub rises: &'a [DVec2],
    /// How far along the ends go for each metre out.
    pub bends: [f64; 2],
    /// Closed at the ends.
    pub caps: [bool; 2],
    /// The faces it is planed to are lit as walls.
    pub walls: bool,
    pub lift: f64,
    /// Between which heights the head is.
    pub neck: f64,
    pub crest: f64,
    /// The place on the picture for a distance, the reach of a point and its share of the polish.
    pub shade: &'a dyn Fn(f64, f64, f64) -> f32,
    /// The same for the ends.
    pub cap_shade: f32,
    /// More distances to lay a ring at.
    pub stations: &'a [f64],
    /// How far a chord may be off the curve.
    pub tolerance: f64,
    /// Metres along to one length of the picture.
    pub tile: f64,
}

impl<'a> Span<'a> {
    pub fn plain(
        track: usize,
        path: usize,
        side: f64,
        from: f64,
        to: f64,
        shade: &'a dyn Fn(f64, f64, f64) -> f32,
    ) -> Self {
        Self {
            track,
            path,
            side,
            from,
            to,
            offsets: &[],
            extents: &[],
            inner: &[],
            drops: &[],
            rises: &[],
            bends: [0.0; 2],
            caps: [false; 2],
            walls: false,
            lift: 0.0,
            neck: 0.0,
            crest: 0.0,
            shade,
            cap_shade: 0.45,
            stations: &[],
            tolerance: 0.005,
            tile: super::RAIL_TILE,
        }
    }

    fn lines(&self) -> [&'a [DVec2]; 5] {
        [self.offsets, self.extents, self.inner, self.drops, self.rises]
    }
}

/// The distances between which a path is as good as straight, by how far a chord may be off it.
pub(super) fn steps(
    world: &World,
    track: usize,
    path: usize,
    from: f64,
    to: f64,
    tolerance: f64,
) -> Vec<f64> {
    let rail = &world.rails[track];
    let segment = &rail.paths[path];
    let mut result = vec![from];
    if to - from > 0.02 && to.is_finite() && from.is_finite() {
        bisect(
            &|at| segment.point_at(at),
            from,
            to,
            tolerance,
            if rail.settles { 1.5 } else { 1e9 },
            0,
            &mut result,
        );
    }
    result.push(to);
    result
}

fn bisect(
    at: &dyn Fn(f64) -> DVec3,
    from: f64,
    to: f64,
    tolerance: f64,
    longest: f64,
    depth: u32,
    result: &mut Vec<f64>,
) {
    let middle = 0.5 * (from + to);
    let (a, b) = (at(from), at(to));
    // a third and the middle, so that an S isn't taken for a straight
    let off = |share: f64| at(mix(from, to, share)).distance(a.lerp(b, share));
    let bent = off(0.5).max(off(0.25)).max(off(0.75)) > tolerance;
    if depth < 14 && to - from > 0.2 && (bent || to - from > longest) {
        bisect(at, from, middle, tolerance, longest, depth + 1, result);
        result.push(middle);
        bisect(at, middle, to, tolerance, longest, depth + 1, result);
    }
}

fn stations(world: &World, span: &Span<'_>, profile: &[Point]) -> Vec<f64> {
    let mut all = steps(world, span.track, span.path, span.from, span.to, span.tolerance);
    let within = |at: &f64| *at > span.from && *at < span.to;
    all.extend(span.stations.iter().copied().filter(within));
    all.extend(
        span.lines()
            .into_iter()
            .flatten()
            .map(|knot| knot.x)
            .filter(within),
    );
    // where the points of the profile meet what it is planed to
    for line in [span.extents, span.inner] {
        for pair in line
            .windows(2)
            .filter(|pair| (pair[1].y - pair[0].y).abs() >= 1e-9)
        {
            let (a, b) = (pair[0], pair[1]);
            for point in profile {
                let t = (point.x - a.y) / (b.y - a.y);
                if t > 0.0 && t < 1.0 {
                    all.extend(Some(mix(a.x, b.x, t)).filter(within));
                }
            }
        }
    }
    all.sort_by(f64::total_cmp);
    all.dedup_by(|next, last| *next - *last < 0.001);
    if span.bends != [0.0; 2] {
        // none so near a slanted end that it reaches past them
        let widest = profile.iter().map(|point| point.x.abs()).fold(0.0, f64::max);
        let margins = span.bends.map(|bend| bend.abs() * widest + 0.001);
        all.retain(|at| !within(at) || (*at >= span.from + margins[0] && *at <= span.to - margins[1]));
    }
    all.truncate(MOST_RINGS);
    if let Some(last) = all.last_mut() {
        *last = span.to;
    }
    all
}

/// A place along a span.
struct Station {
    distance: f64,
    point: DVec3,
    across: DVec3,
    along: DVec3,
    sin_cos: (f64, f64),
    offset: f64,
    extent: f64,
    inner: f64,
    /// In the middle of the step it is an end of: which points are planed off goes by that.
    middle: [f64; 2],
    walls: Option<[DVec3; 2]>,
    drop: f64,
    rise: f64,
    bend: f64,
}

impl Station {
    fn new(world: &World, span: &Span<'_>, distance: f64, middle: f64) -> Self {
        let segment = &world.rails[span.track].paths[span.path];
        let (point, across) = world.station(span.track, span.path, distance);
        let ahead = segment.plan_frame(distance + CHORD).0 - segment.plan_frame(distance - CHORD).0;
        let along = DVec3::new(ahead.x, 0.0, ahead.z).normalize_or_zero();
        // which of two values at one knot it is goes by the side it is looked at from
        let inward = distance + 1e-6 * (middle - distance).signum();
        let slope = |line: &[DVec2]| {
            let at = |d: f64| knots::sample(line, d, 0.0) + knots::sample(span.offsets, d, 0.0);
            (at(distance + CHORD) - at(distance - CHORD)) / (2.0 * CHORD)
        };
        let outward = across * span.side;
        let (sin, cos) = {
            let roll = segment.roll_at(distance);
            (
                f64::from(crate::num::sin32(roll)),
                f64::from(crate::num::cos32(roll)),
            )
        };
        Self {
            distance,
            point,
            across,
            along,
            sin_cos: (sin, cos),
            offset: knots::sample(span.offsets, distance, 0.0),
            extent: knots::sample(span.extents, inward, 1e6),
            inner: knots::sample(span.inner, inward, -1e6),
            middle: [
                knots::sample(span.inner, middle, -1e6),
                knots::sample(span.extents, middle, 1e6),
            ],
            walls: span.walls.then(|| {
                [
                    (along * slope(span.inner) - outward).normalize_or(-outward),
                    (outward - along * slope(span.extents)).normalize_or(outward),
                ]
            }),
            drop: knots::sample(span.drops, distance, 0.0),
            rise: knots::sample(span.rises, distance, 0.0),
            bend: if distance <= span.from {
                span.bends[0]
            } else if distance >= span.to {
                span.bends[1]
            } else {
                0.0
            },
        }
    }

    /// Which side a point is planed off at: 1 the outer one, -1 the inner one.
    fn beyond(&self, x: f64) -> i8 {
        if x > self.middle[1] {
            1
        } else if x < self.middle[0] {
            -1
        } else {
            0
        }
    }
}

/// A point of a ring: out from the gauge face, up, the normal in that plane or in space, and the share of the polish.
#[derive(Clone, Copy)]
struct Placed {
    x: f64,
    y: f64,
    normal: DVec2,
    wall: Option<DVec3>,
    worn: f64,
}

/// A point beyond a limit is pulled in to it, at the height the profile crosses it.
fn pulled_in(profile: &[Point], station: &Station, index: usize, side: i8) -> Placed {
    let point = profile[index];
    let limit = if side > 0 { station.extent } else { station.inner };
    let get = |i: Option<usize>| i.and_then(|i| profile.get(i));
    let open = |other: &&Point| station.beyond(other.x) != side;
    let x = if side > 0 {
        point.x.min(limit)
    } else {
        point.x.max(limit)
    };
    let share = |from: &Point, to: &Point| {
        let span = to.x - from.x;
        if span.abs() < 1e-9 {
            1.0
        } else {
            ((limit - from.x) / span).clamp(0.0, 1.0)
        }
    };
    for neighbour in [index.checked_sub(1), Some(index + 1)] {
        if let Some(other) = get(neighbour).filter(open) {
            let t = share(other, &point);
            let normal = dvec2(mix(other.nx, point.nx, t), mix(other.ny, point.ny, t));
            return Placed {
                x,
                y: mix(other.y, point.y, t),
                normal: normal.normalize_or(dvec2(other.nx, other.ny)),
                wall: None,
                worn: mix(other.worn, point.worn, t),
            };
        }
    }
    // within a run of points beyond it: between the heights the profile crosses the limit at on both sides of the run
    let run_end = |step: isize| {
        let mut i = index;
        while let Some(next) = i.checked_add_signed(step).filter(|n| *n < profile.len()) {
            if station.beyond(profile[next].x) != side {
                let t = share(&profile[next], &profile[i]);
                return Some(mix(profile[next].y, profile[i].y, t));
            }
            i = next;
        }
        None
    };
    let mut y = point.y;
    match (run_end(-1), run_end(1)) {
        (Some(a), Some(b)) => y = y.clamp(a.min(b), a.max(b)),
        (Some(a), None) | (None, Some(a)) => y = y.min(a),
        (None, None) => {}
    }
    Placed {
        x,
        y,
        normal: dvec2(point.nx, point.ny),
        wall: station.walls.map(|walls| {
            let wall = walls[usize::from(side > 0)];
            // a face squeezed onto the wall from the other side of the rail keeps facing that side
            if f64::from(side) * point.nx < 0.0 {
                -wall
            } else {
                wall
            }
        }),
        worn: point.worn,
    }
}

/// The profile at a station. None where nothing of it is left.
fn ring(span: &Span<'_>, profile: &[Point], station: &Station) -> Option<Vec<Placed>> {
    let near = profile.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let far = profile.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
    let [inner, extent] = station.middle;
    if extent <= inner || extent < near || inner > far {
        return None;
    }
    let bottom = profile.iter().map(|p| p.y).fold(f64::INFINITY, f64::min);
    let placed = (profile.iter().enumerate()).map(|(index, point)| {
        let mut placed = match station.beyond(point.x) {
            0 => Placed {
                x: point.x,
                y: point.y,
                normal: dvec2(point.nx, point.ny),
                wall: None,
                worn: point.worn,
            },
            side => pulled_in(profile, station, index, side),
        };
        if station.drop > 0.0 && placed.y > span.neck && span.crest > span.neck {
            placed.y -= station.drop * (placed.y - span.neck) / (span.crest - span.neck);
        }
        if station.rise > 0.0 && placed.y < span.neck && span.neck > bottom {
            placed.y += station.rise * (span.neck - placed.y) / (span.neck - bottom);
        }
        placed
    });
    Some(placed.collect())
}

/// Lays a profile along a span, against an origin.
pub(super) fn loft(world: &World, span: &Span<'_>, profile: &[Point], origin: DVec3, mesh: &mut Mesh) {
    if (span.to - span.from).is_nan() || span.to - span.from < 0.001 || profile.len() < 2 {
        return;
    }
    let stations = stations(world, span, profile);
    let half = 0.5 * world.rails[span.track].gauge;
    let planed = !span.extents.is_empty() || !span.inner.is_empty();
    let v0 = (span.from / span.tile).floor() * span.tile;
    let vertex = |station: &Station, placed: &Placed| {
        let (sin, cos) = station.sin_cos;
        let lateral = span.side * (half + placed.x + station.offset);
        let y = placed.y + span.lift;
        let flat = station.point + station.along * (station.bend * (placed.x + station.offset));
        let mut position = flat + station.across * (lateral * cos + y * sin);
        position.y += y * cos - lateral * sin;
        position += world.settle(
            span.track,
            span.path,
            station.distance,
            station.point,
            station.across,
            position,
        );
        let normal = placed.wall.unwrap_or_else(|| {
            let (x, y) = (span.side * placed.normal.x, placed.normal.y);
            let mut normal = station.across * (x * cos + y * sin);
            normal.y += y * cos - x * sin;
            normal.normalize_or(DVec3::Y)
        });
        Vertex {
            position: (position - origin).as_vec3(),
            normal: normal.as_vec3(),
            uv: Vec2::new(
                (span.shade)(station.distance, placed.x, placed.worn),
                ((station.distance - v0) / span.tile) as f32,
            ),
        }
    };
    let lay = |mesh: &mut Mesh, station: &Station| -> Option<(u32, Vec<Placed>)> {
        let ring = ring(span, profile, station)?;
        let first = mesh.vertices.len() as u32;
        mesh.vertices
            .extend(ring.iter().map(|placed| vertex(station, placed)));
        Some((first, ring))
    };
    let count = profile.len() as u32;
    let mut last: Option<(u32, Vec<Placed>)> = None;
    for (i, pair) in stations.windows(2).enumerate() {
        let middle = 0.5 * (pair[0] + pair[1]);
        let [near, far] = [pair[0], pair[1]].map(|at| Station::new(world, span, at, middle));
        // with nothing planed off, the ring of the step before is the same
        let from = match last.take().filter(|_| !planed) {
            Some(ring) => Some(ring),
            None => lay(mesh, &near),
        };
        let to = lay(mesh, &far);
        let (Some(from), Some(to)) = (from, to) else {
            continue;
        };
        for j in 0..count - 1 {
            let [a, b, c, d] = [from.0 + j, from.0 + j + 1, to.0 + j, to.0 + j + 1];
            let quad = if span.side > 0.0 {
                [a, c, b, b, c, d]
            } else {
                [a, b, c, b, d, c]
            };
            mesh.push_sound(quad);
        }
        if i == 0 && span.caps[0] {
            close(mesh, span, &from, -near.along, false);
        }
        if i + 2 == stations.len() && span.caps[1] {
            close(mesh, span, &to, far.along, true);
        }
        last = Some(to);
    }
}

/// Closes an end with the outline of its ring.
fn close(mesh: &mut Mesh, span: &Span<'_>, (first, ring): &(u32, Vec<Placed>), normal: DVec3, at_end: bool) {
    let outline: Vec<DVec2> = ring.iter().map(|placed| dvec2(placed.x, placed.y)).collect();
    let triangles = cap::triangles(&outline);
    if triangles.is_empty() {
        return;
    }
    let base = mesh.vertices.len() as u32;
    let normal = normal.as_vec3();
    for i in 0..ring.len() {
        let mut vertex = mesh.vertices[*first as usize + i];
        vertex.normal = normal;
        vertex.uv.x = span.cap_shade;
        mesh.vertices.push(vertex);
    }
    for [a, b, c] in triangles {
        let corners = [a, b, c].map(|i| base + i as u32);
        // the outline goes round against the clock with outwards to the right
        let flip = (span.side > 0.0) == at_end;
        mesh.indices.extend(if flip {
            [corners[0], corners[2], corners[1]]
        } else {
            corners
        });
    }
}
