// SPDX-License-Identifier: MPL-2.0
//! A train of plain masses on their couplings, for the tests: the least glue there is around the mechanics of the crate, in
//! the order the original steps its vehicles in (the forces of all of them first, then their movement, then the hits).

// each test file is a crate of its own and uses its part of it
#![allow(dead_code)]

use rsz_core::{ByEnd, End, PHYSICS_DT};
use rsz_dynamics::collision::{
    BufferCategory, ContactEnergy, ContactStep, DRAW_GEAR_CRUSH, EndState, HitInput, VehicleKind,
    elastic_hit, hit,
};
use rsz_dynamics::coupler::{
    EndParameters, LinkStrength, PairInput, PairState, SpringCurve, Stop, solid_hit_loss,
};
use serde::{Deserialize, Serialize};

/// A vehicle on a straight, level track.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Wagon {
    /// kg.
    pub mass: f64,
    /// Between the buffer faces, m.
    pub length: f64,
    /// Of its middle along the track, m.
    pub x: f64,
    /// Towards the front of the train, m/s.
    pub velocity: f64,
    pub acceleration: f64,
    pub ends: ByEnd<EndParameters>,
    /// m.
    pub crush: ByEnd<f64>,
    pub kind: VehicleKind,
}

/// The coupling behind a wagon.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Joint {
    pub state: PairState,
    pub contact: ContactEnergy,
    pub coupled: bool,
    /// The velocity the wagons close in with at the start of the step, m/s.
    pub closing: f64,
    /// Of the buffers, N.
    pub compression: f64,
    /// The force between the wagons, positive when it pulls them together, N.
    pub force: f64,
}

/// The first wagon is the one at the front.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Train {
    pub wagons: Vec<Wagon>,
    pub joints: Vec<Joint>,
    #[serde(skip)]
    forces: Vec<f64>,
}

/// What acts on a wagon besides its couplings.
#[derive(Clone, Copy, Debug, Default)]
pub struct Load {
    /// Along the track, N.
    pub push: f64,
    /// Against the movement: the resistance and the brakes, never turning the wagon back, m/s2.
    pub retardation: f64,
}

/// A freight wagon with screw couplings, its buffers barely apart.
pub fn wagon(mass: f64, length: f64) -> Wagon {
    let end = EndParameters {
        buffers: SpringCurve::new(9.2e6, 0.11, 0.5),
        draw_gear: SpringCurve::new(4.5e6, 0.1, 0.3),
        slack: 0.02,
        buffers_unloading: 0.58,
        draw_gear_unloading: 0.58,
        damping: 5e4,
        link_stiffness: 850e3 / 0.003,
        crush_force: 2125e3,
        solid_restitution: 0.2,
        link: LinkStrength {
            yield_force: 680e3,
            ultimate: 850e3,
            hardening: 170e3 / 0.02,
            breakable: true,
        },
    };
    Wagon {
        mass,
        length,
        x: 0.0,
        velocity: 0.0,
        acceleration: 0.0,
        ends: ByEnd::new(end, end),
        crush: ByEnd::default(),
        kind: VehicleKind::Wagon,
    }
}

impl Train {
    /// The wagons one behind another at the speed \[m/s\], all coupled, their buffers the gap \[m\] apart.
    pub fn new(mut wagons: Vec<Wagon>, velocity: f64, gap: f64) -> Self {
        let mut x = 0.0;
        for wagon in &mut wagons {
            x -= 0.5 * wagon.length;
            wagon.x = x;
            x -= 0.5 * wagon.length + gap;
            wagon.velocity = velocity;
        }
        let joint = Joint {
            state: PairState::default(),
            contact: ContactEnergy::default(),
            coupled: true,
            closing: 0.0,
            compression: 0.0,
            force: 0.0,
        };
        Self {
            joints: vec![joint; wagons.len().saturating_sub(1)],
            wagons,
            forces: Vec::new(),
        }
    }

    /// Uncouples the train behind the wagon and draws the part behind back by the distance \[m\].
    pub fn part_behind(&mut self, wagon: usize, distance: f64) {
        self.joints[wagon].coupled = false;
        for behind in &mut self.wagons[wagon + 1..] {
            behind.x -= distance;
        }
    }

    pub fn momentum(&self) -> f64 {
        self.wagons.iter().map(|wagon| wagon.mass * wagon.velocity).sum()
    }

    pub fn kinetic_energy(&self) -> f64 {
        let energy = |wagon: &Wagon| 0.5 * wagon.mass * wagon.velocity * wagon.velocity;
        self.wagons.iter().map(energy).sum()
    }

    pub fn crushed(&self) -> f64 {
        self.wagons
            .iter()
            .map(|wagon| wagon.crush[End::Front] + wagon.crush[End::Rear])
            .sum()
    }

    pub fn is_whole(&self) -> bool {
        self.joints.iter().all(|joint| joint.coupled)
    }

    pub fn is_finite(&self) -> bool {
        self.wagons
            .iter()
            .all(|wagon| wagon.x.is_finite() && wagon.velocity.is_finite() && wagon.acceleration.is_finite())
            && self.joints.iter().all(|joint| joint.force.is_finite())
    }

    /// A step of [`PHYSICS_DT`], each wagon under its load.
    pub fn step(&mut self, load: impl Fn(usize) -> Load) {
        self.forces.clear();
        self.forces
            .extend((0..self.wagons.len()).map(|index| load(index).push));
        self.springs();
        for (index, (wagon, force)) in self.wagons.iter_mut().zip(&self.forces).enumerate() {
            let stand = wagon.mass * load(index).retardation;
            let way = if wagon.velocity > 0.0 {
                1.0
            } else if wagon.velocity < 0.0 {
                -1.0
            } else {
                0.0
            };
            let total = force - way * stand;
            let before = wagon.acceleration;
            wagon.acceleration = 0.5 * before + 0.5 * (total / wagon.mass);
            let previous = wagon.velocity;
            wagon.velocity += (3.0 * wagon.acceleration - before) * PHYSICS_DT / 2.0;
            if wagon.velocity * previous <= 0.0 && stand > force.abs() {
                // the brakes hold it
                wagon.velocity = 0.0;
                wagon.acceleration = 0.0;
            }
            wagon.x += (3.0 * wagon.velocity - previous) * PHYSICS_DT / 2.0;
        }
        self.hits();
    }

    fn springs(&mut self) {
        for (index, joint) in self.joints.iter_mut().enumerate() {
            let [front, behind] = &self.wagons[index..index + 2] else {
                unreachable!("a joint has a wagon at either end");
            };
            let gap = front.x - 0.5 * front.length - (behind.x + 0.5 * behind.length);
            joint.closing = behind.velocity - front.velocity;
            let result = joint.state.update(
                &front.ends[End::Rear],
                &behind.ends[End::Front],
                &PairInput {
                    gap,
                    gap_rate: -joint.closing,
                    coupled: joint.coupled,
                    adapter: false,
                    damage: true,
                    crush: front.crush[End::Rear] + behind.crush[End::Front],
                },
            );
            joint.contact.update(&ContactStep {
                pressed: gap < 0.0,
                solid: joint.state.stop == Stop::Buffers,
                closing: joint.closing,
                force: result.compression,
                compression: f64::max(0.0, -gap),
                dt: PHYSICS_DT,
            });
            joint.compression = result.compression;
            joint.force = result.force;
            joint.coupled &= !result.broken;
            self.forces[index] -= result.force;
            self.forces[index + 1] += result.force;
        }
    }

    fn hits(&mut self) {
        for (index, joint) in self.joints.iter_mut().enumerate() {
            let [front, behind] = &mut self.wagons[index..index + 2] else {
                unreachable!("a joint has a wagon at either end");
            };
            let closing = match joint.state.stop {
                Stop::None => continue,
                Stop::Buffers => behind.velocity - front.velocity,
                Stop::DrawGear => front.velocity - behind.velocity,
            };
            if closing <= 0.0 {
                continue;
            }
            let (first, second) = (&front.ends[End::Rear], &behind.ends[End::Front]);
            let impact = joint
                .state
                .impact(first, second, closing, front.mass, behind.mass);
            if impact.broken {
                joint.coupled = false;
                continue;
            }
            let loss = solid_hit_loss(first, second);
            if joint.state.stop == Stop::Buffers && joint.closing >= 0.0 {
                let stiffness = first.link_stiffness * second.link_stiffness
                    / (first.link_stiffness + second.link_stiffness);
                let reduced = front.mass * behind.mass / (front.mass + behind.mass);
                let capacity = 4.0 * BufferCategory::A.rating().energy;
                let input = HitInput {
                    velocity: closing,
                    mass1: front.mass,
                    mass2: behind.mass,
                    restitution: (1.0 - loss).sqrt(),
                    stiffness,
                    springs: joint.compression,
                    dt: PHYSICS_DT,
                    start_velocity: Some(joint.closing),
                    budget: joint
                        .contact
                        .budget(reduced, closing.max(joint.closing), capacity),
                };
                let end = |wagon: &Wagon, end| EndState {
                    curve: wagon.kind.default_crush(),
                    crush: wagon.crush[end],
                };
                if let Some(hit) = hit(&end(front, End::Rear), &end(behind, End::Front), &input) {
                    front.velocity += hit.impulse / front.mass;
                    behind.velocity -= hit.impulse / behind.mass;
                    front.crush[End::Rear] += hit.crush1;
                    behind.crush[End::Front] += hit.crush2;
                    joint.contact.crushed(hit.work);
                    if front.crush[End::Rear].max(behind.crush[End::Front]) >= DRAW_GEAR_CRUSH {
                        joint.coupled = false;
                    }
                    continue;
                }
            }
            let after = elastic_hit(
                front.velocity,
                behind.velocity,
                front.mass,
                behind.mass,
                loss,
                false,
            );
            (front.velocity, behind.velocity) = (after.velocity1, after.velocity2);
        }
    }
}
