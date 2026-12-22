// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_joint_jolt.cpp
use super::*;
use crate::num::testing::approx_eps;

/// The computation as the release had it, word for word.
fn as_it_was(v_max: f64, velocity: f64, damage: i32, switch: bool, axle: usize) -> (f64, f64) {
    let safe_clamp = |value: f64, low: f64, high: f64| value.max(low).min(high);
    let headroom = safe_clamp(0.0, v_max, v_max - (velocity + v_max * f64::from(0.32_f32)));
    let jolt = headroom * f64::from(0.05_f32) * f64::from(damage as f32 * 0.25_f32);
    if !switch {
        return (safe_clamp(0.0, 4.0, jolt), 0.0);
    }
    let side = if axle.is_multiple_of(2) { -1.0 } else { 1.0 };
    (safe_clamp(0.0, 2.0, jolt), safe_clamp(0.0, 1.0, jolt) * side)
}

#[test]
fn the_same_to_the_bit_as_the_release() {
    // the top speeds of wagons up to fast units, 0 for a definition which gives none; the speeds over the joints from
    // creeping to over the top speed; the damage flags of the sceneries (31 on all of line 107, 128 derails), and a negative
    // one
    for v_max in [0.0, 20.0, 60.0, 100.0, 120.0, 160.0, 250.0] {
        for speed in [
            0.1, 1.0, 10.0, 33.3, 60.0, 81.6, 100.0, 108.8, 160.0, 200.0, 300.0,
        ] {
            for damage in [0, 1, 2, 4, 7, 31, 128, -4] {
                let jolt = strength(v_max, speed, damage);
                let plain = Shake::on_plain_track(jolt);
                assert_eq!(
                    (plain.vertical, plain.horizontal),
                    as_it_was(v_max, speed, damage, false, 0)
                );
                for axle in 0..4 {
                    let switch = Shake::on_switch(jolt, axle);
                    assert_eq!(
                        (switch.vertical, switch.horizontal),
                        as_it_was(v_max, speed, damage, true, axle)
                    );
                }
            }
        }
    }
}

#[test]
fn a_quarter_of_the_damage_flag_times_0_05_of_the_headroom_under_68_percent_of_the_top_speed() {
    // 100 km/h top speed, 20 km/h: the headroom 100 - (20 + 32) = 48, the jolt 48 * 0.05 * 4 / 4
    approx_eps(strength(100.0, 20.0, 4), 2.4, 1e-6);
    approx_eps(strength(100.0, 20.0, 8), 4.8, 1e-6);
    // slower, a stronger jolt
    assert!(strength(100.0, 10.0, 4) > strength(100.0, 20.0, 4));
    // a track in order has no jolt
    assert_eq!(strength(100.0, 20.0, 0), 0.0);
    // at 68% of the top speed none either
    approx_eps(strength(100.0, 68.0, 4), 0.0, 1e-6);
}

#[test]
fn on_a_plain_track_up_and_down_only_at_most_4() {
    let mild = Shake::on_plain_track(2.4);
    assert_eq!((mild.vertical, mild.horizontal), (2.4, 0.0));
    assert_eq!(Shake::on_plain_track(4.8).vertical, 4.0);
    assert_eq!(Shake::on_plain_track(0.0).vertical, 0.0);
}

#[test]
fn on_a_switch_at_most_2_up_and_down_at_most_1_sideways_the_side_changing_from_axle_to_axle() {
    let strong = Shake::on_switch(4.8, 0);
    assert_eq!((strong.vertical, strong.horizontal), (2.0, -1.0));
    assert_eq!(Shake::on_switch(4.8, 1).horizontal, 1.0);
    assert_eq!(Shake::on_switch(4.8, 2).horizontal, -1.0);
    assert_eq!(Shake::on_switch(4.8, 3).horizontal, 1.0);
    let mild = Shake::on_switch(0.5, 3);
    assert_eq!((mild.vertical, mild.horizontal), (0.5, 0.5));
}

#[test]
fn above_68_percent_of_the_top_speed_the_jolt_goes_below_zero_without_a_lower_limit() {
    // 90 of 100 km/h: the headroom 100 - (90 + 32) = -22, the jolt -22 * 0.05 = -1.1
    let fast = strength(100.0, 90.0, 4);
    approx_eps(fast, -1.1, 1e-6);
    assert_eq!(Shake::on_plain_track(fast).vertical, fast);
    // at the top speed of a 160 km/h vehicle on line 107 (damage 31): -51.2 * 0.05 * 7.75, five times the upper limit
    let top = strength(160.0, 160.0, 31);
    approx_eps(top, -19.84, 1e-6);
    assert_eq!(Shake::on_plain_track(top).vertical, top);
    // on a switch the negative jolt passes too, and turns the side round
    let switch = Shake::on_switch(top, 0);
    assert_eq!((switch.vertical, switch.horizontal), (top, -top));
    // the faster, the stronger downwards
    assert!(strength(160.0, 200.0, 31) < top);
}

#[test]
fn a_vehicle_with_no_top_speed_has_a_jolt_below_zero_at_any_speed() {
    // the headroom is the speed, below zero
    approx_eps(strength(0.0, 10.0, 4), -0.5, 1e-6);
    assert!(strength(0.0, 0.1, 4) < 0.0);
}

#[test]
fn a_negative_damage_flag_turns_the_jolt_round_the_upper_limit_still_holding() {
    // what a scenery's negative damage gives: below 68% of the top speed downwards, above it upwards and capped
    approx_eps(strength(100.0, 20.0, -4), -2.4, 1e-6);
    assert_eq!(Shake::on_plain_track(strength(160.0, 160.0, -31)).vertical, 4.0);
}
