// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/psychrometry.h
//! The moisture of the air and what follows from it: the humidity from the temperature and the dew point and back, the
//! wet-bulb temperature, which tells what falls, and the temperature through the day between its minimum and maximum.

use serde::{Deserialize, Serialize};

use crate::num::{atan, clamp, cos, exp, ln, min, pow};

/// The pressure of the saturated vapour over water \[hPa\] at a temperature \[degrees C\] (Magnus; Alduchov and Eskridge
/// 1996).
pub fn saturation_pressure(temperature: f32) -> f32 {
    6.1094 * exp(17.625 * temperature / (temperature + 243.04))
}

/// The relative humidity, 0..1, of air at a temperature with a dew point \[degrees C\].
pub fn relative_humidity(temperature: f32, dew_point: f32) -> f32 {
    clamp(
        saturation_pressure(min(dew_point, temperature)) / saturation_pressure(temperature),
        0.0,
        1.0,
    )
}

/// The dew point \[degrees C\] of air at a temperature with a relative humidity, 0..1.
pub fn dew_point(temperature: f32, humidity: f32) -> f32 {
    let gamma = ln(clamp(humidity, 0.01, 1.0)) + 17.625 * temperature / (temperature + 243.04);
    243.04 * gamma / (17.625 - gamma)
}

/// The wet-bulb temperature \[degrees C\] of air at a temperature with a relative humidity, 0..1 (Stull 2011, good to
/// about 0.3 degrees between 5% and 99% and from -20 to 50 degrees); the temperature itself in saturated air.
pub fn wet_bulb(temperature: f32, humidity: f32) -> f32 {
    let percent = clamp(humidity, 0.05, 1.0) * 100.0;
    if percent >= 99.0 {
        return temperature;
    }
    let result = temperature * atan(0.151_977 * (percent + 8.313_659).sqrt()) + atan(temperature + percent)
        - atan(percent - 1.676_331)
        + 0.003_918_38 * pow(percent, 1.5) * atan(0.023_101 * percent)
        - 4.686_035;
    min(result, temperature)
}

/// The air temperature at an hour of the local day (0..24) between the minimum of the day, about sunrise, and its maximum in
/// the afternoon: half a cosine up over the ten hours from 5 to 15, half a cosine down over the other fourteen.
pub fn diurnal_temperature(minimum: f32, maximum: f32, hour: f32) -> f32 {
    const COLDEST: f32 = 5.0;
    const WARMEST: f32 = 15.0;
    const PI: f32 = std::f32::consts::PI;
    let mut hour = hour % 24.0;
    if hour < 0.0 {
        hour += 24.0;
    }
    let warmth = if (COLDEST..=WARMEST).contains(&hour) {
        0.5 - 0.5 * cos(PI * (hour - COLDEST) / (WARMEST - COLDEST))
    } else {
        let since = if hour > WARMEST {
            hour - WARMEST
        } else {
            hour + 24.0 - WARMEST
        };
        0.5 + 0.5 * cos(PI * since / (24.0 - WARMEST + COLDEST))
    };
    minimum + (maximum - minimum) * warmth
}

/// What falls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Falling {
    /// Nothing.
    #[default]
    Nothing,
    /// Rain.
    Rain,
    /// Rain on a frozen ground and frozen wires: glaze.
    FreezingRain,
    /// Snow which melts as it falls, sticky and heavy.
    WetSnow,
    /// Snow.
    Snow,
}

impl Falling {
    /// Whether it is a kind of snow.
    pub fn is_snow(self) -> bool {
        matches!(self, Falling::Snow | Falling::WetSnow)
    }
}

/// What falls when something does, by the temperature of the air and, where the moisture of the air is known, its wet-bulb
/// temperature \[degrees C\].
///
/// Snow reaches the ground in dry air a few degrees above zero, since it cools as it evaporates, and turns to rain just
/// above zero in saturated air: it is snow up to a wet-bulb temperature of 1 degree (without the moisture: an air temperature
/// of 1 degree), wet above zero. `rain` is whether a description says rain (true) or snow (false) whatever the temperature.
pub fn falling_kind(temperature: f32, wet_bulb: Option<f32>, rain: Option<bool>) -> Falling {
    let reference = wet_bulb.unwrap_or(temperature);
    let snow = if reference > 0.0 {
        Falling::WetSnow
    } else {
        Falling::Snow
    };
    match rain {
        Some(true) if temperature <= 0.0 => Falling::FreezingRain,
        Some(true) => Falling::Rain,
        Some(false) => snow,
        None if reference > 1.0 => Falling::Rain,
        None => snow,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::num::testing::{approx, approx_eps};

    #[test]
    fn the_moisture_goes_there_and_back() {
        approx_eps(saturation_pressure(20.0).into(), 23.33, 0.005);
        approx(relative_humidity(10.0, 10.0), 1.0);
        // a dew point above the temperature is saturated air
        approx(relative_humidity(10.0, 14.0), 1.0);
        for temperature in [-20.0_f32, -5.0, 0.0, 12.0, 30.0] {
            for humidity in [0.2_f32, 0.55, 0.9] {
                let back = relative_humidity(temperature, dew_point(temperature, humidity));
                approx_eps(back.into(), humidity.into(), 1e-4);
            }
        }
    }

    #[test]
    fn the_wet_bulb_is_the_one_of_the_paper() {
        // the example of Stull (2011): 20 degrees, 50%
        approx_eps(wet_bulb(20.0, 0.5).into(), 13.7, 0.005);
        approx(wet_bulb(3.0, 1.0), 3.0);
        assert!(wet_bulb(3.0, 0.5) < 0.0);
    }

    #[test]
    fn the_day_goes_from_its_lowest_to_its_highest() {
        approx(diurnal_temperature(2.0, 12.0, 5.0), 2.0);
        approx(diurnal_temperature(2.0, 12.0, 15.0), 12.0);
        approx(diurnal_temperature(2.0, 12.0, 10.0), 7.0);
        approx(diurnal_temperature(2.0, 12.0, 22.0), 7.0);
        approx(
            diurnal_temperature(2.0, 12.0, 24.0),
            diurnal_temperature(2.0, 12.0, 0.0).into(),
        );
        approx(diurnal_temperature(2.0, 12.0, -2.0), 7.0);
    }

    #[test]
    fn what_falls_goes_by_the_wet_bulb() {
        assert_eq!(falling_kind(0.5, None, None), Falling::WetSnow);
        assert_eq!(falling_kind(1.5, None, None), Falling::Rain);
        assert_eq!(falling_kind(-0.5, None, None), Falling::Snow);
        // dry air a few degrees above zero lets the snow through
        assert_eq!(falling_kind(3.0, Some(-0.4), None), Falling::Snow);
        assert_eq!(falling_kind(-2.0, None, Some(true)), Falling::FreezingRain);
        assert_eq!(falling_kind(5.0, None, Some(false)), Falling::WetSnow);
        assert!(Falling::WetSnow.is_snow() && !Falling::FreezingRain.is_snow());
    }
}
