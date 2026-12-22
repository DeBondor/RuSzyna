// SPDX-License-Identifier: MPL-2.0
//! Numbers packed into few bits, as the packed vertices have them.

use rsz_core::glam::Vec4;

/// A half, a floating point number of 16 bits.
pub fn half_to_f32(half: u16) -> f32 {
    let sign = if half & 0x8000 == 0 { 1.0 } else { -1.0 };
    let exponent = i32::from(half >> 10 & 0x1F);
    let fraction = f32::from(half & 0x3FF) / 1024.0;
    sign * match exponent {
        0 => fraction * 2.0_f32.powi(-14),
        31 if fraction == 0.0 => f32::INFINITY,
        31 => f32::NAN,
        _ => (1.0 + fraction) * 2.0_f32.powi(exponent - 15),
    }
}

/// The nearest half. What is too large for one is the largest there is.
pub fn f32_to_half(value: f32) -> u16 {
    let sign = if value.is_sign_negative() { 0x8000 } else { 0 };
    if value.is_nan() {
        return sign;
    }
    let size = value.abs().min(65_504.0);
    // in units of the last place: 2^-24 for the numbers below 2^-14, more and more above
    let exponent = if size < 2.0_f32.powi(-14) {
        -14
    } else {
        (size.to_bits() >> 23) as i32 - 127
    };
    let units = (size * 2.0_f32.powi(10 - exponent)).round_ties_even() as u32;
    // the hidden bit, and a fraction rounded up to 1, add themselves to the exponent
    sign | (((exponent + 14) as u32) << 10).wrapping_add(units) as u16
}

/// Three coordinates of 10 bits and one of 2, from -1 to 1.
pub fn unpack_snorm(packed: u32) -> Vec4 {
    let field = |shift: u32, bits: u32| {
        let value = (packed << (32 - shift - bits)) as i32 >> (32 - bits);
        (value as f32 / ((1 << (bits - 1)) - 1) as f32).max(-1.0)
    };
    Vec4::new(field(0, 10), field(10, 10), field(20, 10), field(30, 2))
}

/// The reverse of [`unpack_snorm`].
pub fn pack_snorm(value: Vec4) -> u32 {
    let field = |value: f32, shift: u32, bits: u32| {
        let steps = (value.clamp(-1.0, 1.0) * ((1 << (bits - 1)) - 1) as f32).round() as i32;
        (steps as u32 & ((1 << bits) - 1)) << shift
    };
    field(value.x, 0, 10) | field(value.y, 10, 10) | field(value.z, 20, 10) | field(value.w, 30, 2)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halves_go_there_and_back() {
        for half in 0..=u16::MAX {
            let value = half_to_f32(half);
            if value.is_finite() {
                assert_eq!(f32_to_half(value), half, "{half:x}");
            }
        }
        for (value, half) in [
            (1.0, 0x3C00),
            (-2.0, 0xC000),
            (0.333_251_95, 0x3555),
            (65_504.0, 0x7BFF),
            (5.960_464_5e-8, 1),
            (1e9, 0x7BFF),
            (0.0, 0),
            // halfway between two: the even one; and just under a power of two
            (1.0 + 1.0 / 2048.0, 0x3C00),
            (1.0 + 3.0 / 2048.0, 0x3C02),
            (1.999_9, 0x4000),
        ] {
            assert_eq!(f32_to_half(value), half, "{value}");
        }
        assert!(half_to_f32(0x7C01).is_nan() && half_to_f32(0xFC00) == f32::NEG_INFINITY);
        assert_eq!(f32_to_half(f32::NAN), 0);
    }

    #[test]
    fn directions_go_there_and_back() {
        let value = Vec4::new(0.6, -0.8, 1.0, -1.0);
        assert!((unpack_snorm(pack_snorm(value)) - value).abs().max_element() < 0.001);
        assert_eq!(unpack_snorm(0b01 << 30 | 511), Vec4::new(1.0, 0.0, 0.0, 1.0));
        // -512 is -1 as well
        assert_eq!(unpack_snorm(0x200 << 10), Vec4::new(0.0, -1.0, 0.0, 0.0));
    }
}
