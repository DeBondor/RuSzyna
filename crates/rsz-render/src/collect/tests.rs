// SPDX-License-Identifier: MPL-2.0

use super::*;

#[test]
fn colours_are_linear_with_the_brightness_of_the_material() {
    assert!((tint(Vec3::ONE, None) - Vec3::ONE).length() < 1e-6);
    assert!((tint(Vec3::splat(0.5), Some(0.5)) - Vec3::splat(0.5_f32.powf(2.2))).length() < 1e-6);
    assert!((tint(Vec3::splat(0.5), Some(1.0)) - Vec3::splat(2.0 * 0.5_f32.powf(2.2))).length() < 1e-6);
    assert!(tint(Vec3::ZERO, None).is_finite());
}

#[test]
fn chance_goes_by_the_place_and_the_turn() {
    let at = |x: f64, turn: f64| {
        let place = DMat4::from_translation(DVec3::new(x, 0.0, 50_000.0));
        chance_of(&(place * DMat4::from_rotation_y(turn)))
    };
    assert_eq!(at(10.0, 0.0), at(10.2, 0.001), "it does not change with a little");
    assert_ne!(at(10.0, 0.0), at(11.0, 0.0));
    assert_ne!(at(10.0, 0.0), at(10.0, 0.5));
    // both halves are spread evenly: moments in the lower 15 bits, clips in the upper ones
    for shift in [0, 15] {
        let upper = (0..1000)
            .filter(|&x| at(f64::from(x), 0.0) >> shift & 0x4000 != 0)
            .count();
        assert!((400..600).contains(&upper), "{upper}");
    }
    assert!(chance_of(&DMat4::from_translation(DVec3::NAN)) < 1 << 30);
}

#[test]
fn a_record_has_the_layout_of_the_shader() {
    assert_eq!(size_of::<Record>(), 128);
    let transform = Mat4::from_translation(Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(rows(&transform)[1], [0.0, 1.0, 0.0, 2.0]);
}
