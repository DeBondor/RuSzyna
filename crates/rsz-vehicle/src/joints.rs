// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/update.cpp (updateAxleClatter, applyJointJolt), vehicle/dynamic/visual.cpp (axle_passed_joint)
//! The axles which pass the joints of the rails: when each clatters, how loud, and the jolt it gives the vehicle.

use rsz_dynamics::joint_jolt;
use rsz_scenery::{Surroundings, TrackKind};
use serde::{Deserialize, Serialize};

use crate::num::{circular, lerp};

/// An axle with a sound of its own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
struct Axle {
    /// From the joint behind it \[m\].
    distance: f64,
    /// Its place along the vehicle, ahead of its middle \[m\].
    along: f64,
    /// The distance is that of the joints which are there, not one counted off.
    at_joints: bool,
}

/// The rails under a vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rails {
    /// Between two joints of the track the vehicle is on \[m\]; -1 for none.
    pub joint_distance: f64,
    /// Its quality.
    pub quality: i32,
    /// Its damage.
    pub damage: i32,
    /// Its kind.
    pub kind: TrackKind,
    /// What is around it.
    pub surroundings: Surroundings,
}

/// Where an axle is on its rail, by the follower of its side of the vehicle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Phase {
    /// From the joint behind it \[m\].
    pub distance: f64,
    /// The length of a rail there \[m\].
    pub rail: f64,
}

/// An axle passed a joint.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clatter {
    /// Which of the sounds, from the front of the vehicle.
    pub axle: usize,
    /// How loud.
    pub volume: f32,
}

/// The axles of a vehicle over the joints.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Joints {
    axles: Vec<Axle>,
    /// The rail they count by \[m\].
    rail: f64,
}

impl Joints {
    /// Of axles at places along the vehicle, from the front one on, put down with its middle at a distance along a track.
    /// `along` is whether the front of the vehicle faces the head of its train.
    pub fn new(
        places: impl IntoIterator<Item = f64>,
        along: bool,
        distance: f64,
        joint_distance: f64,
    ) -> Self {
        let start = |place: f64| {
            let offset = if along { place } else { -place };
            if joint_distance > 0.0 {
                circular(offset + distance, joint_distance)
            } else {
                0.0
            }
        };
        let axles = places.into_iter().filter(|place| place.is_finite());
        Self {
            axles: axles
                .map(|place| Axle {
                    distance: start(place),
                    along: place,
                    at_joints: false,
                })
                .collect(),
            rail: 0.0,
        }
    }

    /// The vehicle went a distance \[m\] at a speed \[km/h\]; `phase` tells where the axle at a place along it is on its rail,
    /// where the joints are known. Gives the axles which clatter now.
    pub fn step(
        &mut self,
        rails: &Rails,
        distance: f64,
        speed: f64,
        phase: impl Fn(f64) -> Option<Phase>,
    ) -> Vec<Clatter> {
        if rails.joint_distance == -1.0 {
            return Vec::new();
        }
        if rails.joint_distance != self.rail {
            if self.rail > 0.0 {
                for axle in &mut self.axles {
                    axle.distance = axle.along;
                    axle.at_joints = false;
                }
            }
            self.rail = rails.joint_distance;
        }
        if self.rail.is_nan() || self.rail <= 0.0 || speed <= 0.0 {
            return Vec::new();
        }
        let volume = volume(rails) as f32;
        let rail = self.rail;
        let mut clatters = Vec::new();
        for (index, axle) in self.axles.iter_mut().enumerate() {
            if axle.pass(phase(axle.along), distance, rail) && speed > 0.1 {
                clatters.push(Clatter { axle: index, volume });
            }
        }
        clatters
    }
}

impl Axle {
    /// Whether it passed a joint, having moved so far.
    fn pass(&mut self, phase: Option<Phase>, moved: f64, rail: f64) -> bool {
        if let Some(phase) = phase {
            let passed = self.at_joints && (phase.distance - self.distance).abs() > 0.5 * phase.rail;
            self.distance = phase.distance;
            self.at_joints = true;
            return passed;
        }
        self.at_joints = false;
        self.distance += moved;
        if (0.0..=rail).contains(&self.distance) {
            return false;
        }
        self.distance = circular(self.distance, rail);
        true
    }
}

/// How loud the joints of a track are.
fn volume(rails: &Rails) -> f64 {
    let volume = lerp(0.8, 1.2, (f64::from(rails.quality) / 10.0).clamp(0.0, 1.5));
    volume
        * match rails.surroundings {
            Surroundings::Tunnel => 1.3,
            Surroundings::Bridge => 1.5,
            _ => 1.0,
        }
}

/// The jolt an axle gives its vehicle over a joint: up and down on a plain track, sideways too on a switch. Only a damaged
/// track gives one.
pub fn jolt(rails: &Rails, axle: usize, max_speed: f64, speed: f64) -> joint_jolt::Shake {
    let strength = joint_jolt::strength(max_speed, speed, rails.damage);
    match rails.kind {
        TrackKind::Plain => joint_jolt::Shake::on_plain_track(strength),
        TrackKind::Switch => joint_jolt::Shake::on_switch(strength, axle),
        _ => joint_jolt::Shake::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAILS: Rails = Rails {
        joint_distance: 25.0,
        quality: 10,
        damage: 0,
        kind: TrackKind::Plain,
        surroundings: Surroundings::Flat,
    };

    fn drive(joints: &mut Joints, rails: &Rails, metres: usize) -> Vec<usize> {
        let mut passed = Vec::new();
        for _ in 0..metres * 10 {
            passed.extend(
                joints
                    .step(rails, 0.1, 36.0, |_| None)
                    .iter()
                    .map(|clatter| clatter.axle),
            );
        }
        passed
    }

    #[test]
    fn each_axle_clatters_once_a_rail() {
        let mut joints = Joints::new([4.9, -4.9], true, 0.05, 25.0);
        // the front one starts 4.95 m past a joint, the rear one 20.15 m
        assert_eq!(drive(&mut joints, &RAILS, 50), [1, 0, 1, 0]);
        let mut turned = Joints::new([4.9, -4.9], false, 0.05, 25.0);
        assert_eq!(drive(&mut turned, &RAILS, 25), [0, 1]);
    }

    #[test]
    fn where_the_joints_are_known_the_axles_go_by_them() {
        let mut joints = Joints::new([0.0], true, 0.0, 25.0);
        let at = |distance| move |_| Some(Phase { distance, rail: 25.0 });
        // the first look only finds out where it is
        assert!(joints.step(&RAILS, 0.1, 36.0, at(24.0)).is_empty());
        assert!(joints.step(&RAILS, 0.9, 36.0, at(24.9)).is_empty());
        assert_eq!(joints.step(&RAILS, 0.2, 36.0, at(0.1)).len(), 1);
        // backwards over the same one
        assert_eq!(joints.step(&RAILS, -0.2, 36.0, at(24.9)).len(), 1);
    }

    #[test]
    fn a_track_without_joints_and_a_standing_vehicle_are_silent() {
        let mut joints = Joints::new([0.0], true, 24.95, 25.0);
        assert!(
            joints
                .step(
                    &Rails {
                        joint_distance: -1.0,
                        ..RAILS
                    },
                    0.1,
                    36.0,
                    |_| None
                )
                .is_empty()
        );
        assert!(joints.step(&RAILS, 0.1, 0.0, |_| None).is_empty());
        assert_eq!(joints.step(&RAILS, 0.1, 36.0, |_| None).len(), 1);
        // another length of the rails: they count anew
        let other = Rails {
            joint_distance: 30.0,
            ..RAILS
        };
        assert!(joints.step(&other, 0.1, 36.0, |_| None).is_empty());
        assert!(joints.axles[0].distance < 0.2);
    }

    #[test]
    fn a_tunnel_is_louder_and_only_a_damaged_track_jolts() {
        assert!((volume(&RAILS) - 1.2).abs() < 1e-12);
        let tunnel = Rails {
            surroundings: Surroundings::Tunnel,
            quality: 0,
            ..RAILS
        };
        assert!((volume(&tunnel) - 0.8 * 1.3).abs() < 1e-12);
        assert_eq!(jolt(&RAILS, 0, 100.0, 40.0), joint_jolt::Shake::default());
        let damaged = Rails { damage: 128, ..RAILS };
        assert_eq!(jolt(&damaged, 0, 100.0, 40.0).vertical, 4.0);
        let switch = Rails {
            kind: TrackKind::Switch,
            ..damaged
        };
        assert_eq!(jolt(&switch, 1, 100.0, 40.0).horizontal, 1.0);
    }
}
