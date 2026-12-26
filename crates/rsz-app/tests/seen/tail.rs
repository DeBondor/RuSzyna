// SPDX-License-Identifier: MPL-2.0
//! The red lamps at the end of a train which goes away, as they are seen in picture after picture.

use std::sync::Arc;

use rsz_core::glam::DVec3;

use crate::eye::{Eye, Opening, texels, turn};
use crate::parts::Shapes;
use rsz_app::world::scene::{Scene, VehicleModel};

const COACH: &str = "TWP2-011";
/// \[m/s\]
const SPEED: f64 = 17.0;

/// The lamps are small things on a wall which goes straight away: they aren't to be taken for hidden behind where the wall was before.
#[test]
fn the_red_lamps_of_a_leaving_coach_stay_red() {
    let _turn = turn();
    let opening = Opening {
        size: (1280, 720),
        ..Opening::default()
    };
    let Some(mut eye) = Eye::open(opening) else {
        return;
    };
    let coach = eye.vehicle(COACH);
    let shapes = Shapes::of(&mut eye, &coach);
    let mut faults = Vec::new();
    for distance in [5.0, 20.0, 40.0] {
        // alone on its way, its lamps lit; from the hook on it goes along its own axis
        let (id, home) = (coach.id, coach.motion.pose);
        let begun = eye.scene().moment + 1.0;
        eye.change(Some(Box::new(move |scene: &mut Scene| {
            let gone = (scene.moment - begun).max(0.0) * SPEED;
            scene.vehicles.retain(|vehicle| vehicle.id == id);
            for vehicle in &mut scene.vehicles {
                vehicle.motion.pose.position = home.to_parent(DVec3::new(0.0, 0.0, gone));
                let mut parts = vehicle.parts.to_vec();
                for part in &mut parts {
                    let name = part.submodel.to_lowercase();
                    if name.starts_with("endsignal2") {
                        part.visible = Some(name.ends_with("_on"));
                    }
                }
                vehicle.parts = Arc::from(parts);
            }
        })));
        eye.frames(3);
        let coach = eye.vehicle(COACH);
        let eyes = eye.eyes();
        let lamp = |name: &str| {
            let corners = shapes.corners_in_world(&coach, VehicleModel::Main, name, eyes);
            corners
                .unwrap_or_else(|| panic!("there is no {name}"))
                .iter()
                .sum::<DVec3>()
                / 8.0
        };
        let lamps = ["endsignal22_on", "endsignal23_on"].map(lamp);
        let middle = (lamps[0] + lamps[1]) * 0.5;
        let back = home.rotation * DVec3::NEG_Z;
        eye.look(middle + back * distance + DVec3::Y * 0.3, middle);
        // from farther away a player looks through the zoom, and the lamps are more than a few pixels
        let nearer = distance > 30.0;
        if nearer {
            eye.zoom(true);
        }
        let zoom = eye.play().camera.zoom();
        eye.settle();
        // how red each lamp was, picture by picture
        let mut seen: [Vec<f64>; 2] = Default::default();
        for number in 0..90 {
            let picture = eye.picture(&format!("tail-{distance}-{number:02}"));
            let gone = eye.vehicle(COACH).motion.pose.position - coach.motion.pose.position;
            for (index, lamp) in lamps.iter().enumerate() {
                let at = eye.point(*lamp + gone).expect("it is ahead");
                let half = (40.0 * zoom / (distance + gone.length()) as f32).max(1.0);
                let (mut red, mut other) = (0.0, 0.0);
                for texel in texels(&picture, [at - half, at + half]) {
                    red += f64::from(texel[0]);
                    other += f64::from(texel[1].max(texel[2]));
                }
                let now = red / f64::max(other, 1.0);
                seen[index].push(now);
            }
            eye.frames(1);
        }
        for (lamp, seen) in seen.iter().enumerate() {
            // farther away it is a little less red, but not all at once
            let redder = |red: f64| red - 1.0;
            let worst = seen
                .windows(2)
                .map(|two| redder(two[1]) / redder(two[0]))
                .fold(1.0, f64::min);
            println!(
                "{distance} m, lamp {lamp}: from one picture to the next {worst:.2} at worst, {seen:.2?}"
            );
            if seen[0] < 1.3 || worst < 0.7 {
                faults.push(format!("{distance} m, lamp {lamp}: {worst:.2} as red as before"));
            }
        }
        if nearer {
            eye.zoom(false);
        }
        eye.change(None);
    }
    assert!(faults.is_empty(), "{faults:#?}");
}
