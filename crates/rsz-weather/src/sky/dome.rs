// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/skydome.cpp, utilities/color.h
//! The mean colour of the sky, which the light level of the simulation is made with: the lamps of a scenery light up and the
//! drivers switch on their headlights by it, so it is part of the simulation although it comes from a way to draw the sky.
//!
//! The sky is that of A. J. Preetham, P. Shirley and B. Smits, "A Practical Analytic Model for Daylight" (1999), with the
//! corrections of the original, looked at in the points of a dome.

use std::f32::consts::PI;

use rsz_core::glam::Vec3;
use rsz_core::math;

use crate::num::{clamp, cos, exp, max, min, pow, sin, unit};

/// How many parts the dome has round the horizon.
const ROUND: u8 = 54;
/// And from the horizon to the zenith.
const UP: u8 = ROUND / 4;
/// How much of the colour is kept over the one of the model.
const SATURATION: f32 = 1.65;
/// How much the colour is pulled to the usual tone of the sky.
const TONE: f32 = 0.5;

/// The mean colours of the sky, red, green and blue as the original draws them; over 1 is bright.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Dome {
    /// Of all of it.
    pub mean: Vec3,
    /// Of a band above the horizon: the colour the distance fades into.
    pub horizon: Vec3,
}

/// What the luminance and the two colour components of the model go by: five coefficients of the turbidity each, and the
/// polynomial of the zenith.
const LUMINANCE: [[f32; 2]; 5] = [
    [0.17872, -1.66303],
    [-0.35540, 0.42750],
    [-0.02266, 5.32505],
    [0.12064, -2.57705],
    [-0.06696, 0.37027],
];
const X: [[f32; 2]; 5] = [
    [-0.01925, -0.25922],
    [-0.06651, 0.00081],
    [-0.00041, 0.21247],
    [-0.06409, -0.89887],
    [-0.00325, 0.04517],
];
const Y: [[f32; 2]; 5] = [
    [-0.01669, -0.26078],
    [-0.09495, 0.00921],
    [-0.00792, 0.21023],
    [-0.04405, -1.65369],
    [-0.01092, 0.05291],
];
const ZENITH_X: [[f32; 4]; 3] = [
    [0.00165, -0.00375, 0.00209, 0.0],
    [-0.02903, 0.06377, -0.03202, 0.00394],
    [0.11693, -0.21196, 0.06052, 0.25886],
];
const ZENITH_Y: [[f32; 4]; 3] = [
    [0.00275, -0.00610, 0.00317, 0.0],
    [-0.04214, 0.08970, -0.04153, 0.00516],
    [0.15346, -0.26756, 0.06670, 0.26688],
];

/// The turbidity of the sky under a cover of clouds.
pub(crate) fn turbidity(overcast: f32) -> f32 {
    match overcast {
        o if o <= 0.10 => 3.0,
        o if o <= 0.20 => 4.0,
        o if o <= 0.60 => 5.0,
        o if o <= 0.70 => 6.0,
        o if o <= 0.80 => 7.0,
        o if o <= 0.90 => 8.0,
        _ => 9.0,
    }
}

/// `std::lerp`.
pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    if (a <= 0.0 && b >= 0.0) || (a >= 0.0 && b <= 0.0) {
        return t * b + (1.0 - t) * a;
    }
    if t == 1.0 {
        return b;
    }
    let x = a + t * (b - a);
    if (t > 1.0) == (b > a) {
        max(b, x)
    } else {
        min(b, x)
    }
}

fn zenith(matrix: &[[f32; 4]; 3], theta: f32, turbidity: f32) -> f32 {
    let (theta2, theta3) = (theta * theta, theta * (theta * theta));
    let row = |r: &[f32; 4]| r[0] * theta3 + r[1] * theta2 + r[2] * theta + r[3];
    row(&matrix[0]) * turbidity * turbidity + row(&matrix[1]) * turbidity + row(&matrix[2])
}

/// The distribution of one of the values over the sky.
struct Perez {
    coefficients: [f32; 5],
    zenith: f32,
}

impl Perez {
    fn new(distribution: &[[f32; 2]; 5], turbidity: f32, theta_sun: f32, zenith: f32) -> Self {
        let c = distribution.map(|[slope, base]| slope * turbidity + base);
        let cosine = f64::from(cos(theta_sun));
        let round = f64::from(1.0 + c[2] * exp(c[3] * theta_sun)) + f64::from(c[4]) * (cosine * cosine);
        let value = (f64::from(1.0 + c[0] * exp(c[1])) * round) as f32;
        Self {
            coefficients: c,
            zenith: zenith / value,
        }
    }

    /// `gamma` is the angle to the sun, `slant` one over the cosine of the angle to the zenith.
    fn at(&self, slant: f32, gamma: f32, cos_gamma2: f32) -> f32 {
        let c = &self.coefficients;
        self.zenith * (1.0 + c[0] * exp(c[1] * slant)) * (1.0 + c[2] * exp(c[3] * gamma) + c[4] * cos_gamma2)
    }
}

/// Hue \[degrees\], saturation and value.
fn to_hsv(c: Vec3) -> Vec3 {
    let most = max(max(c.x, c.y), c.z);
    let delta = most - min(min(c.x, c.y), c.z);
    // a grey has no hue
    if f64::from(delta) < 0.00001 || most <= 0.0 {
        return Vec3::new(0.0, 0.0, most);
    }
    let sector = if c.x >= most {
        (c.y - c.z) / delta
    } else if c.y >= most {
        2.0 + (c.y - c.x) / delta // the original's slip: blue less red it should be
    } else {
        4.0 + (c.x - c.y) / delta
    };
    let hue = sector * 60.0;
    Vec3::new(if hue < 0.0 { hue + 360.0 } else { hue }, delta / most, most)
}

fn from_hsv(hsv: Vec3) -> Vec3 {
    let Vec3 {
        x: hue,
        y: saturation,
        z: value,
    } = hsv;
    if saturation <= 0.0 {
        return Vec3::splat(value);
    }
    let hue = if hue >= 360.0 { 0.0 } else { hue } / 60.0;
    let sector = hue as i32;
    let part = hue - sector as f32;
    let p = value * (1.0 - saturation);
    let q = value * (1.0 - saturation * part);
    let t = value * (1.0 - saturation * (1.0 - part));
    match sector {
        0 => Vec3::new(value, t, p),
        1 => Vec3::new(q, value, p),
        2 => Vec3::new(p, value, t),
        3 => Vec3::new(p, q, value),
        4 => Vec3::new(t, p, value),
        _ => Vec3::new(value, p, q),
    }
}

/// From XYZ to the primaries of sRGB.
fn to_rgb(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(
        x * 3.240479 + y * -1.53715 + z * -0.49853,
        x * -0.969256 + y * 1.875991 + z * 0.041556,
        x * 0.055648 + y * -0.204043 + z * 1.057311,
    )
}

/// The sky with the sun in it, ready to be asked for the colour of a direction.
struct Sky {
    sun: Vec3,
    /// The angle of the sun from the zenith \[radians\].
    theta_sun: f32,
    overcast: f32,
    /// The gamma of the twilight.
    gamma: f32,
    x: Perez,
    y: Perez,
    luminance: Perez,
}

impl Sky {
    fn colour(&self, vertex: Vec3) -> Vec3 {
        let vertex = vertex.normalize();
        let gamma = math::acos(f64::from(clamp(vertex.dot(self.sun), -1.0, 1.0))) as f32;
        // the model has nothing below the horizon
        let height = if vertex.y < 0.05 { 0.05 } else { vertex.y };
        let slant = 1.0 / height;
        let cos_gamma = f64::from(cos(gamma));
        let cos_gamma2 = (cos_gamma * cos_gamma) as f32;
        let x = self.x.at(slant, gamma, cos_gamma2);
        let y = self.y.at(slant, gamma, cos_gamma2);
        let clear = max(0.01, self.luminance.at(slant, gamma, cos_gamma2));
        let covered = max(0.01, self.luminance.zenith * (1.0 + 2.0 * height) / 3.0);
        let luminance = lerp(clear, covered, self.overcast);

        let mut hsv = to_hsv(to_rgb(
            x / y * luminance,
            luminance,
            (1.0 - x - y) / y * luminance,
        ));
        hsv.z = pow(max(hsv.z * (1.0 / 10.0), 0.0), self.gamma);
        hsv.y = unit(hsv.y * SATURATION);
        if hsv.y > 0.0 {
            hsv.y *= 1.0 - 0.5 * self.overcast;
        }
        self.toned(hsv, height)
    }

    /// The corrections of the original: the hue pulled to a usual one, the night, the brighter horizon.
    fn toned(&self, hsv: Vec3, height: f32) -> Vec3 {
        // it begins when the sun is 10 degrees above the horizon and is full at 25; from the bottom up to half the height
        let sun_height = (90.0 - f64::from(self.theta_sun) * (180.0 / std::f64::consts::PI)) as f32;
        let by_sun = unit(1.0 / 15.0 * (sun_height - 10.0));
        let by_height = unit(height * 2.0);
        let shift = unit(lerp(by_height, by_sun, by_sun)) * TONE;
        let usual = from_hsv(Vec3::new(210.0, 0.5, hsv.z));
        let mut colour = from_hsv(hsv) * (1.0 - shift) + usual * shift;
        // late at night the model breaks down: the colour of a picture of a night sky in its place
        if colour.x <= 0.05 && colour.y <= 0.05 {
            colour.z = 0.75 * max(colour.z + self.sun.y, 0.075);
            colour.x = 0.20 * colour.z;
            colour.y = 0.65 * colour.z;
        }
        colour *= unit(1.0 - height * 0.75);
        // brighter up to about 11.5 degrees
        colour * lerp(1.0, 1.5 + self.overcast, unit(1.0 - height / 0.2))
    }
}

impl Dome {
    /// The sky with the sun in a direction and at a height \[degrees\], under a cover of clouds (0..1, past it something
    /// falls).
    pub fn new(sun: Vec3, sun_height: f32, overcast: f32) -> Self {
        let turbidity = turbidity(overcast);
        let theta_sun = math::acos(f64::from(clamp(sun.y, -1.0, 1.0))) as f32;
        let chi = (f64::from(4.0_f32 / 9.0 - turbidity / 120.0)
            * (std::f64::consts::PI - f64::from(2.0 * theta_sun))) as f32;
        let luminance =
            (4.0453 * turbidity - 4.9710) * math::tan(f64::from(chi)) as f32 - 0.2155 * turbidity + 2.4192;
        let perez = |distribution, zenith| Perez::new(distribution, turbidity, theta_sun, zenith);
        let sky = Sky {
            sun,
            theta_sun,
            overcast: unit(overcast) * 0.75,
            gamma: {
                let twilight = clamp(-sun_height, 0.0, 18.0) / 18.0;
                1.0 - twilight + 0.45 * twilight
            },
            x: perez(&X, zenith(&ZENITH_X, theta_sun, turbidity)),
            y: perez(&Y, zenith(&ZENITH_Y, theta_sun, turbidity)),
            luminance: perez(&LUMINANCE, luminance),
        };

        let points = usize::from(UP + 1) * usize::from(ROUND + 1);
        // the last points are the lowest: the horizon
        let band = usize::from(ROUND) * 10 + 10;
        let (mut all, mut low) = (Vec3::ZERO, Vec3::ZERO);
        let mut left = points;
        let around: Vec<(f32, f32)> = (0..=ROUND)
            .map(|round| 2.0 * PI * f32::from(round) / f32::from(ROUND))
            .map(|longitude| (cos(longitude), sin(longitude)))
            .collect();
        for up in 0..=UP {
            let latitude = PI * (-0.5 + f32::from(up) / f32::from(UP) / 2.0);
            let (z, across) = (sin(latitude), cos(latitude));
            for &(cosine, sine) in &around {
                let vertex = Vec3::new(-cosine * across, -z - 0.1, -sine * across);
                let colour = sky.colour(vertex);
                all += colour;
                if left <= band {
                    low += colour;
                }
                left -= 1;
            }
        }
        // the original brightens the mean it hands out by a third
        Self {
            mean: (all / points as f32).max(Vec3::ZERO) * 8.0 / 6.0,
            horizon: (low / band as f32).max(Vec3::ZERO),
        }
    }

    /// How bright the sky is: the largest part of its mean colour.
    pub fn brightness(&self) -> f32 {
        max(max(self.mean.x, self.mean.y), self.mean.z)
    }
}
