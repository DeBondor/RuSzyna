// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp
//! Where the models of the sleepers go.

use rsz_core::TrackId;
use rsz_core::glam::{DVec3, Mat3, Mat4, Vec3};

use super::Mesher;

/// The most sleepers on a track.
const MOST: usize = 100_000;

impl Mesher<'_> {
    /// Where each model of a sleeper of a track goes, against an origin: +x of the model to the left of the track, +y up and +z
    /// along it. The model is that of [`Track::sleepers`](crate::Track::sleepers).
    pub fn sleepers(&self, track: TrackId, origin: DVec3) -> Vec<Mat4> {
        let mut places = Vec::new();
        let Some(owner) = self.network.track(track) else {
            return places;
        };
        let Some(sleepers) = owner.sleepers.as_ref().filter(|sleepers| sleepers.spacing > 0.01) else {
            return places;
        };
        let spacing = f64::from(sleepers.spacing);
        // to the side, forward and up
        let offset = Vec3::new(sleepers.offset.x, sleepers.offset.z, sleepers.offset.y);
        let reach = (spacing * 0.25).min(0.1);
        for (path, segment) in owner.paths.iter().enumerate() {
            let length = segment.length();
            // half a spacing from the joint
            let start = (spacing * 0.5).min(length * 0.5);
            for number in 0..MOST {
                let distance = start + number as f64 * spacing;
                if distance >= length || length.is_nan() {
                    break;
                }
                let place = |distance: f64| self.network.placement(track, path as u8, distance);
                let ends = [(distance - reach).max(0.0), (distance + reach).min(length)];
                let [behind, ahead] = ends.map(|distance| place(distance).position);
                let middle = place(distance);
                places.extend(sleeper(
                    ahead - behind,
                    middle.position - origin,
                    middle.roll,
                    offset,
                ));
            }
        }
        places
    }
}

/// None at a place where the track goes nowhere.
fn sleeper(along: DVec3, place: DVec3, roll: f32, offset: Vec3) -> Option<Mat4> {
    let tangent = along.as_vec3();
    if tangent.is_nan() || tangent.length_squared() < 1e-8 {
        return None;
    }
    let tangent = tangent.normalize();
    // for a track going almost straight up
    let reference = if tangent.y.abs() > 0.999 { Vec3::X } else { Vec3::Y };
    let mut side = reference.cross(tangent).normalize();
    let mut up = tangent.cross(side);
    if roll != 0.0 {
        let turn = Mat3::from_axis_angle(tangent, roll);
        (side, up) = (turn * side, turn * up);
    }
    let turned = Mat3::from_cols(side, up, tangent);
    let place = place.as_vec3() + turned * offset;
    Some(Mat4::from_cols(
        side.extend(0.0),
        up.extend(0.0),
        tangent.extend(0.0),
        place.extend(1.0),
    ))
}
