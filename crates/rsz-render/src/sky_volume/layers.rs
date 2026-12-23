// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/weatherstate.cpp, environment/weather.cpp
//! Layers of clouds, as the application gives them and as the shaders take them.

use glam::{DVec2, DVec3, Vec2, Vec4};

use super::data::LayerData;

/// The most layers drawn; more are left out.
pub const MOST_LAYERS: usize = 4;

/// One layer of clouds. Heights are over [`Fog::level`](crate::frame::Fog::level).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CloudLayer {
    /// Share of the sky it covers, 0 to 1.
    pub cover: f32,
    /// Height of its base, metres.
    pub base: f32,
    /// Height of its top, metres.
    pub top: f32,
    /// How dense it is against what is usual for its kind: 1.
    pub density: f32,
    /// What its clouds look like.
    pub shape: CloudShape,
}

/// What a kind of clouds looks like. The numbers are those of `GenusLook` in `rsz-weather`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CloudShape {
    /// Light taken out in a metre inside of a cloud; for a flat layer the optical depth of all of it.
    pub extinction: f32,
    /// Width of a single cloud or of a lump of a sheet, metres.
    pub cell: f32,
    /// Width of the areas the cover is spread over, metres.
    pub spread: f32,
    /// Share of the depth over which the density rises from the base: small for a flat base.
    pub bottom: f32,
    /// Share of the depth from which the density falls towards the top.
    pub fall: f32,
    /// How much the heights of single clouds differ, 0 to 1.
    pub variation: f32,
    /// How far the top spreads out over the sides, 0 to 1.
    pub anvil: f32,
    /// How much is eaten out of the edges, 0 to 1.
    pub erosion: f32,
    /// How many times longer it is along the wind, 1 or more.
    pub stretch: f32,
    /// Share of the light a full layer holds back.
    pub opacity: f32,
    /// A thin sheet high above, without any depth.
    pub flat: bool,
}

const fn shape(numbers: [f32; 10], flat: bool) -> CloudShape {
    let [
        extinction,
        cell,
        spread,
        bottom,
        fall,
        variation,
        anvil,
        erosion,
        stretch,
        opacity,
    ] = numbers;
    CloudShape {
        extinction,
        cell,
        spread,
        bottom,
        fall,
        variation,
        anvil,
        erosion,
        stretch,
        opacity,
        flat,
    }
}

impl CloudShape {
    /// The heaps of fair weather.
    pub const CUMULUS: Self = shape(
        [0.040, 1400.0, 5000.0, 0.06, 0.45, 0.65, 0.0, 0.35, 1.0, 0.80],
        false,
    );
    /// The storm cloud with its anvil.
    pub const CUMULONIMBUS: Self = shape(
        [0.060, 6000.0, 25_000.0, 0.04, 0.15, 0.30, 1.0, 0.20, 1.0, 1.0],
        false,
    );
    /// A low sheet of lumps.
    pub const STRATOCUMULUS: Self = shape(
        [0.030, 900.0, 3500.0, 0.15, 0.50, 0.30, 0.0, 0.30, 1.0, 0.85],
        false,
    );
    /// A low even sheet.
    pub const STRATUS: Self = shape(
        [0.020, 3000.0, 9000.0, 0.25, 0.30, 0.10, 0.0, 0.10, 1.5, 1.0],
        false,
    );
    /// The thick sheet of a lasting rain or snow.
    pub const NIMBOSTRATUS: Self = shape(
        [0.030, 4000.0, 15_000.0, 0.10, 0.30, 0.15, 0.0, 0.10, 1.0, 1.0],
        false,
    );
    /// Small lumps at a middle height.
    pub const ALTOCUMULUS: Self = shape(
        [0.020, 450.0, 3000.0, 0.20, 0.50, 0.30, 0.0, 0.45, 1.0, 0.50],
        false,
    );
    /// An even sheet at a middle height.
    pub const ALTOSTRATUS: Self = shape(
        [0.006, 5000.0, 15_000.0, 0.20, 0.40, 0.10, 0.0, 0.10, 1.5, 0.60],
        false,
    );
    /// Streaks of ice, high up.
    pub const CIRRUS: Self = shape(
        [0.50, 3000.0, 12_000.0, 0.0, 0.0, 0.0, 0.0, 0.50, 5.0, 0.15],
        true,
    );

    /// The same with each number in the range the shaders take.
    fn checked(self) -> Self {
        let share = |value: f32| number(value, 0.0, 0.0, 1.0);
        Self {
            extinction: number(self.extinction, 0.02, 0.0, 10.0),
            cell: number(self.cell, 1000.0, 10.0, 1e5),
            spread: number(self.spread, 5000.0, 10.0, 1e6),
            bottom: share(self.bottom),
            fall: share(self.fall),
            variation: share(self.variation),
            anvil: share(self.anvil),
            erosion: share(self.erosion),
            stretch: number(self.stretch, 1.0, 1.0, 100.0),
            opacity: share(self.opacity),
            flat: self.flat,
        }
    }
}

pub(super) fn number(value: f32, otherwise: f32, least: f32, most: f32) -> f32 {
    if value.is_finite() {
        value.clamp(least, most)
    } else {
        otherwise
    }
}

/// The layers for a single number of the cover, for applications which know no more: 0 a clear sky, 1 all of it covered, up to 2
/// something falls.
pub fn layers_of(overcast: f32) -> Vec<CloudLayer> {
    let overcast = number(overcast, 0.0, 0.0, 2.0);
    let sky = overcast.min(1.0);
    let layer = |shape, cover, base, top, density| CloudLayer {
        cover,
        base,
        top,
        density,
        shape,
    };
    let mut layers = Vec::new();
    if sky < 0.95 {
        layers.push(layer(CloudShape::CIRRUS, 0.15 + 0.3 * sky, 8200.0, 9000.0, 1.0));
    }
    if sky <= 0.5 {
        layers.push(layer(
            CloudShape::CUMULUS,
            (sky * 0.9).max(0.05),
            1200.0,
            2000.0 + 1600.0 * sky,
            1.0,
        ));
    } else if sky < 0.9 {
        let cover = 0.45 + (sky - 0.5) * 1.2;
        layers.push(layer(CloudShape::STRATOCUMULUS, cover, 1000.0, 1700.0, 1.0));
        layers.push(layer(CloudShape::ALTOCUMULUS, 0.3, 3600.0, 4000.0, 1.0));
    } else if overcast <= 1.0 {
        let cover = 0.95 + (sky - 0.9) * 0.5;
        layers.push(layer(CloudShape::STRATOCUMULUS, cover, 700.0, 1500.0, 1.0));
        layers.push(layer(CloudShape::ALTOSTRATUS, 0.6, 3500.0, 5000.0, 1.0));
    } else {
        let falling = overcast - 1.0;
        let base = 600.0 - 300.0 * falling;
        layers.push(layer(
            CloudShape::NIMBOSTRATUS,
            1.0,
            base,
            3500.0,
            1.0 + 0.5 * falling,
        ));
        if falling > 0.6 {
            let cover = 0.3 * (falling - 0.6) / 0.4;
            layers.push(layer(CloudShape::CUMULONIMBUS, cover, 600.0, 9000.0, 1.0));
        }
    }
    layers
}

/// Where the clouds are, for the shaders.
#[derive(Clone, Copy, Debug)]
pub(super) struct Sky {
    /// Place of the camera in the world.
    pub camera: DVec3,
    /// The way the wind blows at the clouds, of length 1.
    pub wind: Vec2,
    /// How far it has carried them.
    pub carried: DVec2,
    pub seed: u32,
    pub time: f64,
}

/// The share of the sky the areas of the clouds take for a cover: heaps leave gaps in their areas, so these are larger.
fn area(cover: f32, shape: &CloudShape) -> f32 {
    let heaps = if shape.flat {
        0.0
    } else {
        (shape.erosion * 2.5).min(1.0)
    };
    cover.powf(1.0 - 0.45 * heaps)
}

/// Single clouds in a tile of the shape, and areas in a tile of the cover.
const CELLS: f64 = 4.0;

/// The layers which are to be drawn, and the share of the sun they let through on average.
pub(super) fn fill(layers: &[CloudLayer], sky: &Sky) -> (Vec<LayerData>, f32) {
    let mut through = 1.0;
    let mut filled = Vec::new();
    for (index, layer) in layers.iter().enumerate() {
        let cover = number(layer.cover, 0.0, 0.0, 1.0);
        let density = number(layer.density, 1.0, 0.0, 100.0);
        if cover <= 0.0 || density <= 0.0 || filled.len() == MOST_LAYERS {
            continue;
        }
        let shape = layer.shape.checked();
        let base = number(layer.base, 1000.0, -1000.0, 20_000.0);
        let top = number(layer.top, base + 1000.0, base + 10.0, 30_000.0);
        let deep = top - base;
        let tile = f64::from(shape.cell) * CELLS;
        let cover_tile = f64::from(shape.spread) * CELLS;
        // the higher, the faster the wind carries them
        let place =
            DVec2::new(sky.camera.x, sky.camera.z) - sky.carried * (1.0 + f64::from(base.max(0.0)) / 8000.0);
        let wind = sky.wind.as_dvec2();
        let along = place.dot(wind);
        let drawn_out = place - wind * along + wind * (along / f64::from(shape.stretch));
        let within = |tile: f64| [drawn_out.x.rem_euclid(tile), drawn_out.y.rem_euclid(tile)];
        // the clouds change their shapes slowly, and the seed moves the layers apart in the noise
        let turn =
            (f64::from(sky.seed) * 0.618_033_988_7 + index as f64 * 0.37 + sky.time * 2e-5).rem_euclid(1.0);
        let (a, b) = (within(tile), within(cover_tile));
        filled.push(LayerData {
            heights: Vec4::new(base, top, (deep * 0.07).min(100.0), (deep * 0.15).min(400.0)),
            shape: Vec4::new(
                area(cover, &shape),
                shape.extinction * density,
                (1.0 / tile) as f32,
                shape.erosion,
            ),
            profile: Vec4::new(shape.bottom, shape.fall, shape.variation, shape.anvil),
            place: Vec4::new(
                a[0] as f32,
                a[1] as f32,
                (1.0 / cover_tile) as f32,
                shape.stretch,
            ),
            more: Vec4::new(
                f32::from(u8::from(shape.flat)),
                turn as f32,
                b[0] as f32,
                b[1] as f32,
            ),
        });
        through *= 1.0 - (cover * shape.opacity * density.min(1.5)).min(1.0);
    }
    (filled, through)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sky(camera: DVec3, carried: DVec2) -> Sky {
        Sky {
            camera,
            wind: Vec2::X,
            carried,
            seed: 3,
            time: 0.0,
        }
    }

    #[test]
    fn the_sky_closes_up_with_the_number() {
        let count = |overcast| layers_of(overcast).len();
        assert_eq!(
            [0.0, 0.7, 1.0, 1.4, 7.0, f32::NAN].map(count),
            [2, 3, 2, 1, 2, 2]
        );
        let through = |overcast| fill(&layers_of(overcast), &sky(DVec3::ZERO, DVec2::ZERO)).1;
        assert!(through(0.0) > 0.9);
        assert!((0.3..0.7).contains(&through(0.5)), "{}", through(0.5));
        assert!(through(1.0) < 0.2);
        assert_eq!(through(1.5), 0.0);
    }

    #[test]
    fn the_wind_carries_the_clouds_and_the_camera_goes_the_other_way() {
        let layers = [CloudLayer {
            cover: 0.5,
            base: 0.0,
            top: 1000.0,
            density: 1.0,
            shape: CloudShape::CUMULUS,
        }];
        let place = |camera, carried| fill(&layers, &sky(camera, carried)).0[0].place;
        let still = place(DVec3::new(500.0, 0.0, 700.0), DVec2::ZERO);
        assert_eq!((still.x, still.y), (500.0, 700.0));
        let both = place(DVec3::new(600.0, 5.0, 700.0), DVec2::new(100.0, 0.0));
        assert_eq!(still, both, "the camera flies with the clouds");
        // a tile farther on it is the same, also far away, where an f32 would be coarse
        let tile = 4.0 * 1400.0;
        let far = place(DVec3::new(500.0 + 20.0 * tile, 0.0, 700.0), DVec2::ZERO);
        assert!((far - still).abs().max_element() < 0.01, "{far}");
    }

    #[test]
    fn nonsense_makes_no_clouds_or_sound_ones() {
        let nonsense = CloudLayer {
            cover: f32::NAN,
            base: f32::NAN,
            top: f32::NEG_INFINITY,
            density: f32::NAN,
            shape: CloudShape {
                cell: 0.0,
                stretch: f32::NAN,
                ..CloudShape::CUMULUS
            },
        };
        let at = sky(DVec3::ZERO, DVec2::ZERO);
        assert!(fill(&[nonsense], &at).0.is_empty());
        let covered = CloudLayer {
            cover: 2.0,
            ..nonsense
        };
        let (layers, through) = fill(&[covered; 7], &at);
        assert_eq!(layers.len(), MOST_LAYERS);
        assert!(through.is_finite());
        for layer in layers {
            let all = [
                layer.heights,
                layer.shape,
                layer.profile,
                layer.place,
                layer.more,
            ];
            assert!(all.iter().all(|numbers| numbers.is_finite()), "{layer:?}");
            assert!(layer.heights.y > layer.heights.x);
        }
    }
}
