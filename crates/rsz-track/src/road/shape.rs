// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Road.cpp (create_shapes), world/RoadBarrier.cpp (build),
// world/RoadRough.cpp
//! What is seen of the roads: surfaces, kerbs, shoulders, sidewalks, banks, islands, markings, stop lines, pedestrian crossings and
//! barriers, as plain triangles.

use rsz_core::glam::{DVec2, DVec3, Vec2, Vec3};

use super::axis::{Axis, Frame, rough_lift, rough_step};
use super::barrier::{BarrierKind, BarrierLine};
use super::bridge::stretches;
use super::busbay::{BaySpan, BusBay, add_bends, line_parts, push};
use super::definition::{Bank, Markings, MedianKind, RoadDefinition, Side, SideKind};
use super::junction::{JunctionDefinition, RightOfWay};
use super::{Roads, StopLine, hatch};
use crate::mesh::Vertex;
use crate::num::lerp as mix;

/// The painted lines, metres: their width, the gap between two of them, how high they are over the surface so that both don't fight for
/// the depth, and how far they are from its edge.
const LINE: f64 = 0.12;
const SPACING: f64 = 0.12;
const LIFT: f64 = 0.02;
const INSET: f64 = 0.15;
/// A third of this many metres of a dashed line is painted, in pieces of the second at most.
const DASHES: f64 = 12.0;
const DASH_STEP: f64 = 2.0;
/// The stripes of a crossing and the stop lines are this wide, and begin so far from the end of the road.
const STRIPE: f64 = 0.5;
const STOP_INSET: f64 = 0.2;
const CROSSWALK_INSET: f64 = 1.0;
/// An end of a road this near to an arm of a junction belongs to it.
const REACH: f64 = 0.25;

/// The barriers, metres: the rail as the depth and the height of its corners, its height, its depth, its top over the road, and where that
/// is once it is led into the ground.
const RAIL: [(f64, f64); 10] = [
    (0.083, 0.156),
    (0.06, 0.15),
    (0.0, 0.105),
    (0.0, 0.055),
    (0.07, 0.012),
    (0.07, -0.012),
    (0.0, -0.055),
    (0.0, -0.105),
    (0.06, -0.15),
    (0.083, -0.156),
];
const RAIL_HEIGHT: f64 = 0.312;
const RAIL_DEPTH: f64 = 0.083;
const RAIL_TOP: f64 = 0.75;
const BURIED: f64 = -0.05;
/// The posts, metres: how deep they are, the gap behind the rail, their width, their length and how far apart they are.
const POST_DEPTH: f64 = 1.0;
const POST_GAP: f64 = 0.06;
const POST_WIDTH: f64 = 0.055;
const POST_LENGTH: f64 = 0.1;
const POST_SPACING: f64 = 2.0;
const SPACER_HEIGHT: f64 = 0.2;
/// The picture of a barrier covers so much, metres.
const BARRIER_TILE: f64 = 2.0;
/// The most cross-sections of one thing.
const MOST: usize = 20_000;

/// What something is covered with.
#[derive(Clone, Debug, PartialEq)]
pub enum Cover {
    /// A material of the scenery.
    Material(String),
    /// A colour, sRGB from 0 to 1.
    Colour([f32; 3]),
}

/// Triangles with one cover, their corners against the clock as seen from outside.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadMesh {
    /// What covers them.
    pub cover: Cover,
    /// The corners, against the origin asked for.
    pub vertices: Vec<Vertex>,
    /// Every three make a triangle.
    pub indices: Vec<u32>,
    /// They are high enough for a shadow.
    pub upright: bool,
}

/// How wide the picture of a material is by its height.
pub type Ratio<'r> = &'r dyn Fn(&str) -> f32;

fn usable(material: &str) -> bool {
    !material.is_empty() && material != "none"
}

fn paint(markings: Markings) -> Option<Cover> {
    match markings {
        Markings::None => None,
        Markings::White => Some(Cover::Colour([0.92; 3])),
        Markings::Orange => Some(Cover::Colour([0.95, 0.5, 0.08])),
    }
}

/// A corner of a cross-section: its distance from the axis, positive to the left, its height, and its place in the picture.
#[derive(Clone, Copy, Debug)]
struct Corner {
    aside: f64,
    height: f64,
    texture: f64,
}

fn corner(aside: f64, height: f64, texture: f64) -> Corner {
    Corner {
        aside,
        height,
        texture,
    }
}

/// A cross-section laid: how far along it is, and its corners with their places across the picture.
type Section = (f64, Frame, Vec<(DVec3, f64)>);

pub(super) struct Maker {
    origin: DVec3,
    pub(super) meshes: Vec<RoadMesh>,
}

impl Maker {
    pub(super) fn new(origin: DVec3) -> Self {
        Self {
            origin,
            meshes: Vec::new(),
        }
    }

    fn mesh(&mut self, cover: &Cover, upright: bool) -> &mut RoadMesh {
        let known = |mesh: &RoadMesh| mesh.cover == *cover && mesh.upright == upright;
        let place = self.meshes.iter().position(known).unwrap_or_else(|| {
            self.meshes.push(RoadMesh {
                cover: cover.clone(),
                vertices: Vec::new(),
                indices: Vec::new(),
                upright,
            });
            self.meshes.len() - 1
        });
        &mut self.meshes[place]
    }

    /// Four corners going round, of which the third is across from the first, seen from where `out` points.
    fn quad(&mut self, cover: &Cover, upright: bool, points: [(DVec3, Vec3, Vec2); 4], out: DVec3) {
        let origin = self.origin;
        let mesh = self.mesh(cover, upright);
        let first = mesh.vertices.len() as u32;
        mesh.vertices.extend(points.map(|(point, normal, uv)| Vertex {
            position: (point - origin).as_vec3(),
            normal,
            uv,
        }));
        for [a, b, c] in [[0, 1, 2], [0, 2, 3]] {
            let face = (points[b].0 - points[a].0).cross(points[c].0 - points[a].0);
            if face.length_squared() < 1e-14 {
                continue;
            }
            let [a, b, c] = [a, b, c].map(|corner| first + corner as u32);
            mesh.indices.extend(if face.dot(out) >= 0.0 {
                [a, b, c]
            } else {
                [a, c, b]
            });
        }
    }

    /// A flat one with one normal.
    pub(super) fn plate(
        &mut self,
        cover: &Cover,
        upright: bool,
        points: [DVec3; 4],
        uvs: [[f64; 2]; 4],
        out: DVec3,
    ) {
        let normal = out.normalize_or(DVec3::Y).as_vec3();
        let uv = |at: usize| Vec2::new(uvs[at][0] as f32, uvs[at][1] as f32);
        let corners = [0, 1, 2, 3].map(|at| (points[at], normal, uv(at)));
        self.quad(cover, upright, corners, out);
    }

    /// Stretches a cross-section along an axis. `shape` gives its corners from the left to the right for a distance along the axis, always
    /// as many.
    fn sweep(
        &mut self,
        cover: &Cover,
        axis: &Axis,
        stations: &[f64],
        tile: f64,
        shape: &dyn Fn(f64) -> Vec<Corner>,
    ) {
        let section = |station: f64| {
            let frame = axis.at(station);
            let corners: Vec<(DVec3, f64)> = shape(station)
                .into_iter()
                .map(|corner| {
                    let point = frame.position + frame.left * corner.aside + DVec3::Y * corner.height;
                    (point, corner.texture)
                })
                .collect();
            (frame, corners)
        };
        let normal = |frame: &Frame, side: DVec3| frame.tangent.cross(side).normalize_or(DVec3::Y);
        let mut last: Option<Section> = None;
        for station in stations.iter().take(MOST) {
            let (frame, corners) = section(*station);
            if let Some((before, last_frame, last_corners)) = &last {
                let v = [before / tile, station / tile];
                for band in 0..corners.len().min(last_corners.len()).saturating_sub(1) {
                    let (a, b) = (last_corners[band], last_corners[band + 1]);
                    let (d, c) = (corners[band], corners[band + 1]);
                    let normals = [normal(last_frame, a.0 - b.0), normal(&frame, d.0 - c.0)];
                    let at = |(point, u): (DVec3, f64), end: usize| {
                        (point, normals[end].as_vec3(), Vec2::new(u as f32, v[end] as f32))
                    };
                    self.quad(
                        cover,
                        false,
                        [at(a, 0), at(b, 0), at(c, 1), at(d, 1)],
                        normals[0] + normals[1],
                    );
                }
            }
            last = Some((*station, frame, corners));
        }
    }

    /// Closes the end of something raised: a face from one distance from the axis to another, up to a height.
    fn close(&mut self, cover: &Cover, frame: &Frame, sides: [f64; 2], height: f64, ahead: bool, tile: f64) {
        let out = if ahead { frame.tangent } else { -frame.tangent };
        let point = |aside: f64, up: f64| frame.position + frame.left * aside + DVec3::Y * up;
        let [a, b] = sides;
        let points = [point(a, 0.0), point(a, height), point(b, height), point(b, 0.0)];
        let uvs = [[a, 0.0], [a, height], [b, height], [b, 0.0]].map(|uv| uv.map(|value| value / tile));
        self.plate(cover, false, points, uvs, out);
    }
}

fn stations(from: f64, to: f64, step: f64) -> Vec<f64> {
    if to <= from || step <= 0.0 {
        return Vec::new();
    }
    let count = ((to - from) / step - 0.001).ceil().clamp(1.0, MOST as f64) as usize;
    (0..=count)
        .map(|part| from + (to - from) * part as f64 / count as f64)
        .collect()
}

/// Lays a picture flat over the world, so that a surface with a grain has it one way everywhere.
fn flatten(mesh: &mut RoadMesh, from: usize, origin: DVec3, tile: f64, length: f64, angle: f64) {
    let (sin, cos) = angle.to_radians().sin_cos();
    let image = |vertex: &Vertex| {
        let place = origin + vertex.position.as_dvec3();
        DVec2::new(
            (place.x * cos + place.z * sin) / tile,
            (place.z * cos - place.x * sin) / length,
        )
    };
    // whole pictures are taken off, the same for all, which keeps the numbers small
    let Some(whole) = mesh.vertices.get(from).map(|vertex| image(vertex).floor()) else {
        return;
    };
    for vertex in &mut mesh.vertices[from..] {
        vertex.uv = (image(vertex) - whole).as_vec2();
    }
}

/// Pieces of the edge of a surface: the cross-section of each from the edge outwards, at the start and at the end.
struct Lining {
    material: String,
    corners: [Vec<Corner>; 2],
    /// The last corner is the foot of a bank, which a bridge has none of.
    banked: bool,
}

/// What the edge of a road or of a junction is lined with.
struct Edge<'e> {
    side: &'e Side,
    kerb: Option<&'e str>,
    kerb_width: f64,
    height: f64,
    slope: [f32; 2],
    bank: Option<Bank>,
    bank_material: &'e str,
    length: f64,
}

impl Edge<'_> {
    fn is_sided(&self) -> bool {
        self.side.kind != SideKind::None && self.side.width > 0.0 && usable(&self.side.material)
    }

    /// The pieces, and what is raised over the surface: from where to where, and with what.
    fn linings(&self, ratio: Ratio<'_>) -> (Vec<Lining>, Vec<(String, [f64; 2])>) {
        let tile = |material: &str| (f64::from(ratio(material)) * self.length).max(0.01);
        let (sided, height, width) = (self.is_sided(), self.height, f64::from(self.side.width));
        let (mut linings, mut raised) = (Vec::new(), Vec::new());
        let (mut reach, mut level) = (0.0, 0.0);
        let mut lay = |material: &str, corners: [Vec<Corner>; 2], banked: bool| {
            linings.push(Lining {
                material: material.to_owned(),
                corners,
                banked,
            });
        };
        if let Some(material) = self.kerb {
            let (tile, wide) = (tile(material), self.kerb_width);
            let mut kerb = vec![
                corner(0.0, 0.0, 0.0),
                corner(0.0, height, height / tile),
                corner(wide, height, (height + wide) / tile),
            ];
            if !(sided && self.side.kind == SideKind::Sidewalk) {
                // with nothing raised behind it the kerb has a back
                kerb.push(corner(wide, 0.0, (2.0 * height + wide) / tile));
            }
            lay(material, [kerb.clone(), kerb], false);
            raised.push((material.to_owned(), [0.0, wide]));
            reach = wide;
        }
        let shoulder = sided && self.side.kind == SideKind::Shoulder;
        if shoulder {
            // the picture is that of the older roads: the edge of the surface on its right, the bank on its left half
            let ends = [0, 1].map(|end| {
                let (wide, drop) = match self.bank {
                    Some(bank) => (bank.width[end], bank.drop[end]),
                    None => (self.slope[0], self.slope[1]),
                };
                (f64::from(wide), f64::from(drop))
            });
            let banked = ends.iter().any(|(wide, _)| *wide > 0.0);
            lay(
                &self.side.material,
                ends.map(|(wide, drop)| {
                    let mut corners = vec![corner(reach, 0.0, 1.0), corner(reach + width, 0.0, 0.5)];
                    if banked {
                        corners.push(corner(reach + width + wide, -drop, 0.0));
                    }
                    corners
                }),
                banked,
            );
            reach += width;
        } else if sided {
            let tile = tile(&self.side.material);
            let mut walk = Vec::new();
            if self.kerb.is_none() {
                walk.push(corner(0.0, 0.0, 0.0));
            }
            walk.push(corner(reach, height, height / tile));
            walk.push(corner(reach + width, height, (height + width) / tile));
            lay(&self.side.material, [walk.clone(), walk], false);
            raised.push((self.side.material.clone(), [reach, reach + width]));
            reach += width;
            level = height;
        }
        if let Some(bank) = self.bank.filter(|bank| {
            !shoulder && usable(self.bank_material) && bank.width.iter().any(|width| *width > 0.0)
        }) {
            let tile = tile(self.bank_material);
            let widest = f64::from(bank.width[0].max(bank.width[1]));
            let ends = [0, 1].map(|end| {
                let (wide, drop) = (f64::from(bank.width[end]), f64::from(bank.drop[end]));
                vec![
                    corner(reach, level, 0.0),
                    corner(reach + wide, level - drop, widest / tile),
                ]
            });
            lay(self.bank_material, ends, true);
        }
        (linings, raised)
    }
}

/// What is seen of a piece of a road, against an origin: without what takes the pieces around it, its barriers, its bridges and the bays
/// of its neighbours, see [`Roads::road_shape`].
pub fn road_shape(road: &RoadDefinition, ratio: Ratio<'_>, origin: DVec3) -> Vec<RoadMesh> {
    let own: Vec<BaySpan> = road.busbays.iter().map(BusBay::placed).collect();
    shape_with(road, &own, ratio, origin)
}

/// The same with the bays for the buses along it.
fn shape_with(road: &RoadDefinition, bays: &[BaySpan], ratio: Ratio<'_>, origin: DVec3) -> Vec<RoadMesh> {
    let axis = Axis::new(&road.axis);
    let length = axis.length();
    let mut maker = Maker {
        origin,
        meshes: Vec::new(),
    };
    if !length.is_finite() || length < 0.01 {
        return Vec::new();
    }
    let step = axis.step(1.0);
    let rough = f64::from(road.rough);
    let wave = f64::from(road.rough_wave);
    let fine = rough_step(rough, wave, road.markings != Markings::None);
    let finer = |step: f64| if fine > 0.0 { step.min(fine) } else { step };
    let texture = f64::from(road.texture_length).max(0.01);
    let tile = |material: &str| (f64::from(ratio(material)) * texture).max(0.01);
    let cut = |from: f64, to: f64| {
        let mut stations = stations(from, to, finer(step));
        add_bends(&mut stations, bays, from, to);
        stations
    };
    let whole = cut(0.0, length);
    let half = |station: f64| 0.5 * road.breadth(station / length);
    let middle = |station: f64| road.middle(station / length);
    let gap = |station: f64| road.median_width(station / length);
    let divided = road.is_divided();
    // so many corners across that an uneven road follows its waves there too
    let across = if fine > 0.0 {
        // along a bay the road can be the widest away from both ends
        let widest = |most: f64, station: &f64| {
            let aside = push(bays, true, *station) + push(bays, false, *station);
            most.max(road.span(station / length) + aside)
        };
        let ends = road.span(0.0).max(road.span(1.0));
        let most = if bays.is_empty() {
            ends
        } else {
            whole.iter().fold(ends, widest)
        };
        (most / fine).ceil().clamp(1.0, 200.0) as usize
    } else {
        1
    };
    if usable(&road.surface) {
        let cover = Cover::Material(road.surface.clone());
        let tile = tile(&road.surface);
        type Line<'l> = &'l dyn Fn(f64) -> f64;
        // the edges are led away along the bays for the buses
        let left = |station: f64| half(station) + 0.5 * gap(station) + push(bays, true, station);
        let right = |station: f64| -half(station) - 0.5 * gap(station) - push(bays, false, station);
        let [left_middle, right_middle] =
            [0.5, -0.5].map(|side| move |station: f64| middle(station) + side * gap(station));
        let mut strips: Vec<[Line<'_>; 2]> = Vec::new();
        if divided {
            strips.push([&left, &left_middle]);
            if road.median.kind != MedianKind::Gap {
                strips.push([&left_middle, &right_middle]);
            }
            strips.push([&right_middle, &right]);
        } else {
            strips.push([&left, &right]);
        }
        for [from, to] in strips {
            maker.sweep(&cover, &axis, &whole, texture, &|station| {
                let (from, to) = (from(station), to(station));
                let at = |part: usize| from + (to - from) * part as f64 / across as f64;
                (0..=across)
                    .map(|part| corner(at(part), 0.0, 0.5 + at(part) / tile))
                    .collect()
            });
        }
        if let Some(angle) = road.texture_angle {
            flatten(maker.mesh(&cover, false), 0, origin, tile, texture, angle.into());
        }
    }
    if divided && road.median.kind == MedianKind::Island {
        island(&mut maker, road, &axis, step, ratio);
    }
    for (side, sign) in [(0, 1.0), (1, -1.0)] {
        let edge = Edge {
            side: &road.sides[side],
            kerb: Some(road.kerb_material.as_str()).filter(|own| road.kerbs[side] && usable(own)),
            kerb_width: road.kerb_width.into(),
            height: road.kerb_height.into(),
            slope: road.slope,
            bank: road.banks[side],
            bank_material: &road.bank_material,
            length: texture,
        };
        let (linings, raised) = edge.linings(ratio);
        let start =
            |station: f64| sign * (half(station) + 0.5 * gap(station) + push(bays, side == 0, station));
        for lining in linings {
            let cover = Cover::Material(lining.material);
            let mut lay = |stations: &[f64], count: usize| {
                maker.sweep(&cover, &axis, stations, texture, &|station| {
                    let share = station / length;
                    let mut corners: Vec<Corner> = (lining.corners[0].iter())
                        .zip(&lining.corners[1])
                        .take(count)
                        .map(|(a, b)| {
                            let aside = start(station) + sign * mix(a.aside, b.aside, share);
                            corner(aside, mix(a.height, b.height, share), a.texture)
                        })
                        .collect();
                    if side == 0 {
                        corners.reverse();
                    }
                    corners
                });
            };
            let count = lining.corners[0].len();
            if !lining.banked || road.bridges.is_empty() {
                lay(&whole, count);
                continue;
            }
            // a bridge has no bank along it: a shoulder goes on without one
            for (from, to) in stretches(&road.bridges, length, true) {
                if count > 2 {
                    lay(&cut(from, to), count - 1);
                }
            }
            for (from, to) in stretches(&road.bridges, length, false) {
                lay(&cut(from, to), count);
            }
        }
        for (material, reach) in raised {
            let (cover, tile) = (Cover::Material(material.clone()), tile(&material));
            for (station, ahead) in [(0.0, false), (length, true)] {
                let sides = reach.map(|reach| start(station) + sign * reach);
                maker.close(
                    &cover,
                    &axis.at(station),
                    sides,
                    road.kerb_height.into(),
                    ahead,
                    tile,
                );
            }
        }
    }
    if let Some(cover) = paint(road.markings) {
        let paint = Paint {
            cover: &cover,
            step: finer(step.min(DASH_STEP)),
            fine,
            bays,
        };
        markings(&mut maker, road, &axis, &paint);
    }
    if rough > 0.0 {
        for mesh in &mut maker.meshes {
            for vertex in &mut mesh.vertices {
                let place = origin + vertex.position.as_dvec3();
                vertex.position.y += rough_lift(place, rough, wave) as f32;
            }
        }
    }
    maker.meshes
}

fn island(maker: &mut Maker, road: &RoadDefinition, axis: &Axis, step: f64, ratio: Ratio<'_>) {
    const NOSE: usize = 8;
    let length = axis.length();
    let nose = road
        .median
        .round
        .map(|round| f64::from(round).clamp(0.0, 0.5 * length));
    let turn = |part: usize| std::f64::consts::FRAC_PI_2 * part as f64 / NOSE as f64;
    let mut along: Vec<f64> = Vec::new();
    if nose[0] > 0.0 {
        along.extend((0..NOSE).map(|part| nose[0] * (1.0 - turn(part).cos())));
    }
    along.extend(stations(nose[0], (length - nose[1]).max(nose[0] + 0.01), step));
    if nose[1] > 0.0 {
        along.extend((1..=NOSE).map(|part| length - nose[1] * (1.0 - turn(part).sin())));
    }
    let middle = |station: f64| road.middle(station / length);
    let half = |station: f64| {
        let own = 0.5 * road.median_width(station / length);
        // rounded: narrower along a quarter of an ellipse
        let past = if station < nose[0] {
            (nose[0] - station) / nose[0]
        } else if station > length - nose[1] {
            (station - (length - nose[1])) / nose[1]
        } else {
            0.0
        };
        own * (1.0 - past * past).max(0.0).sqrt()
    };
    let (height, wide) = (f64::from(road.kerb_height), f64::from(road.kerb_width));
    let texture = f64::from(road.texture_length).max(0.01);
    let (kerbed, covered) = (usable(&road.kerb_material), usable(&road.median.material));
    if kerbed {
        let tile = (f64::from(ratio(&road.kerb_material)) * texture).max(0.01);
        let cover = Cover::Material(road.kerb_material.clone());
        let (top, inner) = (height / tile, (height + wide) / tile);
        maker.sweep(&cover, axis, &along, texture, &|station| {
            let (edge, wide) = (middle(station) + half(station), wide.min(half(station)));
            vec![
                corner(edge, 0.0, 0.0),
                corner(edge, height, top),
                corner(edge - wide, height, inner),
            ]
        });
        maker.sweep(&cover, axis, &along, texture, &|station| {
            let (edge, wide) = (middle(station) - half(station), wide.min(half(station)));
            vec![
                corner(edge + wide, height, inner),
                corner(edge, height, top),
                corner(edge, 0.0, 0.0),
            ]
        });
    }
    if covered {
        let tile = (f64::from(ratio(&road.median.material)) * texture).max(0.01);
        let cover = Cover::Material(road.median.material.clone());
        maker.sweep(&cover, axis, &along, texture, &|station| {
            let (centre, reach) = (middle(station), half(station));
            let inset = if kerbed { wide.min(reach) } else { 0.0 };
            let mut corners = Vec::new();
            if !kerbed {
                corners.push(corner(centre + reach, 0.0, 0.0));
            }
            corners.push(corner(centre + reach - inset, height, height / tile));
            corners.push(corner(
                centre - reach + inset,
                height,
                (height + 2.0 * reach) / tile,
            ));
            if !kerbed {
                corners.push(corner(centre - reach, 0.0, (2.0 * height + 2.0 * reach) / tile));
            }
            corners
        });
    }
    if kerbed || covered {
        let material = if covered {
            &road.median.material
        } else {
            &road.kerb_material
        };
        let tile = (f64::from(ratio(material)) * texture).max(0.01);
        let cover = Cover::Material(material.clone());
        for (end, station) in [0.0, length].into_iter().enumerate() {
            let (centre, reach) = (middle(station), half(station));
            if nose[end] <= 0.0 && reach >= 0.025 {
                let sides = [centre + reach, centre - reach];
                maker.close(&cover, &axis.at(station), sides, height, end == 1, tile);
            }
        }
    }
}

/// How the lines are painted.
struct Paint<'p> {
    cover: &'p Cover,
    /// The longest piece of a line, metres.
    step: f64,
    /// The longest piece which follows the waves of an uneven road, metres; 0 on an even one.
    fine: f64,
    /// The bays for the buses: the line along an edge is broken where one opens.
    bays: &'p [BaySpan],
}

fn markings(maker: &mut Maker, road: &RoadDefinition, axis: &Axis, paint: &Paint<'_>) {
    let (cover, step, fine) = (paint.cover, paint.step, paint.fine);
    let length = axis.length();
    let texture = f64::from(road.texture_length).max(0.01);
    type Line<'l> = &'l dyn Fn(f64) -> f64;
    let mut solid = |line: Line<'_>, from: f64, to: f64| {
        maker.sweep(cover, axis, &stations(from, to, step), texture, &|station| {
            let at = line(station);
            vec![
                corner(at + 0.5 * LINE, LIFT, 0.0),
                corner(at - 0.5 * LINE, LIFT, 1.0),
            ]
        });
    };
    // fitted so that the gaps at both ends are half of the regular one, which makes them match the next piece
    let count = (length / DASHES).round().clamp(1.0, 10_000.0);
    let period = length / count;
    let half = |station: f64| 0.5 * road.breadth(station / length);
    let gap = |station: f64| road.median_width(station / length);
    let middle = |station: f64| road.middle(station / length);
    let divided = road.is_divided();
    let inset = INSET + 0.5 * LINE;
    if half(0.0).min(half(length)) - inset > 0.5 {
        for (from, to) in line_parts(paint.bays, true, length) {
            solid(&|station| half(station) + 0.5 * gap(station) - inset, from, to);
        }
        for (from, to) in line_parts(paint.bays, false, length) {
            solid(&|station| -half(station) - 0.5 * gap(station) + inset, from, to);
        }
    }
    let widths: Vec<f64> = road.lanes.iter().map(|lane| f64::from(lane.width)).collect();
    let backward = usize::try_from(road.backward).unwrap_or(0);
    let divide: f64 = widths.iter().take(backward).sum();
    let mut offset = 0.0;
    for (boundary, change) in road.changes.iter().enumerate().take(widths.len()) {
        offset += widths[boundary];
        let opposite = backward > 0 && boundary + 1 == backward;
        let pair = 0.5 * (LINE + SPACING);
        let own = divide - offset;
        let scale = |station: f64| {
            let whole: f64 = widths.iter().sum();
            // the lanes keep their widths where some come or go, but for the taper
            if road.is_changing() || whole <= 0.0 {
                1.0
            } else {
                road.breadth(station / length) / whole
            }
        };
        let side = match (divided, opposite) {
            (false, _) | (_, true) => 0.0,
            _ if boundary + 1 < backward => 0.5,
            _ => -0.5,
        };
        let line = |shift: f64| {
            move |station: f64| middle(station) + own * scale(station) + side * gap(station) + shift
        };
        let (from, to) = painted_part(road, boundary, length);
        if to - from < 1.0 {
            continue;
        }
        if opposite && divided {
            // each of the two roadways gets its edge line
            solid(&|station| middle(station) + 0.5 * gap(station) + inset, from, to);
            solid(&|station| middle(station) - 0.5 * gap(station) - inset, from, to);
            continue;
        }
        let mut dashed = |line: Line<'_>| {
            for dash in 0..count as usize {
                let start = (dash as f64 + 1.0 / 3.0) * period;
                if start >= from && start + period / 3.0 <= to {
                    solid(line, start, start + period / 3.0);
                }
            }
        };
        match (change.to_right, change.to_left) {
            (true, true) => dashed(&line(0.0)),
            (true, false) => {
                dashed(&line(pair));
                solid(&line(-pair), from, to);
            }
            (false, true) => {
                dashed(&line(-pair));
                solid(&line(pair), from, to);
            }
            // traffic going opposite ways is kept apart with a double line
            (false, false) if opposite => {
                solid(&line(pair), from, to);
                solid(&line(-pair), from, to);
            }
            (false, false) => solid(&line(0.0), from, to),
        }
    }
    if divided && road.median.kind == MedianKind::Painted {
        // what is closed to the traffic has slanted stripes from one edge line to the other
        let count = (length / 3.0).round().clamp(1.0, 10_000.0);
        let spacing = length / count;
        let edge = |station: f64, side: f64| {
            let station = station.clamp(0.0, length);
            let frame = axis.at(station);
            let aside = middle(station) + side * (0.5 * gap(station) - 2.0 * inset).max(0.0);
            frame.position + frame.left * aside + DVec3::Y * LIFT
        };
        for index in 0..count as usize {
            let centre = (index as f64 + 0.5) * spacing;
            let wide = gap(centre);
            if wide < 1.0 {
                continue;
            }
            let slant = wide.clamp(0.0, (spacing - STRIPE - 0.25).max(0.0));
            let start = centre - 0.5 * (slant + STRIPE);
            let left = [start, start + STRIPE].map(|station| edge(station, 1.0));
            let right = [start, start + STRIPE].map(|station| edge(station + slant, -1.0));
            // only the corners are lifted with an uneven road, so there the stripe is in pieces as short as those of the surface
            for (points, uvs) in hatch::stripe(left, right, fine) {
                maker.plate(cover, false, points, uvs, DVec3::Y);
            }
        }
    }
}

/// The part of a piece the line between two lanes is painted on: a lane which comes or goes gets it where there is room for half of it.
fn painted_part(road: &RoadDefinition, boundary: usize, length: f64) -> (f64, f64) {
    const SAMPLES: usize = 64;
    let against = usize::try_from(road.backward).unwrap_or(0);
    if !road.is_changing() || boundary + 1 == against {
        return (0.0, length);
    }
    let outer = if boundary + 1 < against {
        boundary
    } else {
        boundary + 1
    };
    if road.has_lane(outer, 0) && road.has_lane(outer, 1) {
        return (0.0, length);
    }
    let width = |lane: usize| road.lanes.get(lane).map_or(0.0, |lane| f64::from(lane.width));
    let inner = if outer < against {
        outer + 1..against
    } else {
        against..outer
    };
    let needed = 0.5 * width(outer) + inner.map(width).sum::<f64>();
    let room = |sample: &usize| {
        let share = *sample as f64 / SAMPLES as f64;
        let (half, middle) = (0.5 * road.breadth(share), road.middle(share));
        let has = if outer < against {
            half - middle
        } else {
            half + middle
        };
        has >= needed
    };
    let at = |sample: usize| length * sample as f64 / SAMPLES as f64;
    match ((0..=SAMPLES).find(room), (0..=SAMPLES).rev().find(room)) {
        (Some(first), Some(last)) => (at(first), at(last)),
        _ => (0.0, 0.0),
    }
}

/// What is seen of a safety barrier of a road, against an origin.
pub fn barrier_shape(road: &RoadDefinition, line: &BarrierLine, origin: DVec3) -> Vec<RoadMesh> {
    let axis = Axis::new(&road.axis);
    let length = axis.length();
    let mut maker = Maker {
        origin,
        meshes: Vec::new(),
    };
    if line.kind != BarrierKind::Rail || !(line.to - line.from).is_finite() || line.to - line.from < 0.5 {
        return Vec::new();
    }
    let cover = if usable(&line.material) {
        Cover::Material(line.material.clone())
    } else {
        Cover::Colour([0.62, 0.64, 0.66])
    };
    let sign = if line.on_left { 1.0 } else { -1.0 };
    let foot = |station: f64| {
        let frame = axis.at(station);
        let share = (station / length.max(1e-6)).clamp(0.0, 1.0);
        let edge = 0.5 * road.span(share);
        let out = frame.left.with_y(0.0).normalize_or(DVec3::X) * sign;
        (frame, line.point(&frame, edge, station), out)
    };
    let height = |station: f64| {
        let rise = line.profile(station).rise;
        BURIED + (RAIL_TOP - BURIED) * rise - 0.5 * RAIL_HEIGHT
    };
    let step = axis.step(1.0).clamp(0.5, 4.0);
    let mut along = Vec::new();
    let mut station = line.from;
    while station < line.to - 0.01 && along.len() < MOST {
        along.push(station);
        // closer together where it is led down or away
        let profile = line.profile(station);
        let bends = profile.rise < 1.0 || profile.away > 0.0;
        station += if bends { step.min(1.0) } else { step };
    }
    along.push(line.to);
    let ring = |station: f64| {
        let (_, foot, out) = foot(station);
        let middle = foot + DVec3::Y * height(station);
        RAIL.map(|(depth, up)| middle + out * depth + DVec3::Y * up)
    };
    for two in along.windows(2) {
        let (before, after) = (ring(two[0]), ring(two[1]));
        let v = [two[0] / BARRIER_TILE, two[1] / BARRIER_TILE];
        for part in 0..RAIL.len() - 1 {
            let points = [before[part], before[part + 1], after[part + 1], after[part]];
            let u = [part, part + 1].map(|part| part as f64 / (RAIL.len() - 1) as f64);
            let uvs = [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]];
            let out = (points[1] - points[0]).cross(points[3] - points[0]);
            // it is seen from both sides
            maker.plate(&cover, true, points, uvs, out);
            maker.plate(&cover, true, points, uvs, -out);
        }
    }
    let spans = ((line.to - line.from) / POST_SPACING)
        .round()
        .clamp(1.0, 10_000.0) as usize;
    for span in 0..=spans {
        if span == 0 && !line.posted[0] || span == spans && !line.posted[1] {
            continue;
        }
        let station = line.from + (line.to - line.from) * span as f64 / spans as f64;
        if line.profile(station).rise < 0.25 {
            continue;
        }
        let (frame, foot, out) = foot(station);
        let along = frame.tangent.with_y(0.0).normalize_or(DVec3::Z);
        let middle = height(station);
        let post = Block {
            centre: foot + out * (RAIL_DEPTH + POST_GAP + 0.5 * POST_WIDTH) - DVec3::Y * POST_DEPTH,
            half: [along * (0.5 * POST_LENGTH), out * (0.5 * POST_WIDTH)],
            height: POST_DEPTH + middle + 0.5 * RAIL_HEIGHT,
        };
        let spacer = Block {
            centre: foot + out * (RAIL_DEPTH + 0.5 * POST_GAP) + DVec3::Y * (middle - 0.5 * SPACER_HEIGHT),
            half: [along * (0.4 * POST_LENGTH), out * (0.5 * POST_GAP)],
            height: SPACER_HEIGHT,
        };
        for block in [post, spacer] {
            block.put(&mut maker, &cover);
        }
    }
    maker.meshes
}

/// An upright box on the middle of its bottom.
struct Block {
    centre: DVec3,
    half: [DVec3; 2],
    height: f64,
}

impl Block {
    fn put(&self, maker: &mut Maker, cover: &Cover) {
        let [a, b] = self.half;
        let base = [-a - b, a - b, a + b, -a + b].map(|way| self.centre + way);
        let rise = DVec3::Y * self.height;
        let tall = self.height / BARRIER_TILE;
        for side in 0..4 {
            let next = (side + 1) % 4;
            let points = [base[side], base[next], base[next] + rise, base[side] + rise];
            let out = 0.5 * (base[side] + base[next]) - self.centre;
            maker.plate(
                cover,
                true,
                points,
                [[0.0, 0.0], [0.1, 0.0], [0.1, tall], [0.0, tall]],
                out,
            );
        }
        let lid = base.map(|point| point + rise);
        maker.plate(
            cover,
            true,
            lid,
            [[0.0, 0.0], [0.1, 0.0], [0.1, 0.1], [0.0, 0.1]],
            DVec3::Y,
        );
    }
}

fn flat(direction: DVec2) -> DVec3 {
    DVec3::new(direction.x, 0.0, direction.y)
}

/// To the left of a direction on the plan.
fn left_of(direction: DVec2) -> DVec2 {
    DVec2::new(direction.y, -direction.x)
}

/// The arm whose road goes through a junction: that of the straightest way, one with the right of way first, else the widest.
fn main_arm(junction: &JunctionDefinition) -> usize {
    let arms = &junction.arms;
    let mut best: Option<(f64, usize)> = None;
    for first in 0..arms.len() {
        for second in first + 1..arms.len() {
            let straight = -arms[first].direction.dot(arms[second].direction);
            if straight < 0.5 {
                continue;
            }
            let main = [first, second]
                .iter()
                .all(|arm| arms[*arm].priority == RightOfWay::Main);
            let score = straight + f64::from(u8::from(main));
            if best.is_none_or(|(known, _)| score > known) {
                best = Some((score, first));
            }
        }
    }
    let widest = (1..arms.len()).fold(0, |best, arm| {
        if junction.arm_width(arm) > junction.arm_width(best) {
            arm
        } else {
            best
        }
    });
    best.map_or(widest, |(_, arm)| arm)
}

impl Roads {
    /// What is seen of a piece of a road with its bridges and its barriers, against an origin.
    pub fn road_shape(&self, road: usize, ratio: Ratio<'_>, origin: DVec3) -> Vec<RoadMesh> {
        let Some(own) = self.roads.get(road) else {
            return Vec::new();
        };
        let bays = self.bays(road);
        let mut meshes = shape_with(&own.definition, &bays, ratio, origin);
        meshes.extend(self.bridge_shapes(road, &bays, origin));
        for line in self.barriers(road) {
            meshes.extend(barrier_shape(&own.definition, &line, origin));
        }
        meshes
    }

    /// What is seen of a junction, against an origin. One of two roads is a stretch where a road changes its lanes.
    pub fn junction_shape(&self, junction: usize, ratio: Ratio<'_>, origin: DVec3) -> Vec<RoadMesh> {
        let Some(own) = self.junctions.get(junction).map(|own| &own.definition) else {
            return Vec::new();
        };
        if let Some(road) = own.as_road() {
            return road_shape(&road, ratio, origin);
        }
        let mut maker = Maker {
            origin,
            meshes: Vec::new(),
        };
        if own.arms.len() >= 3 {
            self.junction_surface(&mut maker, own, ratio);
            corners(&mut maker, own, ratio);
            junction_markings(&mut maker, own);
        }
        maker.meshes
    }

    fn junction_surface(&self, maker: &mut Maker, own: &JunctionDefinition, ratio: Ratio<'_>) {
        let points = own.outline();
        if !usable(&own.surface) || points.len() < 3 {
            return;
        }
        let texture = f64::from(own.texture_length).max(0.01);
        let tile = (f64::from(ratio(&own.surface)) * texture).max(0.01);
        // the picture goes on from the road of the main arm, where that lays it in the same way
        let arm = &own.arms[main_arm(own)];
        let (mut along, mut station) = (-arm.direction, 0.0);
        for road in &self.roads {
            let road = &road.definition;
            let same = road.texture_angle.is_none()
                && road.texture_length == own.texture_length
                && road.surface == own.surface;
            if road.axis.end.distance(arm.position) <= REACH {
                station = if same { road.length() } else { 0.0 };
                break;
            }
            if road.axis.start.distance(arm.position) <= REACH {
                along = if same { arm.direction } else { along };
                break;
            }
        }
        let across = left_of(along);
        let vertex = |point: DVec3, normal: DVec3| {
            let offset = DVec2::new(point.x - arm.position.x, point.z - arm.position.z);
            let uv = DVec2::new(
                0.5 + offset.dot(across) / tile,
                (station + offset.dot(along)) / texture,
            );
            (point, normal.as_vec3(), uv.as_vec2())
        };
        let cover = Cover::Material(own.surface.clone());
        for (index, current) in points.iter().enumerate() {
            let next = points[(index + 1) % points.len()];
            let normal = (*current - own.centre).cross(next - own.centre);
            if normal.length_squared() < 1e-12 {
                continue;
            }
            let normal = normal.normalize() * normal.y.signum();
            let corners = [own.centre, *current, next, next].map(|point| vertex(point, normal));
            maker.quad(&cover, false, corners, DVec3::Y);
        }
        if let Some(angle) = own.texture_angle {
            let origin = maker.origin;
            flatten(maker.mesh(&cover, false), 0, origin, tile, texture, angle.into());
        }
    }
}

/// The corners between the roads of a junction: the arm each starts at, the next one, and the points of the edge.
fn edges(own: &JunctionDefinition) -> Vec<(usize, usize, Vec<DVec3>)> {
    let points = own.outline();
    let count = own.arms.len();
    let each = points.len() / count.max(1);
    let heading = |arm: usize| rsz_core::math::atan2(own.arms[arm].direction.x, own.arms[arm].direction.y);
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by(|a, b| heading(*a).total_cmp(&heading(*b)));
    (0..count)
        .map(|index| {
            // each arm has its right and its left end, then the points of the corner up to the right end of the next one
            let mut corner: Vec<DVec3> = points[index * each + 1..(index + 1) * each].to_vec();
            corner.push(points[(index + 1) % count * each]);
            (order[index], order[(index + 1) % count], corner)
        })
        .collect()
}

fn corners(maker: &mut Maker, own: &JunctionDefinition, ratio: Ratio<'_>) {
    let texture = f64::from(own.texture_length).max(0.01);
    for (arm, next, points) in edges(own) {
        let edge = Edge {
            side: &own.side,
            kerb: Some(own.kerb_material.as_str()).filter(|material| own.kerbs && usable(material)),
            kerb_width: own.kerb_width.into(),
            height: own.kerb_height.into(),
            slope: own.slope,
            bank: own.arms[arm].bank,
            bank_material: &own.bank_material,
            length: texture,
        };
        // at the ends it is the way across the roads, so that what lines the corner meets what they have along their edges
        let mut outwards: Vec<DVec3> = vec![DVec3::ZERO; points.len()];
        for point in 0..points.len() {
            outwards[point] = if point == 0 {
                flat(left_of(own.arms[arm].direction))
            } else if point + 1 == points.len() {
                -flat(left_of(own.arms[next].direction))
            } else {
                let along = points[point + 1] - points[point - 1];
                let along = DVec2::new(along.x, along.z).normalize_or_zero();
                if along == DVec2::ZERO {
                    outwards[point - 1]
                } else {
                    -flat(left_of(along))
                }
            };
        }
        let total: f64 = points.windows(2).map(|two| two[0].distance(two[1])).sum();
        for lining in edge.linings(ratio).0 {
            let cover = Cover::Material(lining.material);
            let mut station = 0.0;
            for point in 0..points.len() - 1 {
                let length = points[point].distance(points[point + 1]);
                let share = |along: f64| if total > 0.0 { along / total } else { 0.0 };
                let at = |corner: usize, place: usize, share: f64| {
                    let (a, b) = (lining.corners[0][corner], lining.corners[1][corner]);
                    points[place]
                        + outwards[place] * mix(a.aside, b.aside, share)
                        + DVec3::Y * mix(a.height, b.height, share)
                };
                let (start, end) = (share(station), share(station + length));
                for band in 0..lining.corners[0].len().saturating_sub(1) {
                    let quad = [
                        at(band, point, start),
                        at(band + 1, point, start),
                        at(band + 1, point + 1, end),
                        at(band, point + 1, end),
                    ];
                    let u = [band, band + 1].map(|corner| lining.corners[0][corner].texture);
                    let v = [station / texture, (station + length) / texture];
                    let out = (points[point + 1] - points[point]).cross(quad[0] - quad[1]);
                    let uvs = [[u[0], v[0]], [u[1], v[0]], [u[1], v[1]], [u[0], v[1]]];
                    maker.plate(&cover, false, quad, uvs, out);
                }
                station += length;
            }
        }
    }
}

const SQUARE: [[f64; 2]; 4] = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];

fn junction_markings(maker: &mut Maker, own: &JunctionDefinition) {
    let Some(cover) = paint(own.markings) else { return };
    let lift = DVec3::Y * LIFT;
    for (index, arm) in own.arms.iter().enumerate() {
        let (across, inwards) = (flat(left_of(arm.direction)), -flat(arm.direction));
        let half = 0.5 * own.arm_width(index);
        let mut stripe = |from: f64, to: f64, near: f64, far: f64| {
            let at = |aside: f64, along: f64| arm.position + across * aside + inwards * along + lift;
            let points = [at(from, near), at(to, near), at(to, far), at(from, far)];
            maker.plate(&cover, false, points, SQUARE, DVec3::Y);
        };
        if arm.stop_line && arm.incoming > 0 {
            let lanes = f64::from(arm.incoming) * f64::from(arm.width);
            stripe(
                half - lanes + 0.5 * LINE,
                half - INSET - LINE,
                STOP_INSET,
                STOP_INSET + STRIPE,
            );
        }
        if arm.crosswalk > 0.0 {
            // stripes the way the road goes, side by side across it, past the place for a stop line
            let reach = half - INSET;
            let count = ((2.0 * reach + STRIPE) / (2.0 * STRIPE))
                .floor()
                .clamp(1.0, 200.0);
            let first = -0.5 * (count * 2.0 - 1.0) * STRIPE;
            for number in 0..count as usize {
                let from = first + number as f64 * 2.0 * STRIPE;
                stripe(
                    from,
                    from + STRIPE,
                    CROSSWALK_INSET,
                    CROSSWALK_INSET + f64::from(arm.crosswalk),
                );
            }
        }
    }
    for (_, _, points) in edges(own) {
        for two in points.windows(2) {
            // the line keeps its distance from the edge, on the side of the middle
            let inwards = [two[0], two[1]].map(|point| (own.centre - point).with_y(0.0).normalize_or_zero());
            let at = |end: usize, by: f64| two[end] + inwards[end] * by + lift;
            let quad = [
                at(0, INSET + LINE),
                at(0, INSET),
                at(1, INSET),
                at(1, INSET + LINE),
            ];
            maker.plate(&cover, false, quad, SQUARE, DVec3::Y);
        }
    }
}

/// The stop lines before level crossings, against an origin.
pub fn stop_lines(lines: &[StopLine], origin: DVec3) -> Vec<RoadMesh> {
    let mut maker = Maker {
        origin,
        meshes: Vec::new(),
    };
    for line in lines {
        let along = line.direction.with_y(0.0).normalize_or(DVec3::Z);
        let across = DVec3::new(along.z, 0.0, -along.x) * (0.5 * f64::from(line.width) - 0.1).max(0.1);
        let (near, far) = (
            line.position + DVec3::Y * LIFT,
            line.position + along * STRIPE + DVec3::Y * LIFT,
        );
        let points = [near + across, near - across, far - across, far + across];
        maker.plate(&Cover::Colour([0.92; 3]), false, points, SQUARE, DVec3::Y);
    }
    maker.meshes
}

/// A pedestrian crossing painted on a road which goes `along` there and is twice `half` wide, `length` metres of it, against an origin.
pub fn crosswalk(at: DVec3, along: DVec3, half: f64, length: f64, origin: DVec3) -> Vec<RoadMesh> {
    let mut maker = Maker {
        origin,
        meshes: Vec::new(),
    };
    let along = along.with_y(0.0).normalize_or(DVec3::Z);
    let across = DVec3::new(along.z, 0.0, -along.x);
    let reach = (half - INSET).clamp(0.0, 100.0);
    let count = ((2.0 * reach + STRIPE) / (2.0 * STRIPE)).floor().max(1.0);
    let first = -0.5 * (count * 2.0 - 1.0) * STRIPE;
    for number in 0..count as usize {
        let from = first + number as f64 * 2.0 * STRIPE;
        let point =
            |aside: f64, way: f64| at + across * aside + along * (way * 0.5 * length) + DVec3::Y * LIFT;
        let points = [
            point(from, -1.0),
            point(from + STRIPE, -1.0),
            point(from + STRIPE, 1.0),
            point(from, 1.0),
        ];
        maker.plate(&Cover::Colour([0.92; 3]), false, points, SQUARE, DVec3::Y);
    }
    maker.meshes
}

#[cfg(test)]
mod tests {
    use rsz_scenery::Stretch;

    use super::super::definition::{Lane, LaneChange, Median};
    use super::super::junction::Arm;
    use super::*;

    fn straight(length: f64) -> RoadDefinition {
        let mut road = RoadDefinition {
            axis: Stretch {
                start: DVec3::ZERO,
                end: DVec3::new(0.0, 0.0, length),
                ..Stretch::default()
            },
            surface: "asphalt".into(),
            lanes: vec![
                Lane {
                    width: 3.5,
                    velocity: -1.0
                };
                2
            ],
            changes: vec![LaneChange::BOTH],
            ..RoadDefinition::default()
        };
        road.normalize();
        road
    }

    /// The area of what has a cover, seen from above.
    fn area(meshes: &[RoadMesh], cover: &Cover) -> f64 {
        let own = meshes.iter().filter(|mesh| mesh.cover == *cover);
        own.flat_map(|mesh| {
            mesh.indices.as_chunks::<3>().0.iter().map(|three| {
                let [a, b, c] = three.map(|corner| mesh.vertices[corner as usize].position.as_dvec3());
                0.5 * (b - a).cross(c - a).y
            })
        })
        .sum()
    }

    fn material(name: &str) -> Cover {
        Cover::Material(name.into())
    }

    const WHITE: Cover = Cover::Colour([0.92; 3]);

    #[test]
    fn a_plain_road_has_its_surface_and_its_lines() {
        let meshes = road_shape(&straight(120.0), &|_| 1.0, DVec3::ZERO);
        assert!((area(&meshes, &material("asphalt")) - 840.0).abs() < 1e-3);
        // two lines along the edges, and a third of the one in the middle
        let painted = area(&meshes, &WHITE);
        assert!(
            (painted - 120.0 * 0.12 * (2.0 + 1.0 / 3.0)).abs() < 0.01,
            "{painted}"
        );
        let highest = meshes.iter().flat_map(|mesh| &mesh.vertices);
        assert!(
            highest
                .map(|vertex| vertex.position.y)
                .all(|y| (0.0..0.021).contains(&y))
        );
    }

    #[test]
    fn sidewalks_stand_on_kerbs_and_shoulders_have_banks() {
        let mut road = straight(50.0);
        road.kerbs = [true, false];
        road.kerb_material = "stone".into();
        road.sides = [
            Side {
                kind: SideKind::Sidewalk,
                width: 2.0,
                material: "slabs".into(),
            },
            Side {
                kind: SideKind::Shoulder,
                width: 1.0,
                material: "gravel".into(),
            },
        ];
        let meshes = road_shape(&road, &|_| 1.0, DVec3::ZERO);
        assert!((area(&meshes, &material("slabs")) - 100.0).abs() < 1e-3);
        assert!((area(&meshes, &material("stone")) - 50.0 * 0.15).abs() < 1e-3);
        // the shoulder of 1 m and its bank of 1 m
        assert!((area(&meshes, &material("gravel")) - 100.0).abs() < 1e-3);
        let gravel = meshes.iter().find(|mesh| mesh.cover == material("gravel"));
        let lowest = gravel
            .expect("it is there")
            .vertices
            .iter()
            .map(|vertex| vertex.position.y);
        assert!((lowest.fold(0.0, f32::min) + 0.4).abs() < 1e-6);
        // the left of who goes along +z is +x
        let slabs = meshes
            .iter()
            .find(|mesh| mesh.cover == material("slabs"))
            .expect("it is there");
        assert!(slabs.vertices.iter().all(|vertex| vertex.position.x > 3.6));
    }

    #[test]
    fn an_island_keeps_the_directions_apart() {
        let mut road = straight(60.0);
        road.median = Median {
            kind: MedianKind::Island,
            width: [2.0; 2],
            material: "grass".into(),
            round: [2.0, 0.0],
        };
        road.changes = vec![LaneChange::NONE];
        let meshes = road_shape(&road, &|_| 1.0, DVec3::ZERO);
        // the surface goes on under it
        assert!((area(&meshes, &material("asphalt")) - 9.0 * 60.0).abs() < 1e-3);
        let green = area(&meshes, &material("grass"));
        assert!(green > 116.0 && green < 120.0, "{green}");
    }

    fn hatched(rough: f32) -> Vec<RoadMesh> {
        let mut road = straight(60.0);
        road.median = Median {
            kind: MedianKind::Painted,
            width: [4.0; 2],
            ..Median::default()
        };
        road.changes = vec![LaneChange::NONE];
        (road.rough, road.rough_wave) = (rough, 6.0);
        road_shape(&road, &|_| 1.0, DVec3::ZERO)
    }

    #[test]
    fn the_stripes_of_a_painted_median_follow_an_uneven_road() {
        let meshes = hatched(0.15);
        let mut count = 0;
        for mesh in meshes.iter().filter(|mesh| mesh.cover == WHITE) {
            for three in mesh.indices.as_chunks::<3>().0 {
                let corners = three.map(|corner| mesh.vertices[corner as usize].position.as_dvec3());
                let middle = (corners[0] + corners[1] + corners[2]) / 3.0;
                let ground = rough_lift(middle, 0.15, 6.0);
                // as the surface, which has pieces as short, it neither sinks into the waves nor floats
                assert!((middle.y - LIFT - ground).abs() < 0.012, "{middle} over {ground}");
                count += usize::from(middle.x.abs() < 1.7);
            }
        }
        assert!(count > 20 * 2 * 4, "{count}");
    }

    #[test]
    fn an_even_painted_median_costs_what_it_did() {
        let meshes = hatched(0.0);
        let white = meshes.iter().find(|mesh| mesh.cover == WHITE).expect("the paint");
        // twenty stripes from one edge line to the other
        let within = |corner: &&u32| white.vertices[**corner as usize].position.x.abs() < 1.7;
        assert_eq!(white.indices.iter().filter(within).count(), 20 * 6);
    }

    #[test]
    fn a_crossing_for_people_has_stripes_along_the_road() {
        let meshes = crosswalk(DVec3::new(0.0, 1.0, 0.0), DVec3::X, 3.5, 4.0, DVec3::ZERO);
        // seven stripes of half a metre over the 6.7 m between the lines at the edges
        assert!((area(&meshes, &WHITE) - 7.0 * 0.5 * 4.0).abs() < 1e-3);
        assert!(crosswalk(DVec3::ZERO, DVec3::ZERO, -1.0, 4.0, DVec3::ZERO).len() == 1);
    }

    #[test]
    fn a_crossroads_is_closed_and_has_its_paint() {
        let arm = |x: f64, z: f64| Arm {
            position: DVec3::new(x * 10.0, 0.0, z * 10.0),
            direction: DVec2::new(x, z),
            stop_line: true,
            crosswalk: 3.0,
            ..Arm::default()
        };
        let own = JunctionDefinition {
            surface: "asphalt".into(),
            arms: vec![arm(0.0, 1.0), arm(1.0, 0.0), arm(0.0, -1.0), arm(-1.0, 0.0)],
            kerbs: true,
            kerb_material: "stone".into(),
            ..JunctionDefinition::default()
        };
        let mut maker = Maker {
            origin: DVec3::ZERO,
            meshes: Vec::new(),
        };
        Roads::default().junction_surface(&mut maker, &own, &|_| 1.0);
        corners(&mut maker, &own, &|_| 1.0);
        junction_markings(&mut maker, &own);
        let surface = area(&maker.meshes, &material("asphalt"));
        // more than the cross of the two roads, less than the square
        assert!(surface > 2.0 * 20.0 * 7.0 - 49.0 && surface < 400.0, "{surface}");
        assert!(area(&maker.meshes, &material("stone")) > 1.0);
        // seven stripes of 3 m on each arm, and more
        assert!(area(&maker.meshes, &WHITE) > 4.0 * 6.0 * 0.5 * 3.0);
        for mesh in &maker.meshes {
            assert!(
                mesh.indices
                    .iter()
                    .all(|index| (*index as usize) < mesh.vertices.len())
            );
            assert!(mesh.vertices.iter().all(|vertex| vertex.position.is_finite()));
        }
    }
}
