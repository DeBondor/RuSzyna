// SPDX-License-Identifier: MPL-2.0
//! Makes a [`VehicleWalk`] out of the models of a vehicle, which were never made for walking.
//!
//! The way of it:
//! 1. every triangle is sorted by the name of its submodel and by its slope: floor, wall, or nothing at all;
//! 2. what is left is put on a grid of 5 cm seen from above, small gaps in the floor are filled, and every place where a body
//!    fits is marked;
//! 3. doors and gangways are found, and the walls are cut open there; thin walls between rooms without a door get one;
//! 4. on the grid made again it is known what can be reached, and what is a room;
//! 5. where the floor of a room ends and no wall stands, an invisible one is put, so a coach is closed whatever the model is;
//! 6. seats and ladders are looked for.

mod areas;
mod closing;
mod cut;
mod openings;
mod raster;
mod seats;
mod sort;
mod surfaces;

use crate::config::WalkConfig;
use crate::geom::Aabb;
use crate::grid::WalkGrid;
use crate::mesh::{Mesh, Surface, Triangle};
use crate::vehicle::{Side, VehicleWalk};
use areas::Areas;
use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

/// Which model of a vehicle a part comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PartRole {
    /// The model seen from outside.
    Exterior,
    /// The `lowpolyinterior:` of the `.mmd`.
    Interior,
    /// The model of a cab, by its number.
    Cab(u8),
}

/// A submodel with its triangles, already in the frame of the vehicle.
#[derive(Clone, Copy, Debug)]
pub struct RawPart<'a> {
    /// The name, or better the path of names through the parents, as `body/door01/glass`.
    pub name: &'a str,
    /// The model it is from.
    pub role: PartRole,
    /// The corners, in metres in the frame of the vehicle.
    pub points: &'a [[f32; 3]],
    /// Three for every triangle. Empty when the points follow each other three by three.
    pub indices: &'a [u32],
}

/// Where the `.mmd` places a driver.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct DriverHint {
    /// The number of the cab.
    pub cab: u8,
    /// `driverNsitpos:`, which is the place of the eyes.
    pub eyes: DVec3,
}

/// `cabNdefinition:`: the box the eyes of the driver stay in, with the floor as its height.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CabHint {
    /// The number of the cab.
    pub cab: u8,
    /// The lowest corner of the box.
    pub min: DVec3,
    /// The highest corner of the box.
    pub max: DVec3,
}

/// What the definition of the vehicle tells. All of it may be missing.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct VehicleHints {
    /// `Dim` of the `.fiz`: width, height and length. Without it the size is that of the exterior model.
    pub size: Option<DVec3>,
    /// `driver0sitpos:` to `driver2sitpos:`, those which are there.
    pub drivers: Vec<DriverHint>,
    /// `cab0definition:` to `cab2definition:`, those which are there.
    pub cabs: Vec<CabHint>,
    /// `animdoorprefix:`
    pub door_prefix: Option<String>,
    /// `doors:` of the `locations:`: how far along the vehicle, and on which side.
    pub doors: Vec<(f64, Side)>,
}

/// What the builder found, for people who write a `*.walk.toml` and for the list of vehicles tested for walking.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct BuildReport {
    /// How many triangles came in.
    pub triangles_in: usize,
    /// How many are left to walk on and against.
    pub triangles_out: usize,
    /// The floor of the rooms one can stand on, m^2.
    pub room_area: f64,
    /// How much of it can be reached from the largest part of it.
    pub reachable: f64,
    /// Doors between rooms which were made where the model has a wall.
    pub passages: usize,
    /// The gaps in floors which were filled, m^2.
    pub filled: f64,
    /// The length of the invisible walls, m.
    pub barriers: f64,
    /// What was left out, and names in the file which match nothing.
    pub notes: Vec<String>,
}

/// More triangles than this of one vehicle are not looked at.
const MOST_TRIANGLES: usize = 4_000_000;

/// Builds the walkable form of a vehicle. Never fails: what makes no sense is left out and noted.
pub fn build_vehicle(
    parts: &[RawPart],
    hints: &VehicleHints,
    config: &WalkConfig,
) -> (VehicleWalk, BuildReport) {
    let mut report = BuildReport::default();
    let mut soup = sort::sort(parts, hints, config, &mut report);
    let hull = soup.hull;
    if hull.is_empty() {
        report
            .notes
            .push("there is no triangle to walk on or around".into());
        return (VehicleWalk::solid(0.0, 0.0, 0.0, 0.0).emptied(), report);
    }
    surfaces::add_from_config(&mut soup, config);
    surfaces::add_cab_rooms(&mut soup, hints, &mut report);

    // the first look, with the doors still shut, tells where the floors are
    let first = Areas::find(&soup, &[]);
    let mut openings = openings::find(&soup, &first, hints, config, &mut report);
    openings::cut_open(&mut soup, &openings, &first);
    let mut areas = Areas::find(&soup, &openings);
    if config.guesses().passages {
        let found = openings::passages(&areas, &openings);
        if !found.is_empty() {
            report.passages = found.len();
            openings::cut_open(&mut soup, &found, &areas);
            openings.extend(found);
            areas = Areas::find(&soup, &openings);
        }
    }
    let ladders = seats::ladders(&areas, &openings, config, &hull);
    let seats = seats::seats(&soup, &areas, hints, config, &mut report);

    let access = areas.access(&soup, hints);
    report.room_area = areas.room_area();
    report.reachable = areas.reachable_share();
    report.filled = areas.filled_area();
    let mut triangles = surfaces::collect(&soup, &areas);
    triangles.extend(areas.filling());
    if config.guesses().barriers {
        let (walls, length) = closing::close(&areas, &openings, &hull);
        triangles.extend(walls);
        report.barriers = length;
    }
    report.triangles_out = triangles.len();
    let grid = areas.into_grid();
    let walk = VehicleWalk {
        access,
        hull,
        mesh: Mesh::build(triangles),
        grid,
        openings,
        seats,
        ladders,
    };
    (walk, report)
}

impl VehicleWalk {
    /// Without anything to touch.
    fn emptied(mut self) -> Self {
        self.mesh = Mesh::default();
        self.grid = WalkGrid::default();
        self
    }
}

/// A triangle on its way through the builder.
#[derive(Clone, Copy, Debug)]
struct Piece {
    t: Triangle,
    role: PartRole,
    /// Cut away by no door, because a person wrote it down.
    fixed: bool,
}

/// The triangles which count, and what was found among the names.
#[derive(Clone, Debug, Default)]
struct Soup {
    pieces: Vec<Piece>,
    hull: Aabb,
    /// The boxes of the submodels which are door leaves.
    wings: Vec<Wing>,
    /// The boxes of the submodels named in the `submodels` of the config, by entry.
    door_boxes: Vec<Aabb>,
    seat_boxes: Vec<Vec<Aabb>>,
}

/// The leaf of a door, closed, as the model has it.
#[derive(Clone, Debug)]
struct Wing {
    name: String,
    bounds: Aabb,
}

impl Default for Aabb {
    fn default() -> Self {
        Aabb::EMPTY
    }
}

impl Soup {
    fn add(&mut self, points: [DVec3; 3], surface: Surface, role: PartRole) {
        self.pieces.push(Piece {
            t: Triangle::new(points, surface),
            role,
            fixed: true,
        });
    }

    /// Two triangles for a surface with four corners.
    fn add_quad(&mut self, q: [DVec3; 4], surface: Surface, role: PartRole) {
        self.add([q[0], q[1], q[2]], surface, role);
        self.add([q[0], q[2], q[3]], surface, role);
    }
}
