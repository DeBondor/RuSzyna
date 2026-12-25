// SPDX-License-Identifier: MPL-2.0
//! Platforms: from what the stop points say of them, from models, and from the triangles of the scenery.

use std::collections::{BTreeMap, HashMap};

use rsz_core::glam::{DQuat, DVec2, DVec3, Vec3};
use rsz_core::math;
use rsz_scenery::{Model, Triangles};
use rsz_track::Network;
use serde::{Deserialize, Serialize};

use crate::besides::Place;
use crate::plan::{Rect, is_sound, plan, right_of, world};
use crate::scan::Scan;

/// Words in the names of models and materials which stand for a platform.
const WORDS: [&str; 2] = ["peron", "platform"];
/// The shortest thing which is a platform, metres.
const SHORTEST: f64 = 8.0;
/// The narrowest one.
const NARROWEST: f64 = 1.0;
/// What is higher isn't a platform, or has something on it.
const HIGHEST: f64 = 2.5;
/// From the middle of a track to the edge of its platform, metres.
const EDGE: f64 = 1.7;
/// How wide a platform is taken for of which only the length is known, metres.
const WIDTH: f64 = 3.0;
/// A track so near the middle of it leaves no room for a platform, metres.
const NO_ROOM: f64 = 2.2;
/// Pieces nearer to each other than about this are one platform, metres.
const CELL: f64 = 6.0;
/// The most triangles kept of a scenery.
const MOST_TRIANGLES: usize = 200_000;
/// The longest platform a stop point is believed, metres.
const LONGEST: f64 = 1000.0;

/// How sure the shape of a platform is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PlatformSource {
    /// It is a model or a surface of the scenery.
    Seen,
    /// A stop point tells its side and its length; the width is a guess.
    Told,
}

/// A platform.
#[derive(Clone, Debug, PartialEq)]
pub struct Platform {
    /// Its surface on the plan.
    pub triangles: Vec<[DVec2; 3]>,
    /// The rectangle around it.
    pub bounds: Rect,
    /// The height of its surface, metres. None where it isn't known.
    pub height: Option<f64>,
    /// Where it is known from.
    pub source: PlatformSource,
}

impl Platform {
    /// Whether a point of the plan is on it.
    pub fn holds(&self, point: DVec2) -> bool {
        self.bounds.holds(point) && self.triangles.iter().any(|corners| in_triangle(corners, point))
    }

    /// The platform a stop point tells of: `length` metres back from the place, on its right or on its left.
    pub(crate) fn told(network: &Network, stop: &Place, length: f64, right: bool) -> Option<Self> {
        let back = Place {
            forwards: !stop.forwards,
            ..*stop
        };
        let length = length.min(LONGEST);
        let route = network.route_ahead(back.route(), length);
        let steps = (length / 10.0).ceil().max(1.0) as u32;
        let points: Vec<DVec2> = (0..=steps)
            .map_while(|step| network.route_point(&route, length * f64::from(step) / f64::from(steps)))
            .map(plan)
            .collect();
        let side = if right { -1.0 } else { 1.0 };
        let pairs: Vec<[DVec2; 2]> = (0..points.len())
            .map(|at| {
                let way = points[(at + 1).min(points.len() - 1)] - points[at.saturating_sub(1)];
                // the points go back, so what is right for the train is left here
                let out = right_of(way.normalize_or_zero()) * side;
                [points[at] + out * EDGE, points[at] + out * (EDGE + WIDTH)]
            })
            .collect();
        // where another track lies nobody can stand, whatever the stop point says
        let blocked = |pair: &&[DVec2; 2]| {
            let middle = world(
                (pair[0] + pair[1]) * 0.5,
                network.track(stop.track).map_or(0.0, |track| track.middle.y),
            );
            let is_rail = |track: &rsz_track::Track| track.way == rsz_scenery::Way::Rail;
            network.nearest(middle, NO_ROOM, is_rail).is_some()
        };
        if 2 * pairs.iter().filter(blocked).count() > pairs.len() {
            return None;
        }
        let quads = pairs.windows(2).flat_map(|two| {
            let [[a, b], [c, d]] = [two[0], two[1]];
            [[a, b, c], [b, d, c]]
        });
        Self::new(quads.collect(), None, PlatformSource::Told)
    }

    fn new(triangles: Vec<[DVec2; 3]>, height: Option<f64>, source: PlatformSource) -> Option<Self> {
        let bounds = Rect::around(triangles.iter().flatten().copied());
        let sound = !bounds.is_empty() && is_sound(bounds.min) && is_sound(bounds.max);
        sound.then_some(Self {
            triangles,
            bounds,
            height,
            source,
        })
    }
}

fn in_triangle([a, b, c]: &[DVec2; 3], point: DVec2) -> bool {
    let side = |from: DVec2, to: DVec2| (to - from).perp_dot(point - from);
    let sides = [side(*a, *b), side(*b, *c), side(*c, *a)];
    sides.iter().all(|side| *side >= 0.0) || sides.iter().all(|side| *side <= 0.0)
}

/// The size of a model in its own frame: the corners with the lowest and the highest coordinates.
pub type SizeOf<'a> = dyn Fn(&str) -> Option<[Vec3; 2]> + 'a;

fn is_platform_name(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    WORDS.iter().any(|word| name.contains(word))
}

/// Collects the surfaces of platforms out of the triangles of a scenery, as they are read. Give it every chunk: it takes the few
/// it needs.
#[derive(Clone, Debug, Default)]
pub struct PlatformSurfaces {
    pieces: Vec<Piece>,
}

/// A triangle of a platform and its height.
#[derive(Clone, Copy, Debug)]
struct Piece {
    corners: [DVec2; 3],
    height: f64,
}

impl PlatformSurfaces {
    /// Whether triangles of this material are looked at: it is called as one of a platform.
    pub fn takes(material: Option<&str>) -> bool {
        material.is_some_and(is_platform_name)
    }

    /// Takes what is a platform out of a chunk: triangles which lie flat and whose material is called so.
    pub fn add(&mut self, chunk: &Triangles) {
        if !Self::takes(chunk.surface.material.as_deref()) {
            return;
        }
        for corners in chunk.vertices.as_chunks::<3>().0 {
            let [a, b, c] = corners.map(|corner| chunk.origin + Vec3::from(corner.position).as_dvec3());
            let normal = (b - a).cross(c - a);
            // edges and ramps aren't for standing on
            if normal.y.abs() < 0.95 * normal.length()
                || normal.length() < 1e-6
                || self.pieces.len() >= MOST_TRIANGLES
            {
                continue;
            }
            self.pieces.push(Piece {
                corners: [a, b, c].map(plan),
                height: (a.y + b.y + c.y) / 3.0,
            });
        }
    }

    /// How many triangles it has taken.
    pub fn count(&self) -> usize {
        self.pieces.len()
    }
}

/// The platforms seen in a scenery.
pub(crate) fn seen(
    scan: &Scan<'_>,
    size_of: Option<&SizeOf<'_>>,
    surfaces: Option<&PlatformSurfaces>,
) -> Vec<Platform> {
    let mut pieces = surfaces
        .map(|surfaces| surfaces.pieces.clone())
        .unwrap_or_default();
    if let Some(size_of) = size_of {
        let mut known: HashMap<&str, Option<[Vec3; 2]>> = HashMap::new();
        for model in &scan.models {
            let name = &*model.model.model;
            if !is_platform_name(name) {
                continue;
            }
            let size = *known.entry(name).or_insert_with(|| size_of(name));
            pieces.extend(
                size.into_iter()
                    .flat_map(|size| pieces_of(model.model, size))
                    .flatten(),
            );
        }
    }
    joined(&pieces)
}

/// The two triangles over a model which is a platform by its size.
fn pieces_of(model: &Model, [low, high]: [Vec3; 2]) -> Option<[Piece; 2]> {
    let (low, high) = (low.as_dvec3(), high.as_dvec3());
    let size = (high - low) * model.scale.as_dvec3().abs();
    let sound = size.x.max(size.z) >= SHORTEST && size.x.min(size.z) >= NARROWEST && size.y <= HIGHEST;
    if !sound || !size.is_finite() {
        return None;
    }
    let turn = DQuat::from_rotation_y(f64::from(model.angles.y).to_radians());
    let corner =
        |x: f64, z: f64| plan(model.position + turn * (DVec3::new(x, 0.0, z) * model.scale.as_dvec3()));
    let corners = [
        corner(low.x, low.z),
        corner(high.x, low.z),
        corner(high.x, high.z),
        corner(low.x, high.z),
    ];
    let height = model.position.y + high.y * f64::from(model.scale.y);
    let [a, b, c, d] = corners;
    Some([[a, b, c], [a, c, d]].map(|corners| Piece { corners, height }))
}

/// Pieces which lie together make a platform.
fn joined(pieces: &[Piece]) -> Vec<Platform> {
    let mut parent: Vec<usize> = (0..pieces.len()).collect();
    fn root(parent: &mut [usize], mut at: usize) -> usize {
        while parent[at] != at {
            parent[at] = parent[parent[at]];
            at = parent[at];
        }
        at
    }
    let mut cells: HashMap<[i64; 3], usize> = HashMap::new();
    for (index, piece) in pieces.iter().enumerate() {
        let bounds = Rect::around(piece.corners);
        if !is_sound(bounds.min) || !is_sound(bounds.max) {
            continue;
        }
        // along the triangle, a point for each cell or nearly so
        let steps = (bounds.size().max_element() / (0.5 * CELL))
            .ceil()
            .clamp(1.0, 64.0) as u32;
        let [a, b, c] = piece.corners;
        for one in 0..=steps {
            for other in 0..=steps - one {
                let (s, t) = (
                    f64::from(one) / f64::from(steps),
                    f64::from(other) / f64::from(steps),
                );
                let point = a + (b - a) * s + (c - a) * t;
                let level = (piece.height / HIGHEST).round();
                let cell =
                    [(point.x / CELL).floor(), (point.y / CELL).floor(), level].map(|part| part as i64);
                let other = *cells.entry(cell).or_insert(index);
                let (one, other) = (root(&mut parent, index), root(&mut parent, other));
                parent[one.max(other)] = one.min(other);
            }
        }
    }
    let mut groups: BTreeMap<usize, Vec<&Piece>> = BTreeMap::new();
    for (index, piece) in pieces.iter().enumerate() {
        groups.entry(root(&mut parent, index)).or_default().push(piece);
    }
    let platform = |pieces: Vec<&Piece>| {
        let area = |piece: &Piece| {
            let [a, b, c] = piece.corners;
            0.5 * (b - a).perp_dot(c - a).abs()
        };
        let whole: f64 = pieces.iter().map(|piece| area(piece)).sum();
        let height = pieces.iter().map(|piece| area(piece) * piece.height).sum::<f64>() / whole.max(1e-9);
        let platform = Platform::new(
            pieces.iter().map(|piece| piece.corners).collect(),
            Some(height),
            PlatformSource::Seen,
        )?;
        let long = platform.bounds.size().length() >= SHORTEST && whole >= SHORTEST * NARROWEST;
        long.then_some(platform)
    };
    groups.into_values().filter_map(platform).collect()
}

/// Somebody who begins on foot at a station.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Standing {
    /// Where their feet are, in the world. If `sure` is false the height is a guess: look for the ground from about a metre above.
    pub feet: DVec3,
    /// A unit vector towards the track.
    pub facing: DVec3,
    /// It is on a platform which is there.
    pub sure: bool,
}

impl Standing {
    /// The yaw of the look, 0 for `+z` and growing towards `+x`, as `rsz-walk` counts it.
    pub fn yaw(&self) -> f64 {
        math::atan2(self.facing.x, self.facing.z)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{LINE, World};

    fn chunk(material: &str, origin: DVec3, corners: &[[f32; 3]]) -> Triangles {
        let vertex = |position: &[f32; 3]| rsz_scenery::Vertex {
            position: *position,
            ..Default::default()
        };
        Triangles {
            surface: rsz_scenery::Surface {
                material: Some(material.into()),
                ..Default::default()
            },
            origin,
            vertices: corners.iter().map(vertex).collect(),
            at: rsz_text::Location::new("test.scm", 1),
        }
    }

    #[test]
    fn a_stop_point_tells_where_the_platform_is() {
        let world = World::read(LINE);
        let stop = Place {
            track: world.track("t2"),
            path: 0,
            distance: 80.0,
            forwards: true,
        };
        let right = Platform::told(&world.network, &stop, 100.0, true).unwrap();
        // trains go to +z here, so their right is towards -x, which is east
        assert!(
            right.holds(plan(DVec3::new(-3.0, 0.0, 178.0))) && right.holds(plan(DVec3::new(-3.0, 0.0, 85.0)))
        );
        assert!(
            !right.holds(plan(DVec3::new(3.0, 0.0, 150.0)))
                && !right.holds(plan(DVec3::new(-3.0, 0.0, 70.0)))
        );
        let left = Platform::told(&world.network, &stop, 100.0, false).unwrap();
        assert!(left.holds(plan(DVec3::new(3.0, 0.0, 150.0))) && left.source == PlatformSource::Told);
        // the track ends 180 m back, and with it the platform
        let long = Platform::told(&world.network, &stop, 1e9, true).unwrap();
        assert!((long.bounds.min.y).abs() < 11.0, "{:?}", long.bounds);
    }

    #[test]
    fn models_and_surfaces_side_by_side_are_one_platform() {
        let world = World::read(
            "node -1 0 none model 10 1 0 0 x/peron.t3d none endmodel
             node -1 0 none model 10 1 20 0 x/peron.t3d none endmodel
             node -1 0 none model 10 1 200 90 x/peron.t3d none endmodel
             node -1 0 none model 10 1 100 0 x/lawka_peronowa.t3d none endmodel
             node -1 0 none model 10 1 100 0 x/dom.t3d none endmodel",
        );
        let scan = Scan::new(&world.entries, world.events.program());
        let size = |name: &str| {
            assert_ne!(name, "x/dom.t3d", "only what is called a platform is opened");
            let side = if name == "x/peron.t3d" {
                Vec3::new(4.0, 0.7, 20.0)
            } else {
                Vec3::new(2.0, 0.9, 0.5)
            };
            Some([Vec3::ZERO, side])
        };
        let platforms = seen(&scan, Some(&size), None);
        assert_eq!(platforms.len(), 2);
        assert!((platforms[0].bounds.size() - DVec2::new(4.0, 40.0)).length() < 1e-6);
        assert!((platforms[1].bounds.size() - DVec2::new(20.0, 4.0)).length() < 1e-6);
        assert!((platforms[0].height.unwrap() - 1.7).abs() < 1e-6);

        let mut surfaces = PlatformSurfaces::default();
        let square = [
            [0.0, 1.7, 0.0],
            [4.0, 1.7, 0.0],
            [4.0, 1.7, 30.0],
            [0.0, 1.7, 0.0],
            [4.0, 1.7, 30.0],
            [0.0, 1.7, 30.0],
        ];
        surfaces.add(&chunk("tex/peron_1", DVec3::new(10.0, 0.0, 40.0), &square));
        surfaces.add(&chunk("tex/grass", DVec3::new(10.0, 0.0, 40.0), &square));
        surfaces.add(&chunk(
            "tex/peron_bok",
            DVec3::ZERO,
            &[[0.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 9.0]],
        ));
        assert_eq!(surfaces.count(), 2);
        let platforms = seen(&scan, Some(&size), Some(&surfaces));
        assert_eq!(platforms.len(), 2);
        assert!((platforms[0].bounds.size().y - 70.0).abs() < 1e-6);
    }

    #[test]
    fn broken_triangles_are_left_out() {
        let mut surfaces = PlatformSurfaces::default();
        surfaces.add(&chunk("peron", DVec3::NAN, &[[0.0; 3]; 6]));
        surfaces.add(&chunk(
            "peron",
            DVec3::splat(1e300),
            &[[0.0, 0.0, 0.0], [1e30, 0.0, 0.0], [0.0, 0.0, 1e30]],
        ));
        surfaces.add(&chunk(
            "peron",
            DVec3::ZERO,
            &[[0.0, 0.0, 0.0], [1e7, 0.0, 0.0], [0.0, 0.0, 1e7]],
        ));
        let world = World::read("");
        assert!(
            seen(
                &Scan::new(&world.entries, world.events.program()),
                None,
                Some(&surfaces)
            )
            .len()
                <= 1
        );
    }
}
