// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): rendering/common/exposure.cpp (cab_daylight, exposure_range),
// rendering/common/weatherstate.cpp (the compensation of the weather)
//! How the eye takes the light, and what of the light of lamps and of the sky is drawn as the original has it.

/// What is drawn of it. All of it can be switched off by itself.
#[derive(Clone, Debug, PartialEq)]
pub struct LookSettings {
    /// The eye of who sits in a cab by day takes to its light: the exposure may go higher there.
    pub cab_eye: bool,
    /// A covered sky and rain leave the picture darker: the exposure makes up for less of the light they take.
    pub weather_exposure: bool,
    /// The headlights of trains light what is ahead by the picture of their beams
    /// ([`LampShape::Headlights`](crate::frame::LampShape::Headlights)), and not as plain cones. The application looks at it.
    pub headlight_picture: bool,
    /// The sky is that of half past ten in the morning whatever the clock says. The application looks at it.
    pub fixed_daylight: bool,
    /// Things whose radius is smaller than this many texels of a map of the sun cast no shadow into it, 0 to 16. 0: as the map itself allows.
    pub small_casters: f32,
}

impl Default for LookSettings {
    fn default() -> Self {
        Self {
            cab_eye: true,
            weather_exposure: true,
            headlight_picture: true,
            fixed_daylight: false,
            small_casters: 0.0,
        }
    }
}

/// The least exposure and the most, in steps of twice the light.
const LEAST: f32 = -1.0;
const MOST: f32 = 0.5;
/// The most in a cab by day.
const MOST_IN_CAB: f32 = 2.0;
/// Steps the exposure is taken back by when the sky is covered, and the same once more when it rains hard.
const COVERED: f32 = 0.6;

impl LookSettings {
    /// With each number in the range the renderer takes.
    pub(crate) fn checked(self) -> Self {
        let small_casters = if self.small_casters.is_finite() {
            self.small_casters.clamp(0.0, 16.0)
        } else {
            0.0
        };
        Self {
            small_casters,
            ..self
        }
    }

    /// The range of the exposure. `daylight`: how bright it is around the cab the player sits in, nothing outside of one.
    pub(crate) fn range(&self, daylight: Option<f32>) -> (f32, f32) {
        let share = daylight.filter(|_| self.cab_eye).unwrap_or(0.0).clamp(0.0, 1.0);
        (LEAST, MOST + (MOST_IN_CAB - MOST) * share)
    }

    /// What the exposure is corrected by for the weather, in steps.
    pub(crate) fn correction(&self, overcast: f32) -> f32 {
        if !self.weather_exposure || !overcast.is_finite() {
            return 0.0;
        }
        -COVERED * (overcast.clamp(0.0, 1.0) + (overcast - 1.0).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_eye_opens_wider_in_a_cab_by_day_and_only_there() {
        let look = LookSettings::default();
        assert_eq!(look.range(None), (-1.0, 0.5));
        assert_eq!(look.range(Some(1.3)), (-1.0, 2.0));
        // in a tunnel and at night it is dark in the cab, and stays so
        assert!(look.range(Some(0.1)).1 < 0.7);
        let off = LookSettings {
            cab_eye: false,
            ..look
        };
        assert_eq!(off.range(Some(1.3)), (-1.0, 0.5));
    }

    #[test]
    fn bad_weather_leaves_the_picture_darker() {
        let look = LookSettings::default();
        assert_eq!(look.correction(0.0), 0.0);
        assert!((look.correction(1.0) + 0.6).abs() < 1e-6);
        assert!((look.correction(1.5) + 0.9).abs() < 1e-6);
        assert!((look.correction(7.0) + 1.2).abs() < 1e-6);
        assert_eq!(look.correction(f32::NAN), 0.0);
        let off = LookSettings {
            weather_exposure: false,
            ..look
        };
        assert_eq!(off.correction(1.5), 0.0);
    }
}
