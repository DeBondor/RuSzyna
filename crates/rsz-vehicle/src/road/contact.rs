// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/roadcontact.h, vehicle/roadcontact.cpp
//! The hit of a road vehicle: with a train at a level crossing, with another car at a junction or on its lane.
//!
//! An impulse along the normal of the contact stops the two closing in and parts them with a small restitution, and the faces
//! slide along each other with friction. A train keeps to its rails and takes the impulse along them only. A car the train runs
//! into, or one in a hit closing in at [`WRECK_SPEED`] or more, is a wreck: free of its lane it takes the impulse with its
//! turning and slides off the road. Slower, a car only bumps and stays on its lane.
//!
//! The energy the hit takes crushes the faces in it. A car crushes by the linear model of Campbell (SAE 740565), a rail vehicle
//! at the force its end gives at, and not at all along its side. The two faces carry the same force: so a car rarely crushes
//! the end of a train, a lorry does.

use rsz_core::End;
use rsz_core::glam::DVec3;

use rsz_physics::offtrack::contact::{Contact, ContactBody, Footprint, contact_impulse};

use crate::num::left_of;

/// Two road vehicles closing in slower only bump, faster they are wrecks \[m/s\]: 15 km/h, about twice the speed of the hit a
/// car takes with no crush left. An assumption of the original.
pub const WRECK_SPEED: f64 = 15.0 / 3.6;
/// Two closing in slower than this don't hit \[m/s\]: they touch.
pub const CLOSING_FLOOR: f64 = 0.1;
/// The restitution of the hit, the usual one of accident reconstruction at crash speeds.
pub const RESTITUTION: f64 = 0.1;

/// The classes of road vehicles by their mass, up to \[kg\]: a small car, a mid-size one, a large car or a van. Past the last
/// one a lorry or a bus.
const CLASSES: [f64; 3] = [1200.0, 1800.0, 3500.0];
/// The shortest a hit takes \[s\].
const SHORTEST_HIT: f64 = 0.01;

/// The linear crush of a face of a road vehicle (Campbell).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stiffness {
    /// The force per metre of width it takes with no crush left \[N/m\].
    pub a: f64,
    /// Its rise per metre of crush \[N/m2\].
    pub b: f64,
}

impl Stiffness {
    /// Of the front or the rear of a road vehicle of a mass \[kg\], or of its side: of the order of the generic coefficients
    /// of the CRASH3 program, a lorry's are an estimate.
    pub fn of(mass: f64, end: bool) -> Self {
        let (a, b) = match (CLASSES.iter().position(|most| mass < *most), end) {
            (Some(0), true) => (50.0e3, 500.0e3),
            (Some(0), false) => (15.0e3, 250.0e3),
            (Some(1), true) => (60.0e3, 700.0e3),
            (Some(1), false) => (18.0e3, 300.0e3),
            (Some(_), true) => (70.0e3, 900.0e3),
            (Some(_), false) => (20.0e3, 350.0e3),
            (None, true) => (150.0e3, 2000.0e3),
            (None, false) => (50.0e3, 800.0e3),
        };
        Self { a, b }
    }
}

/// A face in a hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Face {
    /// Of a road vehicle, over a width \[m\].
    Road { stiffness: Stiffness, width: f64 },
    /// Of a rail vehicle, which gives at a force \[N\]; none, its side, doesn't crush.
    Rail { gives_at: Option<f64> },
}

/// How an energy crushes two faces in series.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Crush {
    /// The depth of the first \[m\].
    pub first: f64,
    /// The depth of the second \[m\].
    pub second: f64,
    /// They carry at the end \[N\].
    pub force: f64,
}

/// The crush of a road face at a force \[m\].
fn crush_at(stiffness: Stiffness, width: f64, force: f64) -> f64 {
    ((force / width - stiffness.a) / stiffness.b).max(0.0)
}

/// How an energy \[J\] crushes two faces in series.
pub fn crush_of(first: Face, second: Face, energy: f64) -> Crush {
    if energy.is_nan() || energy <= 0.0 {
        return Crush::default();
    }
    match (first, second) {
        (
            Face::Road {
                stiffness: s1,
                width: w1,
            },
            Face::Road {
                stiffness: s2,
                width: w2,
            },
        ) => {
            // the energies F^2 / 2wB of the two add up to it
            let force = (2.0 * energy / (1.0 / (w1 * s1.b) + 1.0 / (w2 * s2.b))).sqrt();
            Crush {
                first: crush_at(s1, w1, force),
                second: crush_at(s2, w2, force),
                force,
            }
        }
        (Face::Road { stiffness, width }, Face::Rail { gives_at }) => {
            let gives_at = gives_at.filter(|force| *force > 0.0).unwrap_or(f64::INFINITY);
            // what the road face takes up to that force: w (A c + B c^2 / 2 + A^2 / 2B) of Campbell comes to F^2 / 2wB
            let taken = gives_at * gives_at / (2.0 * width * stiffness.b);
            if taken >= energy {
                let force = (2.0 * energy * width * stiffness.b).sqrt();
                Crush {
                    first: crush_at(stiffness, width, force),
                    second: 0.0,
                    force,
                }
            } else {
                Crush {
                    first: crush_at(stiffness, width, gives_at),
                    second: (energy - taken) / gives_at,
                    force: gives_at,
                }
            }
        }
        (Face::Rail { .. }, Face::Road { .. }) => {
            let turned = crush_of(second, first, energy);
            Crush {
                first: turned.second,
                second: turned.first,
                force: turned.force,
            }
        }
        // two rail vehicles meet by their buffers, not here
        (Face::Rail { .. }, Face::Rail { .. }) => Crush::default(),
    }
}

/// How a vehicle in a hit moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Motion {
    /// Along its track or its lane \[m/s\].
    Guided(f64),
    /// Off it already: level \[m/s\], and turning to the left \[rad/s\].
    Loose { velocity: DVec3, yaw_rate: f64 },
}

/// A vehicle in a hit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// A rail vehicle, and the forces its front and its rear give at \[N\]. None: a road vehicle.
    pub rail: Option<[f64; 2]>,
    /// \[kg\]
    pub mass: f64,
    pub print: Footprint,
    /// Along its track, level, the way its front faces.
    pub guide: DVec3,
    pub motion: Motion,
}

/// What a hit does to one of the two.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Share {
    /// The change of its velocity, level \[m/s\]; of a rail vehicle or a car on its lane along its guide.
    pub velocity: DVec3,
    /// The change of how fast a wreck turns, to the left positive \[rad/s\].
    pub yaw_rate: f64,
    /// The end of it in the hit, none for its side.
    pub end: Option<End>,
    /// Of that face \[m\].
    pub crush: f64,
    /// A road vehicle thrown off its lane.
    pub wrecked: bool,
    /// The mean force across its guide through the hit, to the left positive \[N\]: what loads the wheels of a rail vehicle.
    pub across: f64,
}

/// A hit.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    /// The speed the two closed in at, at the point and along the normal of the contact \[m/s\].
    pub closing: f64,
    /// Of the motion the hit took \[J\].
    pub energy: f64,
    /// The faces carried at the end of their crush \[N\].
    pub force: f64,
    /// Of the hit \[s\]: the two crushing to a stop from the closing speed.
    pub duration: f64,
    /// On the second one \[N s\], the first takes the opposite.
    pub impulse: DVec3,
    pub first: Share,
    pub second: Share,
}

impl Body {
    fn is_loose(&self) -> bool {
        matches!(self.motion, Motion::Loose { .. })
    }

    /// As the impulse takes it: a rail vehicle and a car staying on its lane along their guides, a wreck free.
    fn moving(&self, free: bool) -> ContactBody {
        let (velocity, yaw_rate) = match self.motion {
            Motion::Guided(speed) => (self.guide * speed, 0.0),
            Motion::Loose { velocity, yaw_rate } => (velocity, yaw_rate),
        };
        let (length, width) = (2.0 * self.print.half_length, 2.0 * self.print.half_width);
        ContactBody {
            mass: self.mass,
            base: self.print.centre,
            velocity,
            yaw_rate,
            gyration: ((length * length + width * width) / 12.0).max(0.5),
            guide: (!free).then_some(self.guide),
        }
    }

    /// The face a contact is at: an end where the normal goes more along it than across.
    fn end_at(&self, normal: DVec3, point: DVec3) -> Option<End> {
        if normal.dot(self.print.axis).abs() < std::f64::consts::FRAC_1_SQRT_2 {
            return None;
        }
        let offset = DVec3::new(point.x - self.print.centre.x, 0.0, point.z - self.print.centre.z);
        Some(if offset.dot(self.print.axis) >= 0.0 {
            End::Front
        } else {
            End::Rear
        })
    }

    /// How wide a face is \[m\]: an end across the body, a side along it.
    fn width(&self, end: Option<End>) -> f64 {
        2.0 * if end.is_none() {
            self.print.half_length
        } else {
            self.print.half_width
        }
    }

    fn face(&self, end: Option<End>, width: f64) -> Face {
        match self.rail {
            Some(gives_at) => Face::Rail {
                gives_at: end.map(|end| gives_at[end.index()]),
            },
            None => Face::Road {
                stiffness: Stiffness::of(self.mass, end.is_some()),
                width: width.max(0.3),
            },
        }
    }
}

/// The energy of the motion of a body \[J\].
fn energy_of(body: &ContactBody) -> f64 {
    let turning = if body.guide.is_some() {
        0.0
    } else {
        body.gyration * body.yaw_rate * body.yaw_rate
    };
    0.5 * body.mass * (body.velocity.length_squared() + turning)
}

/// The hit of a contact, its normal out of the first into the second. Nothing but the closing speed when the two don't close
/// in at [`CLOSING_FLOOR`] or faster.
pub fn respond(contact: &Contact, first: &Body, second: &Body) -> Outcome {
    let normal = contact.normal;
    // how fast each runs into the other at the point
    let first_in = first
        .moving(first.is_loose())
        .velocity_at(contact.point)
        .dot(normal);
    let second_in = -second
        .moving(second.is_loose())
        .velocity_at(contact.point)
        .dot(normal);
    let closing = first_in + second_in;
    if closing.is_nan() || closing < CLOSING_FLOOR {
        return Outcome {
            closing,
            ..Outcome::default()
        };
    }
    // on its lane a car can't give way to a train coming at it across the lane, which would stop on it as on a wall
    let wrecks = |body: &Body, other: &Body, other_in: f64| {
        let run_over = other.rail.is_some() && other_in >= CLOSING_FLOOR;
        body.rail.is_none() && !body.is_loose() && (closing >= WRECK_SPEED || run_over)
    };
    let wrecked = [wrecks(first, second, second_in), wrecks(second, first, first_in)];
    let one = first.moving(first.is_loose() || wrecked[0]);
    let two = second.moving(second.is_loose() || wrecked[1]);
    let push = contact_impulse(contact, &one, &two, RESTITUTION);
    let (velocity1, yaw1) = one.impulse_change(-push, contact.point);
    let (velocity2, yaw2) = two.impulse_change(push, contact.point);
    let after = |body: &ContactBody, velocity: DVec3, yaw_rate: f64| ContactBody {
        velocity: body.velocity + velocity,
        yaw_rate: body.yaw_rate + yaw_rate,
        ..*body
    };
    let energy = (energy_of(&one) + energy_of(&two)
        - energy_of(&after(&one, velocity1, yaw1))
        - energy_of(&after(&two, velocity2, yaw2)))
    .max(0.0);
    // the faces crushed by it
    let ends = [
        first.end_at(normal, contact.point),
        second.end_at(-normal, contact.point),
    ];
    let width = first.width(ends[0]).min(second.width(ends[1]));
    let crush = crush_of(first.face(ends[0], width), second.face(ends[1], width), energy);
    // the mean force across the guide of each, of the impulse over the time of the hit
    let duration = (2.0 * (crush.first + crush.second) / closing).max(SHORTEST_HIT);
    Outcome {
        closing,
        energy,
        force: crush.force,
        duration,
        impulse: push,
        first: Share {
            velocity: velocity1,
            yaw_rate: yaw1,
            end: ends[0],
            crush: crush.first,
            wrecked: wrecked[0],
            across: -push.dot(left_of(first.guide)) / duration,
        },
        second: Share {
            velocity: velocity2,
            yaw_rate: yaw2,
            end: ends[1],
            crush: crush.second,
            wrecked: wrecked[1],
            across: push.dot(left_of(second.guide)) / duration,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_physics::offtrack::contact::{BUFFER_LENGTH, collide, footprint_of};
    use rsz_physics::offtrack::state::BodyPose;

    use crate::num::{near, near_eps};

    const KMH: f64 = 1.0 / 3.6;

    /// A vehicle where it stands: a length over its buffers (a car: its own length, with the buffers the footprint takes off).
    fn body(rail: bool, mass: f64, position: DVec3, way: DVec3, speed: f64, size: [f64; 2]) -> Body {
        let lying = BodyPose {
            position,
            front: way,
            left: left_of(way),
            ..BodyPose::default()
        };
        let length = if rail {
            size[0]
        } else {
            size[0] + 2.0 * BUFFER_LENGTH
        };
        Body {
            rail: rail.then_some([0.0; 2]),
            mass,
            print: footprint_of(&lying, length, size[1], if rail { 4.0 } else { 1.5 }),
            guide: way,
            motion: Motion::Guided(speed),
        }
    }

    /// A locomotive pulling 100 t along +z, the front of its body at z = 0: the end gives at 4 MN.
    fn train(speed: f64, mass: f64) -> Body {
        let position = DVec3::new(0.0, 0.0, -8.0 + BUFFER_LENGTH);
        Body {
            rail: Some([4.0e6; 2]),
            ..body(true, mass, position, DVec3::Z, speed, [16.0, 3.0])
        }
    }

    /// A car crossing the rails along +x, its side against the front of the train.
    fn car() -> Body {
        body(false, 1500.0, DVec3::Z * (0.9 - 0.05), DVec3::X, 0.0, [4.5, 1.8])
    }

    fn hit(first: &Body, second: &Body) -> Outcome {
        respond(
            &collide(&first.print, &second.print).expect("they are in each other"),
            first,
            second,
        )
    }

    #[test]
    fn a_car_takes_the_crush_under_the_yield_of_the_end_of_a_train_and_the_end_the_rest() {
        let side = Stiffness::of(1500.0, false);
        let end = Face::Rail {
            gives_at: Some(4.0e6),
        };
        let soft = crush_of(
            Face::Road {
                stiffness: side,
                width: 3.0,
            },
            end,
            300e3,
        );
        assert_eq!(soft.second, 0.0);
        assert!(near(soft.force, (2.0 * 300e3 * 3.0 * side.b).sqrt()));
        assert!(near(soft.first, (soft.force / 3.0 - side.a) / side.b));
        // a lorry is stiffer: its force reaches the yield of the end, which crushes at it
        let lorry = Stiffness::of(15e3, false);
        let large = crush_of(
            end,
            Face::Road {
                stiffness: lorry,
                width: 3.0,
            },
            6.0e6,
        );
        assert!(near(large.force, 4.0e6));
        assert!(near(
            large.first,
            (6.0e6 - 4.0e6 * 4.0e6 / (2.0 * 3.0 * lorry.b)) / 4.0e6
        ));
        assert!(near(large.second, (4.0e6 / 3.0 - lorry.a) / lorry.b));
        // two cars: the same force in both, the softer face crushes more
        let front = Stiffness::of(1500.0, true);
        let faces = [
            Face::Road {
                stiffness: front,
                width: 1.8,
            },
            Face::Road {
                stiffness: side,
                width: 3.0,
            },
        ];
        let cars = crush_of(faces[0], faces[1], 100e3);
        let energy = cars.force * cars.force / 2.0 * (1.0 / (1.8 * front.b) + 1.0 / (3.0 * side.b));
        assert!(near(energy, 100e3) && cars.second > cars.first);
        assert_eq!(crush_of(faces[0], faces[1], 0.0).force, 0.0);
    }

    #[test]
    fn a_train_at_80_km_h_throws_a_car_off_the_crossing_and_loses_under_1_5_km_h() {
        let speed = 80.0 * KMH;
        let (locomotive, struck) = (train(speed, 100e3), car());
        let hit = hit(&locomotive, &struck);
        assert!(near_eps(hit.closing, speed, 0.01));
        assert!(hit.second.wrecked && !hit.first.wrecked);
        assert_eq!((hit.first.end, hit.second.end), (Some(End::Front), None));
        // the car goes on ahead of the train, a little faster than it with the restitution
        let (car_speed, train_speed) = (hit.second.velocity.z, speed + hit.first.velocity.z);
        assert!(car_speed >= train_speed && car_speed <= train_speed * 1.15);
        assert!(speed - train_speed < 1.5 * KMH && speed > train_speed);
        assert!(near_eps(
            100e3 * train_speed + 1500.0 * car_speed,
            100e3 * speed,
            1e-6
        ));
        // the side of the car crushes deep; the force stays under what the end of the locomotive gives at
        assert!(hit.second.crush > 0.3 && hit.second.crush < 1.5 && hit.first.crush == 0.0);
        assert!(hit.force < 4.0e6);
        let reduced = 100e3 * 1500.0 / 101.5e3;
        let taken = 0.5 * reduced * speed * speed * (1.0 - RESTITUTION * RESTITUTION);
        assert!(near_eps(hit.energy, taken, 0.02));
    }

    #[test]
    fn a_lorry_of_15_t_at_110_km_h_crushes_the_end_of_the_train() {
        // scenario 3 of EN 15227: at a mean deceleration under 7.5 g
        let speed = 110.0 * KMH;
        let locomotive = train(speed, 80e3);
        let lorry = body(false, 15e3, DVec3::Z * (1.25 - 0.05), DVec3::X, 0.0, [10.0, 2.5]);
        let hit = hit(&locomotive, &lorry);
        assert!(hit.second.wrecked && near(hit.force, 4.0e6));
        assert!(hit.first.crush > 0.05 && hit.second.crush > 0.5, "{hit:?}");
        assert!(hit.force / 80e3 < 7.5 * 9.81);
        let slower = 15e3 * speed * (1.0 + RESTITUTION) / 95e3;
        assert!(near_eps(-hit.first.velocity.z, slower, 0.02));
    }

    #[test]
    fn two_cars_at_50_km_h_are_both_wrecks() {
        // one along +z into the middle of the side of the other, which goes along +x at 30 km/h
        let striker = body(
            false,
            1500.0,
            DVec3::Z * (-2.25 + 0.05),
            DVec3::Z,
            50.0 * KMH,
            [4.5, 1.8],
        );
        let struck = body(false, 1300.0, DVec3::Z * 0.9, DVec3::X, 30.0 * KMH, [4.2, 1.8]);
        let hit = hit(&striker, &struck);
        assert!(hit.first.wrecked && hit.second.wrecked);
        assert_eq!((hit.first.end, hit.second.end), (Some(End::Front), None));
        // the momentum of the two is kept, free of their lanes
        let change = hit.first.velocity * 1500.0 + hit.second.velocity * 1300.0;
        assert!(change.length() < 1e-6 * 1500.0 * 50.0 * KMH);
        assert!(hit.second.velocity.z > 5.0 && hit.first.velocity.z < -5.0);
        // the side is softer than the front
        assert!(hit.second.crush > hit.first.crush);
    }

    #[test]
    fn two_cars_bumping_slowly_stay_on_their_lanes_and_two_standing_do_not_hit() {
        let at = |position, speed| {
            body(
                false,
                1500.0,
                DVec3::Z * position,
                DVec3::Z,
                speed * KMH,
                [4.5, 1.8],
            )
        };
        let ahead = at(2.25, 10.0);
        let bump = hit(&at(-2.25 + 0.05, 20.0), &ahead);
        assert!(!bump.first.wrecked && !bump.second.wrecked);
        assert_eq!(
            (bump.first.end, bump.second.end),
            (Some(End::Front), Some(End::Rear))
        );
        assert!(bump.second.velocity.z > 0.0 && bump.first.velocity.z < 0.0);
        assert!(hit(&at(-2.25 + 0.05, 40.0), &ahead).second.wrecked);
        let queue = hit(&at(-2.25 + 0.05, 0.0), &at(2.25, 0.0));
        assert_eq!((queue.closing, queue.impulse), (0.0, DVec3::ZERO));
        assert!(!queue.first.wrecked);
    }

    #[test]
    fn a_car_running_into_the_side_of_a_train_loads_its_wheels_across() {
        let side = DVec3::X * (1.45 + 2.25 - 0.05);
        let passing = body(true, 50e3, DVec3::ZERO, DVec3::Z, 60.0 * KMH, [24.0, 2.9]);
        let striking = |speed: f64| body(false, 1500.0, side, DVec3::NEG_X, speed * KMH, [4.5, 1.8]);
        let hard = hit(&passing, &striking(70.0));
        assert!(hard.second.wrecked && hard.first.crush == 0.0);
        assert_eq!((hard.first.end, hard.second.end), (None, Some(End::Front)));
        // it hits the left side and pushes the train to its right; along the rails only the friction, little
        assert!(hard.first.across < 0.0 && hard.first.velocity.z.abs() < 1.0 * KMH);
        // the car bounces off with the restitution, and the friction carries it along with the train
        assert!(near_eps(
            hard.second.velocity.x,
            (1.0 + RESTITUTION) * 70.0 * KMH,
            0.01
        ));
        assert!(hard.second.velocity.z > 0.0);
        // waiting with its nose inside the outline of the train, whichever way the rounding goes, it isn't hit
        for off in [-1e-9, 0.0, 1e-9] {
            let way = DVec3::new(off, 0.0, 1.0).normalize();
            let passing = body(true, 50e3, DVec3::ZERO, way, 60.0 * KMH, [24.0, 2.9]);
            let hit = hit(&passing, &striking(0.0));
            assert!(hit.closing.abs() < CLOSING_FLOOR && !hit.second.wrecked);
            assert_eq!((hit.impulse, hit.first.velocity), (DVec3::ZERO, DVec3::ZERO));
        }
        // rolling into a standing train under the wreck speed it bumps and bounces back along its lane
        let standing = Body {
            motion: Motion::Guided(0.0),
            ..passing
        };
        let bump = hit(&standing, &striking(3.0));
        assert!(near(bump.closing, 3.0 * KMH) && !bump.second.wrecked);
        assert!(near(bump.second.velocity.x, (1.0 + RESTITUTION) * 3.0 * KMH));
        assert!(bump.first.velocity.z.abs() < 1e-9);
        assert!(hit(&standing, &striking(20.0)).second.wrecked);
        // a train at walking speed wrecks a car standing across the rails, which can't give way along them
        let pushed = hit(&train(3.0 * KMH, 100e3), &car());
        assert!(pushed.second.wrecked && 3.0 * KMH + pushed.first.velocity.z > 2.9 * KMH);
    }

    #[test]
    fn a_wreck_sliding_into_a_car_on_its_lane_wrecks_it_or_bumps_it_along() {
        let sliding = |speed: f64| Body {
            motion: Motion::Loose {
                velocity: DVec3::Z * speed * KMH,
                yaw_rate: 0.0,
            },
            ..body(
                false,
                1300.0,
                DVec3::Z * (-2.25 + 0.05),
                DVec3::Z,
                0.0,
                [4.5, 1.8],
            )
        };
        let on_lane = body(false, 1500.0, DVec3::Z * 0.9, DVec3::X, 0.0, [4.5, 1.8]);
        let hard = hit(&sliding(30.0), &on_lane);
        assert!(near(hard.closing, 30.0 * KMH) && hard.second.wrecked && !hard.first.wrecked);
        assert!(hard.first.velocity.z < 0.0 && hard.second.velocity.z > 0.0);
        let bump = hit(&sliding(10.0), &on_lane);
        assert!(!bump.second.wrecked && bump.first.velocity.z < 0.0);
        assert!(bump.second.velocity.z.abs() < 1e-9);
    }
}
