// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/brakes.cpp, physics/oerlikonest.cpp, utilities/utilities.h
//! The flow of air through an opening, and the little mathematics of the original which must give the same bits.
//!
//! The names are those of the C++, so that the valves can be read side by side with it. Openings (`s`) are in the
//! original's unit, about the section in cm^2 divided by 10; [`d2a`] makes one from a bore in mm.

/// Below this difference of the pressures, bar, the flow is taken as linear.
const DPL: f64 = 0.25;

/// `std::max`: the first value unless it is less than the second. Unlike `f64::max` it lets a NaN in the first through.
pub fn max(a: f64, b: f64) -> f64 {
    if a < b { b } else { a }
}

/// `std::min`: the first value unless the second is less. Unlike `f64::min` it lets a NaN in the first through.
pub fn min(a: f64, b: f64) -> f64 {
    if b < a { b } else { a }
}

/// `std::clamp`, which lets a NaN through and never panics.
pub fn clamp(value: f64, low: f64, high: f64) -> f64 {
    if value < low {
        low
    } else if high < value {
        high
    } else {
        value
    }
}

/// `std::lround`: the nearest whole number, halves away from zero.
pub fn lround(value: f64) -> i32 {
    value.round() as i32
}

/// The direction of a value: 1 for zero too.
pub fn sign(value: f64) -> f64 {
    if value >= 0.0 { 1.0 } else { -1.0 }
}

/// The opening of a bore of `diameter` mm (`d2A`).
pub fn d2a(diameter: f64) -> f64 {
    diameter * diameter * std::f64::consts::PI / 4000.0
}

/// Whether a handle stands in the detent `detent`: over half a position below it, up to half a position above
/// (`is_EQ`, `EQ`).
pub fn in_detent(position: f64, detent: f64) -> bool {
    position <= detent + 0.5 && position > detent - 0.5
}

/// How strongly the pressure `p2` draws `p1` to it, without a dimension; the control reservoirs of the driver's valves
/// go by it.
pub fn pr(p1: f64, p2: f64) -> f64 {
    let ph = max(p1, p2) + 0.1;
    let pl = p1 + p2 - ph + 0.2;
    (p2 - p1) / (1.13 * ph - pl)
}

/// The flow through the opening `s` between the pressures `p1` and `p2`, per second: positive when `p2` is the higher
/// one, so what goes out of the side of `p2` into the side of `p1`.
pub fn pf(p1: f64, p2: f64, s: f64) -> f64 {
    pf_soft(p1, p2, s, 0.25)
}

/// [`pf`] linear below the difference `dp` of the pressures. The slope of the linear part always comes from 0.25 bar, as
/// in the original, so with another `dp` the flow jumps at it.
pub fn pf_soft(p1: f64, p2: f64, s: f64, dp: f64) -> f64 {
    let ph = max(p1, p2) + 1.0; // absolute
    let pl = p1 + p2 - ph + 2.0;
    let sg = pl / ph;
    let fm = ph * 197.0 * s * sign(p2 - p1); // the most that can flow
    if sg > 0.5 {
        // below the critical ratio
        if ph - pl < dp {
            (1.0 - sg) / DPL * fm * 2.0 * (dp * (ph - dp)).sqrt()
        } else {
            fm * 2.0 * (sg * (1.0 - sg)).sqrt()
        }
    } else {
        fm
    }
}

/// [`pf`] without the linear part. The original means to have one below a ratio of the pressures of 0.001, inside a branch
/// for a ratio over 0.5, so it is never taken.
pub fn pf1(p1: f64, p2: f64, s: f64) -> f64 {
    let ph = max(p1, p2) + 1.0;
    let pl = p1 + p2 - ph + 2.0;
    let sg = pl / ph;
    let fm = ph * 197.0 * s * sign(p2 - p1);
    if sg > 0.5 {
        fm * 2.0 * (sg * (1.0 - sg)).sqrt()
    } else {
        fm
    }
}

/// The flow of a filling valve from `ph` into `pl`, per second and never negative: it closes as `pl` comes within
/// 0.1 bar of `limit`, and is shut from there on.
pub fn pfva(ph: f64, pl: f64, s: f64, limit: f64) -> f64 {
    pfva_soft(ph, pl, s, limit, 0.1)
}

/// [`pfva`] closing over the last `dp` bar.
pub fn pfva_soft(ph: f64, pl: f64, s: f64, limit: f64, dp: f64) -> f64 {
    if limit > pl {
        let limit = limit + 1.0;
        let ph = ph + 1.0;
        let pl = pl + 1.0;
        let mut fm = ph * 197.0 * s;
        if limit - pl < dp {
            fm = fm * (limit - pl) / dp;
        }
        throttled(ph, pl, fm)
    } else {
        0.0
    }
}

/// The flow of a letting out valve from `ph` into `pl`, per second and never negative: it closes as `ph` comes within
/// 0.1 bar of `limit`, and is shut from there on.
pub fn pfvd(ph: f64, pl: f64, s: f64, limit: f64) -> f64 {
    pfvd_soft(ph, pl, s, limit, 0.1)
}

/// [`pfvd`] closing with the slope of `dp`, though always only over the last 0.1 bar, as in the original.
pub fn pfvd_soft(ph: f64, pl: f64, s: f64, limit: f64, dp: f64) -> f64 {
    if limit < ph {
        let limit = limit + 1.0;
        let ph = ph + 1.0;
        let pl = pl + 1.0;
        let mut fm = ph * 197.0 * s;
        if ph - limit < 0.1 {
            fm = fm * (ph - limit) / dp;
        }
        throttled(ph, pl, fm)
    } else {
        0.0
    }
}

/// What of the most flow `fm` goes from the absolute pressure `ph` to `pl`.
fn throttled(ph: f64, pl: f64, fm: f64) -> f64 {
    let sg = min(1.0, pl / ph);
    if sg > 0.5 {
        if ph - pl < DPL {
            (ph - pl) / DPL * fm * 2.0 * (sg * (1.0 - sg)).sqrt()
        } else {
            fm * 2.0 * (sg * (1.0 - sg)).sqrt()
        }
    } else {
        fm
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    // the expected numbers were printed by the C++ functions themselves, compiled apart from the game

    #[test]
    #[allow(clippy::excessive_precision)]
    fn the_same_bits_as_the_original() {
        let cases = [
            (pr(5.0, 4.0), -0.60132291040288688),
            (pr(3.0, 3.2), 0.31796502384737707),
            (pr(2.0, 2.0), 0.0),
            (pf(5.0, 3.5, 0.01), -10.236420272732065),
            (pf(3.5, 5.0, 0.01), 10.236420272732065),
            (pf(5.0, 0.0, 0.01), -11.82),
            (pf(0.0, 3.8, 0.0068), 6.4300799999999994),
            (pf(4.9, 5.0, 0.01), 1.8895576201852047),
            (pf_soft(5.0, 4.9, 0.01, 0.1), -1.2105485698640885),
            (pf_soft(5.0, 4.95, 0.01, 0.1), -0.60527428493205226),
            (pf(0.0, 0.0, 0.1), 0.0),
            (pf(8.0, 5.0, 0.5067), -846.99993824835678),
            (pf1(5.0, 3.5, 0.01), -10.236420272732065),
            (pf1(4.9, 5.0, 0.01), 3.0263714246602262),
            (pf1(5.0, 0.0, 0.024), -28.368000000000002),
            (pf1(5.0, 5.0, 0.024), 0.0),
            (pfva(8.0, 3.0, 0.04, 5.0), 70.920000000000002),
            (pfva(8.0, 4.95, 0.04, 5.0), 33.56870751160956),
            (pfva_soft(5.1, 4.95, 0.04, 5.0, 0.4), 1.116661618396539),
            (pfva(4.0, 4.5, 0.04, 5.0), 0.0),
            (pfva(8.0, 5.0, 0.04, 5.0), 0.0),
            (pfva(8.0, 6.0, 0.04, 7.0), 58.968520415557322),
            (pfvd(5.0, 0.0, 0.04, 4.0), 47.280000000000001),
            (pfvd(4.05, 0.0, 0.04, 4.0), 19.896999999999927),
            (pfvd_soft(4.05, 0.0, 0.04, 4.0, 0.4), 4.9742499999999819),
            (pfvd_soft(4.2, 0.0, 0.04, 4.0, 0.4), 40.976000000000006),
            (pfvd(0.1, 0.0, 0.04, 0.0), 1.9934998369701487),
            (pfvd(0.6, 0.0, 0.04, 0.0), 12.207643507245781),
            (pfvd(4.0, 0.0, 0.04, 4.0), 0.0),
            (pfvd(1.0, 2.0, 0.04, 0.0), 0.0),
            (d2a(10.0), 0.078539816339744828),
            (d2a(7.2), 0.040715040790523724),
        ];
        for (index, (ours, original)) in cases.into_iter().enumerate() {
            assert_eq!(ours, original, "case {index}");
        }
    }

    #[test]
    fn worked_out_by_hand() {
        // critical: all of (5 + 1) * 197 * 0.01
        assert!((pf(0.0, 5.0, 0.01) - 11.82).abs() < 1e-12);
        // 4 to 6 bar absolute, a ratio of 2/3: 6 * 197 * 0.01 * 2 * sqrt(2/3 * 1/3)
        assert!((pf(3.0, 5.0, 0.01) - 11.82 * 2.0 * (2.0_f64 / 9.0).sqrt()).abs() < 1e-12);
    }

    #[test]
    fn detents_and_rounding() {
        assert!(in_detent(1.5, 1.0) && !in_detent(1.5, 2.0) && in_detent(1.500001, 2.0));
        assert_eq!(
            (lround(-1.5), lround(0.5), lround(-0.4), lround(f64::NAN)),
            (-2, 1, 0, 0)
        );
        assert_eq!((sign(0.0), sign(-0.0), sign(-2.0)), (1.0, 1.0, -1.0));
    }

    #[test]
    fn the_library_functions_order_a_nan_as_the_original() {
        assert!(
            max(f64::NAN, 1.0).is_nan() && min(f64::NAN, 1.0).is_nan() && clamp(f64::NAN, 0.0, 1.0).is_nan()
        );
        assert_eq!((max(1.0, f64::NAN), min(1.0, f64::NAN)), (1.0, 1.0));
        assert_eq!(
            (clamp(-1.0, 0.0, 1.0), clamp(2.0, 0.0, 1.0), clamp(0.3, 0.0, 1.0)),
            (0.0, 1.0, 0.3)
        );
    }

    proptest! {
        #[test]
        fn air_goes_from_the_higher_pressure(p1 in 0.0..12.0_f64, p2 in 0.0..12.0_f64, s in 0.0001..0.6_f64) {
            let flow = pf(p1, p2, s);
            prop_assert!(flow.is_finite() && flow * (p2 - p1) >= 0.0);
            prop_assert_eq!(flow, -pf(p2, p1, s));
            prop_assert!(flow.abs() <= (max(p1, p2) + 1.0) * 197.0 * s * (1.0 + 1e-12));
        }

        #[test]
        fn valves_open_one_way(ph in 0.0..12.0_f64, pl in 0.0..12.0_f64, limit in 0.0..12.0_f64) {
            let filling = pfva(ph, pl, 0.04, limit);
            prop_assert!(filling.is_finite() && filling >= 0.0 && (filling == 0.0 || (ph > pl && pl < limit)));
            let emptying = pfvd(ph, pl, 0.04, limit);
            prop_assert!(emptying.is_finite() && emptying >= 0.0 && (emptying == 0.0 || (ph > pl && ph > limit)));
        }
    }
}
