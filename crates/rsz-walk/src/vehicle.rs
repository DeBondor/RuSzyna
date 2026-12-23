// SPDX-License-Identifier: MPL-2.0
//! What a kind of vehicle is to people on foot: its surfaces, doors, gangways, seats and ladders, in its own frame.

use crate::geom::{Aabb, flat, lift};
use crate::grid::WalkGrid;
use crate::mesh::{Mesh, Surface, Triangle};
use rsz_core::End;
use rsz_core::glam::{DVec2, DVec3};
use serde::{Deserialize, Serialize};

/// How much of a vehicle people can use.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Access {
    /// There are rooms to walk through.
    Interior,
    /// Only the driver's cab.
    Cab,
    /// No room, but steps, a platform or an open floor to stand on.
    Outside,
    /// A box one can walk around.
    None,
}

/// A side of a vehicle, looking towards its front.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    /// Towards `+x`.
    Left,
    /// Towards `-x`.
    Right,
}

/// What opens and closes an [`Opening`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OpeningKind {
    /// A door for passengers, moved by the doors of that side in the physics of the vehicle.
    Side(Side),
    /// A door a person opens by hand: into a cab, or of a coach without powered doors.
    Manual,
    /// A door between rooms. It never stops anybody; its leaf swings away from whoever comes
    /// ([`Crowd::interior_door`](crate::Crowd::interior_door)).
    Interior,
    /// The way into the next vehicle. Open when the gangways of both are coupled.
    Gangway(End),
}

/// Which way a leaf goes when it opens, along [`Opening::along`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Leaf {
    /// Two leaves which part in the middle.
    #[default]
    Both,
    /// Towards [`Opening::along`].
    Forward,
    /// Against [`Opening::along`].
    Backward,
}

/// A hole in a wall which people pass, and which a door may close.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Opening {
    /// The submodel it was found by, or the name in the file.
    pub name: String,
    /// What opens it.
    pub kind: OpeningKind,
    /// The middle of the threshold, at the height of the floor.
    pub center: DVec3,
    /// The horizontal unit vector out of the vehicle, as `x` and `z`. For a door between rooms either way through it.
    pub outward: DVec2,
    /// Of the free way when it is open, m.
    pub width: f64,
    /// Of the free way, m.
    pub height: f64,
    /// Which way it opens.
    pub leaf: Leaf,
}

impl Opening {
    /// The horizontal unit vector along the wall.
    pub fn along(&self) -> DVec2 {
        self.outward.perp()
    }

    /// The part of the width, along [`Self::along`] from the middle, which a door this far open (0 to 1) leaves free.
    pub fn gap(&self, openness: f64) -> (f64, f64) {
        let (half, open) = (self.width * 0.5, openness.clamp(0.0, 1.0));
        match self.leaf {
            Leaf::Both => (-half * open, half * open),
            Leaf::Forward => (-half, -half + self.width * open),
            Leaf::Backward => (half - self.width * open, half),
        }
    }

    /// Whether a leaf stands in this opening when it isn't open. An interior door gives way to everybody.
    pub fn closes(&self) -> bool {
        self.kind != OpeningKind::Interior
    }

    /// The horizontal distance of a place from the opening.
    pub fn distance(&self, p: DVec3) -> f64 {
        let to = flat(p - self.center);
        let past = (to.dot(self.along()).abs() - self.width * 0.5).max(0.0);
        DVec2::new(to.dot(self.outward), past).length()
    }
}

/// A place to sit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seat {
    /// Of the file, or made up.
    pub name: String,
    /// The place on the floor under the person.
    pub position: DVec3,
    /// Where a person sitting there faces: 0 is the front of the vehicle, growing towards its left.
    pub yaw: f64,
    /// How high the eyes are above `position`.
    pub eye: f64,
    /// How high the cushion is above `position`, for the pose of the body.
    pub cushion: f64,
    /// Where one stands up to.
    pub exit: DVec3,
    /// The number of the cab this is the driver's seat of.
    pub driver: Option<u8>,
}

/// Something to climb with hands and feet. Straight up from `bottom`, then over to `top`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ladder {
    /// Of the file, or made up.
    pub name: String,
    /// The feet of a person on the lowest rung.
    pub bottom: DVec3,
    /// Where one stands after climbing it.
    pub top: DVec3,
    /// Where the climber looks: the horizontal unit vector towards the ladder.
    pub facing: DVec2,
    /// The number of the door it leads to. It can't be climbed while that is closed.
    pub opening: Option<u16>,
}

impl Ladder {
    /// The feet of a person this high on the ladder.
    pub fn at(&self, y: f64) -> DVec3 {
        lift(flat(self.bottom), y.min(self.top.y))
    }
}

/// Everything people need to know of a kind of vehicle. One is shared by all vehicles made from the same files.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct VehicleWalk {
    /// How much of it is for people.
    pub access: Access,
    /// The body of the vehicle.
    pub hull: Aabb,
    /// Everything one stands on or bumps into.
    pub mesh: Mesh,
    /// Where one can stand.
    pub grid: WalkGrid,
    /// Doors and gangways. The number in the list is the number of the opening.
    pub openings: Vec<Opening>,
    /// The number in the list is the number of the seat.
    pub seats: Vec<Seat>,
    /// The number in the list is the number of the ladder.
    pub ladders: Vec<Ladder>,
}

impl VehicleWalk {
    /// A vehicle nothing is known of but its size: a box people walk around.
    pub fn solid(length: f64, width: f64, bottom: f64, top: f64) -> Self {
        let hull = Aabb::new(
            DVec3::new(-width * 0.5, bottom, -length * 0.5),
            DVec3::new(width * 0.5, top, length * 0.5),
        );
        Self {
            access: Access::None,
            hull,
            mesh: Mesh::build(box_triangles(&hull, Surface::Solid).to_vec()),
            grid: WalkGrid::default(),
            openings: Vec::new(),
            seats: Vec::new(),
            ladders: Vec::new(),
        }
    }

    /// The gangway at an end, with its number among the openings.
    pub fn gangway(&self, end: End) -> Option<(usize, &Opening)> {
        self.openings
            .iter()
            .enumerate()
            .find(|(_, o)| o.kind == OpeningKind::Gangway(end))
    }

    /// The seat of the driver in a cab, with its number among the seats.
    pub fn driver_seat(&self, cab: u8) -> Option<(usize, &Seat)> {
        self.seats.iter().enumerate().find(|(_, s)| s.driver == Some(cab))
    }

    /// Everywhere a passenger may appear: on the largest floor where one stands freely, but not in a doorway, nor past it in
    /// the bellows. In a vehicle so narrow that nobody stands freely, every place on that floor.
    pub fn places(&self) -> Vec<DVec3> {
        let doors: Vec<&Opening> = self.openings.iter().filter(|o| o.closes()).collect();
        let good = |p: &DVec3| {
            let inside = self.grid.node_near(*p, 0.1).is_some_and(|n| n.inside);
            (inside || self.access != Access::Interior)
                && doors.iter().all(|o| {
                    let to = flat(*p - o.center);
                    let past = to.dot(o.outward) > 0.0 && to.dot(o.along()).abs() < o.width * 0.5 + 0.5;
                    o.distance(*p) > 0.4 && !past
                })
        };
        let free = |p: &DVec3| {
            let mut fenced = false;
            let around = Aabb::new(*p + DVec3::Y * 0.5, *p + DVec3::Y).inflate(DVec3::new(0.2, 0.0, 0.2));
            self.mesh
                .near(&around, |t| fenced |= t.surface == Surface::Barrier);
            let sides = [DVec3::X, DVec3::NEG_X, DVec3::Z, DVec3::NEG_Z];
            !fenced
                && sides.iter().all(|way| {
                    self.grid
                        .node_near(*p + *way * 0.2, 0.1)
                        .is_some_and(|n| n.area == 0)
                })
        };
        let all: Vec<DVec3> = self.grid.places(0).filter(good).collect();
        let open: Vec<DVec3> = all.iter().copied().filter(free).collect();
        if open.is_empty() { all } else { open }
    }

    /// Where in this vehicle to let a passenger appear, the same place for the same number.
    pub fn place_for(&self, number: usize) -> Option<DVec3> {
        let places = self.places();
        // steps through the area by a large odd stride, so that people who appear together are apart
        (!places.is_empty()).then(|| places[number.wrapping_mul(7919) % places.len()])
    }
}

/// The sides of a box.
pub fn box_triangles(b: &Aabb, surface: Surface) -> [Triangle; 12] {
    let c = b.corners();
    const SIDES: [[usize; 4]; 6] = [
        [0, 1, 3, 2],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 3, 7, 6],
        [0, 2, 6, 4],
        [1, 3, 7, 5],
    ];
    std::array::from_fn(|i| {
        let s = SIDES[i / 2].map(|k| c[k]);
        let points = if i % 2 == 0 {
            [s[0], s[1], s[2]]
        } else {
            [s[0], s[2], s[3]]
        };
        Triangle::new(points, surface)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_free_what_they_should() {
        let mut o = Opening {
            name: String::new(),
            kind: OpeningKind::Side(Side::Left),
            center: DVec3::new(1.4, 1.2, 3.0),
            outward: DVec2::X,
            width: 1.0,
            height: 2.0,
            leaf: Leaf::Both,
        };
        assert_eq!(o.gap(0.5), (-0.25, 0.25));
        o.leaf = Leaf::Forward;
        assert_eq!(o.gap(0.25), (-0.5, -0.25));
        o.leaf = Leaf::Backward;
        assert_eq!(o.gap(1.5), (-0.5, 0.5));
        assert!((o.distance(DVec3::new(1.0, 1.2, 3.9)) - 0.4_f64.hypot(0.4)).abs() < 1e-12);
    }

    #[test]
    fn a_box_is_closed() {
        let w = VehicleWalk::solid(10.0, 3.0, 0.3, 4.0);
        assert_eq!(w.mesh.bounds().size().round(), DVec3::new(3.0, 4.0, 10.0).round());
        let area: f64 = w
            .mesh
            .triangles()
            .iter()
            .map(|t| {
                let [a, b, c] = t.corners();
                (b - a).cross(c - a).length() * 0.5
            })
            .sum();
        assert!((area - 2.0 * (30.0 + 37.0 + 11.1)).abs() < 1e-3);
        assert!(w.place_for(3).is_none());
    }
}
