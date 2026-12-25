// SPDX-License-Identifier: MPL-2.0
//! The boxes it doesn't rain in: vehicles, and halls and roofs over platforms.

use rsz_core::Frame;
use rsz_core::glam::{DVec3, Vec3};
use rsz_render::frame::Shelter;

use super::Round;

/// The renderer takes so many boxes, so the nearest ones are given.
const MOST: usize = 4;
/// Halls and roofs are looked for this near, metres, so often, seconds.
const NEAR: f64 = 120.0;
const LOOK: f32 = 1.0;
/// Of what has these in its name nobody stands in the rain below it.
const ROOFS: [&str; 9] = [
    "wiata",
    "hala_",
    "zadasz",
    "peron_dach",
    "dach_peron",
    "lokomotywownia",
    "parowozownia",
    "shelter",
    "przystanek",
];

/// The boxes, from picture to picture.
#[derive(Clone, Debug, Default)]
pub struct Shelters {
    roofs: Vec<Shelter>,
    look_in: f32,
}

fn is_roof(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    ROOFS.iter().any(|word| name.contains(word))
}

fn away(shelter: &Shelter, eye: DVec3) -> f64 {
    let own = shelter.rotation.inverse() * (eye - shelter.centre);
    (own.abs() - shelter.half.as_dvec3()).max(DVec3::ZERO).length()
}

impl Shelters {
    /// Goes on to a scene: adds the roofs to the boxes of the vehicles and leaves the nearest ones, the vehicle of the player first.
    pub(super) fn update(&mut self, round: &Round<'_>, boxes: &mut Vec<Shelter>) {
        self.look_in -= round.dt;
        if self.look_in <= 0.0 {
            self.look_in = LOOK;
            self.look(round);
        }
        boxes.extend_from_slice(&self.roofs);
        let riding = match round.scene.player.map(|player| player.frame) {
            Some(Frame::Vehicle(id)) => round.scene.vehicle(id),
            _ => None,
        };
        let own = riding.map(|vehicle| vehicle.motion.pose.position);
        boxes.sort_by(|a, b| {
            let rank = |shelter: &Shelter| {
                if own.is_some_and(|own| away(shelter, own + DVec3::Y) == 0.0) {
                    -1.0
                } else {
                    away(shelter, round.eye)
                }
            };
            rank(a).total_cmp(&rank(b))
        });
        boxes.truncate(MOST);
    }

    fn look(&mut self, round: &Round<'_>) {
        self.roofs.clear();
        let places = &round.content.places.models;
        for place in round
            .objects
            .near(round.eye, NEAR)
            .filter_map(|number| places.get(number))
        {
            let Some(path) = place.path.as_deref().filter(|path| is_roof(path)) else {
                continue;
            };
            let info = round
                .objects
                .model(path)
                .and_then(|model| round.infos.get(&model));
            let Some(bounds) = info.and_then(|info| info.bounds) else {
                continue;
            };
            let (scale, rotation, _) = place.transform.to_scale_rotation_translation();
            let scale = scale.as_vec3().abs();
            // the roof itself gets wet, and a little of the edges
            let half = bounds.size() * 0.5 * scale - Vec3::new(0.15, 0.2, 0.15);
            if half.min_element() < 0.5 || half.max_element() > 150.0 {
                continue;
            }
            let centre = bounds.centre().as_dvec3() - DVec3::Y * 0.2;
            self.roofs.push(Shelter {
                centre: place.transform.transform_point3(centre),
                rotation,
                half,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use rsz_core::glam::DQuat;

    use super::*;

    #[test]
    fn roofs_are_told_by_their_names() {
        assert!(is_roof("models/pkp/Wiata_duza") && is_roof("shelter"));
        assert!(!is_roof("models/wiata/lawka") && !is_roof("models/peron_1"));
    }

    #[test]
    fn the_distance_counts_from_the_walls() {
        let shelter = Shelter {
            centre: DVec3::new(10.0, 2.0, 0.0),
            rotation: DQuat::from_rotation_y(std::f64::consts::FRAC_PI_2),
            half: Vec3::new(1.0, 2.0, 5.0),
        };
        assert_eq!(away(&shelter, DVec3::new(6.0, 1.0, 0.5)), 0.0);
        assert!((away(&shelter, DVec3::new(2.0, 1.0, 0.0)) - 3.0).abs() < 1e-9);
    }
}
