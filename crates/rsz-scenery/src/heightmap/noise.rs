// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.cpp
//! Noise which is the same at a place every time.

/// -1 to 1 at the corner of the lattice.
fn corner(x: i64, z: i64) -> f64 {
    let mut h =
        (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (z as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h & 0xff_ffff) as f64 / f64::from(0xff_ffff) * 2.0 - 1.0
}

fn octave(u: f64, v: f64) -> f64 {
    let (iu, iv) = (u.floor(), v.floor());
    let (fu, fv) = (u - iu, v - iv);
    let (su, sv) = (fu * fu * (3.0 - 2.0 * fu), fv * fv * (3.0 - 2.0 * fv));
    let (x, z) = (iu as i64, iv as i64);
    let (x1, z1) = (x.wrapping_add(1), z.wrapping_add(1));
    let a = corner(x, z) + (corner(x1, z) - corner(x, z)) * su;
    let b = corner(x, z1) + (corner(x1, z1) - corner(x, z1)) * su;
    a + (b - a) * sv
}

/// Smooth noise of -1 to 1 in waves of about `scale` metres. Another channel gives another one.
pub fn natural_noise(x: f64, z: f64, scale: f64, channel: i32) -> f64 {
    let scale = scale.max(0.5);
    let u = x / scale + f64::from(channel) * 101.7;
    let v = z / scale - f64::from(channel) * 57.3;
    (0.7 * octave(u, v) + 0.3 * octave(u * 2.7 + 17.3, v * 2.7 - 9.1)).clamp(-1.0, 1.0)
}
