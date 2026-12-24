// SPDX-License-Identifier: MPL-2.0
//! The vehicles: invented types, with everything the game needs to show, drive and walk through them.

pub mod cab;
pub mod coach;
pub mod dials;
pub mod inside;
pub mod loco;
pub mod running;
pub mod skins;
pub mod texts;
pub mod wagons;

use crate::Files;
use crate::mesh::Model;
use crate::textures::material;

/// The folder of all vehicles, below the root of the game and as a trainset gives it.
pub const FOLDER: &str = "testowo";

/// The models by their names in the folder of the vehicles.
pub fn models() -> Vec<(&'static str, Model)> {
    vec![
        ("tek4", loco::exterior()),
        ("tek4_wnetrze", cab::interior()),
        ("tek4_kabina1", cab::cab(1)),
        ("tek4_kabina2", cab::cab(2)),
        ("twp2", coach::exterior()),
        ("twp2a_wnetrze", inside::interior(inside::Inside::Open)),
        ("twp2b_wnetrze", inside::interior(inside::Inside::Compartments)),
        ("twe1", wagons::open()),
        ("twe1_wegiel", wagons::coal()),
        ("twk1", wagons::covered()),
    ]
}

/// Puts all files of the vehicles into `out`.
pub fn write(out: &mut Files) -> Result<(), png::EncodingError> {
    let folder = format!("dynamic/{FOLDER}");
    for (name, model) in models() {
        out.insert(format!("{folder}/{name}.t3d"), model.text().into_bytes());
    }
    let mut texture = |name: &str, picture: &crate::image::Image| {
        out.insert(format!("{folder}/{name}.png"), picture.png()?);
        out.insert(
            format!("{folder}/{name}.mat"),
            material(&format!("{folder}/{name}"), false).into_bytes(),
        );
        Ok::<(), png::EncodingError>(())
    };
    for l in &skins::LIVERIES {
        texture(l.skin, &skins::picture(l))?;
    }
    texture(cab::TEXTURE, &dials::picture())?;
    texture(cab::SCREEN_TEXTURE, &cab::dark_screen())?;
    texture(inside::TEXTURE, &inside::picture())?;
    texture(wagons::COAL, &wagons::coal_picture())?;
    for (name, text) in texts::all() {
        out.insert(format!("{folder}/{name}"), text.into_bytes());
    }
    Ok(())
}
