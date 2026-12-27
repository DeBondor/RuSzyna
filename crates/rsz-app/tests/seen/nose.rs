// SPDX-License-Identifier: MPL-2.0
//! The wipers of vehicles of an installation seen from outside, near by, at places on their way.

use std::path::PathBuf;

use rsz_app::content::Wish;
use rsz_app::world::scene::Scene;
use rsz_core::glam::DVec3;
use rsz_launcher_core::settings::Quality;

use crate::eye::{Eye, Opening, changed_by, turn};
use crate::installation::{Stock, wanted, yard};

/// `RSZ_CABS` names the vehicles, see [`wanted`].
#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_wipers_of_a_nose_move_over_its_glass() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let _turn = turn();
    let (stock, rears): (Vec<Stock>, Vec<bool>) =
        wanted("pkp/303e_v1/303e-ep-zez-1xxx-np,pkp/impuls_v1/45we-a_kd")
            .into_iter()
            .unzip();
    let overlay = tempfile::tempdir().expect("a folder");
    yard(overlay.path(), &stock);
    let opening = Opening {
        wish: Wish {
            scenery: "rsz_seen.scn".into(),
            seed: 1,
            ..Wish::default()
        },
        installation: Some(game),
        overlay: Some(overlay.path().to_owned()),
        vehicle: Some("seen0".into()),
        quality: Quality::Medium,
        size: (960, 540),
    };
    let Some(mut eye) = Eye::open(opening) else { return };
    let mut faults = Vec::new();
    for (number, ((_, definition), is_rear)) in stock.iter().zip(rears).enumerate() {
        let vehicle = eye.vehicle(&format!("seen{number}"));
        let definition = definition.split(['@', '+']).next().unwrap_or_default();
        let cabs = &vehicle.kind.def.mmd.cabs;
        let cab = if is_rear { &cabs.rear } else { &cabs.front };
        let eyes = cab
            .as_ref()
            .and_then(|cab| cab.eyes())
            .expect("a cab with a driver");
        let [side, height, _] = eyes.map(f64::from);
        let ahead = if is_rear { -1.0 } else { 1.0 };
        let nose = vehicle.kind.length() * 0.5;
        let place = |x: f64, y: f64, out: f64| {
            vehicle
                .motion
                .pose
                .to_parent(DVec3::new(x, y, (nose + out) * ahead))
        };
        let id = vehicle.id;
        let mut pictures = Vec::new();
        for (from, view) in [
            ("front", [0.0, 0.3, 1.9]),
            ("side", [-side.signum() * 1.5, -0.2, 0.9]),
        ] {
            eye.look(
                place(view[0], height + view[1], view[2]),
                place(side * 0.3, height - 0.1, -0.6),
            );
            for moment in 0..5 {
                let along = moment as f32 / 4.0;
                eye.change(Some(Box::new(move |scene: &mut Scene| {
                    for own in scene.vehicles.iter_mut().filter(|own| own.id == id) {
                        let mut works = (*own.works).clone();
                        // at rest they are of the body the simple way
                        works.wipers = vec![(f32::max(along, 0.001), false); 2];
                        own.works = works.into();
                    }
                })));
                eye.frames(2);
                eye.settle();
                pictures.push(eye.picture(&format!(
                    "{definition}-{}-{from}-{moment}",
                    if is_rear { 2 } else { 1 }
                )));
            }
        }
        let moved = pictures[..5]
            .windows(2)
            .map(|two| changed_by(&two[0], &two[1], eye.whole(), 24));
        let moved: Vec<usize> = moved.collect();
        println!("{definition}: {moved:?}");
        if moved.iter().any(|moved| *moved < 100) {
            faults.push(format!("{definition}: {moved:?}"));
        }
    }
    assert!(faults.is_empty(), "they stand still: {}", faults.join("\n"));
}
