// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/climate.cpp
//! One day of a kind of weather, put together.

use super::{Kind, MONTH_DAYS, Month, Station, WindRose, month_index};
use crate::clouds::{CloudLayer, Genus};
use crate::conditions::{Conditions, Precipitation};
use crate::num::{clamp, max, min, unit};
use crate::psychrometry;

/// A number 0..1 made of a seed and the place of the number in the weather.
fn hashed(seed: u32, salt: u32) -> f32 {
    let mut value = seed
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(salt.wrapping_mul(0x85EB_CA6B))
        .wrapping_add(0x27D4_EB2F);
    value ^= value >> 15;
    value = value.wrapping_mul(0x2C1B_3C6D);
    value ^= value >> 12;
    value = value.wrapping_mul(0x297A_2D39);
    value ^= value >> 15;
    (value & 0x00FF_FFFF) as f32 / 0x0100_0000 as f32
}

/// Where the wind blows from \[degrees\], drawn from a rose.
fn rose_direction(rose: &WindRose, random: f32, jitter: f32) -> f32 {
    let mut total = 0.0;
    for share in rose {
        total += max(*share, 0.0);
    }
    let mut sector = 6; // from the west, when the rose is empty
    if total > 0.0 {
        let mut left = random * total;
        for (index, share) in (0_u8..).zip(rose) {
            left -= max(*share, 0.0);
            if left <= 0.0 {
                sector = index;
                break;
            }
        }
    }
    let direction = f32::from(sector) * 45.0 + (jitter - 0.5) * 40.0;
    (direction + 360.0) % 360.0
}

/// The weather being put together.
struct Draft {
    temperature_min: f32,
    temperature_max: f32,
    /// 0..1 at the mean temperature of the day.
    humidity: f32,
    wind_speed: f32,
    /// Of the mean speed.
    gusts: f32,
    /// Where from, when the kind of weather tells it.
    wind_direction: Option<f32>,
    /// The snow lies whenever the month has any to speak of.
    snow_likely: bool,
    /// Of the deepest snow of the month.
    snow_share: f32,
    snow_drift: f32,
    snow_fresh: f32,
    weather: Conditions,
}

impl Draft {
    /// The temperatures of the day squeezed towards their mean under a thick sky, a share of the range left.
    fn squeeze(&mut self, share: f32) {
        let mean = 0.5 * (self.temperature_min + self.temperature_max);
        self.temperature_min = mean + (self.temperature_min - mean) * share;
        self.temperature_max = mean + (self.temperature_max - mean) * share;
    }

    fn shift(&mut self, minimum: f32, maximum: f32) {
        self.temperature_min += minimum;
        self.temperature_max += maximum;
    }

    fn cloud(&mut self, genus: Genus, coverage: f32, base: f32, top: f32) {
        self.thin_cloud(genus, coverage, base, top, 1.0);
    }

    fn thin_cloud(&mut self, genus: Genus, coverage: f32, base: f32, top: f32, density: f32) {
        self.weather.clouds.push(CloudLayer {
            genus,
            coverage: unit(coverage),
            base,
            top,
            density,
        });
    }

    fn falls(&mut self, kind: Precipitation, intensity: f32) {
        self.weather.precipitation = kind;
        self.weather.precipitation_intensity = intensity;
    }

    /// The clouds, the visibility, what falls and how the kind of weather changes the temperatures, the moisture and the
    /// wind.
    fn shape(&mut self, month: &Month, kind: Kind) {
        let warm = month.temperature() > 8.0;
        let cold = month.temperature() < 1.5;
        match kind {
            Kind::Typical => self.typical(month, warm),
            Kind::Fair => self.fair(warm),
            Kind::Overcast => self.overcast(),
            Kind::Precipitation => self.precipitation(cold),
            Kind::Showers => self.showers(),
            Kind::Storm => self.storm(),
            Kind::Fog => self.fog(),
            Kind::Frost => self.frost(),
            Kind::Thaw => self.thaw(),
            Kind::Blizzard => self.blizzard(),
            Kind::Gale => self.gale(),
            Kind::Heat => self.heat(),
        }
    }

    fn typical(&mut self, month: &Month, warm: bool) {
        let cover = unit(month.cloudiness / 8.0);
        self.weather.visibility = if warm { 20000.0 } else { 10000.0 };
        if warm {
            self.cloud(Genus::Cumulus, cover * 0.8, 1200.0, 2400.0);
        } else {
            self.cloud(Genus::Stratocumulus, cover, 600.0, 1300.0);
        }
        self.thin_cloud(Genus::Cirrus, 0.25, 8500.0, 9200.0, 0.7);
    }

    fn fair(&mut self, warm: bool) {
        let (minimum, maximum) = if warm { (-1.0, 2.5) } else { (-3.0, 0.5) };
        self.shift(minimum, maximum);
        self.humidity -= 0.10;
        self.wind_speed *= 0.7;
        self.weather.visibility = 30000.0;
        if warm {
            self.cloud(Genus::Cumulus, 0.15, 1400.0, 2400.0);
        }
        self.thin_cloud(Genus::Cirrus, 0.2, 8500.0, 9200.0, 0.7);
    }

    fn overcast(&mut self) {
        self.squeeze(0.45);
        self.humidity += 0.08;
        self.weather.visibility = 9000.0;
        self.cloud(Genus::Stratocumulus, 1.0, 500.0, 1100.0);
    }

    fn precipitation(&mut self, cold: bool) {
        self.squeeze(0.35);
        self.humidity = 0.93;
        self.wind_speed *= 1.2;
        self.weather.visibility = if cold { 3500.0 } else { 6000.0 };
        self.falls(Precipitation::Automatic, 0.45);
        self.cloud(Genus::Nimbostratus, 1.0, 350.0, 2800.0);
        self.snow_fresh = 0.9;
        self.snow_likely = cold;
    }

    fn showers(&mut self) {
        self.humidity += 0.05;
        self.wind_speed *= 1.35;
        self.gusts = 1.9;
        self.weather.visibility = 15000.0;
        self.falls(Precipitation::Automatic, 0.5);
        self.cloud(Genus::Cumulus, 0.5, 900.0, 2200.0);
        self.cloud(Genus::ToweringCumulus, 0.3, 900.0, 4500.0);
    }

    fn storm(&mut self) {
        self.shift(1.0, 2.0);
        self.humidity = 0.85;
        self.wind_speed *= 1.5;
        self.gusts = 2.6;
        self.weather.visibility = 4000.0;
        self.falls(Precipitation::Rain, 0.9);
        self.cloud(Genus::Cumulonimbus, 0.75, 800.0, 10500.0);
        self.cloud(Genus::Stratocumulus, 0.6, 600.0, 1200.0);
    }

    fn fog(&mut self) {
        self.temperature_max = self.temperature_min + 3.0;
        self.humidity = 1.0;
        self.wind_speed = 1.0;
        self.gusts = 1.2;
        self.weather.visibility = 1500.0;
        self.weather.groundfog_thickness = 90.0;
        self.weather.groundfog_visibility = 200.0;
        self.weather.fog_noise = 0.35;
        self.cloud(Genus::Stratus, 0.9, 150.0, 400.0);
    }

    fn frost(&mut self) {
        self.shift(-8.0, -5.0);
        self.humidity = 0.75;
        self.wind_speed = 2.0;
        self.wind_direction = Some(80.0); // the continental air comes from the east
        self.snow_likely = true;
        self.snow_share = 1.0;
        self.snow_fresh = 0.5;
        self.weather.visibility = 25000.0;
        self.thin_cloud(Genus::Cirrus, 0.1, 8500.0, 9200.0, 0.6);
    }

    fn thaw(&mut self) {
        self.temperature_min = max(self.temperature_min + 4.0, 1.0);
        self.temperature_max = max(self.temperature_max + 4.0, 5.0);
        self.humidity = 0.95;
        self.wind_speed = max(self.wind_speed * 1.4, 6.0);
        self.wind_direction = Some(230.0); // mild air from the Atlantic
        self.snow_likely = true;
        self.snow_share = 0.6;
        self.snow_fresh = 0.0;
        self.weather.visibility = 5000.0;
        self.falls(Precipitation::Rain, 0.2);
        self.cloud(Genus::Nimbostratus, 1.0, 250.0, 2000.0);
    }

    fn blizzard(&mut self) {
        self.temperature_min = min(self.temperature_min, -6.0);
        self.temperature_max = min(self.temperature_max, -2.0);
        self.humidity = 0.9;
        self.wind_speed = 12.0;
        self.gusts = 1.7;
        self.snow_likely = true;
        self.snow_share = 1.5;
        self.snow_drift = 0.8;
        self.snow_fresh = 1.0;
        self.weather.visibility = 600.0;
        self.falls(Precipitation::Snow, 0.85);
        self.cloud(Genus::Nimbostratus, 1.0, 200.0, 3000.0);
    }

    fn gale(&mut self) {
        self.squeeze(0.6);
        self.wind_speed = 14.0;
        self.gusts = 1.75;
        self.wind_direction = Some(280.0);
        self.snow_drift = 0.7;
        self.weather.visibility = 12000.0;
        self.falls(Precipitation::Automatic, 0.25);
        self.cloud(Genus::Stratocumulus, 0.8, 600.0, 1500.0);
        self.cloud(Genus::Altostratus, 0.6, 3000.0, 4200.0);
    }

    fn heat(&mut self) {
        self.shift(4.0, 7.0);
        self.humidity = 0.45;
        self.wind_speed = 2.0;
        self.wind_direction = Some(150.0);
        self.weather.visibility = 20000.0;
        self.cloud(Genus::Cumulus, 0.1, 1800.0, 2600.0);
    }
}

/// The weather of a kind in a month (1..=12) at a station. `seed` makes one day of that kind out of many: the direction of
/// the wind, how much colder or warmer than the average it is, whether the snow lies.
pub fn make(station: &Station, month: u8, kind: Kind, seed: u32) -> Conditions {
    let index = month_index(month);
    let month = &station.months[index];
    // the numbers of the day, other ones in another month
    let day = seed.wrapping_add((index as u32).wrapping_mul(7919));
    // a day a little colder or warmer than the average of the month
    let anomaly = (hashed(day, 1) - 0.5) * 3.0;
    let mut draft = Draft {
        temperature_min: month.temperature_min + anomaly,
        temperature_max: month.temperature_max + anomaly,
        humidity: month.humidity / 100.0,
        wind_speed: month.wind_speed * (0.8 + 0.4 * hashed(day, 2)),
        gusts: 1.5,
        wind_direction: None,
        snow_likely: false,
        snow_share: 0.6,
        snow_drift: 0.3,
        snow_fresh: 0.3,
        weather: Conditions {
            seed,
            precipitation: Precipitation::None,
            ..Conditions::default()
        },
    };
    draft.shape(month, kind);

    let lowest = draft.temperature_min;
    let highest = max(draft.temperature_max, draft.temperature_min + 0.5);
    let mean = 0.5 * (lowest + highest);
    let mut weather = std::mem::take(&mut draft.weather);
    weather.temperature_min = Some(lowest);
    weather.temperature_max = Some(highest);
    weather.temperature = Some(mean);
    weather.dew_point = Some(psychrometry::dew_point(mean, clamp(draft.humidity, 0.2, 1.0)));

    let direction = match draft.wind_direction {
        Some(direction) => (direction + (hashed(day, 3) - 0.5) * 40.0 + 360.0) % 360.0,
        None => {
            // winter from December to February, spring, summer, autumn
            let rose = &station.roses[(index + 1) % 12 / 3];
            rose_direction(rose, hashed(day, 4), hashed(day, 5))
        }
    };
    // the clouds go with the same wind, faster
    weather.describe_wind(direction, draft.wind_speed, draft.wind_speed * draft.gusts);

    // the snow lying: as often as the month has it, always in the weather which comes with it, never in a warm one
    let often = unit(month.snow_days / MONTH_DAYS[index]);
    let lying = mean < 4.0
        && month.snow_days >= 1.0
        && ((draft.snow_likely && often > 0.08) || hashed(day, 6) < often);
    let blizzard = kind == Kind::Blizzard;
    if lying || blizzard {
        let deepest = max(month.snow_depth, if blizzard { 15.0 } else { 2.0 }) / 100.0;
        weather.snow.depth = Some(deepest * draft.snow_share * (0.6 + 0.6 * hashed(day, 7)));
        weather.snow.drift = draft.snow_drift;
        weather.snow.fresh = draft.snow_fresh;
    } else {
        weather.snow.depth = Some(0.0);
    }
    weather
}
