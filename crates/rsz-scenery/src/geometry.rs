// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/scenenode.cpp
//! Terrain and other shapes written into the scenery: `node ... triangles`, `lines` and their kinds.
//!
//! A large scenery has tens of millions of triangles, most in nodes of their own. They are put together by their
//! surface and by squares of the plane, and handed over in chunks a graphics card can take as they are.

use std::collections::HashMap;
use std::sync::Arc;

use rsz_core::glam::{DVec3, Vec3};
use rsz_text::{Case, Location};
use serde::{Deserialize, Serialize};

use crate::divide::{Divider, Placed};
use crate::input::{Input, some_name};
use crate::place::Place;
use crate::{Name, Node};

mod template;

pub use template::TemplateShape;
pub(crate) use template::read_template_shape;

/// The side of the squares the shapes are put together by, metres.
pub const CELL: f64 = 1000.0;
/// The most vertices of a chunk, so that indices of 16 bits can be made for it.
pub const MOST_VERTICES: usize = 65_532;
/// The largest chunks are handed over when all that wait hold so many vertices, about 60 MB, until half of that waits.
const MOST_WAITING: usize = 2_000_000;
/// The farthest coordinate, metres. What is farther comes from a broken number and can't be drawn.
const FARTHEST: f64 = 1.0e7;
/// The widest line, pixels: about a post of a signal from a metre away.
pub(crate) const WIDEST_LINE: f32 = 30.0;
/// A normal shorter than this, squared, isn't given.
const NO_NORMAL: f32 = 1e-12;

/// A corner of a triangle, relative to the origin of its chunk.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    /// Metres.
    pub position: [f32; 3],
    /// As written, not always of length 1. Those which are missing are made from the triangle.
    pub normal: [f32; 3],
    /// The place in the texture.
    pub uv: [f32; 2],
}

/// How a shape is seen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Surface {
    /// The material or the texture, in lower case. The original draws one with `@` in its name as translucent.
    pub material: Option<Name>,
    /// 0 to 1.
    pub ambient: [f32; 3],
    /// 0 to 1.
    pub diffuse: [f32; 3],
    /// 0 to 1.
    pub specular: [f32; 3],
    /// Metres: it isn't drawn nearer than that.
    pub range_min: f32,
    /// Metres: it isn't drawn farther than that.
    pub range_max: Option<f32>,
}

impl Default for Surface {
    fn default() -> Self {
        Self {
            material: None,
            ambient: [0.2; 3],
            diffuse: [0.8; 3],
            specular: [0.0; 3],
            range_min: 0.0,
            range_max: None,
        }
    }
}

/// How lines are seen.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineLook {
    /// 0 to 1.
    pub colour: [f32; 3],
    /// Pixels.
    pub width: f32,
    /// Metres: they aren't drawn nearer than that.
    pub range_min: f32,
    /// Metres: they aren't drawn farther than that.
    pub range_max: Option<f32>,
}

/// Triangles of one surface which are near each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Triangles {
    /// How they are seen.
    pub surface: Surface,
    /// What the vertices are relative to, in the world: the middle of a square, at height 0.
    pub origin: DVec3,
    /// Three for each triangle, counterclockwise as seen from the front.
    pub vertices: Vec<Vertex>,
    /// Where the first of them is written.
    pub at: Location,
}

/// Lines of one look which are near each other.
#[derive(Clone, Debug, PartialEq)]
pub struct Lines {
    /// How they are seen.
    pub look: LineLook,
    /// What the points are relative to, in the world.
    pub origin: DVec3,
    /// Two for each line.
    pub points: Vec<[f32; 3]>,
    /// Where the first of them is written.
    pub at: Location,
}

/// How the vertices of a node make triangles or lines.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Primitive {
    List,
    Strip,
    /// A fan of triangles, a closed loop of lines.
    Closed,
}

/// Negative stands for no limit.
fn range_max(node: &Node) -> Option<f32> {
    (node.range_max >= 0.0).then_some(node.range_max as f32)
}

#[derive(Clone, Copy, Debug, Default)]
struct Corner {
    position: DVec3,
    normal: Vec3,
    uv: [f32; 2],
}

impl Corner {
    fn read(input: &mut Input<'_>) -> Self {
        Self {
            position: input.point("the place of a vertex"),
            normal: input.floats("the normal of a vertex").into(),
            uv: [(); 2].map(|()| input.value("the place of a vertex in the texture")),
        }
    }
}

/// Makes separate triangles of the vertices, whichever way the node lists them.
struct Assembler<'c> {
    primitive: Primitive,
    corners: &'c mut Vec<[Corner; 3]>,
    count: usize,
    first: Corner,
    second: Corner,
    degenerate: usize,
}

impl Assembler<'_> {
    fn add(&mut self, corner: Corner) {
        let index = self.count;
        self.count += 1;
        match index {
            0 => return self.first = corner,
            1 => return self.second = corner,
            _ => {}
        }
        let (a, b) = (self.first, self.second);
        let flat = (b.position - a.position).cross(corner.position - a.position) == DVec3::ZERO;
        self.degenerate += usize::from(flat);
        match self.primitive {
            Primitive::List => {
                self.count = 0;
                if !flat {
                    self.corners.push([a, b, corner]);
                }
            }
            // after a flat triangle the next one is made with the same two corners, as in the original
            Primitive::Closed if !flat => {
                self.corners.push([a, b, corner]);
                self.second = corner;
            }
            Primitive::Strip if !flat => {
                // every other one the other way round, so that all of them face the same way
                self.corners.push(match index % 2 {
                    0 => [a, b, corner],
                    _ => [b, a, corner],
                });
                (self.first, self.second) = (b, corner);
            }
            _ => {}
        }
    }
}

/// Gives the normals which are missing the direction the triangle faces: older shapes have none.
fn fill_normals(triangle: &mut [Corner; 3]) {
    if triangle
        .iter()
        .all(|corner| corner.normal.length_squared() > NO_NORMAL)
    {
        return;
    }
    let [a, b, c] = triangle.map(|corner| corner.position);
    let normal = (b - a)
        .cross(c - a)
        .try_normalize()
        .map_or(Vec3::Y, DVec3::as_vec3);
    for corner in triangle {
        if corner.normal.length_squared() <= NO_NORMAL {
            corner.normal = normal;
        }
    }
}

/// The square a point is in.
pub(crate) type Cell = (i32, i32);

pub(crate) fn cell_of(point: DVec3) -> Option<Cell> {
    let far = point.abs().max_element();
    // a comparison with a number which isn't one fails as well
    (far <= FARTHEST).then(|| ((point.x / CELL).floor() as i32, (point.z / CELL).floor() as i32))
}

pub(crate) fn origin_of((x, z): Cell) -> DVec3 {
    DVec3::new((f64::from(x) + 0.5) * CELL, 0.0, (f64::from(z) + 0.5) * CELL)
}

/// The bits of the numbers of a look, to find an equal one by.
pub(crate) type LookBits = [u32; 11];

fn bits<const N: usize>(numbers: [f32; N]) -> LookBits {
    let mut bits = [0; 11];
    for (bits, number) in bits.iter_mut().zip(numbers) {
        *bits = number.to_bits();
    }
    bits
}

pub(crate) fn look_bits(surface: &Surface) -> LookBits {
    let [ambient, diffuse, specular] = [surface.ambient, surface.diffuse, surface.specular];
    bits([
        ambient[0],
        ambient[1],
        ambient[2],
        diffuse[0],
        diffuse[1],
        diffuse[2],
        specular[0],
        specular[1],
        specular[2],
        surface.range_min,
        surface.range_max.unwrap_or(-1.0),
    ])
}

pub(crate) fn look_bits_of_lines(look: &LineLook) -> LookBits {
    let [red, green, blue] = look.colour;
    let range_max = look.range_max.unwrap_or(-1.0);
    bits([red, green, blue, look.width, look.range_min, range_max])
}

/// The parts of one look still to be handed over. Of triangles the vertices, of lines the points.
#[derive(Debug)]
struct Waiting<L, V> {
    looks: Vec<L>,
    known: HashMap<(Option<Name>, LookBits), usize>,
    /// The look met last, for the next node has the same one as a rule.
    last: Option<((Option<Name>, LookBits), usize)>,
    parts: Vec<Part<V>>,
    by_place: HashMap<(usize, Cell), usize>,
    count: usize,
}

#[derive(Debug)]
struct Part<V> {
    look: usize,
    cell: Cell,
    at: Location,
    vertices: Vec<V>,
}

impl<L, V> Default for Waiting<L, V> {
    fn default() -> Self {
        Self {
            looks: Vec::new(),
            known: HashMap::new(),
            last: None,
            parts: Vec::new(),
            by_place: HashMap::new(),
            count: 0,
        }
    }
}

impl<L: Clone, V> Waiting<L, V> {
    fn look(&mut self, key: (Option<Name>, LookBits), look: impl FnOnce() -> L) -> usize {
        if let Some((last, index)) = &self.last
            && *last == key
        {
            return *index;
        }
        let index = *self.known.entry(key.clone()).or_insert_with(|| {
            self.looks.push(look());
            self.looks.len() - 1
        });
        self.last = Some((key, index));
        index
    }

    fn part(&mut self, look: usize, cell: Cell, at: impl FnOnce() -> Location) -> &mut Part<V> {
        let index = *self.by_place.entry((look, cell)).or_insert_with(|| {
            self.parts.push(Part {
                look,
                cell,
                at: at(),
                vertices: Vec::new(),
            });
            self.parts.len() - 1
        });
        &mut self.parts[index]
    }

    /// Hands a part over when it is full, or all of them when too many wait. `of` is how many vertices belong together.
    fn give_full(
        &mut self,
        look: usize,
        cell: Cell,
        of: usize,
        give: &mut dyn FnMut(L, DVec3, Vec<V>, Location),
    ) {
        let Some(&index) = self.by_place.get(&(look, cell)) else {
            return;
        };
        let part = &mut self.parts[index];
        let most = MOST_VERTICES - MOST_VERTICES % of;
        while part.vertices.len() >= most {
            let rest = part.vertices.split_off(most);
            let mut full = std::mem::replace(&mut part.vertices, rest);
            trim(&mut full);
            self.count = self.count.saturating_sub(full.len());
            if let Some(look) = self.looks.get(look) {
                give(look.clone(), origin_of(cell), full, part.at.clone());
            }
        }
        if self.count >= MOST_WAITING {
            self.give_largest(give);
        }
    }

    /// Hands over the largest parts until half as many wait as may, so that the chunks aren't small ones.
    fn give_largest(&mut self, give: &mut dyn FnMut(L, DVec3, Vec<V>, Location)) {
        let mut parts = std::mem::take(&mut self.parts);
        // those of one size stay in their order, so the chunks are the same every time
        parts.sort_by_key(|part| std::cmp::Reverse(part.vertices.len()));
        let mut most = self.count;
        let given = parts
            .iter()
            .take_while(|part| {
                let goes = most > MOST_WAITING / 2;
                most = most.saturating_sub(part.vertices.len());
                goes
            })
            .count();
        self.parts = parts.split_off(given);
        self.count = self.parts.iter().map(|part| part.vertices.len()).sum();
        self.by_place = (self.parts.iter().enumerate())
            .map(|(index, part)| ((part.look, part.cell), index))
            .collect();
        for part in parts {
            self.give(part, give);
        }
    }

    fn give(&self, mut part: Part<V>, give: &mut dyn FnMut(L, DVec3, Vec<V>, Location)) {
        if let Some(look) = self.looks.get(part.look)
            && !part.vertices.is_empty()
        {
            trim(&mut part.vertices);
            give(look.clone(), origin_of(part.cell), part.vertices, part.at);
        }
    }

    fn give_all(&mut self, give: &mut dyn FnMut(L, DVec3, Vec<V>, Location)) {
        self.by_place.clear();
        self.count = 0;
        for part in std::mem::take(&mut self.parts) {
            self.give(part, give);
        }
    }
}

/// Gives back the memory a list doesn't use, for whoever keeps it.
fn trim<V>(list: &mut Vec<V>) {
    if list.capacity() > list.len() + list.len() / 16 {
        list.shrink_to_fit();
    }
}

/// What takes the finished chunks.
pub(crate) trait Chunks {
    fn triangles(&mut self, triangles: Triangles);
    fn lines(&mut self, lines: Lines);
    /// Whether it takes a shape of a template with its place, and no triangles of it.
    fn placed(&mut self, shape: &Arc<TemplateShape>, place: &Place, at: &Location) -> bool {
        let _ = (shape, place, at);
        false
    }
}

/// Puts the shapes together.
#[derive(Debug, Default)]
pub(crate) struct Collector {
    triangles: Waiting<Surface, Vertex>,
    lines: Waiting<LineLook, [f32; 3]>,
    corners: Vec<[Corner; 3]>,
    divider: Divider,
    /// How many triangles and lines went through.
    pub counts: (u64, u64),
}

/// The materials of the trackbeds which come with the switches made of files. The original can make them itself.
const SWITCH_TRACKBEDS: [&str; 13] = [
    "rkpd34r190-tpd1",
    "rkpd34r190-tpd2",
    "rkpd34r190-tpd-oil2",
    "rozkrz8r150-1pods-new",
    "rozkrz8r150-2pods-new",
    "rozkrz34r150-tpbps-new2",
    "rozkrz34r150-tpd1",
    "rz-1200-185",
    "zwr41r500",
    "zwrot-tpd-oil1",
    "zwrot34r300pods",
    "zwrotl65r1200pods-new",
    "zwrotp65r1200pods-new",
];

fn is_switch_trackbed(file: &str, material: &str) -> bool {
    let file = file.to_ascii_lowercase();
    file.starts_with("scenery/zwr") && file.ends_with(".inc")
        || SWITCH_TRACKBEDS.iter().any(|name| material.contains(name))
}

impl Collector {
    /// Reads what follows the head of a node of triangles, `endtri` included. `trackbeds`: those of switches are wanted.
    pub fn read_triangles(
        &mut self,
        node: &Node,
        primitive: Primitive,
        place: &Place,
        trackbeds: bool,
        input: &mut Input<'_>,
        chunks: &mut dyn Chunks,
    ) {
        let start = input.location();
        let surface = read_surface(node, input);
        if !trackbeds && is_switch_trackbed(&start.file, surface.material.as_deref().unwrap_or_default()) {
            input.skip_past("endtri");
            return;
        }
        let mut corners = std::mem::take(&mut self.corners);
        read_corners(primitive, &start, input, &mut corners);
        self.add_triangles(&surface, &corners, place, &start, input, chunks);
        self.corners = corners;
    }

    fn add_triangles(
        &mut self,
        surface: &Surface,
        corners: &[[Corner; 3]],
        place: &Place,
        at: &Location,
        input: &Input<'_>,
        chunks: &mut dyn Chunks,
    ) {
        let look = self
            .triangles
            .look((surface.material.clone(), look_bits(surface)), || surface.clone());
        let (mut far, mut whole) = (0_usize, 0_usize);
        for triangle in corners {
            let mut triangle = *triangle;
            fill_normals(&mut triangle);
            let placed = triangle.map(|corner| Placed {
                position: place.vertex(corner.position),
                normal: place.direction(corner.normal.as_dvec3()).as_vec3(),
                uv: corner.uv,
            });
            let sound = |corner: &Placed| cell_of(corner.position).is_some();
            if !placed.iter().all(sound) || !triangle.iter().all(|corner| corner.normal.is_finite()) {
                far += 1;
                continue;
            }
            if !self.add_triangle(look, placed, at, chunks) {
                whole += 1;
            }
        }
        match far {
            0 => {}
            1 => input.error(format!("1 triangle is farther than {FARTHEST} m, it is left out")),
            _ => input.error(format!(
                "{far} triangles are farther than {FARTHEST} m, they are left out"
            )),
        }
        if whole > 0 {
            input.warning(format!(
                "{whole} of the triangles are too large to be cut, they are seen from near their middles only"
            ));
        }
    }

    /// Adds triangles which were read from a file of another kind; three vertices each, relative to `origin`.
    pub fn add_vertices(
        &mut self,
        surface: &Surface,
        origin: DVec3,
        vertices: &[Vertex],
        at: &Location,
        chunks: &mut dyn Chunks,
    ) {
        let look = self
            .triangles
            .look((surface.material.clone(), look_bits(surface)), || surface.clone());
        let (triangles, _) = vertices.as_chunks::<3>();
        for triangle in triangles {
            let mut corners = triangle.map(|vertex| Corner {
                position: origin + Vec3::from(vertex.position).as_dvec3(),
                normal: vertex.normal.into(),
                uv: vertex.uv,
            });
            fill_normals(&mut corners);
            let sound = |corner: &Corner| {
                cell_of(corner.position).is_some()
                    && corner.normal.is_finite()
                    && corner.uv.iter().all(|uv| uv.is_finite())
            };
            if corners.iter().all(sound) {
                let placed = corners.map(|corner| Placed {
                    position: corner.position,
                    normal: corner.normal,
                    uv: corner.uv,
                });
                self.add_triangle(look, placed, at, chunks);
            }
        }
    }

    /// Adds lines which were read from a file of another kind; two points each, relative to `origin`.
    pub fn add_points(
        &mut self,
        look: LineLook,
        origin: DVec3,
        points: &[[f32; 3]],
        at: &Location,
        chunks: &mut dyn Chunks,
    ) {
        let index = self.lines.look((None, look_bits_of_lines(&look)), || look);
        let (pairs, _) = points.as_chunks::<2>();
        for pair in pairs {
            let pair = pair.map(|point| origin + Vec3::from(point).as_dvec3());
            if let [Some(cell), Some(_)] = pair.map(cell_of) {
                self.add_line(index, cell, pair, at, chunks);
            }
        }
    }

    /// Adds a triangle to the squares it lies in. Returns false when it is too large to be cut by them.
    fn add_triangle(
        &mut self,
        look: usize,
        triangle: [Placed; 3],
        at: &Location,
        chunks: &mut dyn Chunks,
    ) -> bool {
        let mut divider = std::mem::take(&mut self.divider);
        let is_cut = divider.divide(triangle, |cell, piece| {
            self.add_piece(look, cell, piece, at, chunks)
        });
        self.divider = divider;
        is_cut
    }

    fn add_piece(
        &mut self,
        look: usize,
        cell: Cell,
        piece: [Placed; 3],
        at: &Location,
        chunks: &mut dyn Chunks,
    ) {
        let origin = origin_of(cell);
        let part = self.triangles.part(look, cell, || at.clone());
        for corner in piece {
            part.vertices.push(Vertex {
                position: (corner.position - origin).as_vec3().to_array(),
                normal: corner.normal.to_array(),
                uv: corner.uv,
            });
        }
        let full = part.vertices.len() >= MOST_VERTICES;
        self.triangles.count += 3;
        self.counts.0 += 1;
        if full || self.triangles.count >= MOST_WAITING {
            self.triangles
                .give_full(look, cell, 3, &mut |surface, origin, vertices, at| {
                    chunks.triangles(Triangles {
                        surface,
                        origin,
                        vertices,
                        at,
                    });
                });
        }
    }

    fn add_line(
        &mut self,
        look: usize,
        cell: Cell,
        pair: [DVec3; 2],
        at: &Location,
        chunks: &mut dyn Chunks,
    ) {
        let origin = origin_of(cell);
        let part = self.lines.part(look, cell, || at.clone());
        part.vertices
            .extend(pair.map(|point| (point - origin).as_vec3().to_array()));
        let full = part.vertices.len() >= MOST_VERTICES;
        self.lines.count += 2;
        self.counts.1 += 1;
        if full || self.lines.count >= MOST_WAITING {
            self.lines
                .give_full(look, cell, 2, &mut |look, origin, points, at| {
                    chunks.lines(Lines {
                        look,
                        origin,
                        points,
                        at,
                    });
                });
        }
    }

    /// Reads what follows the head of a node of lines, `endline` included.
    pub fn read_lines(
        &mut self,
        node: &Node,
        primitive: Primitive,
        place: &Place,
        input: &mut Input<'_>,
        chunks: &mut dyn Chunks,
    ) {
        let start = input.location();
        let look = LineLook {
            colour: input.floats("the colour of lines").map(|part| part / 255.0),
            width: input.value::<f32>("the width of lines").min(WIDEST_LINE),
            range_min: node.range_min as f32,
            range_max: range_max(node),
        };
        let mut points = Vec::new();
        while input.next_with(&rsz_text::Breaks::WORDS, Case::Lower) && !input.is("endline") {
            let x = input.value_of_word("the place of a point");
            let [y, z] = [(); 2].map(|()| input.value("the place of a point"));
            points.push(place.vertex(DVec3::new(x, y, z)));
        }
        if input.word.is_empty() {
            input.missing_end(start.clone(), "endline");
        }
        let mut pairs: Vec<[DVec3; 2]> = match primitive {
            Primitive::List => points.as_chunks().0.to_vec(),
            _ => points
                .windows(2)
                .filter_map(|pair| pair.try_into().ok())
                .collect(),
        };
        if primitive == Primitive::List && points.len() % 2 != 0 {
            input.error("the lines have an odd number of points, the last one is left out");
        }
        if let (Primitive::Closed, [first, _, .., last]) = (primitive, points.as_slice()) {
            pairs.push([*last, *first]);
        }
        self.add_lines(look, &pairs, &start, input, chunks);
    }

    fn add_lines(
        &mut self,
        look: LineLook,
        pairs: &[[DVec3; 2]],
        at: &Location,
        input: &Input<'_>,
        chunks: &mut dyn Chunks,
    ) {
        let index = self.lines.look((None, look_bits_of_lines(&look)), || look);
        for pair in pairs {
            let [Some(cell), Some(_)] = pair.map(cell_of) else {
                input.error(format!("a line is farther than {FARTHEST} m, it is left out"));
                continue;
            };
            self.add_line(index, cell, *pair, at, chunks);
        }
    }

    /// Takes over what another collector holds, as if its nodes had been read by this one.
    pub fn absorb(&mut self, other: Collector, chunks: &mut dyn Chunks) {
        self.counts.0 += other.counts.0;
        self.counts.1 += other.counts.1;
        let mut give = |surface, origin, vertices, at| {
            chunks.triangles(Triangles {
                surface,
                origin,
                vertices,
                at,
            });
        };
        absorb(&mut self.triangles, other.triangles, 3, &mut give);
        let mut give = |look, origin, points, at| {
            chunks.lines(Lines {
                look,
                origin,
                points,
                at,
            });
        };
        absorb(&mut self.lines, other.lines, 2, &mut give);
    }

    /// Hands over everything which waits.
    pub fn finish(&mut self, chunks: &mut dyn Chunks) {
        self.triangles.give_all(&mut |surface, origin, vertices, at| {
            chunks.triangles(Triangles {
                surface,
                origin,
                vertices,
                at,
            });
        });
        self.lines.give_all(&mut |look, origin, points, at| {
            chunks.lines(Lines {
                look,
                origin,
                points,
                at,
            });
        });
    }
}

fn absorb<L: Clone, V>(
    to: &mut Waiting<L, V>,
    from: Waiting<L, V>,
    of: usize,
    give: &mut dyn FnMut(L, DVec3, Vec<V>, Location),
) {
    let mut keys: Vec<_> = from.known.into_iter().collect();
    keys.sort_unstable_by_key(|(_, index)| *index);
    let looks: Vec<usize> = keys
        .into_iter()
        .zip(from.looks)
        .map(|((key, _), look)| to.look(key, || look))
        .collect();
    for part in from.parts {
        let Some(&look) = looks.get(part.look) else {
            continue;
        };
        to.count += part.vertices.len();
        let mine = to.part(look, part.cell, || part.at.clone());
        if mine.vertices.is_empty() {
            mine.vertices = part.vertices;
        } else {
            mine.vertices.extend(part.vertices);
        }
        to.give_full(look, part.cell, of, give);
    }
}

/// Reads how the triangles of a node are seen, up to the material.
fn read_surface(node: &Node, input: &mut Input<'_>) -> Surface {
    let mut surface = Surface {
        range_min: node.range_min as f32,
        range_max: range_max(node),
        ..Surface::default()
    };
    input.next();
    if input.is("material") {
        read_material(&mut surface, input);
    }
    if input.word.contains('\\') {
        input.word = input.word.replace('\\', "/");
    }
    surface.material = some_name(input.name_of_word("the material of triangles"));
    surface
}

/// Reads the vertices of a node of triangles, `endtri` included.
fn read_corners(
    primitive: Primitive,
    start: &Location,
    input: &mut Input<'_>,
    corners: &mut Vec<[Corner; 3]>,
) {
    corners.clear();
    let mut assembler = Assembler {
        primitive,
        corners,
        count: 0,
        first: Corner::default(),
        second: Corner::default(),
        degenerate: 0,
    };
    loop {
        let corner = Corner::read(input);
        if input.at_end() {
            break;
        }
        assembler.add(corner);
        // any word stands between two vertices, "end" as a rule
        if !input.next() || input.is("endtri") {
            break;
        }
    }
    if input.word.is_empty() || input.at_end() {
        input.missing_end(start.clone(), "endtri");
    }
    let (degenerate, count) = (assembler.degenerate, assembler.count);
    match degenerate {
        0 => {}
        1 => input.warning("1 triangle of the node has no area, it is left out"),
        _ => input.warning(format!(
            "{degenerate} triangles of the node have no area, they are left out"
        )),
    }
    if (primitive == Primitive::List && count != 0) || count == 1 || count == 2 {
        input.warning(format!(
            "the last {count} vertices of the node don't make a triangle"
        ));
    }
}

/// Reads the colours after `material`, up to the word after `endmaterial`, which stays as the word read last.
fn read_material(surface: &mut Surface, input: &mut Input<'_>) {
    while input.next() && !input.is("endmaterial") {
        let colour = match input.word.as_str() {
            "ambient:" => &mut surface.ambient,
            "diffuse:" => &mut surface.diffuse,
            "specular:" => &mut surface.specular,
            _ => continue,
        };
        *colour = input.floats("a colour of a material").map(|part| part / 255.0);
    }
    input.next();
}
