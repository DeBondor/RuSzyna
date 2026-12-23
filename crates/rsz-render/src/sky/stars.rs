// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/starcatalog.cpp,
// rendering/common/weatherstate.cpp
//! The stars of the night sky: the Yale Bright Star Catalogue, 5th revised edition (Hoffleit and Warren, 1991).

use bytemuck::{Pod, Zeroable};
use glam::Vec3;

use super::luminance;

/// The catalogue: right ascension and declination in hundredths of a degree, magnitude in hundredths, colour temperature
/// in tens of kelvins, each in 16 bits, little endian.
static CATALOGUE: &[u8] = include_bytes!("stars.bin");
/// The dimmest star drawn: what an eye sees far from a town.
const FAINTEST: f32 = 6.5;

/// A star as the shader takes it.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct StarVertex {
    /// Direction in the equatorial frame, then the visual magnitude.
    pub direction_magnitude: [f32; 4],
    /// Colour of luminance 1, then a phase of the twinkling.
    pub colour_phase: [f32; 4],
}

/// The stars, the brightest first: a low level of quality draws only the beginning.
pub fn stars() -> Vec<StarVertex> {
    let mut stars: Vec<_> = CATALOGUE
        .as_chunks::<8>()
        .0
        .iter()
        .enumerate()
        .filter_map(|(index, record)| {
            let word = |at: usize| [record[at], record[at + 1]];
            let ascension = (f32::from(u16::from_le_bytes(word(0))) * 0.01).to_radians();
            let declination = (f32::from(i16::from_le_bytes(word(2))) * 0.01).to_radians();
            let magnitude = f32::from(i16::from_le_bytes(word(4))) * 0.01;
            let colour = colour(f32::from(u16::from_le_bytes(word(6))) * 10.0);
            let (sin_a, cos_a) = ascension.sin_cos();
            let (sin_d, cos_d) = declination.sin_cos();
            // a phase which does not repeat from star to star
            let phase = (index as f32 * 0.618_034).fract();
            (magnitude <= FAINTEST).then_some(StarVertex {
                direction_magnitude: [cos_d * cos_a, cos_d * sin_a, sin_d, magnitude],
                colour_phase: [colour.x, colour.y, colour.z, phase],
            })
        })
        .collect();
    stars.sort_by(|a, b| a.direction_magnitude[3].total_cmp(&b.direction_magnitude[3]));
    stars
}

/// Colour of a glowing body of the given temperature, linear, of luminance 1, half way to white: a dark adapted eye sees
/// little colour.
pub fn colour(kelvin: f32) -> Vec3 {
    let t = kelvin.clamp(1500.0, 40000.0) / 100.0;
    let red = if t <= 66.0 {
        255.0
    } else {
        329.698_73 * (t - 60.0).powf(-0.133_204_76)
    };
    let green = if t <= 66.0 {
        99.470_8 * t.ln() - 161.119_57
    } else {
        288.122_17 * (t - 60.0).powf(-0.075_514_85)
    };
    let blue = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.517_73 * (t - 10.0).ln() - 305.044_8
    };
    let colour = (Vec3::new(red, green, blue) / 255.0)
        .clamp(Vec3::ZERO, Vec3::ONE)
        .powf(2.2);
    (colour / luminance(colour).max(1e-3)).lerp(Vec3::ONE, 0.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_catalogue_holds_the_sky() {
        let stars = stars();
        assert!(stars.len() > 8000, "{}", stars.len());
        // Sirius: 6h45m, -16.72 degrees, magnitude -1.46
        let sirius = stars[0];
        assert!((sirius.direction_magnitude[3] + 1.46).abs() < 0.001);
        let direction = Vec3::from_slice(&sirius.direction_magnitude);
        assert!((direction.z.asin().to_degrees() + 16.72).abs() < 0.05);
        assert!((direction.y.atan2(direction.x).to_degrees() - 101.29).abs() < 0.05);
        // the polar star is within a degree of the pole
        assert!(
            stars
                .iter()
                .take(100)
                .any(|star| star.direction_magnitude[2] > 0.9998)
        );
    }

    #[test]
    fn cool_stars_are_red_and_hot_ones_blue() {
        let (cool, hot) = (colour(3000.0), colour(20000.0));
        assert!(cool.x > cool.z * 1.5, "{cool}");
        assert!(hot.z > hot.x, "{hot}");
        assert!((luminance(cool) - 1.0).abs() < 0.01);
    }
}
