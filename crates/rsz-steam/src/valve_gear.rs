// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/steam/valve_gear.h, physics/steam/valve_gear.cpp
//! Heusinger (Walschaerts) valve gear as a plane linkage, solved exactly from its dimensions, with no linearisation: the
//! slip of the die block and the unequal cutoffs of the two ends of the cylinder come out of the geometry.
//!
//! The crank angle is counted the way the wheels turn running forwards; at 0 the crank points forwards and the piston is at
//! its front dead centre, at pi at the back one. Lengths in m, angles in rad.

use std::f64::consts::{PI, TAU};

use rsz_core::glam::{DVec2, dvec2};
use serde::{Deserialize, Serialize};

use crate::math::Math;
use crate::parameters::{CylinderParameters, ValveGearParameters};

pub(crate) const MILLIMETRES: f64 = 1000.0;

/// Where the parts of the gear of one cylinder are.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ValvePosition {
    /// The travel of the valve from its central position, forwards.
    pub valve: f64,
    /// The die block along the arc of the link from its pivot, up.
    pub die_block: f64,
    /// The angle of the link.
    pub link: f64,
    /// The angle of the combination lever.
    pub lever: f64,
    /// x of the crosshead pin from the driving axle.
    pub crosshead: f64,
}

/// Where the rods of one side are which one sees from outside. They follow from the angle of its crank alone: the reverser moves
/// only what is between the link and the valve. The angles are those of the way from the back end of a rod to its front one, up from
/// straight ahead.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RodPlaces {
    /// The crank pin from the driving axle, forwards and up.
    pub crank_pin: [f64; 2],
    /// x of the crosshead pin from the driving axle; the piston goes with it.
    pub crosshead: f64,
    /// The angle of the connecting rod, from the crank pin to the crosshead.
    pub connecting_rod: f64,
    /// The angle of the eccentric rod, from the return crank to the foot of the link.
    pub eccentric_rod: f64,
    /// The angle of the link, as [`ValvePosition::link`].
    pub link: f64,
}

/// The openings of the ports of a cylinder, m along the valve.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PortOpenings {
    /// Of the front end to the steam chest.
    pub front_admission: f64,
    /// Of the front end to the exhaust.
    pub front_exhaust: f64,
    /// Of the back end to the steam chest.
    pub back_admission: f64,
    /// Of the back end to the exhaust.
    pub back_exhaust: f64,
}

/// x of the valve spindle pin, the angle of the combination lever, the die block on the link; mm and rad.
type Unknowns = [f64; 3];

/// The last solution of a gear, which the next one carries on from. It is a part of the state of the engine: the solution
/// is one of several the rods could be put together in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GearSolution {
    link: f64,
    unknowns: Unknowns,
    solved: bool,
    crank: f64,
    weighshaft: f64,
}

impl GearSolution {
    /// Whether all its numbers are numbers.
    pub(crate) fn is_finite(&self) -> bool {
        self.link.is_finite()
            && self.unknowns.iter().all(|value| value.is_finite())
            && self.crank.is_finite()
            && self.weighshaft.is_finite()
    }
}

/// The dimensions of the valve gear of one cylinder, in mm as on the drawing.
#[derive(Clone, Copy, Debug)]
pub struct ValveGear {
    crank: f64,
    connecting_rod: f64,
    return_crank: f64,
    return_crank_angle: f64,
    eccentric_rod: f64,
    link_pivot: DVec2,
    link_foot: f64,
    link_foot_setback: f64,
    link_radius: f64,
    radius_rod: f64,
    radius_rod_tail: f64,
    lever_upper: f64,
    lever_lower: f64,
    valve_height: f64,
    valve_centre: f64,
    union_link: f64,
    crosshead_arm: f64,
    weighshaft_x: f64,
    weighshaft_y: f64,
    lifting_arm: f64,
    lifting_link: f64,
    steam_lap: f64,
    exhaust_lap: f64,
    port_width: f64,
}

pub(crate) fn radians(degrees: f64) -> f64 {
    degrees * PI / 180.0
}

/// A turn by an angle.
struct Turn {
    cosine: f64,
    sine: f64,
}

impl Turn {
    fn by(angle: f64) -> Self {
        Self {
            cosine: angle.cosine(),
            sine: angle.sine(),
        }
    }

    fn turned(&self, vector: DVec2) -> DVec2 {
        dvec2(
            self.cosine * vector.x - self.sine * vector.y,
            self.sine * vector.x + self.cosine * vector.y,
        )
    }
}

/// What doesn't move while the rods are being solved, in mm.
struct Held {
    link: Turn,
    /// The centre of the arc of the link, from its pivot, before the link turns.
    arc_centre: DVec2,
    /// Where on the arc the middle of the link is.
    arc_middle: f64,
    crosshead_pin: DVec2,
    /// The end of the lifting arm.
    lift: DVec2,
}

/// How far an angle is from another one round the circle.
fn angle_between(first: f64, second: f64) -> f64 {
    let rest = ((first - second) % TAU).abs();
    if rest > PI { TAU - rest } else { rest }
}

/// Solves `matrix * x = right` by Gaussian elimination with partial pivoting.
fn solve3(mut matrix: [[f64; 3]; 3], mut right: [f64; 3]) -> [f64; 3] {
    for column in 0..3 {
        // the row of the largest element of the column, from the diagonal down
        let mut pivot = column;
        for row in column + 1..3 {
            if matrix[row][column].abs() > matrix[pivot][column].abs() {
                pivot = row;
            }
        }
        matrix.swap(column, pivot);
        right.swap(column, pivot);
        for row in column + 1..3 {
            let factor = matrix[row][column] / matrix[column][column];
            for element in column..3 {
                matrix[row][element] -= factor * matrix[column][element];
            }
            right[row] -= factor * right[column];
        }
    }
    let mut result = [0.0; 3];
    for row in (0..3).rev() {
        let mut sum = right[row];
        for element in row + 1..3 {
            sum -= matrix[row][element] * result[element];
        }
        result[row] = sum / matrix[row][row];
    }
    result
}

impl ValveGear {
    /// The gear of one side of a locomotive.
    pub fn new(gear: &ValveGearParameters, cylinders: &CylinderParameters) -> Self {
        Self {
            crank: cylinders.crank * MILLIMETRES,
            connecting_rod: cylinders.connecting_rod * MILLIMETRES,
            return_crank: gear.return_crank * MILLIMETRES,
            return_crank_angle: radians(gear.return_crank_angle),
            eccentric_rod: gear.eccentric_rod * MILLIMETRES,
            link_pivot: dvec2(gear.link_x * MILLIMETRES, gear.link_y * MILLIMETRES),
            link_foot: gear.link_foot * MILLIMETRES,
            link_foot_setback: gear.link_foot_setback * MILLIMETRES,
            link_radius: gear.link_radius * MILLIMETRES,
            radius_rod: gear.radius_rod * MILLIMETRES,
            radius_rod_tail: gear.radius_rod_tail * MILLIMETRES,
            lever_upper: gear.combination_lever_upper * MILLIMETRES,
            lever_lower: gear.combination_lever_lower * MILLIMETRES,
            valve_height: gear.valve_height * MILLIMETRES,
            valve_centre: gear.valve_centre * MILLIMETRES,
            union_link: gear.union_link * MILLIMETRES,
            crosshead_arm: gear.crosshead_arm * MILLIMETRES,
            weighshaft_x: gear.weighshaft_x * MILLIMETRES,
            weighshaft_y: gear.weighshaft_y * MILLIMETRES,
            lifting_arm: gear.lifting_arm * MILLIMETRES,
            lifting_link: gear.lifting_link * MILLIMETRES,
            steam_lap: gear.steam_lap * MILLIMETRES,
            exhaust_lap: gear.exhaust_lap * MILLIMETRES,
            port_width: gear.port_width * MILLIMETRES,
        }
    }

    /// x of the crosshead pin, mm.
    fn crosshead(&self, crank: f64) -> f64 {
        let offset = self.crank * crank.sine();
        self.crank * crank.cosine() + (self.connecting_rod * self.connecting_rod - offset * offset).sqrt()
    }

    /// The piston's way from its front dead centre, 0..stroke.
    pub fn piston(&self, crank: f64) -> f64 {
        (self.connecting_rod + self.crank - self.crosshead(crank)) / MILLIMETRES
    }

    /// The derivative of the piston's way by the crank angle.
    pub fn piston_rate(&self, crank: f64) -> f64 {
        let sine = crank.sine();
        let cosine = crank.cosine();
        let offset = self.crank * sine;
        (self.crank * sine
            + self.crank * self.crank * sine * cosine
                / (self.connecting_rod * self.connecting_rod - offset * offset).sqrt())
            / MILLIMETRES
    }

    /// The stroke of the piston.
    pub fn stroke(&self) -> f64 {
        2.0 * self.crank / MILLIMETRES
    }

    /// How far the valve covers the port to the steam chest when central.
    pub fn steam_lap(&self) -> f64 {
        self.steam_lap / MILLIMETRES
    }

    /// How far the valve covers the port to the exhaust when central.
    pub fn exhaust_lap(&self) -> f64 {
        self.exhaust_lap / MILLIMETRES
    }

    /// The width of a port along the valve.
    pub fn port_width(&self) -> f64 {
        self.port_width / MILLIMETRES
    }

    /// The rod from the return crank to the foot of the link, and the way the foot swings, with the link at the angle.
    fn eccentric_rod(&self, crank: f64, link: f64) -> (DVec2, DVec2) {
        let eccentric = crank - self.return_crank_angle;
        let return_crank = dvec2(
            self.return_crank * eccentric.cosine(),
            -self.return_crank * eccentric.sine(),
        );
        let foot = dvec2(
            -self.link_foot_setback,
            -(self.link_foot * self.link_foot - self.link_foot_setback * self.link_foot_setback).sqrt(),
        );
        let turn = Turn::by(link);
        (
            self.link_pivot + turn.turned(foot) - return_crank,
            turn.turned(dvec2(-foot.y, foot.x)),
        )
    }

    /// The angle of the link, its foot held by the eccentric rod to the return crank: Newton's method from the last angle.
    fn link_angle(&self, last: f64, crank: f64) -> f64 {
        const ITERATIONS: usize = 30;
        let mut angle = last;
        for _ in 0..ITERATIONS {
            let (rod, swing) = self.eccentric_rod(crank, angle);
            let step = (rod.dot(rod) - self.eccentric_rod * self.eccentric_rod) / (2.0 * rod.dot(swing));
            angle -= step;
            if step.abs() < 1.0e-13 {
                break;
            }
        }
        angle
    }

    /// Where the rods outside are with the crank at an angle.
    pub fn rods(&self, crank: f64) -> RodPlaces {
        // the link swings about its middle, from where the root is found at any angle of the crank
        let link = self.link_angle(0.0, crank);
        let (rod, _) = self.eccentric_rod(crank, link);
        let pin = dvec2(self.crank * crank.cosine(), -self.crank * crank.sine());
        RodPlaces {
            crank_pin: [pin.x / MILLIMETRES, pin.y / MILLIMETRES],
            crosshead: self.crosshead(crank) / MILLIMETRES,
            connecting_rod: (-pin.y / self.connecting_rod).arcsine(),
            eccentric_rod: (rod.y / self.eccentric_rod).clamp(-1.0, 1.0).arcsine(),
            link,
        }
    }

    /// What the rods are held by at the given angle of the link, place of the crosshead (mm) and angle of the lifting arm.
    fn held(&self, link: f64, crosshead: f64, weighshaft: f64) -> Held {
        // the arc of the link has its centre at the head of the lever with the valve central
        let arc_centre = dvec2(
            self.valve_centre - self.link_pivot.x,
            self.valve_height + self.lever_upper - self.link_pivot.y,
        );
        Held {
            link: Turn::by(link),
            arc_centre,
            arc_middle: (-arc_centre.y / self.link_radius).arcsine(),
            crosshead_pin: dvec2(crosshead, -self.crosshead_arm),
            lift: dvec2(
                self.weighshaft_x + self.lifting_arm * weighshaft.cosine(),
                self.weighshaft_y + self.lifting_arm * weighshaft.sine(),
            ),
        }
    }

    /// How far the union link, the radius rod and the lifting link are from their lengths (squared), for the given place of
    /// the valve spindle pin, angle of the combination lever and place of the die block.
    fn residuals(&self, unknowns: &Unknowns, held: &Held) -> Unknowns {
        let along = dvec2(unknowns[1].sine(), unknowns[1].cosine());
        let spindle = dvec2(unknowns[0], self.valve_height);
        let lever_head = spindle + along * self.lever_upper;
        let lever_foot = spindle - along * self.lever_lower;
        let arc = held.arc_middle + unknowns[2] / self.link_radius;
        let block = self.link_pivot
            + held
                .link
                .turned(held.arc_centre + dvec2(-arc.cosine(), arc.sine()) * self.link_radius);
        let tail = block + (block - lever_head) * (self.radius_rod_tail / self.radius_rod);
        let union_link = lever_foot - held.crosshead_pin;
        let radius_rod = lever_head - block;
        let lifting_link = tail - held.lift;
        [
            union_link.dot(union_link) - self.union_link * self.union_link,
            radius_rod.dot(radius_rod) - self.radius_rod * self.radius_rod,
            lifting_link.dot(lifting_link) - self.lifting_link * self.lifting_link,
        ]
    }

    /// The step of Newton's method, the Jacobian taken by central differences.
    fn newton_step(&self, unknowns: &Unknowns, held: &Held) -> Unknowns {
        const PROBES: Unknowns = [1.0e-4, 1.0e-7, 1.0e-4];
        let mut jacobian = [[0.0; 3]; 3];
        for (column, probe) in PROBES.into_iter().enumerate() {
            let mut ahead = *unknowns;
            let mut behind = *unknowns;
            ahead[column] += probe;
            behind[column] -= probe;
            let up = self.residuals(&ahead, held);
            let down = self.residuals(&behind, held);
            for row in 0..3 {
                jacobian[row][column] = (up[row] - down[row]) / (2.0 * probe);
            }
        }
        solve3(jacobian, self.residuals(unknowns, held))
    }

    /// The linkage at the given angle of the crank and of the lifting arm of the weighshaft. The solution carries on from
    /// the last one, so the angles are to change little between the calls; [`ValveGear::follow`] gets there from anywhere.
    pub fn solve(&self, last: &mut GearSolution, crank: f64, weighshaft: f64) -> ValvePosition {
        const ITERATIONS: usize = 60;
        let link = self.link_angle(last.link, crank);
        let crosshead = self.crosshead(crank);
        let held = self.held(link, crosshead, weighshaft);
        let mut x = if last.solved {
            last.unknowns
        } else {
            [self.valve_centre, 0.0, 0.0]
        };
        for _ in 0..ITERATIONS {
            let step = self.newton_step(&x, &held);
            for index in 0..3 {
                x[index] -= step[index];
            }
            if step[0].abs().max(step[1].abs() / 1.0e-3).max(step[2].abs()) < 1.0e-9 {
                break;
            }
        }
        *last = GearSolution {
            link,
            unknowns: x,
            solved: true,
            crank,
            weighshaft,
        };
        ValvePosition {
            valve: (x[0] - self.valve_centre) / MILLIMETRES,
            die_block: x[2] / MILLIMETRES,
            link,
            lever: x[1],
            crosshead: crosshead / MILLIMETRES,
        }
    }

    /// The linkage brought to the given angles from wherever it was, going round with the crank in small steps.
    pub fn follow(&self, last: &mut GearSolution, crank: f64, weighshaft: f64) -> ValvePosition {
        const NEAR_CRANK: f64 = 0.2; // rad
        const NEAR_WEIGHSHAFT: f64 = 0.02;
        const STRIDE: f64 = PI / 180.0;
        if last.solved
            && angle_between(crank, last.crank) < NEAR_CRANK
            && (weighshaft - last.weighshaft).abs() < NEAR_WEIGHSHAFT
        {
            return self.solve(last, crank, weighshaft);
        }
        // from the crank pointing forwards once round and on to where it is, on the continuous branch of the solution
        *last = GearSolution::default();
        let target = TAU + (crank % TAU + TAU) % TAU;
        let strides = (target / STRIDE).ceil() as u32;
        for step in 0..strides {
            self.solve(last, target * f64::from(step) / f64::from(strides), weighshaft);
        }
        let position = self.solve(last, target, weighshaft);
        last.crank = crank;
        position
    }

    /// The openings the valve leaves with the given travel from its centre.
    pub fn openings(&self, valve: f64) -> PortOpenings {
        let travel = valve * MILLIMETRES;
        let open = |opening: f64| opening.clamp(0.0, self.port_width) / MILLIMETRES;
        PortOpenings {
            front_admission: open(travel - self.steam_lap),
            front_exhaust: open(-travel - self.exhaust_lap),
            back_admission: open(-travel - self.steam_lap),
            back_exhaust: open(travel - self.exhaust_lap),
        }
    }

    /// The first place round the revolution where the rods don't meet, with the lifting arm at the given angle.
    pub(crate) fn gap(&self, weighshaft: f64) -> Option<f64> {
        const STEPS: u32 = 72;
        const TOLERANCE: f64 = 1.0e-3; // mm^2
        let mut last = GearSolution::default();
        // twice round, for the solution to settle on its continuous branch
        (0..2 * STEPS).find_map(|step| {
            let crank = TAU * f64::from(step) / f64::from(STEPS);
            self.solve(&mut last, crank, weighshaft);
            let held = self.held(last.link, self.crosshead(crank), weighshaft);
            let left = self.residuals(&last.unknowns, &held);
            let rod = self.eccentric_rod(crank, last.link).0;
            let eccentric = rod.dot(rod) - self.eccentric_rod * self.eccentric_rod;
            // a NaN isn't under the tolerance either
            let closed = left.iter().chain([&eccentric]).all(|rod| rod.abs() < TOLERANCE);
            (step >= STEPS && !closed).then_some(crank - TAU)
        })
    }
}

/// The angle of the lifting arm with the die block, on the average of a revolution, in the pivot of the link.
pub fn mid_gear(gear: &ValveGear) -> f64 {
    const BISECTIONS: usize = 60;
    const STEPS: u32 = 72;
    let mut low = radians(-20.0);
    let mut high = radians(20.0);
    for _ in 0..BISECTIONS {
        let middle = 0.5 * (low + high);
        let mut last = GearSolution::default();
        let mut sum = 0.0;
        for step in 0..STEPS {
            sum += gear
                .solve(&mut last, TAU * f64::from(step) / f64::from(STEPS), middle)
                .die_block;
        }
        if sum > 0.0 {
            high = middle;
        } else {
            low = middle;
        }
    }
    0.5 * (low + high)
}

/// The angle of the lifting arm for the given place of the reverser's nut, -1 full reverse gear .. 1 full forward gear.
pub fn weighshaft_angle(parameters: &ValveGearParameters, mid_gear: f64, reverser: f64) -> f64 {
    let travel = reverser
        * if reverser >= 0.0 {
            parameters.screw_forward
        } else {
            parameters.screw_reverse
        };
    mid_gear - (travel / parameters.reach_rod_arm).clamp(-0.999, 0.999).arcsine()
}

/// The place of the reverser's nut for the given angle of the lifting arm: [`weighshaft_angle`] the other way round.
pub fn reverser_position(parameters: &ValveGearParameters, mid_gear: f64, weighshaft: f64) -> f64 {
    let travel = (mid_gear - weighshaft).sine() * parameters.reach_rod_arm;
    travel
        / if travel >= 0.0 {
            parameters.screw_forward
        } else {
            parameters.screw_reverse
        }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rods_outside_are_where_the_whole_gear_has_them() {
        let (figures, cylinders) = (ValveGearParameters::default(), CylinderParameters::default());
        let gear = ValveGear::new(&figures, &cylinders);
        let mut last = GearSolution::default();
        for degrees in 0..720 {
            let crank = radians(f64::from(degrees));
            let whole = gear.solve(&mut last, crank, 0.1);
            let rods = gear.rods(crank);
            assert!((rods.link - whole.link).abs() < 1e-9, "{degrees}: {rods:?}");
            assert!((rods.crosshead - whole.crosshead).abs() < 1e-12);
            // from the crank pin along the rod one comes to the crosshead
            let [x, y] = rods.crank_pin;
            let rod = cylinders.connecting_rod;
            let end = [
                x + rod * rods.connecting_rod.cosine(),
                y + rod * rods.connecting_rod.sine(),
            ];
            assert!((end[0] - rods.crosshead).abs() < 1e-9 && end[1].abs() < 1e-9);
            // and along the eccentric rod to the foot of the link, as far from its pivot as the link is long
            let eccentric = crank - radians(figures.return_crank_angle);
            let foot = dvec2(
                figures.return_crank * eccentric.cosine()
                    + figures.eccentric_rod * rods.eccentric_rod.cosine(),
                -figures.return_crank * eccentric.sine() + figures.eccentric_rod * rods.eccentric_rod.sine(),
            );
            let away = foot.distance(dvec2(figures.link_x, figures.link_y));
            assert!((away - figures.link_foot).abs() < 1e-9, "{degrees}: {away}");
        }
    }
}
