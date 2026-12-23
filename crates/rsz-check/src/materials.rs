// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): model/material.cpp
//! Checks materials: `.mat` files.

use std::collections::BTreeSet;
use std::sync::Arc;

use rsz_model::{Conditions, MaterialFile, Season, Weather};
use rsz_text::{Diagnostics, Location};

use crate::fault::{Fault, Kind};
use crate::find::{TEXTURES, texture_path};
use crate::recorder::Recorder;
use crate::watch::Stage;
use crate::work::{Work, every_way};

/// The shaders of materials the original has: the files `shaders/ogl46/mat_*.frag`.
const SHADERS: &[&str] = &[
    "bugs_windscreen",
    "clouds",
    "colored",
    "default",
    "default_0",
    "default_1",
    "default_2",
    "default_detail",
    "default_specgloss",
    "detail_normalmap",
    "detail_normalmap_specgloss",
    "detail_parallax",
    "detail_parallax_specgloss",
    "invalid",
    "leaves",
    "normalmap",
    "normalmap_specgloss",
    "parallax",
    "parallax_specgloss",
    "pbr",
    "pbr_coat",
    "pbr_detail",
    "pbr_parallax",
    "rain_windscreen",
    "reflmap",
    "reflmap_specgloss",
    "shadowlessnormalmap",
    "shadowlessnormalmap_specgloss",
    "snow_windscreen",
    "stars",
    "sunlessnormalmap",
    "sunlessnormalmap_specgloss",
    "terrain",
    "terrain_holes",
    "trackblend",
    "trackblend_normalmap",
    "trackblend_parallax",
    "trackblend_specgloss",
    "vat",
    "water",
    "water_specgloss",
];

const SEASONS: [Season; 4] = [Season::Winter, Season::Spring, Season::Summer, Season::Autumn];
const WEATHERS: [Weather; 6] = [
    Weather::Clear,
    Weather::Scattered,
    Weather::Broken,
    Weather::Overcast,
    Weather::Rain,
    Weather::Snow,
];

/// The textures and the shaders a material may use in any season and weather.
fn names(material: &MaterialFile) -> (BTreeSet<String>, BTreeSet<String>) {
    let seasons = if material.depends_on_season() {
        &SEASONS[..]
    } else {
        &[Season::Summer]
    };
    let weathers = if material.depends_on_weather() {
        &WEATHERS[..]
    } else {
        &[Weather::Clear]
    };
    let mut names = (BTreeSet::new(), BTreeSet::new());
    for &season in seasons {
        for &weather in weathers {
            let conditions = Conditions {
                season,
                weather,
                snow_textures: true,
            };
            every_way(|nth| {
                let resolved = material.resolve(&conditions, Some(nth));
                let textures = resolved.textures.into_iter().flat_map(|texture| texture.names);
                names.0.extend(textures);
                names.1.extend(resolved.shader);
            });
        }
    }
    names
}

impl Work<'_> {
    /// Checks the textures of a `.mat` file. They are looked for from the folder of who asks for the material, not from
    /// that of the file.
    pub fn check_textures(&self, path: &Arc<str>, folder: &str, user: &str) {
        self.check_textures_from(path, &[folder], user);
    }

    /// The same when it isn't known who asks: a texture is there when it is found from any of the folders.
    fn check_textures_from(&self, path: &Arc<str>, folders: &[&str], user: &str) {
        let folder = folders.first().copied().unwrap_or_default();
        if !self.materials.is_new((path.clone(), folder.to_lowercase())) {
            return;
        }
        let files = Recorder::new(&self.finder.vfs);
        let diagnostics = Diagnostics::default();
        let material = match MaterialFile::open(&files, path, &diagnostics) {
            Ok(material) => material,
            Err(error) => return self.unreadable(path, error),
        };
        self.faults.add_text(diagnostics.take(), "");
        let whole = || Location::new(path.clone(), 0);
        if material.is_empty() {
            self.faults.add(Fault::new(Kind::EmptyMaterial, whole(), ""));
            return;
        }
        let (textures, shaders) = names(&material);
        for name in textures {
            let Some(texture) = texture_path(&name) else {
                continue;
            };
            let is_there = || {
                folders
                    .iter()
                    .any(|folder| self.finder.texture(folder, &name).is_some())
            };
            if texture != "none" && !is_there() {
                let at = files.locate(&name).unwrap_or_else(whole);
                let fault = Fault::new(Kind::MissingTexture, at, texture);
                self.faults.add(fault.detail(folder).user(user));
            }
        }
        for name in shaders {
            if !SHADERS.contains(&name.to_lowercase().as_str()) {
                let at = files.locate(&name).unwrap_or_else(whole);
                self.faults
                    .add(Fault::new(Kind::MissingShader, at, name).user(user));
            }
        }
    }

    /// Checks all the materials. One no vehicle and no model asked for is looked at from its own folder and
    /// all those it is in: that of the model may be any of them.
    pub fn check_materials(&self) -> usize {
        let files = self.finder.vfs.walk("").into_iter().flatten();
        let files: Vec<Arc<str>> = files
            .filter(|file| file.path().extension() == Some("mat") && self.in_scope(file))
            .map(|file| file.path().as_str().into())
            .collect();
        self.each(
            Stage::Materials,
            &files,
            |path| path,
            |path| {
                if self.asked_for.has(path) {
                    return;
                }
                let lower = path.to_lowercase();
                let mut folders: Vec<&str> = lower
                    .match_indices('/')
                    .filter_map(|(at, _)| lower.get(..=at))
                    .collect();
                folders.reverse();
                if folders.is_empty() {
                    folders.push(TEXTURES);
                }
                self.check_textures_from(path, &folders, "");
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fault::Fault;
    use crate::testing::{Game, faults_of};

    fn told(faults: &[Fault]) -> Vec<(Kind, &str, u32)> {
        faults
            .iter()
            .map(|fault| (fault.kind, &*fault.target, fault.at.line))
            .collect()
    }

    #[test]
    fn textures_of_all_seasons_and_choices_are_checked() {
        let game = Game::new(&[
            (
                "textures/a.mat",
                "texture_diffuse: [ one two ]\nwinter: { texture_diffuse: snow.dds }\nshader: shiny\n",
            ),
            ("textures/one.dds", ""),
            ("textures/empty.mat", ""),
            ("textures/made.mat", "texture1: make:clock?a=1\n"),
            ("textures/good.mat", "texture1: one.tga:st\nshader: water"),
        ]);
        let faults = faults_of(&game, &[Stage::Materials]);
        assert_eq!(
            told(&faults),
            [
                (Kind::MissingTexture, "two", 1),
                (Kind::MissingTexture, "snow", 2),
                (Kind::MissingShader, "shiny", 3),
                (Kind::EmptyMaterial, "", 0),
            ]
        );
    }

    #[test]
    fn a_material_is_looked_at_from_the_folder_of_the_vehicle() {
        let game = Game::new(&[
            ("dynamic/car/a.mat", "texture1: skin"),
            ("dynamic/car/skin.dds", ""),
            ("dynamic/car/parts/c.mat", "texture1: parts/bolt"),
            ("dynamic/car/parts/bolt.dds", ""),
            ("dynamic/bus/b.mat", "texture1: skin"),
        ]);
        let faults = faults_of(&game, &[Stage::Materials]);
        assert_eq!(told(&faults), [(Kind::MissingTexture, "skin", 1)]);
        assert_eq!(&*faults[0].at.file, "dynamic/bus/b.mat");
        assert_eq!(faults[0].detail, "dynamic/bus/");
    }
}
