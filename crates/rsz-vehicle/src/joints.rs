// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/update.cpp (updateAxleClatter, applyJointJolt), vehicle/dynamic/visual.cpp (axle_passed_joint, axle_passed_switch_end)
//! The axles which pass the joints of the rails: when each clatters, how loud, and the jolt it gives the vehicle.

use rsz_core::TrackId;
use rsz_dynamics::joint_jolt;
use rsz_scenery::{Surroundings, TrackKind};
use rsz_track::rail_joints::{HALF_PLATE, SwitchJoint};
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
    /// The track whose joints these are, and whether it is a switch.
    track: Option<TrackId>,
    in_switch: bool,
    /// The joint of a switch it was last near to.
    switch: Option<SwitchJoint>,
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
    /// The track under the axle, which isn't always that of the vehicle.
    pub track: TrackId,
    /// It is a switch, whose joints go by its blades.
    pub in_switch: bool,
}

/// The joints by an axle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Seen {
    /// Where it is on its rail, where the joints are known.
    pub phase: Option<Phase>,
    /// The nearest joint at an end of a switch or behind its blades.
    pub switch: Option<SwitchJoint>,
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
                    ..Axle::default()
                })
                .collect(),
            rail: 0.0,
        }
    }

    /// The vehicle went a distance \[m\] at a speed \[km/h\]; `see` tells which joints are by the axle at a place
    /// along it, and `gap` how loud the gap between the rails there makes it. Gives the axles which clatter now.
    pub fn step(
        &mut self,
        rails: &Rails,
        distance: f64,
        speed: f64,
        see: impl Fn(f64) -> Seen,
        gap: impl Fn(f64) -> f64,
    ) -> Vec<Clatter> {
        let counted = rails.joint_distance != -1.0;
        if counted && rails.joint_distance != self.rail {
            if self.rail > 0.0 {
                for axle in &mut self.axles {
                    axle.distance = axle.along;
                    axle.at_joints = false;
                }
            }
            self.rail = rails.joint_distance;
        }
        if speed.is_nan() || speed <= 0.0 {
            return Vec::new();
        }
        let volume = volume(rails);
        let rail = self.rail;
        let counted = counted && rail > 0.0;
        let mut clatters = Vec::new();
        for (index, axle) in self.axles.iter_mut().enumerate() {
            let seen = see(axle.along);
            // the joint at an end of a switch is there whatever the track beside it has for the sound
            let at_switch = axle.pass_switch(seen.switch);
            let at_joint = counted && axle.pass(seen.phase, distance, rail);
            if (at_switch || at_joint) && speed > 0.1 {
                // louder over a wider gap between the rails under the axle
                let gap = if axle.at_joints { gap(axle.along) } else { 1.0 };
                clatters.push(Clatter {
                    axle: index,
                    volume: (volume * gap) as f32,
                });
            }
        }
        clatters
    }
}

impl Axle {
    /// Whether it passed a joint of a switch.
    fn pass_switch(&mut self, joint: Option<SwitchJoint>) -> bool {
        let passed = joint.is_some_and(|joint| joint.passed_since(self.switch.as_ref()));
        self.switch = joint;
        passed
    }

    /// Whether it passed a joint, having moved so far.
    fn pass(&mut self, phase: Option<Phase>, moved: f64, rail: f64) -> bool {
        if let Some(phase) = phase {
            // the joints of a switch go by its blades, so there is nothing to compare from it to the track beside it
            let same = self.track == Some(phase.track) || (!phase.in_switch && !self.in_switch);
            // beside one which is always there no other is laid
            let by_end = (self.switch).is_some_and(|joint| joint.at.abs() < 2.0 * HALF_PLATE);
            let jump = (phase.distance - self.distance).abs();
            let passed = self.at_joints && same && !by_end && jump > 0.5 * phase.rail;
            self.track = Some(phase.track);
            self.in_switch = phase.in_switch;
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
    use rsz_track::rail_joints::JointOf;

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
                    .step(rails, 0.1, 36.0, |_| Seen::default(), |_| 1.0)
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
        let at = |distance| move |_| on(0, distance, false);
        // the first look only finds out where it is
        assert!(joints.step(&RAILS, 0.1, 36.0, at(24.0), |_| 1.0).is_empty());
        assert!(joints.step(&RAILS, 0.9, 36.0, at(24.9), |_| 1.0).is_empty());
        assert_eq!(joints.step(&RAILS, 0.2, 36.0, at(0.1), |_| 1.0).len(), 1);
        // backwards over the same one
        assert_eq!(joints.step(&RAILS, -0.2, 36.0, at(24.9), |_| 1.0).len(), 1);
    }

    fn on(track: u32, distance: f64, in_switch: bool) -> Seen {
        Seen {
            phase: Some(Phase {
                distance,
                rail: 25.0,
                track: TrackId(track),
                in_switch,
            }),
            switch: None,
        }
    }

    fn by(mut seen: Seen, of: JointOf, at: f64) -> Seen {
        seen.switch = Some(SwitchJoint {
            switch: TrackId(7),
            of,
            at,
            solid: false,
        });
        seen
    }

    /// An axle from one place to the next, and how often it clatters there.
    fn goes(rails: &Rails, from: Seen, to: Seen) -> usize {
        let mut joints = Joints::new([0.0], true, 0.0, 25.0);
        joints.step(rails, 0.1, 36.0, |_| from, |_| 1.0);
        joints.step(rails, 0.1, 36.0, |_| to, |_| 1.0).len()
    }

    #[test]
    fn the_joints_of_a_switch_arent_compared_with_those_beside_it() {
        // from rail to rail over a joint, on the same track or the next one
        assert_eq!(goes(&RAILS, on(0, 24.9, false), on(1, 0.1, false)), 1);
        // into a switch and out of it the phase jumps without a joint; within one it is a joint
        assert_eq!(goes(&RAILS, on(0, 24.9, false), on(7, 0.0, true)), 0);
        assert_eq!(goes(&RAILS, on(7, 20.0, true), on(0, 1.0, false)), 0);
        assert_eq!(goes(&RAILS, on(7, 24.9, true), on(7, 0.1, true)), 1);
        assert_eq!(goes(&RAILS, on(7, 24.9, true), on(8, 0.1, true)), 0);
    }

    #[test]
    fn the_joint_at_an_end_of_a_switch_clatters_once_whatever_the_track_beside_it_has() {
        let start = |seen, at| by(seen, JointOf::Start, at);
        let (before, after) = (on(0, 24.95, false), on(7, 0.0, true));
        assert_eq!(goes(&RAILS, start(before, -0.05), start(after, 0.05)), 1);
        // one of the rails which ends right there is the same joint
        let here = on(0, 0.02, false);
        assert_eq!(goes(&RAILS, start(before, -0.05), start(here, -0.01)), 0);
        // welded rails beside it, and those without any sound of joints
        for joint_distance in [0.0, -1.0] {
            let rails = Rails {
                joint_distance,
                ..RAILS
            };
            let none = Seen::default();
            assert_eq!(
                goes(&rails, start(none, -0.05), start(none, 0.05)),
                1,
                "{joint_distance}"
            );
            assert_eq!(goes(&rails, none, start(none, 0.05)), 0);
        }
    }

    #[test]
    fn a_wider_gap_is_louder_only_where_the_joints_are_known() {
        let mut joints = Joints::new([0.0], true, 0.0, 25.0);
        joints.step(&RAILS, 0.1, 36.0, |_| on(0, 24.9, false), |_| 1.5);
        let known = joints.step(&RAILS, 0.2, 36.0, |_| on(0, 0.1, false), |_| 1.5);
        assert!((known[0].volume - 1.2 * 1.5).abs() < 1e-6, "{known:?}");
        let counted = joints.step(&RAILS, 25.0, 36.0, |_| Seen::default(), |_| 1.5);
        assert!((counted[0].volume - 1.2).abs() < 1e-6, "{counted:?}");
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
                    |_| Seen::default(),
                    |_| 1.0
                )
                .is_empty()
        );
        assert!(
            joints
                .step(&RAILS, 0.1, 0.0, |_| Seen::default(), |_| 1.0)
                .is_empty()
        );
        assert_eq!(
            joints.step(&RAILS, 0.1, 36.0, |_| Seen::default(), |_| 1.0).len(),
            1
        );
        // another length of the rails: they count anew
        let other = Rails {
            joint_distance: 30.0,
            ..RAILS
        };
        assert!(
            joints
                .step(&other, 0.1, 36.0, |_| Seen::default(), |_| 1.0)
                .is_empty()
        );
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
