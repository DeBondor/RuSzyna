// SPDX-License-Identifier: MPL-2.0
//! Vehicles made for the tests, as untidy as real ones: single-sided walls, gaps, clutter and closed ends.

use rsz_core::glam::{DQuat, DVec3};
use rsz_core::{Pose, VehicleId};
use rsz_walk::vehicle::VehicleWalk;
use rsz_walk::*;
use std::sync::{Arc, OnceLock};

pub const FLOOR: f64 = 1.2;
pub const HALF: f64 = 12.0;
pub const SIDE: f64 = 1.45;

/// Submodels being put together.
#[derive(Default, Clone)]
pub struct Model {
    pub parts: Vec<(String, PartRole, Vec<[f32; 3]>)>,
}

impl Model {
    fn part(&mut self, name: &str, role: PartRole) -> &mut Vec<[f32; 3]> {
        self.parts.push((name.into(), role, Vec::new()));
        &mut self.parts.last_mut().unwrap().2
    }

    pub fn build(&self, hints: &VehicleHints, config: &str) -> (VehicleWalk, BuildReport) {
        let parts: Vec<RawPart> = self
            .parts
            .iter()
            .map(|(name, role, points)| RawPart {
                name,
                role: *role,
                points,
                indices: &[],
            })
            .collect();
        let config = if config.is_empty() {
            WalkConfig::default()
        } else {
            WalkConfig::parse("test.walk.toml", config).unwrap()
        };
        build_vehicle(&parts, hints, &config)
    }
}

pub fn quad(out: &mut Vec<[f32; 3]>, q: [[f64; 3]; 4]) {
    let p = q.map(|c| c.map(|v| v as f32));
    out.extend([p[0], p[1], p[2], p[0], p[2], p[3]]);
}

/// A level rectangle.
pub fn level(out: &mut Vec<[f32; 3]>, x: (f64, f64), z: (f64, f64), y: f64) {
    quad(
        out,
        [[x.0, y, z.0], [x.1, y, z.0], [x.1, y, z.1], [x.0, y, z.1]],
    );
}

/// An upright rectangle over a line.
pub fn wall(out: &mut Vec<[f32; 3]>, a: (f64, f64), b: (f64, f64), y: (f64, f64)) {
    quad(
        out,
        [
            [a.0, y.0, a.1],
            [b.0, y.0, b.1],
            [b.0, y.1, b.1],
            [a.0, y.1, a.1],
        ],
    );
}

pub fn block(out: &mut Vec<[f32; 3]>, x: (f64, f64), y: (f64, f64), z: (f64, f64)) {
    level(out, x, z, y.0);
    level(out, x, z, y.1);
    wall(out, (x.0, z.0), (x.1, z.0), y);
    wall(out, (x.1, z.0), (x.1, z.1), y);
    wall(out, (x.1, z.1), (x.0, z.1), y);
    wall(out, (x.0, z.1), (x.0, z.0), y);
}

/// A coach with an entry at each end, a saloon between them with seats on both sides of an aisle, and a compartment behind a
/// closed wall at the rear. The doors have steps in the body, as old coaches do.
pub fn coach_model() -> Model {
    let mut m = Model::default();
    let door_z = 11.0;
    let door = (door_z - 0.45, door_z + 0.45);
    let ceiling = 3.4;

    let body = m.part("pudlo", PartRole::Exterior);
    for x in [-SIDE, SIDE] {
        // from the first entry over the windows to the last, and the corners
        wall(body, (x, -door.0), (x, door.0), (0.9, 3.6));
        for s in [-1.0, 1.0] {
            wall(body, (x, s * door.1), (x, s * HALF), (0.9, 3.6));
            wall(body, (x, s * door.0), (x, s * door.1), (3.25, 3.6));
        }
    }
    for z in [-HALF, HALF] {
        wall(body, (-SIDE, z), (SIDE, z), (0.9, 3.6));
    }
    level(body, (-SIDE, SIDE), (-HALF, HALF), 3.6);
    let wheels = m.part("wheel01", PartRole::Exterior);
    block(wheels, (-0.8, 0.8), (0.0, 0.9), (8.0, 9.0));
    let steps = m.part("stopnie", PartRole::Exterior);
    for x in [-1.0, 1.0] {
        for z in [-1.0, 1.0] {
            let z = (z * door.0, z * door.1);
            level(steps, (x * 1.0, x * 1.24), z, 0.88);
            level(steps, (x * 1.2, x * 1.5), z, 0.55);
            wall(steps, (x * 1.0, z.0), (x * 1.0, z.1), (0.88, FLOOR));
            wall(steps, (x * 1.22, z.0), (x * 1.22, z.1), (0.55, 0.88));
        }
    }
    for (i, (x, z)) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)]
        .into_iter()
        .enumerate()
    {
        let leaf = m.part(&format!("door0{}/skrzydlo", i + 1), PartRole::Exterior);
        let x = x * (SIDE - 0.05);
        block(
            leaf,
            (x - 0.02, x + 0.02),
            (0.95, 3.2),
            (z * door.0, z * door.1),
        );
    }

    let inside = m.part("podloga", PartRole::Interior);
    // the floor is in three pieces with gaps between them, and leaves the steps free
    level(inside, (-1.0, 1.0), (-HALF + 0.05, -9.6), FLOOR);
    level(inside, (-1.4, 1.4), (-9.4, 9.35), FLOOR);
    level(inside, (-1.0, 1.0), (9.55, HALF - 0.05), FLOOR + 0.01);
    for x in [-1.0, 1.0] {
        for z in [-1.0, 1.0] {
            level(inside, (x * 1.0, x * 1.4), (z * 9.55, z * door.0), FLOOR);
            level(inside, (x * 1.0, x * 1.4), (z * door.1, z * 11.95), FLOOR);
        }
    }
    let walls = m.part("sciany", PartRole::Interior);
    for x in [-1.4, 1.4] {
        wall(walls, (x, -door.0), (x, door.0), (FLOOR, ceiling));
        for s in [-1.0, 1.0] {
            wall(walls, (x, s * door.1), (x, s * 11.95), (FLOOR, ceiling));
        }
    }
    for z in [-11.95, 11.95] {
        wall(walls, (-1.4, z), (1.4, z), (FLOOR, ceiling));
    }
    level(walls, (-1.4, 1.4), (-11.95, 11.95), ceiling);
    // the front partition has a doorway, the rear one is shut
    for x in [-1.0, 1.0] {
        wall(walls, (x * 0.36, 9.45), (x * 1.4, 9.45), (FLOOR, ceiling));
    }
    wall(walls, (-0.36, 9.45), (0.36, 9.45), (3.2, ceiling));
    wall(walls, (-1.4, -9.45), (1.4, -9.45), (FLOOR, ceiling));

    let seats = m.part("fotele", PartRole::Interior);
    for x in [-1.0, 1.0] {
        for row in 0..11 {
            let z = -8.0 + 1.5 * f64::from(row);
            let side: (f64, f64) = (x * 0.37, x * 1.38);
            let side = (side.0.min(side.1), side.0.max(side.1));
            block(seats, side, (FLOOR + 0.35, FLOOR + 0.45), (z, z + 0.5));
            block(seats, side, (FLOOR + 0.35, FLOOR + 1.15), (z - 0.12, z));
        }
    }
    let cup = m.part("kubek", PartRole::Interior);
    block(cup, (-0.05, 0.05), (FLOOR + 0.5, FLOOR + 0.6), (1.0, 1.08));
    let figure = m.part("mechanik1", PartRole::Interior);
    block(figure, (-0.3, 0.3), (FLOOR, FLOOR + 1.7), (0.0, 0.5));
    m
}

pub fn coach_hints() -> VehicleHints {
    VehicleHints {
        size: Some(DVec3::new(2.9, 3.6, 24.0)),
        door_prefix: Some("door0".into()),
        ..VehicleHints::default()
    }
}

/// The coach, built once.
pub fn coach() -> Arc<VehicleWalk> {
    static COACH: OnceLock<Arc<VehicleWalk>> = OnceLock::new();
    COACH
        .get_or_init(|| Arc::new(coach_model().build(&coach_hints(), "").0))
        .clone()
}

/// A picture of the places to stand, for looking at: one letter for each area, `.` for outside.
#[allow(dead_code)]
pub fn picture(w: &VehicleWalk) -> String {
    let mut out = String::new();
    let hull = w.hull;
    let mut z = hull.min.z - 0.5;
    while z < hull.max.z + 0.5 {
        let mut x = hull.min.x - 0.5;
        out.push_str(&format!("{z:7.2} "));
        while x < hull.max.x + 0.5 {
            let c = (0..30)
                .rev()
                .find_map(|i| {
                    let y = hull.min.y - 0.5 + f64::from(i) * 0.1;
                    let g = w.grid.nearest(DVec3::new(x, y, z), 0.04)?;
                    let n = w.grid.node_near(g, 0.05)?;
                    let letter = (b'A' + (n.area % 26) as u8) as char;
                    Some(if n.inside { letter } else { letter.to_ascii_lowercase() })
                })
                .unwrap_or(' ');
            out.push(c);
            x += 0.05;
        }
        out.push('\n');
        z += 0.15;
    }
    out
}

pub fn at(x: f64, y: f64, z: f64, yaw: f64) -> Pose {
    Pose {
        position: DVec3::new(x, y, z),
        rotation: DQuat::from_rotation_y(yaw),
    }
}

pub const TRAIN: VehicleId = VehicleId(1);
