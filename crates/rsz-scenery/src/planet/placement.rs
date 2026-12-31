// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldimport.cpp, scene/placedblocks.cpp, scene/scene.cpp (place_on_body), environment/georeference.cpp (MainFileGeoreference)
//! Where a flat scenery lies on a body: the azimuthal equidistant projection around its zero.

use rsz_core::glam::{DMat3, DVec3, Vec3};
use rsz_core::math::{atan, atan2, cos, hypot, sin, tan};

use super::body::{Body, Geodetic, Position};
use super::mercator::Projection;
use super::plan::Plan;
use crate::{Georeference, Header, Vertex};

/// It settles to the last bit in a few steps for any distance a scenery has.
const VINCENTY_STEPS: usize = 20;
/// Where a scenery goes which doesn't say where it is, and the point 500 km, 500 km of the grid of the made-up ones: the middle of
/// Poland, over which the plane has always had its sun.
const USUAL_LATITUDE: f64 = 52.0;
const USUAL_LONGITUDE: f64 = 19.0;
const GRID_ANCHOR: f64 = 500.0;
/// How far into the file of a scenery its mark counts \[lines\].
const MARKED_LINES: u32 = 200;
/// A block is put onto a body as a whole while its corners come no farther than this from their places \[m\]: 4 cm for a square of a
/// kilometre on the Earth, more than this on a ball of less than about 2500 km.
pub const MOST_BEND: f64 = 0.1;

/// Where the zero of a plane lies on a body, and which way it is turned.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Placement {
    /// Radians to the north.
    pub latitude: f64,
    /// Radians to the east.
    pub longitude: f64,
    /// How far its north is turned clockwise from that of the body, radians.
    pub azimuth: f64,
    /// Metres over the body.
    pub height: f64,
}

/// The place, in radians to the north and to the east, one comes to on the shortest way of so many metres which leaves another in this
/// azimuth: the direct formula of Vincenty (1975), good to a fraction of a millimetre. On a ball it is the great circle.
fn geodesic(body: &Body, from: (f64, f64), azimuth: f64, distance: f64) -> (f64, f64) {
    let (major, minor) = body.semi_axes();
    let flattening = 1.0 - minor / major;
    let reduced = atan((1.0 - flattening) * tan(from.0));
    let (sin_u, cos_u) = (sin(reduced), cos(reduced));
    let (sin_a1, cos_a1) = (sin(azimuth), cos(azimuth));
    let sigma1 = atan2(tan(reduced), cos_a1);
    let sin_alpha = cos_u * sin_a1;
    let cos2_alpha = 1.0 - sin_alpha * sin_alpha;
    let u2 = cos2_alpha * (major * major - minor * minor) / (minor * minor);
    let a = 1.0 + u2 / 16384.0 * (4096.0 + u2 * (-768.0 + u2 * (320.0 - 175.0 * u2)));
    let b = u2 / 1024.0 * (256.0 + u2 * (-128.0 + u2 * (74.0 - 47.0 * u2)));
    let mut sigma = distance / (minor * a);
    for _ in 0..VINCENTY_STEPS {
        let cos_2m = cos(2.0 * sigma1 + sigma);
        let (sin_s, cos_s) = (sin(sigma), cos(sigma));
        let apart = b
            * sin_s
            * (cos_2m
                + b / 4.0
                    * (cos_s * (-1.0 + 2.0 * cos_2m * cos_2m)
                        - b / 6.0 * cos_2m * (-3.0 + 4.0 * sin_s * sin_s) * (-3.0 + 4.0 * cos_2m * cos_2m)));
        let next = distance / (minor * a) + apart;
        let settled = (next - sigma).abs() < 1e-14;
        sigma = next;
        if settled {
            break;
        }
    }
    let cos_2m = cos(2.0 * sigma1 + sigma);
    let (sin_s, cos_s) = (sin(sigma), cos(sigma));
    let across = sin_u * sin_s - cos_u * cos_s * cos_a1;
    let latitude = atan2(
        sin_u * cos_s + cos_u * sin_s * cos_a1,
        (1.0 - flattening) * (sin_alpha * sin_alpha + across * across).sqrt(),
    );
    let lambda = atan2(sin_s * sin_a1, cos_u * cos_s - sin_u * sin_s * cos_a1);
    let c = flattening / 16.0 * cos2_alpha * (4.0 + flattening * (4.0 - 3.0 * cos2_alpha));
    let apart = lambda
        - (1.0 - c)
            * flattening
            * sin_alpha
            * (sigma + c * sin_s * (cos_2m + c * cos_s * (-1.0 + 2.0 * cos_2m * cos_2m)));
    (latitude, from.1 + apart)
}

impl Placement {
    /// The middle of Poland, its north that of the body.
    pub fn usual() -> Self {
        Self {
            latitude: USUAL_LATITUDE.to_radians(),
            longitude: USUAL_LONGITUDE.to_radians(),
            ..Self::default()
        }
    }

    /// Where a point of the plane is: as far from the zero as on the plane, along the shortest way which leaves it in the same direction,
    /// and as high over the body as over the plane.
    pub fn place(&self, body: &Body, local: DVec3) -> Position {
        let distance = hypot(local.x, local.z);
        let mut point = (self.latitude, self.longitude);
        if distance > 0.0 {
            // the east is -x
            let bearing = atan2(-local.x, local.z) + self.azimuth;
            point = geodesic(body, point, bearing, distance);
        }
        Position::from_metres(body.to_cartesian(Geodetic {
            latitude: point.0,
            longitude: point.1,
            height: self.height + local.y,
        }))
    }

    /// The axes of the plane at a point of it, put on the body: its columns are the ways west, up and north in the world. Up is the
    /// vertical of the body there.
    pub fn frame(&self, body: &Body, local: DVec3) -> DMat3 {
        // to 10 m on both sides: the micrometres of the positions leave it 1e-7 off at most
        let step = DVec3::new(0.0, 0.0, 10.0);
        let place = |local| self.place(body, local).to_metres();
        let up = body.up(place(local));
        let along = place(local + step) - place(local - step);
        let north = (along - up * along.dot(up)).normalize();
        DMat3::from_cols(up.cross(north), up, north)
    }
}

/// A block of a scenery put onto a body as a whole, turned and moved as its middle is, instead of point by point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlockFrame {
    /// Its middle in the scenery.
    pub centre: DVec3,
    /// Its middle in the world of the body.
    pub placed: DVec3,
    /// Turns vectors of the scenery into those of the world.
    pub frame: DMat3,
}

impl BlockFrame {
    /// A point of the block in the world.
    pub fn point(&self, local: DVec3) -> DVec3 {
        self.placed + self.frame * (local - self.centre)
    }

    /// A direction in the block in the world.
    pub fn vector(&self, local: DVec3) -> DVec3 {
        self.frame * local
    }

    /// The point of the block which is at a place in the world.
    pub fn local(&self, world: DVec3) -> DVec3 {
        self.centre + self.frame.transpose() * (world - self.placed)
    }

    /// Turns the vertices of a chunk and gives the place in the world they are counted from then.
    pub fn place(&self, origin: DVec3, vertices: &mut [Vertex]) -> DVec3 {
        let turned = |vector: [f32; 3]| self.vector(Vec3::from(vector).as_dvec3()).as_vec3().to_array();
        for vertex in vertices {
            vertex.position = turned(vertex.position);
            vertex.normal = turned(vertex.normal);
        }
        self.point(origin)
    }
}

/// Where a scenery lies on a body. Every point of it goes through [`place`](Self::place), every direction through
/// [`frame`](Self::frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SceneryPlacement {
    /// The body.
    pub body: Body,
    /// Where the projection has its zero.
    pub placement: Placement,
    /// Where the zero of the scenery is, counted from that of the projection.
    pub shift: DVec3,
}

/// Where a scenery says it is, by the first mark of a known system in the first 200 lines of its own file. `None` for a point in PUWG
/// 1992 which isn't in Poland: the system reaches no further.
pub fn georeference_of(header: &Header) -> Option<Georeference> {
    let marks = header
        .marks
        .iter()
        .filter(|mark| mark.letter == 'g' && mark.line <= MARKED_LINES);
    let found = marks
        .filter_map(|mark| Georeference::from_text(&mark.text))
        .next()?;
    let known = match found {
        Georeference::Puwg1992 { east, north } => {
            (140_000.0..=890_000.0).contains(&east) && (120_000.0..=800_000.0).contains(&north)
        }
        Georeference::Eu07 { .. } => true,
    };
    known.then_some(found)
}

impl SceneryPlacement {
    /// Of a scenery which says where it is, or doesn't. In PUWG 1992 its north goes along that of the grid, and its lengths stay those of
    /// its files; the made-up sceneries of a grid all go through one projection, so they join each other exactly; the others go to
    /// the middle of Poland.
    pub fn new(body: Body, georeference: Option<Georeference>) -> Self {
        let (placement, shift) = match georeference {
            Some(Georeference::Puwg1992 { east, north }) => {
                let place = Projection::PUWG_1992.to_geodetic(east, north);
                let placement = Placement {
                    latitude: place.latitude,
                    longitude: place.longitude,
                    azimuth: place.convergence,
                    height: 0.0,
                };
                (placement, DVec3::ZERO)
            }
            Some(Georeference::Eu07 { east, north }) => {
                let shift = DVec3::new(
                    -(east - GRID_ANCHOR) * 1000.0,
                    0.0,
                    (north - GRID_ANCHOR) * 1000.0,
                );
                (Placement::usual(), shift)
            }
            None => (Placement::usual(), DVec3::ZERO),
        };
        Self {
            body,
            placement,
            shift,
        }
    }

    /// Where a point of the scenery is in the world.
    pub fn place(&self, local: DVec3) -> DVec3 {
        self.placement.place(&self.body, local + self.shift).to_metres()
    }

    /// Turns vectors of the scenery at the point into those of the world: its columns are the ways west, up and north there.
    pub fn frame(&self, local: DVec3) -> DMat3 {
        self.placement.frame(&self.body, local + self.shift)
    }

    /// The point of the scenery which is at a place in the world, to the micrometres of [`Position`].
    pub fn locate(&self, world: DVec3) -> DVec3 {
        let mut local = self.frame(DVec3::ZERO).transpose() * (world - self.place(DVec3::ZERO));
        // the frame misses the projection by the square of the distance over the radius, so each step leaves that much of the miss
        for _ in 0..6 {
            let miss = world - self.place(local);
            local += self.frame(local).transpose() * miss;
            if miss.length() < 1e-5 {
                break;
            }
        }
        local
    }

    /// How a block of the scenery around the point goes onto the body as a whole.
    pub fn block(&self, centre: DVec3) -> BlockFrame {
        BlockFrame {
            centre,
            placed: self.place(centre),
            frame: self.frame(centre),
        }
    }

    /// How far the corner of a square comes from its place when the square goes onto the body as a whole \[m\]. `half` is half of its side.
    pub fn bend(&self, half: f64) -> f64 {
        let corner = DVec3::new(half, 0.0, half);
        (self.block(DVec3::ZERO).point(corner) - self.place(corner)).length()
    }

    /// Puts a chunk of a scenery onto the body: turns its vertices and gives the place in the world they are counted from then. A chunk which
    /// reaches so far that it would bend by more than [`MOST_BEND`] as a whole goes there point by point.
    pub fn place_chunk(&self, origin: DVec3, vertices: &mut [Vertex]) -> DVec3 {
        let block = self.block(origin);
        let reach = |vertex: &Vertex| hypot(vertex.position[0].into(), vertex.position[2].into());
        let reach = vertices.iter().map(reach).fold(0.0, f64::max);
        if reach * reach / (2.0 * self.body.semi_axes().1) <= MOST_BEND {
            return block.place(origin, vertices);
        }
        for vertex in vertices {
            let place = self.place(origin + Vec3::from(vertex.position).as_dvec3());
            vertex.position = (place - block.placed).as_vec3().to_array();
            vertex.normal = block
                .vector(Vec3::from(vertex.normal).as_dvec3())
                .as_vec3()
                .to_array();
        }
        block.placed
    }

    /// The plane of the scenery as seen from the world: the one which touches the body at its zero, in its axes there.
    pub fn plan(&self) -> Plan {
        Plan::with_frame(
            self.body,
            self.place(DVec3::ZERO),
            self.frame(DVec3::ZERO).transpose(),
        )
    }

    /// The latitude, the longitude and the height of a point of the scenery.
    pub fn geodetic(&self, local: DVec3) -> Geodetic {
        self.body.to_geodetic(self.place(local))
    }

    /// What a cache of things put onto the body has to have in its name: all the placement is made of, to the last bit.
    pub fn key(&self) -> String {
        let (a, b) = self.body.semi_axes();
        let Placement {
            latitude,
            longitude,
            azimuth,
            height,
        } = self.placement;
        let numbers = [
            a,
            b,
            latitude,
            longitude,
            azimuth,
            height,
            self.shift.x,
            self.shift.z,
        ];
        let numbers = numbers.map(|number| format!("{:x}", number.to_bits()));
        format!("planet 1 {} {}", self.body.kind() as u8, numbers.join(" "))
    }
}

#[cfg(test)]
#[path = "placement_tests.rs"]
mod tests;
