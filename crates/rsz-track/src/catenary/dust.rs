// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_dust.h, world/catenary_dust.cpp,
// world/catenary_scene.cpp (rail_near, drop_rail), shaders/vk14/dust.glsl
//! The dust on the poles and the fittings of the overhead lines, and the snow on them in winter, as numbers.
//!
//! Brown dust of the wires and the track lies by the place in the world, not by the texture, so a pole and what is bolted to it have one
//! layer: most on what faces up, less on walls, next to nothing underneath, and by the height over the rails of the pole. So whoever
//! draws a part needs to know [the height of those rails](DustRails); a part without one takes no dust.
//!
//! - [`Dust`] are the settings, of `data/traction_dust.txt` where there is one,
//! - [`Dust::frame`] is what a shader is given once in a frame,
//! - [`Dust::amount`] and [`Dust::snow`] are what the shader works out for a point, to compare it with.

use std::collections::HashMap;

use rsz_core::glam::{DVec3, Vec2, Vec3, Vec4};
use rsz_text::{Diagnostics, Files, Location, Severity, decode};

use super::look::Poles;
use super::scene::Catenary;
use super::support::PoleShape;

/// The file with the settings.
pub const FILE: &str = "data/traction_dust.txt";
/// The points of the profile of heights.
pub const PROFILE_POINTS: usize = 8;
/// The noise of the dust repeats after so many metres, in every direction. The place of the camera is wrapped to it.
pub const PERIOD: f64 = 4096.0;
/// A pole is that of a part so near it in plan, metres.
const REACH: f64 = 3.0;
/// The most lines read of the file.
const MOST_LINES: usize = 10_000;

/// Over these distances from the camera the finer patches fade to their mean, metres: those of 0.25 m, and of 1 m.
const FINE_FADE: [f32; 2] = [25.0, 45.0];
const MEDIUM_FADE: [f32; 2] = [90.0, 160.0];
/// The wind sweeps the snow off high parts: from this height over the rails, all of it at that, and how much is left.
const SNOW_HIGH: [f32; 2] = [4.0, 7.5];
const SNOW_HIGH_LEFT: f32 = 0.45;
/// Thin round parts hold little snow: from this bend (1 / radius, 1/m), at most at that, and how much is left.
const SNOW_THIN: [f32; 2] = [8.0, 30.0];
const SNOW_THIN_LEFT: f32 = 0.35;

/// How dust and snow lie on the parts of the lines. The colours are linear; the shares are 0 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Dust {
    /// The colour of the dust.
    pub colour: Vec3,
    /// All of it is multiplied by this; 0: no dust.
    pub strength: f32,
    /// On walls, against what faces up.
    pub side: f32,
    /// Underneath.
    pub bottom: f32,
    /// 0: an even layer, 1: patches from nothing to twice as much.
    pub contrast: f32,
    /// By how much the whole dust takes the gloss away.
    pub gloss: f32,
    /// The same of the metal.
    pub metal: f32,
    /// The same of what the surface mirrors.
    pub reflection: f32,
    /// The height over the rails taken for a part which doesn't know them, metres.
    pub no_rail: f32,
    /// The height over the heads of the rails, metres, rising, and how much dust there is; straight between them.
    pub profile: [Vec2; PROFILE_POINTS],
    /// The colour of the snow.
    pub snow_colour: Vec3,
    /// All of it is multiplied by this; 0: no snow.
    pub snow_strength: f32,
    /// On what faces up.
    pub snow_top: f32,
    /// On walls the wind blew at.
    pub snow_side: f32,
    /// On the walls behind, and underneath.
    pub snow_lee: f32,
    /// How patchy it is.
    pub snow_contrast: f32,
    /// By how much the whole snow takes the gloss away.
    pub snow_gloss: f32,
    /// The same of the metal.
    pub snow_metal: f32,
    /// The same of what the surface mirrors.
    pub snow_reflection: f32,
    /// How large the regions are over which the wind came from one side, metres.
    pub snow_region: f32,
}

impl Default for Dust {
    fn default() -> Self {
        let profile = [
            (-3.0, 1.0),
            (0.0, 1.0),
            (0.6, 0.75),
            (2.0, 0.4),
            (4.0, 0.3),
            (5.5, 0.5),
            (7.0, 0.55),
            (10.0, 0.35),
        ];
        Self {
            colour: Vec3::new(0.148, 0.066, 0.033),
            strength: 1.0,
            side: 0.45,
            bottom: 0.08,
            contrast: 0.7,
            gloss: 0.6,
            metal: 0.9,
            reflection: 0.8,
            no_rail: 2.0,
            profile: profile.map(Vec2::from),
            snow_colour: Vec3::new(0.84, 0.87, 0.92),
            snow_strength: 1.0,
            snow_top: 0.80,
            snow_side: 0.40,
            snow_lee: 0.04,
            snow_contrast: 0.85,
            snow_gloss: 0.97,
            snow_metal: 1.0,
            snow_reflection: 1.0,
            snow_region: 1500.0,
        }
    }
}

/// What the shader is given once in a frame, in the order of the original's block (`gl::scene_ubs`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DustFrame {
    /// The camera in the period of the noise, metres; `w` is 1 if there is anything to be laid at all.
    pub origin: Vec4,
    /// The colour of the dust, and its strength.
    pub colour: Vec4,
    /// Walls, underneath, contrast, the height without rails.
    pub params: Vec4,
    /// Gloss, metal, reflection, nothing.
    pub params2: Vec4,
    /// Two points of the profile in each.
    pub profile: [Vec4; PROFILE_POINTS / 2],
    /// The colour of the snow, and its strength; 0 while there is none.
    pub snow_colour: Vec4,
    /// Tops, windward walls, lee, contrast.
    pub snow_params: Vec4,
    /// Gloss, metal, reflection, the size of a region (at least 50 m).
    pub snow_params2: Vec4,
}

/// A number of the file. One which isn't finite is none.
fn number(word: &str) -> Option<f32> {
    word.parse().ok().filter(|value: &f32| value.is_finite())
}

/// `#RRGGBB`, or three numbers from 0 to 1; both are sRGB and made linear.
fn read_colour(words: &[&str]) -> Option<Vec3> {
    let first = words.first()?;
    let colour = match first.strip_prefix('#').filter(|hex| hex.len() == 6) {
        Some(hex) => {
            let value = u32::from_str_radix(hex, 16).ok()?;
            Vec3::from([16, 8, 0].map(|shift| (value >> shift & 0xff) as f32)) / 255.0
        }
        None => Vec3::new(number(first)?, number(words.get(1)?)?, number(words.get(2)?)?),
    };
    Some(colour.clamp(Vec3::ZERO, Vec3::ONE).powf(2.2))
}

/// Two to eight pairs of a height and an amount, the heights rising. The last pair stands for those which are missing.
fn read_profile(words: &[&str]) -> Option<[Vec2; PROFILE_POINTS]> {
    let mut points = Vec::new();
    for pair in words.chunks(2) {
        points.push(Vec2::new(number(pair[0])?, number(pair.get(1)?)?));
    }
    let is_rising = points.is_sorted_by(|a, b| a.x <= b.x);
    let last = *points.last()?;
    ((2..=PROFILE_POINTS).contains(&points.len()) && is_rising)
        .then(|| std::array::from_fn(|index| points.get(index).copied().unwrap_or(last)))
}

impl Dust {
    /// The settings of an installation. What its file doesn't say is as usual, and so is everything without the file; a line which can't
    /// be read is told and left out.
    pub fn read(files: &dyn Files, diagnostics: &Diagnostics) -> Self {
        let mut dust = Self::default();
        let Ok(bytes) = files.open(FILE) else {
            return dust;
        };
        for (number, line) in decode(bytes.as_slice()).lines().enumerate().take(MOST_LINES) {
            let words: Vec<&str> = line.split("//").next().unwrap_or("").split_whitespace().collect();
            let Some((key, values)) = words.split_first() else {
                continue;
            };
            if dust.take(key, values).is_none() {
                let at = Location::new(FILE, number as u32 + 1);
                let message = format!("unknown key or wrong values: \"{}\"", line.trim());
                diagnostics.report(Severity::Error, at, message);
            }
        }
        dust
    }

    fn take(&mut self, key: &str, values: &[&str]) -> Option<()> {
        let field = match key {
            "color" => {
                self.colour = read_colour(values)?;
                return Some(());
            }
            "snow_color" => {
                self.snow_colour = read_colour(values)?;
                return Some(());
            }
            "profile" => {
                self.profile = read_profile(values)?;
                return Some(());
            }
            "strength" => &mut self.strength,
            "side" => &mut self.side,
            "bottom" => &mut self.bottom,
            "contrast" => &mut self.contrast,
            "gloss" => &mut self.gloss,
            "metal" => &mut self.metal,
            "reflection" => &mut self.reflection,
            "no_rail" => &mut self.no_rail,
            "snow_strength" => &mut self.snow_strength,
            "snow_top" => &mut self.snow_top,
            "snow_side" => &mut self.snow_side,
            "snow_lee" => &mut self.snow_lee,
            "snow_contrast" => &mut self.snow_contrast,
            "snow_gloss" => &mut self.snow_gloss,
            "snow_metal" => &mut self.snow_metal,
            "snow_reflection" => &mut self.snow_reflection,
            "snow_region" => &mut self.snow_region,
            _ => return None,
        };
        *field = number(values.first()?)?;
        Some(())
    }

    /// What the shader needs in a frame seen from `camera`. `snowy`: it is winter, and the player wants snow on the lines
    /// (`gfx.catenary.snow`, off by default).
    pub fn frame(&self, camera: DVec3, snowy: bool) -> DustFrame {
        let snow = if snowy { self.snow_strength.max(0.0) } else { 0.0 };
        let is_laid = self.strength > 0.0 || snow > 0.0;
        DustFrame {
            origin: wrapped(camera).extend(if is_laid { 1.0 } else { 0.0 }),
            colour: self.colour.extend(self.strength),
            params: Vec4::new(self.side, self.bottom, self.contrast, self.no_rail),
            params2: Vec4::new(self.gloss, self.metal, self.reflection, 0.0),
            profile: std::array::from_fn(|index| {
                let [a, b] = [self.profile[2 * index], self.profile[2 * index + 1]];
                Vec4::new(a.x, a.y, b.x, b.y)
            }),
            snow_colour: self.snow_colour.extend(snow),
            snow_params: Vec4::new(self.snow_top, self.snow_side, self.snow_lee, self.snow_contrast),
            snow_params2: Vec4::new(
                self.snow_gloss,
                self.snow_metal,
                self.snow_reflection,
                self.snow_region.max(50.0),
            ),
        }
    }

    /// How much dust there is so high over the rails, metres.
    pub fn at_height(&self, height: f32) -> f32 {
        let points = &self.profile;
        if height <= points[0].x {
            return points[0].y;
        }
        for pair in points.windows(2) {
            if height <= pair[1].x {
                let span = pair[1].x - pair[0].x;
                let share = if span > 1e-4 {
                    (height - pair[0].x) / span
                } else {
                    1.0
                };
                return mix(pair[0].y, pair[1].y, share);
            }
        }
        points[PROFILE_POINTS - 1].y
    }

    /// How much of a material shows its dust: `param_dust` of the material, or, where that is 0 (not given), all of a part of a line and
    /// none of anything else. A negative one takes none.
    fn scale(rail: Option<f64>, scale: f32) -> f32 {
        if scale == 0.0 && rail.is_some() {
            1.0
        } else {
            scale.max(0.0)
        }
    }

    fn height(&self, at: DVec3, rail: Option<f64>) -> f32 {
        rail.map_or(self.no_rail, |rail| (at.y - rail) as f32)
    }

    /// The share of the dust, 0 to 1, at a point in the world whose surface faces `normal`. `rail` is the height of the rails of its pole,
    /// `scale` the `param_dust` of its material and `range` how far the camera is, metres.
    pub fn amount(&self, at: DVec3, normal: Vec3, rail: Option<f64>, scale: f32, range: f32) -> f32 {
        let scale = Self::scale(rail, scale);
        let up = normal.normalize_or_zero().y;
        let facing = if up >= 0.0 {
            mix(self.side, 1.0, up)
        } else {
            mix(self.side, self.bottom, -up)
        };
        let amount = self.strength * scale * facing * self.at_height(self.height(at, rail));
        if amount <= 0.0 {
            return 0.0;
        }
        let patches = if self.contrast > 0.0 {
            patches(wrapped(at), range)
        } else {
            0.0
        };
        (amount * (1.0 + self.contrast * patches)).clamp(0.0, 1.0)
    }

    /// The same of the snow in winter. `bend` is how sharply the surface is bent there, 1 / radius, 1/m; 0 for a flat one.
    pub fn snow(&self, at: DVec3, normal: Vec3, rail: Option<f64>, scale: f32, range: f32, bend: f32) -> f32 {
        let scale = Self::scale(rail, scale);
        if self.snow_strength <= 0.0 || scale <= 0.0 {
            return 0.0;
        }
        let up = normal.normalize_or_zero();
        let place = wrapped(at);
        // the side the wind came from; the regions fit into the period whole
        let cells = (PERIOD as f32 / self.snow_region.max(50.0) + 0.5)
            .floor()
            .max(1.0);
        let slow = Vec3::new(place.x, 0.0, place.z) * (cells / PERIOD as f32);
        let turn = noise(slow, cells) * 12.566_371;
        let from = Vec2::new(turn.cos(), turn.sin());
        let level = Vec2::new(up.x, up.z);
        let flat = level.length();
        let windward = if flat > 1e-3 {
            (level / flat).dot(from).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let mut amount = self.snow_top * smoothstep([0.35, 0.9], up.y)
            + flat * mix(self.snow_lee, self.snow_side, windward)
            + (-up.y).max(0.0) * self.snow_lee;
        let height = self.height(at, rail);
        // drifts at the ground
        amount *= 1.0 + 0.5 * (1.0 - smoothstep([0.0, 1.0], height));
        amount *= mix(1.0, SNOW_HIGH_LEFT, smoothstep(SNOW_HIGH, height));
        amount *= mix(1.0, SNOW_THIN_LEFT, smoothstep(SNOW_THIN, bend));
        // its own patches, apart from those of the dust
        amount *= 1.0 + self.snow_contrast * patches(place + Vec3::new(517.0, 0.0, 911.0), range);
        (smoothstep([0.2, 0.55], amount) * self.snow_strength * scale).clamp(0.0, 1.0)
    }
}

/// A place in the period of the noise.
fn wrapped(place: DVec3) -> Vec3 {
    let wrap = |value: f64| value.rem_euclid(PERIOD) as f32;
    Vec3::new(wrap(place.x), wrap(place.y), wrap(place.z))
}

fn mix(a: f32, b: f32, share: f32) -> f32 {
    a * (1.0 - share) + b * share
}

fn smoothstep([from, to]: [f32; 2], value: f32) -> f32 {
    let share = ((value - from) / (to - from)).clamp(0.0, 1.0);
    share * share * (3.0 - 2.0 * share)
}

fn hash(corner: [u32; 3]) -> u32 {
    let [mut x, mut y, mut z] = corner.map(|value| value.wrapping_mul(1_664_525).wrapping_add(1_013_904_223));
    let stir = |x: &mut u32, y: &mut u32, z: &mut u32| {
        *x = x.wrapping_add(y.wrapping_mul(*z));
        *y = y.wrapping_add(z.wrapping_mul(*x));
        *z = z.wrapping_add(x.wrapping_mul(*y));
    };
    stir(&mut x, &mut y, &mut z);
    [x, y, z] = [x, y, z].map(|value| value ^ value >> 16);
    stir(&mut x, &mut y, &mut z);
    x ^ y ^ z
}

/// A smooth noise from 0 to 1 which repeats after so many cells of a metre.
fn noise(place: Vec3, period: f32) -> f32 {
    let cell = place.floor();
    let part = place - cell;
    let share = part * part * (Vec3::splat(3.0) - 2.0 * part);
    let corner = |x: f32, y: f32, z: f32| {
        let at = cell + Vec3::new(x, y, z);
        let at = [at.x, at.y, at.z].map(|value| (value - period * (value / period).floor()) as u32);
        (hash(at) & 0xffff) as f32 * (1.0 / 65_535.0)
    };
    let along = |y: f32, z: f32| mix(corner(0.0, y, z), corner(1.0, y, z), share.x);
    let level = |z: f32| mix(along(0.0, z), along(1.0, z), share.y);
    mix(level(0.0), level(1.0), share.z)
}

/// Patches from -1 to 1, of 4 m, 1 m and 0.25 m; the finer ones only near the camera.
fn patches(place: Vec3, range: f32) -> f32 {
    let period = PERIOD as f32;
    let fading = |size: f32, fade: [f32; 2]| {
        if range < fade[1] {
            mix(noise(place * size, period * size), 0.5, smoothstep(fade, range))
        } else {
            0.5
        }
    };
    let sum = 0.5 * noise(place * 0.25, period * 0.25)
        + 0.3 * fading(1.0, MEDIUM_FADE)
        + 0.2 * fading(4.0, FINE_FADE);
    // the sum keeps to the middle: it is stretched to the whole range
    ((sum - 0.5) * 2.5).clamp(-1.0, 1.0)
}

/// How high the heads of the rails are at the poles of each part which is drawn, metres in the world. None: no pole is near, and the part
/// takes no dust.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DustRails {
    /// Of [`Poles::instances`].
    pub poles: Vec<Option<f64>>,
    /// Of the brackets, by the suspensions ([`Catenary::bracket`]).
    pub brackets: Vec<Option<f64>>,
    /// Of the tensioning devices ([`Catenary::device_shape`]).
    pub anchors: Vec<Option<f64>>,
    /// Of the portals ([`Catenary::gantry_shape`]): of the first leg, the second leg and the beam. The beam takes the dust of the pole near
    /// its first end, as the original has it.
    pub gantries: Vec<[Option<f64>; 3]>,
    /// Of the two ends of each span ([`Catenary::span_shape`]): what hangs at its wires within 3 m of the pole there takes the dust of it.
    pub spans: Vec<[Option<f64>; 2]>,
}

/// A pole as the dust sees it: the file it is of, where it stands, and how high the rails are there.
struct Foot {
    file: usize,
    at: DVec3,
    rail: f64,
}

/// The poles by their places.
#[derive(Default)]
struct Feet {
    all: Vec<Foot>,
    cells: HashMap<[i64; 2], Vec<usize>>,
}

fn cell(at: DVec3) -> [i64; 2] {
    [at.x, at.z].map(|value| (value / REACH).floor() as i64)
}

impl Feet {
    fn add(&mut self, file: usize, at: DVec3, rail: f64) {
        self.cells.entry(cell(at)).or_default().push(self.all.len());
        self.all.push(Foot { file, at, rail });
    }

    /// The rails of the nearest pole in plan, of one file or of any.
    fn near(&self, file: Option<usize>, at: DVec3) -> Option<f64> {
        let [x, z] = cell(at);
        let around = (-1..=1).flat_map(|dx| (-1..=1).map(move |dz| [x + dx, z + dz]));
        let mut found: Vec<usize> = around
            .filter_map(|cell| self.cells.get(&cell))
            .flatten()
            .copied()
            .collect();
        // of two as near, the first one
        found.sort_unstable();
        let mut best = (REACH * REACH, None);
        for foot in found.into_iter().map(|index| &self.all[index]) {
            let away = (foot.at - at).with_y(0.0).length_squared();
            if file.is_none_or(|file| file == foot.file) && away < best.0 {
                best = (away, Some(foot.rail));
            }
        }
        best.1
    }
}

impl Catenary {
    /// Whether a pole hangs from a portal instead of standing.
    fn is_drop(&self, kind: &str) -> bool {
        self.supports.pole(kind).shape == PoleShape::Drop
    }

    /// The rails under a drop of a portal: the mean of the legs of the portal it hangs from.
    fn rail_of_drop(&self, at: DVec3) -> Option<f64> {
        self.gantries.iter().find_map(|(_, gantry)| {
            if gantry.masts[0].is_empty() {
                return None;
            }
            let [from, to] = self.supports.beam_ends(gantry);
            let run = (to - from).with_y(0.0);
            let along = (at - from).dot(run) / run.length_squared().max(1e-6);
            let beam = from.lerp(to, along.clamp(0.0, 1.0));
            let aside = (beam - at).with_y(0.0).length();
            (aside <= 0.3 && (beam.y - at.y).abs() <= 1.0).then(|| legs(gantry))
        })
    }

    /// How high the rails are for each part of the lines, for the dust on them. `poles` are those of [`Catenary::poles`].
    pub fn dust_rails(&self, poles: &Poles) -> DustRails {
        let mut feet = Feet::default();
        for held in &self.suspensions {
            let Some(pole) = &held.entry.pole else { continue };
            if !self.is_drop(&pole.kind) {
                feet.add(held.file, pole.at, pole.at.y);
            } else if let Some(rail) = self.rail_of_drop(pole.at) {
                // its point is at the beam, not at the rails
                feet.add(held.file, pole.at, rail);
            }
        }
        for anchor in &self.anchors {
            // one on the pole of something else has that one already
            if anchor.entry.on.is_empty() && anchor.entry.portal.is_none() {
                feet.add(anchor.file, anchor.entry.pole.at, anchor.entry.pole.at.y);
            }
        }
        for (file, gantry) in &self.gantries {
            for (mast, at) in gantry.masts.iter().zip(gantry.points) {
                if !mast.is_empty() {
                    feet.add(*file, at, at.y);
                }
            }
        }
        DustRails {
            poles: (poles.instances.iter())
                .map(|instance| feet.near(None, instance.at))
                .collect(),
            brackets: (self.suspensions.iter())
                .map(|held| {
                    let entry = &held.entry;
                    let pole = entry.pole.as_ref();
                    // on a pole of its own it takes that one, whatever else stands near
                    if let Some(pole) = pole.filter(|pole| !self.is_drop(&pole.kind)) {
                        return Some(pole.at.y);
                    }
                    let at = pole.map(|pole| pole.at);
                    feet.near(Some(held.file), at.or(entry.attach).or(entry.at)?)
                })
                .collect(),
            anchors: (self.anchors.iter())
                .map(|anchor| {
                    let foot = anchor.device?.foot;
                    if self.is_drop(&anchor.pole) {
                        // its point is at the beam
                        feet.near(Some(anchor.file), foot)
                    } else {
                        Some(foot.y)
                    }
                })
                .collect(),
            gantries: (self.gantries.iter())
                .map(|(file, gantry)| {
                    let leg = |leg: usize| (!gantry.masts[leg].is_empty()).then(|| gantry.points[leg].y);
                    let [from, _] = self.supports.beam_ends(gantry);
                    [leg(0), leg(1), feet.near(Some(*file), from)]
                })
                .collect(),
            spans: (self.spans.iter())
                .map(|span| {
                    let file = self.chains[span.chain].file;
                    span.traction.contact.map(|at| feet.near(Some(file), at))
                })
                .collect(),
        }
    }
}

/// The rails at a portal: between its legs, or at the only one.
fn legs(gantry: &super::entry::Gantry) -> f64 {
    let [first, second] = gantry.points;
    if gantry.masts[1].is_empty() {
        first.y
    } else {
        0.5 * (first.y + second.y)
    }
}
