// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): shaders/ogl46/atmosphere_common.glsl,
// shaders/vk14/atmosphere_integrate.glsl, shaders/vk14/atmosphere_transmittance.comp, shaders/vk14/atmosphere_multiscattering.comp, shaders/vk14/atmosphere_ambient.comp,
// rendering/common/skylight.cpp
//! The light of the sun scattered by the air, after S. Hillaire, "A Scalable and Production Ready Sky and Atmosphere
//! Rendering Technique" (EGSR 2020), at four wavelengths.
//!
//! The game works the tables out on the graphics card. Here a thread of the processor does it: they change only when the sun
//! has moved a little, and the processor needs their averages for the ambient light anyway. Distances are in kilometres,
//! radiance is that of a sun of irradiance 1.

use std::f32::consts::PI;

use glam::{Vec2, Vec3, Vec4};

use super::luminance;

const BOTTOM: f32 = 6360.0;
const TOP: f32 = 6460.0;
/// 630, 560, 490 and 430 nm.
const WAVELENGTHS: Vec4 = Vec4::new(630.0, 560.0, 490.0, 430.0);
const RAYLEIGH: Vec4 = Vec4::new(7.82e-3, 12.60e-3, 21.64e-3, 36.76e-3);
const RAYLEIGH_HEIGHT: f32 = 8.0;
const MIE_EXTINCTION: f32 = 4.44e-3;
const OZONE: Vec4 = Vec4::new(2.05e-3, 2.22e-3, 0.57e-3, 0.057e-3);
const OZONE_ALTITUDE: f32 = 25.0;
const OZONE_HALF_WIDTH: f32 = 15.0;
/// The ozone above makes a column of this many Dobson units.
const OZONE_REFERENCE: f32 = 318.0;
/// From the four wavelengths to linear RGB, with the colour of the sun.
const TO_RED: Vec4 = Vec4::new(1.12936, -0.22651, 0.25696, -0.21065);
const TO_GREEN: Vec4 = Vec4::new(-0.05107, 0.80810, 0.38715, -0.12398);
const TO_BLUE: Vec4 = Vec4::new(-0.01557, -0.11982, 0.42496, 0.66002);
/// The planet does not hide the sun from the point of its surface the light is worked out at.
const PLANET_OFFSET: f32 = 0.01;
const UNIFORM_PHASE: f32 = 1.0 / (4.0 * PI);

/// Width of the table of the sky, over the angle from the sun around the zenith.
pub const SKY_WIDTH: usize = 80;
/// Height of the table of the sky, over the elevation.
pub const SKY_HEIGHT: usize = 48;

/// What floats in the air (simplified from the OPAC models of Hess, Koepke and Schult, 1998).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Aerosol {
    /// Clean land far from towns.
    Continental,
    /// The usual countryside.
    #[default]
    Rural,
    /// Soot of a town.
    Urban,
    /// Salt of the sea.
    Maritime,
    /// Dust.
    Desert,
    /// The clear air of the poles.
    Polar,
}

impl Aerosol {
    /// Angstrom exponent, albedo at the wavelengths, amount against the rural haze, scale height, asymmetry.
    fn numbers(self) -> (f32, Vec4, f32, f32, f32) {
        match self {
            Self::Continental => (1.2, Vec4::splat(0.97), 0.6, 2.0, 0.75),
            Self::Rural => (1.3, Vec4::new(0.95, 0.95, 0.94, 0.93), 1.0, 1.2, 0.76),
            Self::Urban => (1.4, Vec4::new(0.83, 0.82, 0.81, 0.80), 1.8, 1.0, 0.72),
            Self::Maritime => (0.4, Vec4::splat(0.99), 0.9, 0.9, 0.80),
            Self::Desert => (0.3, Vec4::new(0.97, 0.94, 0.90, 0.85), 1.8, 2.0, 0.78),
            Self::Polar => (1.0, Vec4::splat(0.98), 0.35, 1.5, 0.75),
        }
    }
}

/// The air over a place.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Air {
    /// What floats in it.
    pub aerosol: Aerosol,
    /// How hazy it is: 3 clear, 9 the haze under a covered sky.
    pub turbidity: f32,
    /// Day of the year: the ozone and the haze go with the seasons.
    pub year_day: f32,
    /// Degrees north.
    pub latitude: f32,
    /// Share of the light the ground gives back.
    pub ground_albedo: f32,
    /// Height of the observer over the sea, metres.
    pub altitude: f32,
}

impl Air {
    /// The same air, in steps which are hardly seen: the tables are made again only when this changes.
    pub fn rounded(self) -> Self {
        Self {
            turbidity: (self.turbidity.clamp(1.0, 12.0) * 4.0).round() / 4.0,
            year_day: (self.year_day / 10.0).round() * 10.0,
            latitude: (self.latitude / 2.0).round() * 2.0,
            ground_albedo: (self.ground_albedo.clamp(0.0, 1.0) * 20.0).round() / 20.0,
            altitude: (self.altitude.clamp(0.0, 8000.0) / 200.0).round() * 200.0,
            ..self
        }
    }

    fn medium(self) -> Medium {
        // the seasons: half a year apart on the two halves of the earth
        let day = if self.latitude < 0.0 {
            self.year_day + 182.5
        } else {
            self.year_day
        };
        let season = |peak: f32| (2.0 * PI * (day - peak) / 365.25).cos();
        let reach = (self.latitude.abs() / 50.0).clamp(0.0, 1.2);
        let ozone = (260.0 + 75.0 * reach.min(1.0) + 45.0 * reach * season(80.0)) / OZONE_REFERENCE;
        let (angstrom, albedo, amount, height, asymmetry) = self.aerosol.numbers();
        let haze = 1.0 + 0.5 * (self.turbidity.clamp(3.0, 9.0) - 3.0);
        let extinction = (550.0 / WAVELENGTHS).powf(angstrom)
            * (MIE_EXTINCTION * haze * amount * (1.0 + 0.25 * season(196.0)));
        Medium {
            mie_extinction: extinction,
            mie_scattering: extinction * albedo,
            mie_height: height,
            asymmetry,
            ozone: OZONE * ozone,
            ground: self.ground_albedo,
            observer: BOTTOM + self.altitude.max(0.0) * 0.001 + 0.001,
        }
    }
}

/// Coefficients per kilometre.
#[derive(Clone, Copy, Debug)]
struct Medium {
    mie_extinction: Vec4,
    mie_scattering: Vec4,
    mie_height: f32,
    asymmetry: f32,
    ozone: Vec4,
    ground: f32,
    observer: f32,
}

/// Rayleigh scattering, mie scattering, extinction.
fn sample_medium(medium: &Medium, radius: f32) -> (Vec4, Vec4, Vec4) {
    let height = (radius - BOTTOM).max(0.0);
    let rayleigh = RAYLEIGH * (-height / RAYLEIGH_HEIGHT).exp();
    let haze = (-height / medium.mie_height).exp();
    let ozone = (1.0 - (height - OZONE_ALTITUDE).abs() / OZONE_HALF_WIDTH).max(0.0);
    (
        rayleigh,
        medium.mie_scattering * haze,
        (rayleigh + medium.mie_extinction * haze + medium.ozone * ozone).max(Vec4::splat(1e-7)),
    )
}

/// Distance to the nearest point ahead where a ray meets a sphere around the origin.
fn ray_sphere(origin: Vec3, direction: Vec3, radius: f32) -> Option<f32> {
    let b = origin.dot(direction);
    let discriminant = b * b - (origin.length_squared() - radius * radius);
    if discriminant < 0.0 {
        return None;
    }
    let root = discriminant.sqrt();
    [-b - root, -b + root]
        .into_iter()
        .find(|&distance| distance >= 0.0)
}

/// A table with bilinear lookups.
#[derive(Clone, Debug)]
struct Table {
    width: usize,
    height: usize,
    texels: Vec<Vec4>,
}

impl Table {
    fn new(width: usize, height: usize, mut texel: impl FnMut(f32, f32) -> Vec4) -> Self {
        let mut texels = Vec::with_capacity(width * height);
        for y in 0..height {
            for x in 0..width {
                // the first and the last texel hold the ends of the parameter
                texels.push(texel(
                    x as f32 / (width - 1) as f32,
                    y as f32 / (height - 1) as f32,
                ));
            }
        }
        Self {
            width,
            height,
            texels,
        }
    }

    fn sample(&self, uv: Vec2) -> Vec4 {
        let x = uv.x.clamp(0.0, 1.0) * (self.width - 1) as f32;
        let y = uv.y.clamp(0.0, 1.0) * (self.height - 1) as f32;
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let row = |y: usize| self.texels[y * self.width + x0].lerp(self.texels[y * self.width + x1], fx);
        row(y0).lerp(row(y1), fy)
    }
}

fn transmittance_uv(radius: f32, cosine: f32) -> Vec2 {
    let h = (TOP * TOP - BOTTOM * BOTTOM).sqrt();
    let rho = (radius * radius - BOTTOM * BOTTOM).max(0.0).sqrt();
    let discriminant = radius * radius * (cosine * cosine - 1.0) + TOP * TOP;
    let distance = (-radius * cosine + discriminant.max(0.0).sqrt()).max(0.0);
    let (least, most) = (TOP - radius, rho + h);
    Vec2::new((distance - least) / (most - least).max(1e-6), rho / h)
}

fn transmittance_table(medium: &Medium) -> Table {
    Table::new(192, 48, |u, v| {
        let h = (TOP * TOP - BOTTOM * BOTTOM).sqrt();
        let rho = h * v;
        let radius = (rho * rho + BOTTOM * BOTTOM).sqrt();
        let (least, most) = (TOP - radius, rho + h);
        let distance = least + u * (most - least);
        let cosine = if distance <= 0.0 {
            1.0
        } else {
            ((h * h - rho * rho - distance * distance) / (2.0 * radius * distance)).clamp(-1.0, 1.0)
        };
        let origin = Vec3::new(0.0, 0.0, radius);
        let direction = Vec3::new((1.0 - cosine * cosine).max(0.0).sqrt(), 0.0, cosine);
        const STEPS: usize = 40;
        let step = distance / STEPS as f32;
        let mut depth = Vec4::ZERO;
        for index in 0..STEPS {
            let position = origin + direction * ((index as f32 + 0.5) * step);
            depth += sample_medium(medium, position.length()).2 * step;
        }
        (-depth).exp()
    })
}

/// How [`integrate`] scatters the light.
enum Scattering<'a> {
    /// Evenly to all sides, once.
    Uniform,
    /// Rayleigh with its phase and all further scattering, with haze kept apart and without its phase.
    Physical(&'a Table),
}

struct Integrated {
    light: Vec4,
    haze: Vec4,
    again: Vec4,
}

/// Light scattered along a ray towards its origin.
fn integrate(
    medium: &Medium,
    transmittance: &Table,
    origin: Vec3,
    direction: Vec3,
    sun: Vec3,
    steps: usize,
    scattering: &Scattering<'_>,
) -> Integrated {
    let mut result = Integrated {
        light: Vec4::ZERO,
        haze: Vec4::ZERO,
        again: Vec4::ZERO,
    };
    let ground = ray_sphere(origin, direction, BOTTOM);
    let Some(length) = ground.or_else(|| ray_sphere(origin, direction, TOP)) else {
        return result;
    };
    let cosine = direction.dot(sun);
    let rayleigh_phase = 3.0 / (16.0 * PI) * (1.0 + cosine * cosine);
    let mut throughput = Vec4::ONE;
    for index in 0..steps {
        // the steps grow with the distance: the air near the observer matters most
        let t0 = (index as f32 / steps as f32).powi(2) * length;
        let t1 = ((index + 1) as f32 / steps as f32).powi(2) * length;
        let step = t1 - t0;
        let position = origin + direction * (t0 + step * 0.3);
        let radius = position.length();
        let up = position / radius;
        let (rayleigh, mie, extinction) = sample_medium(medium, radius);
        let passed = (-extinction * step).exp();
        let toward_sun = sun.dot(up);
        let lit = ray_sphere(position + up * PLANET_OFFSET, sun, BOTTOM).is_none();
        let sunlight = if lit {
            transmittance.sample(transmittance_uv(radius, toward_sun))
        } else {
            Vec4::ZERO
        };
        // the integral over the step of what is scattered at the sample, dimmed on the way to the start of the step
        let gathered = throughput * (Vec4::ONE - passed) / extinction;
        match scattering {
            Scattering::Uniform => {
                result.light += gathered * sunlight * (rayleigh + mie) * UNIFORM_PHASE;
                result.again += gathered * (rayleigh + mie);
            }
            Scattering::Physical(further) => {
                let height = (radius - BOTTOM) / (TOP - BOTTOM);
                let further = further.sample(Vec2::new(toward_sun * 0.5 + 0.5, height));
                result.light +=
                    gathered * (sunlight * rayleigh * rayleigh_phase + further * (rayleigh + mie));
                result.haze += gathered * sunlight * mie;
            }
        }
        throughput *= passed;
    }
    if let (Some(distance), Scattering::Uniform) = (ground, scattering) {
        let up = (origin + direction * distance).normalize();
        let toward_sun = up.dot(sun);
        let sunlight = transmittance.sample(transmittance_uv(BOTTOM, toward_sun));
        result.light += sunlight * throughput * (toward_sun.clamp(0.0, 1.0) * medium.ground / PI);
    }
    result
}

/// Light scattered twice and more, as if it came from all sides. The first parameter is the height of the sun.
fn multiple_scattering_table(medium: &Medium, transmittance: &Table) -> Table {
    const DIRECTIONS: usize = 8;
    Table::new(32, 16, |u, v| {
        let cosine = u * 2.0 - 1.0;
        let sun = Vec3::new(0.0, (1.0 - cosine * cosine).max(0.0).sqrt(), cosine);
        let origin = Vec3::new(
            0.0,
            0.0,
            BOTTOM + (v + 1e-4).clamp(0.0, 1.0) * (TOP - BOTTOM - 1e-3),
        );
        let (mut light, mut again) = (Vec4::ZERO, Vec4::ZERO);
        for index in 0..DIRECTIONS * DIRECTIONS {
            let theta = 2.0 * PI * ((index / DIRECTIONS) as f32 + 0.5) / DIRECTIONS as f32;
            let height = 1.0 - 2.0 * ((index % DIRECTIONS) as f32 + 0.5) / DIRECTIONS as f32;
            let flat = (1.0 - height * height).sqrt();
            let direction = Vec3::new(theta.cos() * flat, theta.sin() * flat, height);
            let one = integrate(
                medium,
                transmittance,
                origin,
                direction,
                sun,
                20,
                &Scattering::Uniform,
            );
            light += one.light;
            again += one.again;
        }
        let share = 1.0 / (DIRECTIONS * DIRECTIONS) as f32;
        // each further scattering is the one before, times `again`
        light * share / (Vec4::ONE - again * share).max(Vec4::splat(1e-3))
    })
}

/// The tables which stay while the air does.
#[derive(Clone, Debug)]
pub struct AirTables {
    air: Air,
    medium: Medium,
    transmittance: Table,
    further: Table,
}

impl AirTables {
    /// Works them out: a few hundredths of a second.
    pub fn new(air: Air) -> Self {
        let medium = air.medium();
        let transmittance = transmittance_table(&medium);
        let further = multiple_scattering_table(&medium, &transmittance);
        Self {
            air,
            medium,
            transmittance,
            further,
        }
    }

    /// The air they are for.
    pub fn air(&self) -> Air {
        self.air
    }

    /// The sky with the sun in the given direction (`y` up): a few hundredths of a second.
    pub fn sky(&self, sun: Vec3) -> ClearSky {
        let sun_up = sun.y.clamp(-1.0, 1.0);
        let sun_flat = (1.0 - sun_up * sun_up).sqrt();
        // in the frame of the planet, z up, the sun over the x axis
        let local_sun = Vec3::new(sun_flat, 0.0, sun_up);
        let origin = Vec3::new(0.0, 0.0, self.medium.observer);
        let mut air = Vec::with_capacity(SKY_WIDTH * SKY_HEIGHT);
        let mut haze = Vec::with_capacity(SKY_WIDTH * SKY_HEIGHT);
        for y in 0..SKY_HEIGHT {
            let elevation = (y as f32 / (SKY_HEIGHT - 1) as f32).powi(2) * PI * 0.5;
            let (up, flat) = elevation.sin_cos();
            for x in 0..SKY_WIDTH {
                let u = x as f32 / (SKY_WIDTH - 1) as f32;
                let cosine = 1.0 - 2.0 * u * u;
                let direction = Vec3::new(flat * cosine, flat * (1.0 - cosine * cosine).max(0.0).sqrt(), up);
                let scattering = Scattering::Physical(&self.further);
                let ray = integrate(
                    &self.medium,
                    &self.transmittance,
                    origin,
                    direction,
                    local_sun,
                    32,
                    &scattering,
                );
                air.push(to_rgb(ray.light));
                haze.push(to_rgb(ray.haze));
            }
        }
        let hidden = ray_sphere(origin + Vec3::Z * PLANET_OFFSET, local_sun, BOTTOM).is_some();
        let through = |cosine: f32| {
            to_rgb(
                self.transmittance
                    .sample(transmittance_uv(self.medium.observer, cosine)),
            )
        };
        let mut sky = ClearSky {
            sun,
            air,
            haze,
            asymmetry: self.medium.asymmetry,
            sun_transmittance: if hidden {
                Vec3::ZERO
            } else {
                through(sun_up).max(Vec3::ZERO)
            },
            zenith_transmittance: through(1.0),
            harmonics: [Vec3::ZERO; 9],
            horizon: Vec3::ZERO,
            average: Vec3::ZERO,
        };
        sky.gather(self.medium.ground);
        sky
    }
}

fn to_rgb(spectral: Vec4) -> Vec3 {
    Vec3::new(
        TO_RED.dot(spectral),
        TO_GREEN.dot(spectral),
        TO_BLUE.dot(spectral),
    )
}

/// Real spherical harmonics of the first three bands.
pub fn harmonics(n: Vec3) -> [f32; 9] {
    [
        0.282_095,
        0.488_603 * n.y,
        0.488_603 * n.z,
        0.488_603 * n.x,
        1.092_548 * n.x * n.y,
        1.092_548 * n.y * n.z,
        0.315_392 * (3.0 * n.z * n.z - 1.0),
        1.092_548 * n.x * n.z,
        0.546_274 * (n.x * n.x - n.y * n.y),
    ]
}

/// The cloudless sky, in the units of a sun of irradiance 1.
#[derive(Clone, Debug)]
pub struct ClearSky {
    /// Towards the sun.
    pub sun: Vec3,
    /// Light scattered by the air, and by the haze more than once: [`SKY_HEIGHT`] rows of [`SKY_WIDTH`].
    pub air: Vec<Vec3>,
    /// Light scattered once by the haze, without the phase function: the glow around the sun is too narrow for the table.
    pub haze: Vec<Vec3>,
    /// How much the haze scatters forward.
    pub asymmetry: f32,
    /// What comes through of the light of the sun, 0 when it is down.
    pub sun_transmittance: Vec3,
    /// What would come through from the zenith.
    pub zenith_transmittance: Vec3,
    /// The light from all sides, with the lit ground below.
    pub harmonics: [Vec3; 9],
    /// The light of the sky by the horizon, on average.
    pub horizon: Vec3,
    /// The light of the sky on average.
    pub average: Vec3,
}

impl ClearSky {
    /// The light from a direction. Under the horizon it is that of the horizon.
    pub fn radiance(&self, direction: Vec3) -> Vec3 {
        let up = direction.y.clamp(0.0, 1.0);
        let v = (up.asin() / (PI * 0.5)).sqrt();
        let lengths =
            Vec2::new(direction.x, direction.z).length() * Vec2::new(self.sun.x, self.sun.z).length();
        let cosine = if lengths > 1e-6 {
            ((direction.x * self.sun.x + direction.z * self.sun.z) / lengths).clamp(-1.0, 1.0)
        } else {
            1.0
        };
        let u = (0.5 - 0.5 * cosine).max(0.0).sqrt();
        let phase = mie_phase(direction.dot(self.sun), self.asymmetry);
        (self.lookup(&self.air, u, v) + self.lookup(&self.haze, u, v) * phase).max(Vec3::ZERO)
    }

    /// The whole light at each place of the tables, in their order.
    pub fn at_texels(&self) -> impl Iterator<Item = Vec3> + '_ {
        let sun_up = self.sun.y.clamp(-1.0, 1.0);
        let sun_flat = (1.0 - sun_up * sun_up).sqrt();
        self.air
            .iter()
            .zip(&self.haze)
            .enumerate()
            .map(move |(index, (air, haze))| {
                let elevation = ((index / SKY_WIDTH) as f32 / (SKY_HEIGHT - 1) as f32).powi(2) * PI * 0.5;
                let u = (index % SKY_WIDTH) as f32 / (SKY_WIDTH - 1) as f32;
                let (up, flat) = elevation.sin_cos();
                let towards = flat * (1.0 - 2.0 * u * u) * sun_flat + up * sun_up;
                (*air + *haze * mie_phase(towards, self.asymmetry)).max(Vec3::ZERO)
            })
    }

    fn lookup(&self, table: &[Vec3], u: f32, v: f32) -> Vec3 {
        let x = u.clamp(0.0, 1.0) * (SKY_WIDTH - 1) as f32;
        let y = v.clamp(0.0, 1.0) * (SKY_HEIGHT - 1) as f32;
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(SKY_WIDTH - 1), (y0 + 1).min(SKY_HEIGHT - 1));
        let row = |y: usize| table[y * SKY_WIDTH + x0].lerp(table[y * SKY_WIDTH + x1], x - x0 as f32);
        row(y0).lerp(row(y1), y - y0 as f32)
    }

    fn gather(&mut self, ground: f32) {
        const DIRECTIONS: usize = 1024;
        let solid_angle = 2.0 * PI / DIRECTIONS as f32;
        let mut sums = [Vec3::ZERO; 9];
        let (mut on_ground, mut horizon, mut low) = (Vec3::ZERO, Vec3::ZERO, 0.0_f32);
        for index in 0..DIRECTIONS {
            // an even spread over the upper half: a spiral
            let y = (index as f32 + 0.5) / DIRECTIONS as f32;
            let flat = (1.0 - y * y).sqrt();
            let azimuth = 2.399_963_2 * index as f32;
            let direction = Vec3::new(flat * azimuth.cos(), y, flat * azimuth.sin());
            let radiance = self.radiance(direction);
            for (sum, basis) in sums.iter_mut().zip(harmonics(direction)) {
                *sum += radiance * (basis * solid_angle);
            }
            on_ground += radiance * (y * solid_angle);
            if y < 0.1 {
                horizon += radiance;
                low += 1.0;
            }
        }
        self.average = sums[0] / (0.282_095 * 2.0 * PI);
        self.horizon = horizon / low.max(1.0);
        // the ground gives back a part of what falls on it, evenly over the lower half
        let returned = (self.sun_transmittance * self.sun.y.max(0.0) + on_ground) * (ground / PI);
        sums[0] += returned * (0.282_095 * 2.0 * PI);
        sums[1] -= returned * (0.488_603 * PI);
        self.harmonics = sums;
    }

    /// Average brightness of the sky.
    pub fn brightness(&self) -> f32 {
        luminance(self.average)
    }
}

/// How much light the haze scatters by the angle (Cornette and Shanks).
pub fn mie_phase(cosine: f32, g: f32) -> f32 {
    let k = 3.0 / (8.0 * PI) * (1.0 - g * g) / (2.0 + g * g);
    k * (1.0 + cosine * cosine) / (1.0 + g * g - 2.0 * g * cosine).max(1e-4).powf(1.5)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn air() -> Air {
        Air {
            aerosol: Aerosol::Rural,
            turbidity: 3.0,
            year_day: 172.0,
            latitude: 52.0,
            ground_albedo: 0.2,
            altitude: 100.0,
        }
    }

    fn towards(elevation: f32) -> Vec3 {
        let (up, flat) = elevation.to_radians().sin_cos();
        Vec3::new(0.0, up, -flat)
    }

    #[test]
    fn the_day_is_blue_and_the_low_sun_red() {
        let tables = AirTables::new(air());
        let day = tables.sky(towards(45.0));
        let zenith = day.radiance(Vec3::Y);
        assert!(zenith.z > zenith.y && zenith.y > zenith.x, "blue: {zenith}");
        assert!(zenith.z > 2.0 * zenith.x, "blue: {zenith}");
        // the C++ measured 10^-1.51 as the average with the sun at 45 degrees
        let expected = 10_f32.powf(-1.51);
        assert!(
            (day.brightness() / expected - 1.0).abs() < 0.35,
            "{} {expected}",
            day.brightness()
        );

        let dusk = tables.sky(towards(2.0));
        assert!(
            dusk.sun_transmittance.x > 3.0 * dusk.sun_transmittance.z,
            "red: {}",
            dusk.sun_transmittance
        );
        let at_sun = dusk.radiance(towards(4.0));
        let away = dusk.radiance(Vec3::new(0.0, 0.07, 1.0).normalize());
        assert!(
            at_sun.x > 3.0 * away.x,
            "the glow is round the sun: {at_sun} {away}"
        );
    }

    #[test]
    fn the_twilight_fades_by_orders_of_magnitude() {
        let tables = AirTables::new(air());
        let brightness = [0.0, -6.0, -12.0].map(|elevation| tables.sky(towards(elevation)).brightness());
        assert!(brightness[0] > 20.0 * brightness[1], "{brightness:?}");
        assert!(brightness[1] > 100.0 * brightness[2], "{brightness:?}");
        assert_eq!(tables.sky(towards(-6.0)).sun_transmittance, Vec3::ZERO);
    }

    #[test]
    fn more_light_comes_from_above_than_from_below() {
        let sky = AirTables::new(air()).sky(towards(40.0));
        let up: Vec3 = harmonics(Vec3::Y)
            .iter()
            .zip(sky.harmonics)
            .map(|(&basis, light)| light * basis)
            .sum();
        let down: Vec3 = harmonics(Vec3::NEG_Y)
            .iter()
            .zip(sky.harmonics)
            .map(|(&basis, light)| light * basis)
            .sum();
        assert!(up.z > down.z, "{up} {down}");
    }

    #[test]
    fn haze_hides_the_sun() {
        let clear = AirTables::new(air()).sky(towards(20.0));
        let hazy = AirTables::new(Air {
            turbidity: 9.0,
            ..air()
        })
        .sky(towards(20.0));
        assert!(hazy.sun_transmittance.y < 0.97 * clear.sun_transmittance.y);
    }
}
