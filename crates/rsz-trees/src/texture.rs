// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/trees/treetexture.h, world/trees/treetexture.cpp
//! Procedural bark, bark normal map, and leaf atlas textures, plus 24-bit TGA encoding.

use std::path::Path;

use rsz_core::glam::{IVec2, IVec3, Vec2, Vec3};

use crate::math::lerp;
use crate::species::Species;

/// Albedo brightening factors matching `treetexture.cpp`.
const BARK_ALBEDO: f32 = 1.3;
const LEAF_ALBEDO: f32 = 1.45;

/// An uncompressed RGB image stored top-down, three bytes per texel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Image {
    /// Width in texels.
    pub width: u32,
    /// Height in texels.
    pub height: u32,
    /// RGB bytes, row-major from top to bottom (`width * height * 3`).
    pub rgb: Vec<u8>,
}

impl Image {
    /// Encodes the image as an uncompressed 24-bit top-down TGA byte buffer.
    #[must_use]
    pub fn to_tga_bytes(&self) -> Option<Vec<u8>> {
        let expected = (self.width as usize)
            .checked_mul(self.height as usize)?
            .checked_mul(3)?;
        if self.width == 0 || self.height == 0 || self.rgb.len() != expected {
            return None;
        }
        let mut out = Vec::with_capacity(18 + expected);
        let mut header = [0_u8; 18];
        header[2] = 2; // uncompressed true colour
        header[12] = (self.width & 0xff) as u8;
        header[13] = ((self.width >> 8) & 0xff) as u8;
        header[14] = (self.height & 0xff) as u8;
        header[15] = ((self.height >> 8) & 0xff) as u8;
        header[16] = 24;
        header[17] = 0x20; // top-left origin
        out.extend_from_slice(&header);
        for chunk in self.rgb.as_chunks::<3>().0 {
            out.push(chunk[2]);
            out.push(chunk[1]);
            out.push(chunk[0]);
        }
        Some(out)
    }
}

/// Visual bark pattern family of a species.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum BarkLook {
    /// Vertical ridges and furrows (oak, lime, poplar, robinia, alder, willow).
    Furrowed,
    /// Scales and plates (pine, spruce, larch, fir).
    Plated,
    /// Smooth and mottled (beech, hornbeam, plum, blackthorn, rowan).
    Smooth,
    /// White bark with dark horizontal lenticels (birch).
    Birch,
}

fn hash(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    h
}

fn corner(x: i32, y: i32, period: IVec2, seed: u32) -> f32 {
    let px = x.rem_euclid(period.x) as u32;
    let py = y.rem_euclid(period.y) as u32;
    (hash(px, py, seed) & 0xffff) as f32 / 65535.0
}

#[inline]
fn smooth(t: f32) -> f32 {
    t * t * (3.0 - 2.0 * t)
}

fn noise(at: Vec2, cells: IVec2, seed: u32) -> f32 {
    let p = at * cells.as_vec2();
    let cell = p.floor();
    let f = p - cell;
    let x = cell.x as i32;
    let y = cell.y as i32;
    let a = corner(x, y, cells, seed);
    let b = corner(x + 1, y, cells, seed);
    let c = corner(x, y + 1, cells, seed);
    let d = corner(x + 1, y + 1, cells, seed);
    let u = smooth(f.x);
    let v = smooth(f.y);
    lerp(lerp(a, b, u), lerp(c, d, u), v)
}

fn layered(at: Vec2, mut cells: IVec2, seed: u32, octaves: i32) -> f32 {
    let mut sum = 0.0_f32;
    let mut weight = 0.0_f32;
    let mut amplitude = 1.0_f32;
    for octave in 0..octaves {
        sum += noise(at, cells, seed.wrapping_add((octave as u32).wrapping_mul(101))) * amplitude;
        weight += amplitude;
        amplitude *= 0.5;
        cells *= 2;
    }
    sum / weight
}

fn seed_of(id: &str) -> u32 {
    let mut seed: u32 = 2_166_136_261;
    for byte in id.bytes() {
        seed = (seed ^ u32::from(byte)).wrapping_mul(16_777_619);
    }
    seed
}

fn put(image: &mut Image, x: u32, y: u32, colour: Vec3) {
    let index = ((y as usize) * (image.width as usize) + (x as usize)) * 3;
    let clamped = colour.clamp(Vec3::ZERO, Vec3::splat(255.0));
    image.rgb[index] = (clamped.x + 0.5) as u8;
    image.rgb[index + 1] = (clamped.y + 0.5) as u8;
    image.rgb[index + 2] = (clamped.z + 0.5) as u8;
}

fn blank(size: u32) -> Image {
    let side = size.max(8);
    Image {
        width: side,
        height: side,
        rgb: vec![0; (side as usize) * (side as usize) * 3],
    }
}

fn bark_shade(look: BarkLook, at: Vec2, seed: u32, twig: bool) -> f32 {
    let fine = if twig { 2 } else { 1 };
    match look {
        BarkLook::Plated => {
            let plates = noise(at, IVec2::new(6, 4) * fine, seed);
            let cracks = (layered(at, IVec2::new(8, 3) * fine, seed.wrapping_add(7), 3) - 0.5).abs() * 2.0;
            let crack = 1.0 - ((0.18 - cracks) * 6.0).clamp(0.0, 1.0) * 0.6;
            (0.75 + 0.5 * plates)
                * crack
                * (0.9 + 0.2 * layered(at, IVec2::new(32, 32), seed.wrapping_add(9), 2))
        }
        BarkLook::Smooth => {
            0.88 + 0.22 * layered(at, IVec2::new(4, 4) * fine, seed, 4)
                + 0.06 * (noise(at, IVec2::new(64, 64), seed.wrapping_add(3)) - 0.5)
        }
        BarkLook::Birch => {
            if twig {
                return 0.9 + 0.15 * layered(at, IVec2::new(4, 8), seed, 3);
            }
            let dash = noise(at, IVec2::new(6, 48), seed.wrapping_add(5));
            let stretched = noise(at, IVec2::new(3, 48), seed.wrapping_add(6));
            let lenticel = ((dash * stretched - 0.42) * 8.0).clamp(0.0, 1.0);
            let patch =
                ((layered(at, IVec2::new(3, 2), seed.wrapping_add(8), 3) - 0.66) * 5.0).clamp(0.0, 1.0);
            (1.0 - 0.75 * lenticel)
                * (1.0 - 0.65 * patch)
                * (0.95 + 0.08 * layered(at, IVec2::new(16, 16), seed.wrapping_add(4), 2))
        }
        BarkLook::Furrowed => {
            let wander = layered(at, IVec2::new(3, 2), seed.wrapping_add(2), 3) - 0.5;
            let across = at.x + wander * 0.08;
            let ridges = layered(Vec2::new(across, at.y), IVec2::new(12, 1) * fine, seed, 2);
            let furrow = (((ridges - 0.5).abs() * 2.0 - 0.08) * 3.0).clamp(0.0, 1.0);
            let fibres = noise(at, IVec2::new(48, 4) * fine, seed.wrapping_add(11));
            let cracks =
                ((noise(at, IVec2::new(8, 12) * fine, seed.wrapping_add(13)) - 0.8) * 6.0).clamp(0.0, 1.0);
            (0.4 + 0.75 * furrow.sqrt() * (0.85 + 0.3 * fibres)) * (1.0 - 0.35 * cracks)
        }
    }
}

/// Determines the bark pattern family from a species identifier.
#[must_use]
pub fn look_of_bark(species: &Species) -> BarkLook {
    let id = species.id.as_str();
    if id.starts_with("brzoza") {
        return BarkLook::Birch;
    }
    if id.starts_with("sosna")
        || id.starts_with("swierk")
        || id.starts_with("modrzew")
        || id.starts_with("jodla")
    {
        return BarkLook::Plated;
    }
    if id.starts_with("buk")
        || id.starts_with("grab")
        || id.starts_with("mirabelka")
        || id.starts_with("tarnina")
        || id.starts_with("jarzab")
    {
        return BarkLook::Smooth;
    }
    BarkLook::Furrowed
}

/// Generates a seamlessly tiling bark or twig diffuse texture (`size` x `size` texels, default 256).
#[must_use]
pub fn bark_image(species: &Species, colour: IVec3, twig: bool, size: u32) -> Image {
    let mut made = blank(size);
    let look = look_of_bark(species);
    let seed = seed_of(&species.id).wrapping_add(if twig { 17 } else { 0 });
    let base = colour.as_vec3() * BARK_ALBEDO;
    for y in 0..made.height {
        for x in 0..made.width {
            let at = Vec2::new(
                (x as f32 + 0.5) / made.width as f32,
                (y as f32 + 0.5) / made.height as f32,
            );
            let shade = bark_shade(look, at, seed, twig);
            let tint =
                Vec3::new(0.92, 0.94, 1.0).lerp(Vec3::new(1.04, 1.0, 0.95), (shade - 0.5).clamp(0.0, 1.0));
            put(&mut made, x, y, base * shade * tint);
        }
    }
    made
}

/// Generates a seamlessly tiling tangent-space normal map matching [`bark_image`] (`treegenx.detail`).
#[must_use]
pub fn bark_normals(profile: &Species, size: u32) -> Image {
    let side = size.max(8);
    let look = look_of_bark(profile);
    let seed = seed_of(&profile.id);
    let side_usize = side as usize;
    let mut height = vec![0.0_f32; side_usize * side_usize];
    for y in 0..side {
        for x in 0..side {
            let at = Vec2::new((x as f32 + 0.5) / side as f32, (y as f32 + 0.5) / side as f32);
            height[y as usize * side_usize + x as usize] = bark_shade(look, at, seed, false);
        }
    }
    let depth = match look {
        BarkLook::Smooth => 3.0,
        BarkLook::Birch => 2.5,
        BarkLook::Plated => 10.0,
        BarkLook::Furrowed => 12.0,
    };
    let side_i = side as i32;
    let sample = |x: i32, y: i32| -> f32 {
        let sx = (x + side_i) % side_i;
        let sy = (y + side_i) % side_i;
        height[sy as usize * side_usize + sx as usize]
    };
    let mut made = blank(side);
    for y in 0..side_i {
        for x in 0..side_i {
            let across_u = (sample(x + 1, y) - sample(x - 1, y)) * 0.5;
            let across_v = (sample(x, y - 1) - sample(x, y + 1)) * 0.5;
            let normal = Vec3::new(-across_u * depth, -across_v * depth, 1.0).normalize();
            let encoded = (normal * 0.5 + Vec3::splat(0.5)) * 255.0 + Vec3::splat(0.5);
            let texel = (y as usize * side_usize + x as usize) * 3;
            made.rgb[texel] = encoded.x as u8;
            made.rgb[texel + 1] = encoded.y as u8;
            made.rgb[texel + 2] = encoded.z as u8;
        }
    }
    made
}

/// Generates a single leaf or needle spray texture (`size` x `size` texels, default 128).
#[must_use]
pub fn leaf_image(species: &Species, colour: IVec3, size: u32) -> Image {
    let mut made = blank(size);
    let seed = seed_of(&species.id).wrapping_add(31);
    let needles = species.leaves.is_needles();
    let base = colour.as_vec3() * LEAF_ALBEDO;
    for y in 0..made.height {
        for x in 0..made.width {
            let at = Vec2::new(
                (x as f32 + 0.5) / made.width as f32,
                1.0 - (y as f32 + 0.5) / made.height as f32,
            );
            let mottle = layered(at, IVec2::new(6, 6), seed, 3);
            let mut shade = 0.9 + 0.2 * mottle;
            if needles {
                let side = (at.x - 0.5).abs() * 2.0;
                let slant = (at.y * 18.0 - side * 4.0 + 40.0) % 1.0;
                let needle = (1.0 - (slant - 0.5).abs() * 3.0).clamp(0.0, 1.0);
                let shoot = (1.0 - side * 12.0).clamp(0.0, 1.0);
                shade *= 0.72 + 0.42 * needle - 0.12 * side;
                put(&mut made, x, y, base * shade * (1.0 + 0.25 * shoot));
                continue;
            }
            let side = (at.x - 0.5).abs();
            let rib = (1.0 - side / (0.018 + 0.012 * (1.0 - at.y))).clamp(0.0, 1.0);
            let vein_place = ((at.y - side * 0.9 + 10.0) % 0.11) / 0.11;
            let vein = (1.0 - (vein_place - 0.5).abs() * 14.0).clamp(0.0, 1.0)
                * if side > 0.02 { 1.0 } else { 0.0 }
                * (1.0 - side * 1.2);
            shade *= 1.0 - 0.18 * side * 2.0 + 0.06 * (1.0 - at.y);
            let lighter = 1.0 + 0.35 * rib + 0.16 * vein;
            let yellower = Vec3::ONE.lerp(Vec3::new(1.08, 1.1, 0.85), rib.max(vein * 0.6));
            put(&mut made, x, y, base * shade * lighter * yellower);
        }
    }
    made
}

/// Generates a 2x2 seasonal leaf colour atlas (`2*cell` x `2*cell` texels, default cell 128).
#[must_use]
pub fn leaf_atlas(species: &Species, first: IVec3, last: IVec3, cell: u32) -> Image {
    let cell = cell.max(8);
    let side = cell * 2;
    let mut made = Image {
        width: side,
        height: side,
        rgb: vec![0; (side as usize) * (side as usize) * 3],
    };
    let first_v = first.as_vec3();
    let last_v = last.as_vec3();
    let cell_usize = cell as usize;
    let side_usize = side as usize;
    for slot in 0..4_u32 {
        let share = (slot as f32 + 0.5) / 4.0;
        let mixed = first_v.lerp(last_v, share) + Vec3::splat(0.5);
        let colour = IVec3::new(mixed.x as i32, mixed.y as i32, mixed.z as i32);
        let leaf = leaf_image(species, colour, cell);
        let left = (slot % 2) as usize * cell_usize;
        let top = (1 - slot / 2) as usize * cell_usize;
        for y in 0..cell_usize {
            let src = y * cell_usize * 3;
            let dst = ((top + y) * side_usize + left) * 3;
            made.rgb[dst..dst + cell_usize * 3].copy_from_slice(&leaf.rgb[src..src + cell_usize * 3]);
        }
    }
    made
}

/// Returns the texture stem `<species_id>_<part>` without extension.
#[must_use]
pub fn texture_name(species: &Species, part: &str) -> String {
    format!("{}_{part}", species.id)
}

/// Atomically writes an uncompressed 24-bit TGA image to `path` (`.part` then rename).
pub fn write_tga(image: &Image, path: &Path) -> Result<(), String> {
    let Some(bytes) = image.to_tga_bytes() else {
        return Err(format!("no picture to write to {}", path.display()));
    };
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        let _ = std::fs::create_dir_all(parent);
    }
    let part = Path::new(&format!("{}.part", path.display())).to_path_buf();
    std::fs::write(&part, bytes).map_err(|_| format!("can't write {}", part.display()))?;
    std::fs::rename(&part, path).map_err(|error| format!("can't put {} in place: {error}", path.display()))
}
