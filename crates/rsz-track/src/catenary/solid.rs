// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_network.cpp, world/catenary_span.cpp
//! Shapes made in code: tubes, prisms, plates and discs, and what they look like.

use rsz_core::glam::{DVec2, DVec3, Vec2};
use rsz_core::math;

use super::types::Metal;
use crate::mesh::Vertex;

/// How worn the wires are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Wear {
    /// New.
    #[default]
    New,
    /// Used for some time.
    Worn,
    /// Black with soot.
    Black,
    /// Green or grey with age.
    Tarnished,
}

impl Wear {
    /// Of the state a chain says: bit 0 tarnished, bit 1 worn, bit 2 black.
    pub fn of(state: i32) -> Self {
        match state {
            state if state & 1 != 0 => Self::Tarnished,
            state if state & 4 != 0 => Self::Black,
            state if state & 2 != 0 => Self::Worn,
            _ => Self::New,
        }
    }
}

/// How a steel rope has aged. A new one is [`Material::SteelRope`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RopeAge {
    /// Grey and matt.
    Used,
    /// Dark, with rust on it.
    Old,
    /// Rusted through.
    Extreme,
}

/// How the paint of a number plate shines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Gloss {
    /// New.
    New,
    /// Painted again on an old pole.
    Repainted,
    /// Matt.
    Matt,
}

/// What a wire or its clamps are made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Substance {
    /// Copper.
    Copper,
    /// Aluminium.
    Aluminium,
    /// Bronze.
    Bronze,
}

/// What a shape is made of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Material {
    /// A contact wire, a copper rope or its clamps.
    Wire(Substance, Wear),
    /// The clamps on them.
    Fitting(Substance, Wear),
    /// A steel rope.
    SteelRope,
    /// A steel rope which isn't new any more.
    AgedSteel(RopeAge),
    /// The yellow of a number plate.
    NumberPlate(Gloss),
    /// The black of its digits.
    NumberDigits(Gloss),
    /// Zinc-coated steel: tubes and small parts.
    Galvanised,
    /// The painted steel of poles and portals.
    PaintedSteel,
    /// Concrete.
    Concrete,
    /// Brown insulators of porcelain.
    Porcelain,
    /// Grey insulators of silicone.
    Silicone,
    /// The iron of the weights, grey, and yellow.
    Weight(bool),
    /// Something of a colour of its own, sRGB.
    Painted([u8; 3]),
    /// The glass of a lamp, which glows in that colour while it is lit.
    LampGlass([u8; 3]),
}

/// How a material looks: sRGB, and each of the rest from 0 to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    /// Its colour, sRGB from 0 to 1.
    pub color: [f32; 3],
    /// How metallic it is.
    pub metalness: f32,
    /// How smooth it is.
    pub gloss: f32,
    /// How much of what is around it reflects.
    pub reflection: f32,
}

const fn look(color: [f32; 3], metalness: f32, gloss: f32, reflection: f32) -> Look {
    Look {
        color,
        metalness,
        gloss,
        reflection,
    }
}

/// By the substance, the wear, and whether it is a clamp. Bronze ropes have clamps like copper ones.
const METALS: [[[Look; 4]; 2]; 3] = [
    [
        [
            look([0.89, 0.59, 0.50], 0.9, 0.65, 0.60),
            look([0.50, 0.30, 0.16], 0.8, 0.18, 0.15),
            look([0.11, 0.09, 0.08], 0.5, 0.08, 0.05),
            look([0.30, 0.52, 0.46], 0.3, 0.10, 0.10),
        ],
        [
            look([0.94, 0.66, 0.50], 0.85, 0.55, 0.50),
            look([0.52, 0.40, 0.20], 0.8, 0.15, 0.15),
            look([0.14, 0.12, 0.10], 0.5, 0.08, 0.05),
            look([0.36, 0.46, 0.38], 0.4, 0.10, 0.10),
        ],
    ],
    [
        [
            look([0.80, 0.81, 0.83], 0.9, 0.45, 0.30),
            look([0.55, 0.55, 0.56], 0.8, 0.25, 0.15),
            look([0.16, 0.16, 0.16], 0.6, 0.08, 0.05),
            look([0.30, 0.30, 0.31], 0.6, 0.15, 0.10),
        ],
        [
            look([0.70, 0.71, 0.73], 0.9, 0.35, 0.30),
            look([0.48, 0.48, 0.49], 0.8, 0.20, 0.15),
            look([0.18, 0.18, 0.18], 0.6, 0.08, 0.05),
            look([0.32, 0.32, 0.33], 0.6, 0.15, 0.10),
        ],
    ],
    [
        [
            look([0.88, 0.72, 0.38], 0.9, 0.65, 0.60),
            look([0.62, 0.41, 0.15], 0.8, 0.18, 0.15),
            look([0.13, 0.10, 0.06], 0.5, 0.08, 0.05),
            look([0.40, 0.44, 0.30], 0.3, 0.10, 0.10),
        ],
        [
            look([0.94, 0.66, 0.50], 0.85, 0.55, 0.50),
            look([0.52, 0.40, 0.20], 0.8, 0.15, 0.15),
            look([0.14, 0.12, 0.10], 0.5, 0.08, 0.05),
            look([0.36, 0.46, 0.38], 0.4, 0.10, 0.10),
        ],
    ],
];

impl Material {
    /// A rope of a type of line.
    pub fn rope(metal: Metal, wire: Substance, wear: Wear) -> Self {
        match metal {
            Metal::Copper => Self::Wire(wire, wear),
            Metal::Steel => Self::SteelRope,
            Metal::Bronze => Self::Wire(Substance::Bronze, wear),
        }
    }

    /// A steel rope with fittings of a texture. The ropes age with the fittings since #1050, they were always new before.
    pub fn steel_rope(fittings: &str) -> Self {
        const NET: &str = "siec_trakcyjna/siec";
        // another texture than one of the net is that of a pole or a portal, and the fittings are the usual new ones
        if !fittings.starts_with(NET) || fittings.len() == NET.len() {
            Self::SteelRope
        } else if fittings.contains("extreme") {
            Self::AgedSteel(RopeAge::Extreme)
        } else if fittings.contains("_old") {
            Self::AgedSteel(RopeAge::Old)
        } else if fittings.contains("_used") {
            Self::AgedSteel(RopeAge::Used)
        } else {
            Self::SteelRope
        }
    }

    /// How it looks.
    pub fn look(self) -> Look {
        let metal = |substance: Substance, wear: Wear, fitting: usize| {
            METALS[substance as usize][fitting][wear as usize]
        };
        match self {
            Self::Wire(substance, wear) => metal(substance, wear, 0),
            Self::Fitting(substance, wear) => metal(substance, wear, 1),
            Self::SteelRope => look([0.56, 0.57, 0.58], 0.8, 0.30, 0.20),
            Self::AgedSteel(RopeAge::Used) => look([0.46, 0.46, 0.45], 0.6, 0.18, 0.10),
            Self::AgedSteel(RopeAge::Old) => look([0.33, 0.30, 0.27], 0.35, 0.10, 0.04),
            Self::AgedSteel(RopeAge::Extreme) => look([0.34, 0.22, 0.14], 0.15, 0.06, 0.02),
            Self::NumberPlate(Gloss::New) => look([0.95, 0.78, 0.02], 0.0, 0.65, 0.10),
            Self::NumberPlate(Gloss::Repainted) => look([0.90, 0.74, 0.04], 0.0, 0.35, 0.05),
            Self::NumberPlate(Gloss::Matt) => look([0.86, 0.71, 0.06], 0.0, 0.12, 0.02),
            Self::NumberDigits(Gloss::New) => look([0.03; 3], 0.0, 0.65, 0.10),
            Self::NumberDigits(Gloss::Repainted) => look([0.04; 3], 0.0, 0.35, 0.05),
            Self::NumberDigits(Gloss::Matt) => look([0.05; 3], 0.0, 0.12, 0.02),
            Self::Galvanised => look([0.60, 0.61, 0.62], 0.7, 0.30, 0.20),
            Self::PaintedSteel => look([0.42, 0.45, 0.45], 0.1, 0.25, 0.10),
            Self::Concrete => look([0.62, 0.61, 0.58], 0.0, 0.08, 0.02),
            Self::Porcelain => look([0.32, 0.17, 0.10], 0.0, 0.75, 0.30),
            Self::Silicone => look([0.45, 0.47, 0.50], 0.0, 0.35, 0.08),
            Self::Weight(false) => look([0.38, 0.38, 0.37], 0.2, 0.15, 0.05),
            Self::Weight(true) => look([0.80, 0.66, 0.10], 0.0, 0.25, 0.06),
            Self::Painted(color) => look(color.map(|part| f32::from(part) / 255.0), 0.0, 0.20, 0.05),
            Self::LampGlass(_) => look([0.80, 0.80, 0.78], 0.0, 0.60, 0.20),
        }
    }
}

/// A shape of one material: triangles, counter-clockwise seen from outside.
#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    /// What it is made of.
    pub material: Material,
    /// The corners, against an origin.
    pub vertices: Vec<Vertex>,
    /// Three for each triangle.
    pub indices: Vec<u32>,
}

/// The most pieces a round shape is made of.
const MOST_SIDES: usize = 32;

/// Shapes being made, one for each material, against an origin.
#[derive(Clone, Debug, Default)]
pub struct Builder {
    origin: DVec3,
    shapes: Vec<Shape>,
}

/// The two directions across an axis, `v` upwards as far as it can be.
fn across(axis: DVec3) -> [DVec3; 2] {
    let reference = if axis.y.abs() < 0.9 { DVec3::Y } else { DVec3::X };
    let u = axis.cross(reference).normalize();
    [u, u.cross(axis)]
}

fn turn(side: usize, sides: usize) -> DVec2 {
    let angle = std::f64::consts::TAU * side as f64 / sides as f64;
    DVec2::new(math::cos(angle), math::sin(angle))
}

impl Builder {
    /// With places against an origin.
    pub fn new(origin: DVec3) -> Self {
        Self {
            origin,
            shapes: Vec::new(),
        }
    }

    /// What was made.
    pub fn finish(self) -> Vec<Shape> {
        self.shapes
    }

    /// Adds shapes which are made against the same origin.
    pub(super) fn add(&mut self, shapes: Vec<Shape>) {
        for other in shapes {
            let shape = self.shape(other.material);
            let first = shape.vertices.len() as u32;
            shape.vertices.extend(other.vertices);
            shape
                .indices
                .extend(other.indices.iter().map(|index| first + index));
        }
    }

    fn shape(&mut self, material: Material) -> &mut Shape {
        let index = self.shapes.iter().position(|shape| shape.material == material);
        let index = index.unwrap_or_else(|| {
            self.shapes.push(Shape {
                material,
                vertices: Vec::new(),
                indices: Vec::new(),
            });
            self.shapes.len() - 1
        });
        &mut self.shapes[index]
    }

    /// A flat triangle, its corners counter-clockwise seen from where the normal points to.
    pub(super) fn triangle(&mut self, material: Material, corners: [DVec3; 3], normal: DVec3) {
        self.face(material, corners.map(|corner| (corner, normal, Vec2::ZERO)));
    }

    /// Corners which go round counter-clockwise, with a normal each, as a fan.
    fn face(&mut self, material: Material, corners: impl IntoIterator<Item = (DVec3, DVec3, Vec2)>) {
        let origin = self.origin;
        let shape = self.shape(material);
        let first = shape.vertices.len() as u32;
        shape
            .vertices
            .extend(corners.into_iter().map(|(at, normal, uv)| Vertex {
                position: (at - origin).as_vec3(),
                normal: normal.as_vec3(),
                uv,
            }));
        for index in first + 2..shape.vertices.len() as u32 {
            shape.indices.extend([first, index - 1, index]);
        }
    }

    /// A tapering tube through two rings, its ends shut where told.
    pub fn frustum(
        &mut self,
        material: Material,
        ends: [DVec3; 2],
        radii: [f64; 2],
        sides: usize,
        shut: [bool; 2],
    ) {
        let run = ends[1] - ends[0];
        let length = run.length();
        if !(1e-6..1e9).contains(&length) {
            return;
        }
        let axis = run / length;
        let sides = sides.clamp(3, MOST_SIDES);
        let [u, v] = across(axis);
        // around the axis the right-hand way
        let ring = |side: usize| {
            let turn = turn(side, sides);
            u * turn.x - v * turn.y
        };
        let slope = axis * ((radii[0] - radii[1]) / length);
        let origin = self.origin;
        let shape = self.shape(material);
        let first = shape.vertices.len() as u32;
        for side in 0..=sides {
            let out = ring(side);
            let normal = (out + slope).normalize().as_vec3();
            for (end, at) in ends.iter().enumerate() {
                shape.vertices.push(Vertex {
                    position: (*at + out * radii[end] - origin).as_vec3(),
                    normal,
                    uv: Vec2::new(side as f32 / sides as f32, (length * end as f64) as f32),
                });
            }
        }
        for side in 0..sides as u32 {
            let at = first + 2 * side;
            // the ring goes round so that this side is seen from outside
            shape.indices.extend([at, at + 2, at + 1, at + 1, at + 2, at + 3]);
        }
        for end in 0..2 {
            if !shut[end] || radii[end] <= 0.0 {
                continue;
            }
            let normal = if end == 1 { axis } else { -axis };
            let corners = (0..sides).map(|side| {
                let side = if end == 1 { side } else { sides - 1 - side };
                (ends[end] + ring(side) * radii[end], normal, Vec2::ZERO)
            });
            let corners: Vec<_> = corners.collect();
            self.face(material, corners);
        }
    }

    /// A tube of one radius with shut ends.
    pub fn tube(&mut self, material: Material, from: DVec3, to: DVec3, radius: f64, sides: usize) {
        self.frustum(material, [from, to], [radius; 2], sides, [true; 2]);
    }

    /// A rope through points: its ends are shut, and at the points between, its pieces meet in one ring.
    pub fn rope(&mut self, material: Material, points: &[DVec3], radius: f64, sides: usize) {
        let mut line: Vec<DVec3> = Vec::with_capacity(points.len());
        for point in points {
            if line.last().is_none_or(|last| last.distance(*point) > 1e-4) {
                line.push(*point);
            }
        }
        let count = line.len();
        if count < 2 {
            return;
        }
        let sides = sides.clamp(3, MOST_SIDES);
        let ways: Vec<DVec3> = line.windows(2).map(|two| (two[1] - two[0]).normalize()).collect();
        let way = |index: usize| {
            let before = ways[index.saturating_sub(1)];
            let after = ways[index.min(count - 2)];
            (before + after).try_normalize().unwrap_or(after)
        };
        // the directions across are carried from ring to ring, so that the rope doesn't twist
        let mut u = across(way(0))[0];
        let mut length = 0.0;
        let origin = self.origin;
        let shape = self.shape(material);
        let first = shape.vertices.len() as u32;
        let mut frames = Vec::with_capacity(count);
        for (index, at) in line.iter().enumerate() {
            let axis = way(index);
            u = (u - axis * u.dot(axis))
                .try_normalize()
                .unwrap_or_else(|| across(axis)[0]);
            let v = axis.cross(u);
            frames.push([u, v]);
            if index > 0 {
                length += at.distance(line[index - 1]);
            }
            for side in 0..=sides {
                let turn = turn(side, sides);
                let out = u * turn.x + v * turn.y;
                shape.vertices.push(Vertex {
                    position: (*at + out * radius - origin).as_vec3(),
                    normal: out.as_vec3(),
                    uv: Vec2::new(side as f32 / sides as f32, length as f32),
                });
            }
        }
        let step = sides as u32 + 1;
        for ring in 0..count as u32 - 1 {
            for side in 0..sides as u32 {
                let at = first + ring * step + side;
                shape
                    .indices
                    .extend([at, at + 1, at + step, at + step, at + 1, at + step + 1]);
            }
        }
        for end in 0..2 {
            let index = if end == 0 { 0 } else { count - 1 };
            let [u, v] = frames[index];
            let normal = if end == 0 { -u.cross(v) } else { u.cross(v) };
            let corners = (0..sides).map(|side| {
                let turn = turn(if end == 1 { side } else { sides - 1 - side }, sides);
                (
                    line[index] + (u * turn.x + v * turn.y) * radius,
                    normal,
                    Vec2::ZERO,
                )
            });
            let corners: Vec<_> = corners.collect();
            self.face(material, corners);
        }
    }

    /// A block about a middle, with half its size along each of three axes, which are square to each other.
    pub fn block(&mut self, material: Material, middle: DVec3, half: [DVec3; 3]) {
        let [a, b, mut c] = half;
        if a.cross(b).dot(c) < 0.0 {
            c = -c;
        }
        for (out, side, up) in [(a, b, c), (b, c, a), (c, a, b)] {
            for sign in [1.0, -1.0] {
                let side = side * sign;
                let centre = middle + out * sign;
                let normal = (out * sign).normalize_or_zero();
                let corners = [-side - up, side - up, side + up, -side + up].map(|corner| centre + corner);
                let uv = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
                let corners = corners.into_iter().zip(uv).map(|(at, uv)| (at, normal, uv));
                self.face(material, corners);
            }
        }
    }

    /// A block along a level direction: its length, width and height.
    pub fn level_block(&mut self, material: Material, middle: DVec3, along: DVec3, size: [f64; 3]) {
        let side = DVec3::Y.cross(along);
        let half = [
            along * (0.5 * size[0]),
            DVec3::Y * (0.5 * size[2]),
            side * (0.5 * size[1]),
        ];
        self.block(material, middle, half);
    }

    /// A bar of a square section between two places.
    pub fn bar(&mut self, material: Material, from: DVec3, to: DVec3, width: f64) {
        let Some(axis) = (to - from).try_normalize() else {
            return;
        };
        let [u, v] = across(axis);
        let half = 0.5 * width;
        self.block(
            material,
            0.5 * (from + to),
            [u * half, v * half, 0.5 * (to - from)],
        );
    }

    /// A tapering post of a rectangular section: its foot and top, and half its size along two level directions at each.
    pub fn post(&mut self, material: Material, ends: [DVec3; 2], half: [[DVec3; 2]; 2]) {
        let ring = |end: usize| {
            let [a, b] = half[end];
            [-a - b, a - b, a + b, -a + b].map(|corner| ends[end] + corner)
        };
        let (low, high) = (ring(0), ring(1));
        // which way round the corners go depends on the directions
        let turned = half[0][0].cross(half[0][1]).dot(ends[1] - ends[0]) < 0.0;
        for side in 0..4 {
            let next = (side + 1) % 4;
            let mut corners = [low[side], low[next], high[next], high[side]];
            if turned {
                corners.reverse();
            }
            let normal = (corners[1] - corners[0])
                .cross(corners[2] - corners[0])
                .normalize_or_zero();
            let uv = [Vec2::ZERO, Vec2::X, Vec2::ONE, Vec2::Y];
            self.face(
                material,
                corners.into_iter().zip(uv).map(|(at, uv)| (at, normal, uv)),
            );
        }
        let mut top = high;
        if turned {
            top.reverse();
        }
        let normal = (ends[1] - ends[0]).normalize_or_zero();
        self.face(material, top.map(|at| (at, normal, Vec2::ZERO)));
    }

    /// An insulator between two places: a rod with sheds.
    pub fn insulator(
        &mut self,
        material: Material,
        from: DVec3,
        to: DVec3,
        radius: f64,
        sheds: usize,
        sides: usize,
    ) {
        let length = from.distance(to);
        if length < 0.02 {
            return;
        }
        let axis = (to - from) / length;
        let cap = (0.12 * length).min(0.05);
        self.tube(
            Material::Galvanised,
            from,
            from + axis * cap,
            0.45 * radius,
            sides,
        );
        self.tube(Material::Galvanised, to - axis * cap, to, 0.45 * radius, sides);
        self.frustum(
            material,
            [from + axis * cap, to - axis * cap],
            [0.4 * radius; 2],
            sides,
            [false; 2],
        );
        let step = (length - 2.0 * cap) / sheds.max(1) as f64;
        for shed in 0..sheds {
            let at = from + axis * (cap + (shed as f64 + 0.25) * step);
            let ends = [at, at + axis * (0.35 * step)];
            self.frustum(material, ends, [radius, 0.55 * radius], sides, [true, true]);
        }
    }
}

/// An edge of the section of a contact wire: across and up, metres, and whether it is a part of the circle.
type Edge = ([DVec2; 2], bool);

/// The section of a contact wire with the grooves its clamps hold it by, worn flat from below by so many metres. The edges go round
/// counter-clockwise.
pub fn contact_section(diameter: f64, wear: f64) -> Vec<Edge> {
    let radius = 0.5 * diameter;
    let scale = diameter / 0.012;
    let neck = DVec2::new(0.5 * (0.0087 - 0.0025), 0.00138) * scale;
    let head_x = 0.5 * 0.0087 * scale;
    let head = DVec2::new(head_x, (radius * radius - head_x * head_x).max(0.0).sqrt());
    // the lower side of the groove goes out and down at 27 degrees until it meets the circle
    let angle = 27.0_f64.to_radians();
    let way = DVec2::new(math::cos(angle), -math::sin(angle));
    let b = neck.dot(way);
    let t = -b
        + (b * b - (neck.length_squared() - radius * radius))
            .max(0.0)
            .sqrt();
    let meet = neck + way * t;
    let bottom = -radius + wear.clamp(0.0, 0.4 * diameter);
    let worn = (radius * radius - bottom * bottom).max(0.0).sqrt();
    let angle_of = |at: DVec2| math::atan2(at.y, at.x);
    let mut points: Vec<(DVec2, bool)> = Vec::new();
    let mut arc = |from: f64, to: f64, steps: u32| {
        for step in 0..steps {
            let angle = from + (to - from) * f64::from(step) / f64::from(steps);
            points.push((DVec2::new(math::cos(angle), math::sin(angle)) * radius, true));
        }
    };
    arc(math::atan2(bottom, worn), angle_of(meet), 3);
    let quarter = std::f64::consts::FRAC_PI_2;
    points.extend([(meet, false), (neck, false)]);
    let mut arc = |from: f64, to: f64, steps: u32| {
        for step in 0..steps {
            let angle = from + (to - from) * f64::from(step) / f64::from(steps);
            points.push((DVec2::new(math::cos(angle), math::sin(angle)) * radius, true));
        }
    };
    arc(angle_of(head), quarter, 2);
    points.push((DVec2::new(0.0, radius), true));
    let mut edges: Vec<Edge> = Vec::new();
    if worn > 1e-6 && bottom > -radius + 1e-6 {
        edges.push(([DVec2::new(-worn, bottom), DVec2::new(worn, bottom)], false));
    }
    let right: Vec<Edge> = points
        .windows(2)
        .map(|two| ([two[0].0, two[1].0], two[0].1))
        .collect();
    edges.extend(&right);
    let mirrored = |at: DVec2| DVec2::new(-at.x, at.y);
    edges.extend(
        right
            .iter()
            .rev()
            .map(|(ends, round)| ([mirrored(ends[1]), mirrored(ends[0])], *round)),
    );
    edges
}

impl Builder {
    /// A contact wire with its grooves, level across.
    pub fn grooved(&mut self, material: Material, from: DVec3, to: DVec3, section: &[Edge]) {
        let Some(axis) = (to - from).try_normalize() else {
            return;
        };
        let Some(v) = (DVec3::Y - axis * axis.y).try_normalize() else {
            return;
        };
        let u = v.cross(axis);
        let place = |at: DVec2| u * at.x + v * at.y;
        for (ends, round) in section {
            let [a, b] = ends.map(place);
            let normals = if *round {
                [a.normalize_or_zero(), b.normalize_or_zero()]
            } else {
                let run = ends[1] - ends[0];
                [(u * run.y - v * run.x).normalize_or_zero(); 2]
            };
            let corners = [
                (from + a, normals[0], Vec2::ZERO),
                (from + b, normals[1], Vec2::X),
                (to + b, normals[1], Vec2::ONE),
                (to + a, normals[0], Vec2::Y),
            ];
            self.face(material, corners);
        }
    }
}
