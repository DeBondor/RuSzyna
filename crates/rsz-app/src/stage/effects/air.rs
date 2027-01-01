// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/weatherstate.cpp
//! The clouds and the air in depth, from the weather.

use rsz_render::sky_volume::{CloudLayer, CloudShape, SkyVolumeInput};
use rsz_weather::Genus;

use crate::world::scene::WeatherScene;

/// Layers which cover less than this aren't seen.
const THIN: f32 = 0.02;
/// Share of the light the air of a cab sends aside in a metre.
const DUST: f32 = 0.005;

/// What the clouds of a genus look like.
fn shape_of(genus: Genus) -> CloudShape {
    let look = genus.look();
    CloudShape {
        extinction: look.extinction,
        cell: look.cell,
        spread: look.spread,
        bottom: look.bottom,
        fall: look.top,
        variation: look.top_variation,
        anvil: look.anvil,
        erosion: look.erosion,
        stretch: look.stretch,
        opacity: look.opacity,
        flat: look.flat,
    }
}

/// The layers of clouds of a weather, the lowest first. The renderer takes four; of more, those which cover the least are left out.
pub fn layers(weather: &WeatherScene) -> Vec<CloudLayer> {
    let mut layers: Vec<CloudLayer> = weather
        .air
        .clouds
        .iter()
        .filter(|layer| layer.coverage > THIN && layer.top > layer.base)
        .map(|layer| CloudLayer {
            cover: layer.coverage,
            base: layer.base,
            top: layer.top,
            density: layer.density,
            shape: shape_of(layer.genus),
        })
        .collect();
    layers.sort_by(|a, b| b.cover.total_cmp(&a.cover));
    layers.truncate(rsz_render::sky_volume::MOST_LAYERS);
    layers.sort_by(|a, b| a.base.total_cmp(&b.base));
    layers
}

/// The input of the renderer with these layers.
pub fn input<'a>(weather: &WeatherScene, layers: &'a [CloudLayer]) -> SkyVolumeInput<'a> {
    let air = &weather.air;
    SkyVolumeInput {
        clouds: layers,
        wind: air.cloud_wind,
        carried: air.carried,
        seed: air.seed,
        patchiness: air.patchiness.clamp(0.0, 1.0),
        dust: DUST,
        ..SkyVolumeInput::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn weather(layers: &[(Genus, f32, f32)]) -> WeatherScene {
        let mut weather = WeatherScene::default();
        let layers = layers.iter();
        weather.air.clouds = layers
            .map(|(genus, cover, base)| rsz_weather::CloudLayer::typical(*genus, *cover, *base))
            .collect();
        weather
    }

    #[test]
    fn the_heaviest_layers_are_drawn_from_below() {
        let layers = layers(&weather(&[
            (Genus::Cirrus, 0.5, 8000.0),
            (Genus::Cumulus, 0.3, 1000.0),
            (Genus::Stratus, 0.0, 300.0),
            (Genus::Altocumulus, 0.1, 3500.0),
            (Genus::Altostratus, 0.7, 4000.0),
            (Genus::Cirrocumulus, 0.05, 7500.0),
        ]));
        let bases: Vec<f32> = layers.iter().map(|layer| layer.base).collect();
        assert_eq!(bases, [1000.0, 3500.0, 4000.0, 8000.0]);
        assert!(layers[3].shape.flat && !layers[0].shape.flat);
        assert_eq!(layers[0].shape.fall, Genus::Cumulus.look().top);
    }

    #[test]
    fn a_clear_sky_has_no_layers() {
        assert!(layers(&weather(&[])).is_empty());
    }
}
