// SPDX-License-Identifier: MPL-2.0
//! What the characterisation tests of the original are made of: its generator of random numbers, its way to write a number and
//! its hash. With them the tests here draw the same thousands of inputs and compare the hash of all the results.

use crate::conditions::Conditions;

/// `std::mt19937`.
pub struct Mersenne {
    state: [u32; 624],
    next: usize,
}

impl Mersenne {
    pub fn new(seed: u32) -> Self {
        let mut state = [seed; 624];
        for i in 1..624 {
            let before = state[i - 1];
            state[i] = 1_812_433_253_u32
                .wrapping_mul(before ^ (before >> 30))
                .wrapping_add(i as u32);
        }
        Self { state, next: 624 }
    }

    pub fn draw(&mut self) -> u32 {
        if self.next == 624 {
            for i in 0..624 {
                let y = (self.state[i] & 0x8000_0000) | (self.state[(i + 1) % 624] & 0x7fff_ffff);
                let mix = if y & 1 == 0 { 0 } else { 0x9908_b0df };
                self.state[i] = self.state[(i + 397) % 624] ^ (y >> 1) ^ mix;
            }
            self.next = 0;
        }
        let mut y = self.state[self.next];
        self.next += 1;
        y ^= y >> 11;
        y ^= (y << 7) & 0x9d2c_5680;
        y ^= (y << 15) & 0xefc6_0000;
        y ^ (y >> 18)
    }

    /// 0 to `bound - 1`.
    pub fn pick(&mut self, bound: usize) -> usize {
        self.draw() as usize % bound
    }

    pub fn one<T: Copy>(&mut self, values: &[T]) -> T {
        values[self.pick(values.len())]
    }
}

pub const START: u64 = 14_695_981_039_346_656_037;

/// FNV-1a.
pub fn fnv(text: &str, hash: u64) -> u64 {
    text.bytes().fold(hash, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(1_099_511_628_211)
    })
}

/// `{:.4g}`.
pub fn number(value: f32) -> String {
    let value = f64::from(value);
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    if !value.is_finite() {
        return format!("{value}").to_lowercase();
    }
    let scientific = format!("{value:.3e}");
    let (digits, exponent) = scientific.split_once('e').unwrap();
    let exponent: i32 = exponent.parse().unwrap();
    let strip = |text: &str| match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => text.to_owned(),
    };
    if (-4..4).contains(&exponent) {
        strip(&format!("{value:.*}", (3 - exponent) as usize))
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", strip(digits), exponent.abs())
    }
}

pub fn maybe(value: Option<f32>) -> String {
    value.map_or_else(|| "-".to_owned(), number)
}

/// The conditions as the tests of the original write them, without the snow, the seed and the place.
pub fn describe_sky(weather: &Conditions) -> String {
    let mut out = String::new();
    for l in &weather.clouds {
        let numbers = [l.coverage, l.base, l.top, l.density].map(number).join(" ");
        out += &format!("cloud {} {numbers}\n", l.genus as u8);
    }
    let fog = [
        weather.groundfog_thickness,
        weather.groundfog_visibility,
        weather.fog_noise,
    ]
    .map(number);
    out += &format!(
        "visibility {} haze {} fog {}\n",
        number(weather.visibility),
        number(weather.haze_height),
        fog.join(" ")
    );
    out += &format!(
        "precipitation {} {}\n",
        weather.precipitation as u8,
        number(weather.precipitation_intensity)
    );
    out += &format!(
        "cloudwind {} {}\n",
        number(weather.cloud_wind_direction),
        number(weather.cloud_wind_speed)
    );
    let wind = [weather.wind.direction, weather.wind.speed, weather.wind.gust]
        .map(number)
        .join(" ");
    out += &format!("wind {} {wind}\n", u8::from(weather.wind.described));
    let air = [
        weather.temperature,
        weather.temperature_min,
        weather.temperature_max,
    ]
    .map(maybe)
    .join(" ");
    out + &format!("temperature {air} dew {}\n", maybe(weather.dew_point))
}

/// All of the conditions.
pub fn describe(weather: &Conditions) -> String {
    let snow = &weather.snow;
    let place = weather.place.map_or("-".to_owned(), |p| {
        format!("{} {}", number(p.latitude), number(p.longitude))
    });
    describe_sky(weather)
        + &format!(
            "snow {} {} seed {}\nlocation {place}\n",
            maybe(snow.depth),
            [snow.drift, snow.fresh, snow.tracks].map(number).join(" "),
            weather.seed
        )
}

#[test]
fn the_tools_are_those_of_the_standard_library() {
    let mut generator = Mersenne::new(5489);
    let last = (0..10_000).map(|_| generator.draw()).last();
    // the value the C++ standard asks for
    assert_eq!(last, Some(4_123_659_995));
    let written = [0.1, 1234.5, 12345.0, 100_000.0, 0.000_012_3, -3.0, 0.5, 9999.6].map(number);
    assert_eq!(
        written,
        [
            "0.1",
            "1234",
            "1.234e+04",
            "1e+05",
            "1.23e-05",
            "-3",
            "0.5",
            "1e+04"
        ]
    );
}
