// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldgeometry.cpp, world/levelgeometry.h
//! The bodies a world can be on, and places on them.

use std::ops::{Add, Sub};

use rsz_core::glam::{DMat3, DVec2, DVec3};
use rsz_core::math::{atan2, cos, hypot, sin};

use crate::ground::Bytes;

/// WGS 84.
const SEMI_MAJOR: f64 = 6_378_137.0;
const FLATTENING: f64 = 1.0 / 298.257_223_563;
const SEMI_MINOR: f64 = SEMI_MAJOR * (1.0 - FLATTENING);
/// Enough for the latitude to settle to its last bit anywhere on the Earth: that takes 3 or 4.
const LATITUDE_STEPS: usize = 12;
const MICROMETRES: f64 = 1e6;
/// The radius of a curve larger than this is taken for a straight line \[m\].
const STRAIGHT: f64 = 15_000.0;

/// Metres as whole micrometres, halves away from zero. For numbers of a file take [`micrometres_checked`].
pub fn micrometres(metres: f64) -> i64 {
    (metres * MICROMETRES).round() as i64
}

/// The same; `None` for what isn't a number or doesn't fit.
pub fn micrometres_checked(metres: f64) -> Option<i64> {
    (metres.is_finite() && metres.abs() <= 9.2e12).then(|| micrometres(metres))
}

/// A place in the world of a body in whole micrometres: differences are exact, however far it is from the middle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Position {
    /// Micrometres.
    pub x: i64,
    /// Micrometres.
    pub y: i64,
    /// Micrometres.
    pub z: i64,
}

impl Position {
    /// The nearest one to a place in metres.
    pub fn from_metres(metres: DVec3) -> Self {
        let [x, y, z] = metres.to_array().map(micrometres);
        Self { x, y, z }
    }

    /// In metres, the nearest numbers there are.
    pub fn to_metres(self) -> DVec3 {
        DVec3::from([self.x, self.y, self.z].map(|along| along as f64 / MICROMETRES))
    }
}

impl Add for Position {
    type Output = Self;
    fn add(self, other: Self) -> Self {
        Self {
            x: self.x.wrapping_add(other.x),
            y: self.y.wrapping_add(other.y),
            z: self.z.wrapping_add(other.z),
        }
    }
}

impl Sub for Position {
    type Output = Self;
    fn sub(self, other: Self) -> Self {
        Self {
            x: self.x.wrapping_sub(other.x),
            y: self.y.wrapping_sub(other.y),
            z: self.z.wrapping_sub(other.z),
        }
    }
}

/// The kinds of bodies, with the numbers they have in files.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BodyKind {
    /// The Earth.
    Earth = 0,
    /// The planet the made-up sceneries share.
    Fictional = 1,
    /// No body at all: up is `y` everywhere.
    Plane = 2,
}

/// What a world is on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    kind: BodyKind,
    /// From the middle to the equator \[m\].
    a: f64,
    /// From the middle to a pole \[m\].
    b: f64,
}

/// A place on a body.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Geodetic {
    /// Radians to the north.
    pub latitude: f64,
    /// Radians to the east.
    pub longitude: f64,
    /// Metres over the ellipsoid.
    pub height: f64,
}

impl Body {
    /// The Earth, WGS 84.
    pub const EARTH: Self = Self {
        kind: BodyKind::Earth,
        a: SEMI_MAJOR,
        b: SEMI_MINOR,
    };
    /// The planet of the made-up sceneries, as large as the Earth.
    pub const FICTIONAL: Self = Self {
        kind: BodyKind::Fictional,
        a: SEMI_MAJOR,
        b: SEMI_MINOR,
    };
    /// The plane sceneries are written on.
    pub const PLANE: Self = Self {
        kind: BodyKind::Plane,
        a: 0.0,
        b: 0.0,
    };

    /// A planet of the made-up sceneries which is a ball. `None` for a radius which isn't one.
    pub fn ball(radius: f64) -> Option<Self> {
        (radius > 0.0 && radius.is_finite()).then_some(Self {
            kind: BodyKind::Fictional,
            a: radius,
            b: radius,
        })
    }

    /// Which kind it is.
    pub fn kind(&self) -> BodyKind {
        self.kind
    }

    /// From its middle to the equator, and to a pole \[m\]. Zeros for the plane.
    pub fn semi_axes(&self) -> (f64, f64) {
        (self.a, self.b)
    }

    /// Whether it is anything but the plane.
    pub fn is_curved(&self) -> bool {
        self.kind != BodyKind::Plane
    }

    /// The square of the first eccentricity.
    pub fn eccentricity_squared(&self) -> f64 {
        1.0 - (self.b * self.b) / (self.a * self.a)
    }

    /// Its record in a file: the kind, then both axes.
    pub fn to_bytes(&self) -> [u8; 17] {
        let mut bytes = [0; 17];
        bytes[0] = self.kind as u8;
        bytes[1..9].copy_from_slice(&self.a.to_le_bytes());
        bytes[9..].copy_from_slice(&self.b.to_le_bytes());
        bytes
    }

    /// From its record. `None` if it is cut short, of an unknown kind, or has axes a body of its kind can't have.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let mut bytes = Bytes(bytes);
        let (kind, a, b) = (bytes.u8()?, bytes.f64()?, bytes.f64()?);
        let kind = match kind {
            0 => BodyKind::Earth,
            1 => BodyKind::Fictional,
            2 => BodyKind::Plane,
            _ => return None,
        };
        let sound = match kind {
            BodyKind::Plane => a == 0.0 && b == 0.0,
            BodyKind::Earth => a == SEMI_MAJOR && b == SEMI_MINOR,
            BodyKind::Fictional => b > 0.0 && b <= a && a.is_finite(),
        };
        sound.then_some(Self { kind, a, b })
    }

    /// The way up at a place, 1 long: across the ellipsoid scaled through the place. In the very middle of a body no way is up; then it
    /// is that to the pole.
    pub fn up(&self, place: DVec3) -> DVec3 {
        if !self.is_curved() {
            return DVec3::Y;
        }
        let (a2, b2) = (self.a * self.a, self.b * self.b);
        let normal = DVec3::new(place.x / a2, place.y / a2, place.z / b2);
        let length = (normal.x * normal.x + normal.y * normal.y + normal.z * normal.z).sqrt();
        if length > 0.0 && length.is_finite() {
            normal / length
        } else {
            DVec3::Z
        }
    }

    /// The point of the surface on the ray from the middle. Without a meaning on the plane.
    pub fn surface_along(&self, direction: DVec3) -> DVec3 {
        let across = (direction.x * direction.x + direction.y * direction.y) / (self.a * self.a);
        let scale = 1.0 / (across + direction.z * direction.z / (self.b * self.b)).sqrt();
        direction * scale
    }

    /// Turns vectors of the world into the axes at the place: `x` to the west, `y` up, `z` to the north. At a pole, where no way is
    /// north, the west is against the `y` of the body.
    pub fn local_frame(&self, place: DVec3) -> DMat3 {
        if !self.is_curved() {
            return DMat3::IDENTITY;
        }
        let up = self.up(place);
        // the axis of the poles crossed with the vertical
        let east = DVec3::new(-up.y, up.x, 0.0);
        let length = (east.x * east.x + east.y * east.y).sqrt();
        let east = if length < 1e-12 { DVec3::Y } else { east / length };
        let north = up.cross(east);
        DMat3::from_cols(-east, up, north).transpose()
    }

    /// A vector of the world in the axes at the place. On the plane it is the same one, to the bit.
    pub fn to_local(&self, place: DVec3, vector: DVec3) -> DVec3 {
        if self.is_curved() {
            self.local_frame(place) * vector
        } else {
            vector
        }
    }

    /// A vector in the axes at the place, such as the wind, in those of the world.
    pub fn from_local(&self, place: DVec3, vector: DVec3) -> DVec3 {
        if self.is_curved() {
            self.local_frame(place).transpose() * vector
        } else {
            vector
        }
    }

    /// The slope which pulls at a vehicle: minus the part of its way ahead, 1 long, which goes up there.
    pub fn track_gradient(&self, ahead: DVec3, place: DVec3) -> f64 {
        if self.is_curved() {
            -ahead.dot(self.up(place))
        } else {
            -ahead.y
        }
    }

    /// The radius of the tightest curve of a path seen from above, by the circles through each three points \[m\]. `None` for a
    /// straight one.
    pub fn tightest_plan_radius(&self, points: &[DVec3]) -> Option<f64> {
        let origin = *points.get(points.len() / 2)?;
        let frame = self.local_frame(origin);
        let plan = |point: DVec3| {
            if !self.is_curved() {
                return DVec2::new(point.x, point.z);
            }
            let local = frame * (point - origin);
            DVec2::new(local.x, local.z)
        };
        let mut tightest: Option<f64> = None;
        for three in points.windows(3) {
            let &[a, b, c] = three else { continue };
            let [a, b, c] = [a, b, c].map(plan);
            let (ab, ac) = (b - a, c - a);
            let twice_area = (ab.x * ac.y - ab.y * ac.x).abs();
            if twice_area < 1e-9 {
                continue;
            }
            let radius = ab.length() * (c - b).length() * ac.length() / (2.0 * twice_area);
            if radius < STRAIGHT && tightest.is_none_or(|known| radius < known) {
                tightest = Some(radius);
            }
        }
        tightest
    }

    /// The vector turned a quarter about the vertical; the part of it which goes up stays. Without `back` it turns as `(-z, y, x)` on
    /// the plane, with it as `(z, y, -x)`.
    pub fn quarter_turn(&self, place: DVec3, vector: DVec3, back: bool) -> DVec3 {
        if !self.is_curved() {
            return match back {
                false => DVec3::new(-vector.z, vector.y, vector.x),
                true => DVec3::new(vector.z, vector.y, -vector.x),
            };
        }
        let up = self.up(place);
        let along = up * up.dot(vector);
        along
            + match back {
                false => vector.cross(up),
                true => up.cross(vector),
            }
    }

    /// What raises a point there by so much.
    pub fn lift(&self, place: DVec3, height: f64) -> DVec3 {
        if self.is_curved() {
            height * self.up(place)
        } else {
            DVec3::new(0.0, height, 0.0)
        }
    }

    /// How far a vector goes up there.
    pub fn rise(&self, place: DVec3, vector: DVec3) -> f64 {
        if self.is_curved() {
            self.up(place).dot(vector)
        } else {
            vector.y
        }
    }

    /// The part of a vector which lies level there.
    pub fn level(&self, place: DVec3, vector: DVec3) -> DVec3 {
        if !self.is_curved() {
            return DVec3::new(vector.x, 0.0, vector.z);
        }
        let up = self.up(place);
        vector - vector.dot(up) * up
    }

    /// A level vector to the left of a direction there, as long as the level part of it: `(z, 0, -x)` on the plane.
    pub fn level_left(&self, place: DVec3, direction: DVec3) -> DVec3 {
        if self.is_curved() {
            self.up(place).cross(direction)
        } else {
            DVec3::new(direction.z, 0.0, -direction.x)
        }
    }

    /// How high a place is over the surface, along its vertical \[m\]; its `y` on the plane.
    pub fn height(&self, place: DVec3) -> f64 {
        if !self.is_curved() {
            return place.y;
        }
        let ground = self.surface_along(place);
        (place - ground).dot(self.up(ground))
    }

    /// Where a place is in the world. Zero on the plane, which has no such places.
    pub fn to_cartesian(&self, place: Geodetic) -> DVec3 {
        if !self.is_curved() {
            return DVec3::ZERO;
        }
        let e2 = self.eccentricity_squared();
        let (sine, cosine) = (sin(place.latitude), cos(place.latitude));
        let n = self.a / (1.0 - e2 * sine * sine).sqrt();
        DVec3::new(
            (n + place.height) * cosine * cos(place.longitude),
            (n + place.height) * cosine * sin(place.longitude),
            (n * (1.0 - e2) + place.height) * sine,
        )
    }

    /// The latitude, the longitude and the height of a place in the world, the height to less than a micrometre. Zeros on the plane.
    pub fn to_geodetic(&self, place: DVec3) -> Geodetic {
        if !self.is_curved() {
            return Geodetic::default();
        }
        let e2 = self.eccentricity_squared();
        let p = hypot(place.x, place.y);
        let across = |sine: f64| self.a / (1.0 - e2 * sine * sine).sqrt();
        let mut latitude = atan2(place.z, p * (1.0 - e2));
        for _ in 0..LATITUDE_STEPS {
            let sine = sin(latitude);
            latitude = atan2(place.z + e2 * across(sine) * sine, p);
        }
        let sine = sin(latitude);
        Geodetic {
            latitude,
            longitude: atan2(place.y, place.x),
            // good at the poles as well, unlike p / cos(latitude) - n
            height: p * cos(latitude) + place.z * sine - self.a * self.a / across(sine),
        }
    }
}

#[cfg(test)]
#[path = "body_tests.rs"]
mod tests;
