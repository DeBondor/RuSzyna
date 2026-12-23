// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): vehicle/dynamic/lifecycle.cpp (Init), vehicle/dynamic/movement.cpp (place_by_axles), simulation/simulationstateserializer.cpp (deserialize_endtrainset)
//! Puts the trains of a scenery on their tracks, standing.

use std::sync::Arc;

use rsz_core::glam::{DMat3, DQuat, DVec3};
use rsz_core::{End, Pose, TrackId, VehicleId};
use rsz_scenery::Name;
use rsz_track::{Effect, Follower, Network, Placement, Run, Train};

use crate::content::vehicle::VehicleKind;
use crate::content::{Content, TrainEntry};

/// A trainset which would stand less than this far onto a track with an event for standing trains is put here, metres.
const REACH_EVENT: f64 = 8.0;

/// A vehicle on its track.
#[derive(Clone, Debug)]
pub struct Standing {
    /// Its number.
    pub id: VehicleId,
    /// Its name.
    pub name: Name,
    /// Its files.
    pub kind: Arc<VehicleKind>,
    /// Where it is.
    pub pose: Pose,
    /// The track under its middle.
    pub track: TrackId,
    /// Which cab somebody drives it from: 1 the front one, 2 the rear one.
    pub driver: Option<u8>,
    /// What it is coupled with at its front and at its rear.
    pub coupled: [Option<(VehicleId, End)>; 2],
    /// The end with the lamps of the head of its train, when somebody drives it from there.
    pub heads: Option<End>,
    /// The end which is the tail of its train.
    pub tail: Option<End>,
    /// Its number of vehicles before it in its train, and the number of the train.
    pub train: (usize, usize),
}

/// The pose of a vehicle whose outer axles are at two places. Nothing for axles at one point.
pub fn pose_on_axles(front: &Placement, rear: &Placement) -> Option<Pose> {
    let along = (front.position - rear.position).try_normalize()?;
    let mut left = DVec3::Y.cross(along).try_normalize()?;
    let mut up = along.cross(left);
    let roll = f64::from(front.roll) + f64::from(rear.roll);
    if roll != 0.0 {
        // the sum of the cants of both axles, so half of it
        up = DQuat::from_axis_angle(along, roll * 0.5) * up;
        left = up.cross(along).try_normalize()?;
    }
    Some(Pose {
        position: 0.5 * (rear.position + front.position),
        rotation: DQuat::from_mat3(&DMat3::from_cols(left, up, along)).normalize(),
    })
}

/// Puts an axle a distance from the start of a track, over whatever switches lie between.
fn axle(
    network: &mut Network,
    id: VehicleId,
    track: TrackId,
    along: bool,
    distance: f64,
) -> Option<Placement> {
    let mut effects: Vec<Effect> = Vec::new();
    let mut wish = |_: &Network, _: TrackId| None;
    let mut run = Run {
        vehicle: id,
        train: Train {
            speed_kmh: 0.0,
            braking: false,
            pantographs: false,
        },
        primary: false,
        on_rails: false,
        driver: false,
        cab_occupied: false,
        intended: None,
        others: &[],
        wish: &mut wish,
    };
    let mut axle = Follower::default();
    axle.put(network, track, along, &mut run, &mut effects);
    axle.advance(network, distance, &mut run, &mut effects);
    // it can't be reckoned where it is exactly without having moved
    axle.advance(network, 0.0001, &mut run, &mut effects);
    axle.track().map(|_| *axle.placement())
}

/// Puts all trains of a scenery on the tracks. What has no track or no files is left out with a word in the log.
pub fn place_all(content: &Content, network: &mut Network) -> Vec<Standing> {
    let mut placed = Vec::new();
    for (number, train) in content.trains.iter().enumerate() {
        place_train(number, train, network, &mut placed);
    }
    placed
}

fn place_train(number: usize, train: &TrainEntry, network: &mut Network, placed: &mut Vec<Standing>) {
    let own = train
        .vehicles
        .first()
        .and_then(|entry| entry.vehicle.own_track.as_ref());
    let track_name = match (&train.trainset, own) {
        (Some(trainset), _) => &trainset.track,
        (None, Some(own)) => &own.track,
        (None, None) => return,
    };
    let Some(track) = network.find(track_name) else {
        tracing::warn!("there is no track {track_name} for a train");
        return;
    };
    let has_event = network
        .track(track)
        .is_some_and(|track| !track.events.driven[0].is_empty());
    let (mut offset, reversed) = match &train.trainset {
        Some(trainset) => {
            let offset = f64::from(trainset.offset);
            let short = !trainset.reversed && has_event && trainset.velocity.abs() <= 1.0;
            let offset = if short && (0.0..REACH_EVENT).contains(&offset) {
                REACH_EVENT
            } else {
                offset
            };
            (offset, trainset.reversed)
        }
        // a vehicle by itself is counted back from the start of its track
        None => {
            let slow = own.is_none_or(|own| own.velocity.abs() <= 1.0);
            (if has_event && slow { REACH_EVENT } else { 0.0 }, false)
        }
    };
    let first = placed.len();
    let mut coupled_before = false;
    for (place, entry) in train.vehicles.iter().enumerate() {
        let vehicle = &entry.vehicle;
        let name = vehicle.node.name.clone().unwrap_or_else(|| "".into());
        let Some(kind) = &entry.kind else { continue };
        let length = kind.length();
        let nearer_end = if reversed {
            offset + vehicle.offset + length
        } else {
            offset - vehicle.offset
        };
        let along = vehicle.turned == reversed;
        let middle = nearer_end - 0.5 * length;
        let middle = if along { middle } else { -middle };
        let half = 0.5 * kind.axle_distance();
        let id = VehicleId::from(placed.len());
        let front = axle(network, id, track, along, middle + half);
        let rear = axle(network, id, track, along, middle - half);
        let pose = front
            .zip(rear)
            .and_then(|(front, rear)| pose_on_axles(&front, &rear));
        let Some(pose) = pose else {
            tracing::warn!("the vehicle {name} has no place on the track {track_name}");
            continue;
        };
        offset += if reversed { length } else { -length };
        let mut standing = Standing {
            id,
            name,
            kind: Arc::clone(kind),
            pose,
            track,
            driver: match &*vehicle.driver {
                "headdriver" | "1" => Some(1),
                "reardriver" | "2" => Some(2),
                _ => None,
            },
            coupled: [None; 2],
            heads: None,
            tail: None,
            train: (place, number),
        };
        if coupled_before && let Some(before) = placed.last_mut().filter(|_| id.index() > first) {
            couple(before, &mut standing);
        }
        coupled_before = vehicle.coupling != 0;
        placed.push(standing);
    }
    mark_ends(placed.get_mut(first..).unwrap_or_default());
}

/// Finds the head of a train, which is where its driver looks, and its tail.
fn mark_ends(train: &mut [Standing]) {
    let Some(place) = train.iter().position(|standing| standing.driver.is_some()) else {
        return;
    };
    let driver = &train[place];
    let way = if driver.driver == Some(2) {
        End::Rear
    } else {
        End::Front
    };
    if driver.coupled[way.index()].is_some() {
        // pushed from behind: whoever is ahead has no lamps lit
        return;
    }
    train[place].heads = Some(way);
    let tail = if place == 0 { train.len() - 1 } else { 0 };
    let free = End::BOTH
        .into_iter()
        .find(|end| train[tail].coupled[end.index()].is_none());
    train[tail].tail = if train.len() == 1 { Some(way.other()) } else { free };
}

/// Joins two vehicles at the ends which face each other.
fn couple(one: &mut Standing, other: &mut Standing) {
    let end_towards = |from: &Pose, to: &Pose| {
        if (to.position - from.position).dot(from.rotation * DVec3::Z) >= 0.0 {
            End::Front
        } else {
            End::Rear
        }
    };
    let ends = (
        end_towards(&one.pose, &other.pose),
        end_towards(&other.pose, &one.pose),
    );
    one.coupled[ends.0.index()] = Some((other.id, ends.1));
    other.coupled[ends.1.index()] = Some((one.id, ends.0));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, z: f64, roll: f32) -> Placement {
        Placement {
            position: DVec3::new(x, 1.0, z),
            roll,
            ..Placement::default()
        }
    }

    #[test]
    fn a_vehicle_lies_between_its_axles() {
        let pose = pose_on_axles(&at(0.0, 10.0, 0.0), &at(0.0, -4.0, 0.0)).expect("two axles");
        assert_eq!(pose.position, DVec3::new(0.0, 1.0, 3.0));
        assert!((pose.rotation * DVec3::Z - DVec3::Z).length() < 1e-12);
        assert!((pose.rotation * DVec3::X - DVec3::X).length() < 1e-12);
        let west = pose_on_axles(&at(10.0, 0.0, 0.0), &at(0.0, 0.0, 0.0)).expect("two axles");
        assert!((west.rotation * DVec3::Z - DVec3::X).length() < 1e-9);
        assert!((west.rotation * DVec3::Y - DVec3::Y).length() < 1e-9);
        assert!(pose_on_axles(&at(1.0, 1.0, 0.0), &at(1.0, 1.0, 0.0)).is_none());
    }

    #[test]
    fn a_cant_leans_the_vehicle_by_the_mean_of_both_axles() {
        let pose = pose_on_axles(&at(0.0, 10.0, 0.2), &at(0.0, -10.0, 0.0)).expect("two axles");
        let up = pose.rotation * DVec3::Y;
        assert!((up.angle_between(DVec3::Y) - 0.1).abs() < 1e-6, "{up}");
    }
}
