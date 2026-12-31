// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldtiles.cpp
//! The squares bodies are divided into: the six faces of a cube around the body, each split in four again and again.
//!
//! The faces, the transform which evens out the sizes and the order along the Hilbert curve are those of S2, and so are the numbers of the
//! tiles. The grid goes by the direction from the middle of the body: a latitude has to go through
//! [`Body::to_cartesian`](super::Body::to_cartesian) first. The plane is a seventh face, a square split the same way.

use std::num::NonZeroU64;

use rsz_core::glam::{DMat3, DQuat, DVec2, DVec3};

use super::body::{Body, Position, micrometres};
use crate::ground::Bytes;

/// The faces of the cube are 0 to 5.
pub const CUBE_FACES: u8 = 6;
/// The face of the tiles of the plane.
pub const PLANE_FACE: u8 = 6;
/// The side of the square of the plane, its middle at the zero of the scenery \[micrometres\]: 8192 tiles of 1024 m.
pub const PLANE_SIDE: i64 = 8192 * 1024 * 1_000_000;
/// The finest level.
pub const MOST_LEVEL: u8 = 30;
/// The level whose tiles are 1024 m wide on the plane and about 1.2 km on the Earth.
pub const SURROUNDINGS_LEVEL: u8 = 13;
/// The level of the regions the logic of a scenery is split by, 8192 m on the plane.
pub const LOGIC_LEVEL: u8 = 10;

/// 2 bits for each level stand below the 3 bits of the face.
const FACE_SHIFT: u32 = 61;
const LEAVES: i64 = 1 << MOST_LEVEL;

/// The orientation of the curve in a quadrant: the axes swapped, the bits inverted.
const SWAP: usize = 1;
const INVERT: usize = 2;
/// The quadrant (i, j) at each position along the curve, by the orientation.
const POSITION_TO_IJ: [[u8; 4]; 4] = [[0, 1, 3, 2], [0, 2, 3, 1], [3, 2, 0, 1], [3, 1, 0, 2]];
/// The other way round.
const IJ_TO_POSITION: [[u8; 4]; 4] = [[0, 1, 3, 2], [0, 3, 1, 2], [2, 3, 1, 0], [2, 1, 3, 0]];
/// How the orientation changes at each position.
const TURN: [usize; 4] = [SWAP, 0, 0, INVERT | SWAP];

/// Twice the offset over this is the number of a leaf of the plane: one is 7812.5 micrometres wide.
const TWO_LEAVES: i64 = 15_625;

/// A tile: 3 bits of the face, 2 for each level of the place along the curve, then a 1. Tiles near each other have numbers near each other.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileId(NonZeroU64);

/// Which tile of a face it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FaceCell {
    /// 0 to 5, or [`PLANE_FACE`].
    pub face: u8,
    /// Along the first axis of the face; along x of the plane.
    pub i: u32,
    /// Along the second axis of the face; along z of the plane.
    pub j: u32,
}

fn cube_point(face: u8, u: f64, v: f64) -> DVec3 {
    match face {
        0 => DVec3::new(1.0, u, v),
        1 => DVec3::new(-u, 1.0, v),
        2 => DVec3::new(-u, -v, 1.0),
        3 => DVec3::new(-1.0, -v, -u),
        4 => DVec3::new(v, -1.0, -u),
        _ => DVec3::new(v, u, -1.0),
    }
}

/// The face a direction goes through: by its largest part, the later axis where two are as large.
fn face_of(point: DVec3) -> u8 {
    let size = point.abs();
    let (axis, along) = if size.x > size.y && size.x > size.z {
        (0, point.x)
    } else if size.x <= size.y && size.y > size.z {
        (1, point.y)
    } else {
        (2, point.z)
    };
    if along < 0.0 { axis + 3 } else { axis }
}

fn on_face(face: u8, p: DVec3) -> DVec2 {
    match face {
        0 => DVec2::new(p.y / p.x, p.z / p.x),
        1 => DVec2::new(-p.x / p.y, p.z / p.y),
        2 => DVec2::new(-p.x / p.z, -p.y / p.z),
        3 => DVec2::new(p.z / p.x, p.y / p.x),
        4 => DVec2::new(p.z / p.y, -p.x / p.y),
        _ => DVec2::new(-p.y / p.z, -p.x / p.z),
    }
}

/// From 0 to 1 along a face to -1 to 1 along the cube, so that the tiles differ less in size.
fn to_cube(s: f64) -> f64 {
    if s >= 0.5 {
        (1.0 / 3.0) * (4.0 * s * s - 1.0)
    } else {
        (1.0 / 3.0) * (1.0 - 4.0 * (1.0 - s) * (1.0 - s))
    }
}

fn from_cube(u: f64) -> f64 {
    if u >= 0.0 {
        0.5 * (1.0 + 3.0 * u).sqrt()
    } else {
        1.0 - 0.5 * (1.0 - 3.0 * u).sqrt()
    }
}

fn leaf_at(s: f64) -> u32 {
    ((s * LEAVES as f64).floor() as i64).clamp(0, LEAVES - 1) as u32
}

/// The number of a tile of the finest level.
fn leaf(face: u8, i: u32, j: u32) -> u64 {
    let (mut position, mut orientation) = (0_u64, usize::from(face) & SWAP);
    for bit in (0..MOST_LEVEL).rev() {
        let quadrant = ((i >> bit) & 1) << 1 | ((j >> bit) & 1);
        let step = IJ_TO_POSITION[orientation & 3][quadrant as usize & 3];
        position = position << 2 | u64::from(step);
        orientation ^= TURN[usize::from(step) & 3];
    }
    u64::from(face) << FACE_SHIFT | position << 1 | 1
}

/// The tile of a level a tile lies in. The level is no finer than its own.
fn ancestor(raw: u64, level: u8) -> TileId {
    let lowest = 1_u64 << (2 * (MOST_LEVEL - level.min(MOST_LEVEL)));
    TileId(NonZeroU64::MIN).with(raw & lowest.wrapping_neg() | lowest)
}

impl TileId {
    /// Another number, which is never 0 here.
    fn with(self, raw: u64) -> Self {
        NonZeroU64::new(raw).map_or(self, Self)
    }

    /// From its number. `None` if no tile has it.
    pub fn from_raw(raw: u64) -> Option<Self> {
        let number = NonZeroU64::new(raw)?;
        // the 1 stands an even number of bits from the end
        let sound = raw >> FACE_SHIFT <= u64::from(PLANE_FACE)
            && raw.isolate_lowest_one() & 0x1555_5555_5555_5555 != 0;
        sound.then_some(Self(number))
    }

    /// The tile of a level with these numbers on its face. `None` if there is none.
    pub fn from_cell(cell: FaceCell, level: u8) -> Option<Self> {
        if cell.face > PLANE_FACE || level > MOST_LEVEL {
            return None;
        }
        let side = 1_u64 << level;
        if u64::from(cell.i) >= side || u64::from(cell.j) >= side {
            return None;
        }
        let shift = MOST_LEVEL - level;
        Some(ancestor(leaf(cell.face, cell.i << shift, cell.j << shift), level))
    }

    /// The tile of the cube a direction from the middle of the body goes through. `None` for a level there isn't.
    pub fn at(direction: DVec3, level: u8) -> Option<Self> {
        if level > MOST_LEVEL {
            return None;
        }
        let face = face_of(direction);
        let at = on_face(face, direction);
        let raw = leaf(face, leaf_at(from_cube(at.x)), leaf_at(from_cube(at.y)));
        Self::from_raw(ancestor(raw, level).raw())
    }

    /// The tile of the plane a place is in, whatever its height. `None` outside of the square.
    pub fn on_plane(place: Position, level: u8) -> Option<Self> {
        let leaf_of = |along: i64| {
            let offset = along.checked_add(PLANE_SIDE / 2)?;
            (0..PLANE_SIDE)
                .contains(&offset)
                .then(|| (2 * offset / TWO_LEAVES) as u32)
        };
        let (i, j) = (leaf_of(place.x)?, leaf_of(place.z)?);
        (level <= MOST_LEVEL).then(|| ancestor(leaf(PLANE_FACE, i, j), level))
    }

    /// Its number.
    pub fn raw(self) -> u64 {
        self.0.get()
    }

    fn lowest(self) -> u64 {
        self.raw() & self.raw().wrapping_neg()
    }

    /// Its face, 0 to 5, or [`PLANE_FACE`].
    pub fn face(self) -> u8 {
        (self.raw() >> FACE_SHIFT) as u8
    }

    /// How often its face was split for it, 0 to [`MOST_LEVEL`].
    pub fn level(self) -> u8 {
        MOST_LEVEL - (self.raw().trailing_zeros() / 2) as u8
    }

    /// Whether it is one of the plane.
    pub fn is_of_plane(self) -> bool {
        self.face() == PLANE_FACE
    }

    /// Which one of its level it is.
    pub fn cell(self) -> FaceCell {
        let face = self.face();
        let mut cell = FaceCell { face, i: 0, j: 0 };
        let mut orientation = usize::from(face) & SWAP;
        for level in 0..u32::from(self.level()) {
            let step = (self.raw() >> (FACE_SHIFT - 2 * (level + 1)) & 3) as usize;
            let quadrant = POSITION_TO_IJ[orientation & 3][step];
            cell.i = cell.i << 1 | u32::from(quadrant >> 1);
            cell.j = cell.j << 1 | u32::from(quadrant & 1);
            orientation ^= TURN[step];
        }
        cell
    }

    /// The tile it is a quarter of.
    pub fn parent(self) -> Option<Self> {
        self.parent_at(self.level().checked_sub(1)?)
    }

    /// The tile of a level it lies in; itself for its own. `None` for a finer one.
    pub fn parent_at(self, level: u8) -> Option<Self> {
        (level <= self.level()).then(|| ancestor(self.raw(), level))
    }

    /// Its quarters, in their order. `None` at the finest level.
    pub fn children(self) -> Option<[Self; 4]> {
        let quarter = self.lowest() >> 2;
        let first = self.raw() - self.lowest() + quarter;
        (quarter != 0).then(|| [0, 2, 4, 6].map(|step| self.with(first + step * quarter)))
    }

    /// The tiles beside its edges, on other faces too: below, right, above and left as its face has it. At the edge of the plane there is
    /// none.
    pub fn neighbours(self) -> [Option<Self>; 4] {
        let (level, cell) = (self.level(), self.cell());
        let size = 1_i64 << (MOST_LEVEL - level);
        let (i, j) = (i64::from(cell.i) * size, i64::from(cell.j) * size);
        [(i, j - size), (i + size, j), (i, j + size), (i - size, j)].map(|(i, j)| {
            let inside = (0..LEAVES).contains(&i) && (0..LEAVES).contains(&j);
            if inside {
                Some(ancestor(leaf(cell.face, i as u32, j as u32), level))
            } else if self.is_of_plane() {
                None
            } else {
                Some(across_edge(cell.face, i, j, level))
            }
        })
    }

    /// The next tile of its level along the curve; after the last one of the cube, or of the plane, comes the first.
    pub fn next(self) -> Self {
        let next = self.raw().wrapping_add(self.lowest() << 1);
        let face = (next >> FACE_SHIFT) as u8;
        if self.is_of_plane() {
            return match face {
                PLANE_FACE => self.with(next),
                _ => self.with(u64::from(PLANE_FACE) << FACE_SHIFT | self.lowest()),
            };
        }
        self.with(if face < CUBE_FACES { next } else { self.lowest() })
    }

    /// A direction through a point of a tile of the cube, given from 0 to 1 along both of its sides.
    fn direction(self, along: DVec2) -> Option<DVec3> {
        let cell = self.cell();
        let side = (1_u64 << self.level()) as f64;
        let at = (DVec2::new(cell.i.into(), cell.j.into()) + along) / side;
        (!self.is_of_plane()).then(|| cube_point(cell.face, to_cube(at.x), to_cube(at.y)).normalize())
    }

    /// The direction from the middle of the body to that of the tile, 1 long. `None` for one of the plane.
    pub fn centre_direction(self) -> Option<DVec3> {
        self.direction(DVec2::splat(0.5))
    }

    /// The directions to its corners: first that with the lowest numbers, then counterclockwise. `None` for one of the plane.
    pub fn corner_directions(self) -> Option<[DVec3; 4]> {
        let corner = |i, j| self.direction(DVec2::new(i, j));
        Some([
            corner(0.0, 0.0)?,
            corner(1.0, 0.0)?,
            corner(1.0, 1.0)?,
            corner(0.0, 1.0)?,
        ])
    }

    /// The middle of a tile of the plane, at height 0, exact down to level 28. `None` for one of the cube.
    pub fn plane_centre(self) -> Option<Position> {
        let cell = self.cell();
        // in quarters of a tile, for the finest have halves of a micrometre
        let quarters = TWO_LEAVES << (MOST_LEVEL - self.level());
        let middle = |index: u32| (2 * i64::from(index) + 1) * quarters / 4 - PLANE_SIDE / 2;
        self.is_of_plane().then(|| Position {
            x: middle(cell.i),
            y: 0,
            z: middle(cell.j),
        })
    }
}

/// The tile a leaf beyond the edge of a face falls into, on the face next to it.
fn across_edge(face: u8, i: i64, j: i64, level: u8) -> TileId {
    // the point stays barely beyond the face, so that going back to a face doesn't move it into another leaf
    const LIMIT: f64 = 1.0 + f64::EPSILON;
    let along = |at: i64| {
        let at = at.clamp(-1, LEAVES);
        ((2 * (at - LEAVES / 2) + 1) as f64 / LEAVES as f64).clamp(-LIMIT, LIMIT)
    };
    let point = cube_point(face, along(i), along(j));
    let face = face_of(point);
    let at = on_face(face, point);
    ancestor(
        leaf(face, leaf_at(0.5 * (at.x + 1.0)), leaf_at(0.5 * (at.y + 1.0))),
        level,
    )
}

/// The axes of a tile, `x` to the west, `y` up and `z` to the north, and the place they start from. They are kept with the data, so that
/// nobody has to work them out again.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileFrame {
    /// The tile.
    pub tile: TileId,
    /// Its middle at some height.
    pub anchor: Position,
    /// Turns its axes into those of the world.
    pub orientation: DQuat,
}

impl TileFrame {
    /// Of a tile, with the anchor so high over the body. `None` for a tile of the cube on the plane, and for one of the plane on a body.
    pub fn new(body: &Body, tile: TileId, height: f64) -> Option<Self> {
        if !body.is_curved() {
            let mut anchor = tile.plane_centre()?;
            anchor.y = micrometres(height);
            return Some(Self {
                tile,
                anchor,
                orientation: DQuat::IDENTITY,
            });
        }
        let surface = body.surface_along(tile.centre_direction()?);
        let up = body.up(surface);
        let level = |way: DVec3| way - up * way.dot(up);
        let mut north = level(DVec3::Z);
        if north.length() < 1e-12 {
            // at a pole as just short of it on the meridian of Greenwich
            north = level(if up.z > 0.0 { DVec3::NEG_X } else { DVec3::X });
        }
        let north = north.normalize();
        let axes = DMat3::from_cols(up.cross(north), up, north);
        Some(Self {
            tile,
            anchor: Position::from_metres(surface + up * height),
            orientation: DQuat::from_mat3(&axes).normalize(),
        })
    }

    /// A place in the axes of the tile \[m\]. The difference is exact.
    pub fn to_local(&self, place: Position) -> DVec3 {
        self.orientation.conjugate() * (place - self.anchor).to_metres()
    }

    /// The place of a point in the axes of the tile.
    pub fn to_position(&self, local: DVec3) -> Position {
        self.anchor + Position::from_metres(self.orientation * local)
    }

    /// Its record in a file: the tile, the anchor, the quaternion from its real part on.
    pub fn to_bytes(&self) -> [u8; 64] {
        let turn = self.orientation;
        let anchor = [self.anchor.x, self.anchor.y, self.anchor.z];
        let numbers = std::iter::once(self.tile.raw().to_le_bytes())
            .chain(anchor.map(i64::to_le_bytes))
            .chain([turn.w, turn.x, turn.y, turn.z].map(f64::to_le_bytes));
        let mut bytes = [0; 64];
        for (place, number) in bytes.as_chunks_mut::<8>().0.iter_mut().zip(numbers) {
            *place = number;
        }
        bytes
    }

    /// From its record. `None` if it is cut short, has no tile, a quaternion which isn't 1 long, or is one of the plane which is turned or
    /// starts outside of its tile.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut bytes = Bytes(bytes);
        let tile = TileId::from_raw(bytes.u64()?)?;
        let mut whole = || bytes.u64().map(u64::cast_signed);
        let anchor = Position {
            x: whole()?,
            y: whole()?,
            z: whole()?,
        };
        let (w, x, y, z) = (bytes.f64()?, bytes.f64()?, bytes.f64()?, bytes.f64()?);
        let orientation = DQuat::from_xyzw(x, y, z, w);
        let is_turn = (orientation.length() - 1.0).abs() < 1e-9;
        let is_of_plane =
            || orientation == DQuat::IDENTITY && TileId::on_plane(anchor, tile.level()) == Some(tile);
        (is_turn && (!tile.is_of_plane() || is_of_plane())).then_some(Self {
            tile,
            anchor,
            orientation,
        })
    }
}

#[cfg(test)]
#[path = "tiles_tests.rs"]
mod tests;
