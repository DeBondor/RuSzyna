// SPDX-License-Identifier: MPL-2.0
//! Wipers which would go into something, or into each other.

use rsz_model::{Geometry, Submodel, Vertex};

use super::clearance::{Depth, depths, nearest, torn};
use super::tests::{GLASS, HALF, bar, cab, found, one_arm};
use super::*;

/// Something which stands still and looks to the front: a strip between two sides, `out` of the glass at each of them.
fn plate(model: &mut Model, [left, right]: [f32; 2], [low, high]: [f32; 2], out: [f32; 2]) {
    let corner = |x: f32, y: f32, z: f32| Vertex {
        position: GLASS + Vec3::new(x, y, z),
        normal: Vec3::Z,
        ..Vertex::default()
    };
    let [a, b] = [corner(left, low, out[0]), corner(right, low, out[1])];
    let [c, d] = [corner(right, high, out[1]), corner(left, high, out[0])];
    let mesh = Geometry::new(vec![a, b, c, a, c, d], None).expect("whole triangles");
    model.add(None, Submodel::new("body", Kind::Mesh(mesh)));
}

fn worst(model: &Model, glass: &GlassOfCab, wipers: &[Wiper]) -> f32 {
    let depths = depths(&[model], glass, wipers);
    depths.iter().map(|Depth { more, .. }| *more).fold(0.0, f32::max)
}

#[test]
fn a_wiper_turns_back_before_a_post_on_the_glass() {
    let mut model = cab(&one_arm());
    let (_, free) = found(&model);
    // so high that no blade is lifted over it
    plate(&mut model, [0.05, 0.12], [-0.6, 0.6], [0.09, 0.09]);
    let (glass, wipers) = found(&model);
    assert!(worst(&model, &glass, &free) > 0.05, "it would go into the post");
    assert!(
        worst(&model, &glass, &wipers) < 0.004,
        "{}",
        worst(&model, &glass, &wipers)
    );
    let reach = |wipers: &[Wiper]| {
        let ends = wipers[0].blade(1.0).map(|end| end.x - GLASS.x);
        ends[0].max(ends[1])
    };
    assert!(
        reach(&free) > 0.3 && (-0.3..0.05).contains(&reach(&wipers)),
        "{}",
        reach(&wipers)
    );
}

#[test]
fn a_blade_is_lifted_over_glass_which_bulges() {
    let mut model = cab(&one_arm());
    let (_, free) = found(&model);
    plate(&mut model, [-0.4, 0.8], [-0.6, 0.6], [0.0, 0.06]);
    let (glass, wipers) = found(&model);
    assert!(worst(&model, &glass, &free) > 0.02, "it would go into the bulge");
    assert!(
        worst(&model, &glass, &wipers) < 0.004,
        "{}",
        worst(&model, &glass, &wipers)
    );
    assert!(
        (wipers[0].turn / free[0].turn - 1.0).abs() < 0.1,
        "and it goes as far as before"
    );
}

/// Two on one glass whose blades lie towards each other when they are parked, one a little over the other.
fn two_which_cross() -> Vec<Vec<Vec3>> {
    [(1.0, -0.33), (-1.0, -0.27)]
        .into_iter()
        .flat_map(|(side, height)| {
            [
                bar([-0.45 * side, -0.55, 0.04], [-0.18 * side, height, 0.02], 0.015),
                bar(
                    [-0.4 * side, height - 0.04, 0.012],
                    [0.04 * side, height + 0.04, 0.012],
                    0.015,
                ),
            ]
        })
        .collect()
}

#[test]
fn two_wipers_on_one_glass_both_move_and_never_touch() {
    let mut model = cab(&two_which_cross());
    let id = model.find("details").expect("it is there");
    model[id].name = "wycieraczki".into();
    let (_, wipers) = found(&model);
    let [one, other] = wipers.as_slice() else {
        panic!("two wipers and not {}", wipers.len())
    };
    for wiper in [one, other] {
        let [from, to] = [0.0, 1.0].map(|along| wiper.blade(along));
        assert!(
            from[0].distance(to[0]).max(from[1].distance(to[1])) > 0.3,
            "{from:?} to {to:?}"
        );
    }
    let parked = nearest(one, other, 0..=0);
    for place in 1..=PLACES {
        let away = nearest(one, other, place..=place);
        assert!(
            away > parked.min(0.05) * 0.7,
            "{away} m at {place} of {PLACES}, parked {parked}"
        );
    }
}

#[test]
fn two_wipers_which_go_over_the_same_glass_never_meet() {
    let mirrored = one_arm().into_iter().map(|bar| {
        let corners = bar
            .into_iter()
            .map(|corner| Vec3::new(2.0 * GLASS.x - corner.x, corner.y, corner.z));
        corners.collect()
    });
    let (_, wipers) = found(&cab(&one_arm()
        .into_iter()
        .chain(mirrored)
        .collect::<Vec<Vec<Vec3>>>()));
    let [one, other] = wipers.as_slice() else {
        panic!("two wipers and not {}", wipers.len())
    };
    for place in 0..=PLACES {
        let away = nearest(one, other, place..=place);
        assert!(away > 0.045, "{away} m at {place} of {PLACES}");
    }
    assert!(
        one.turn.abs().min(other.turn.abs()) > 0.5,
        "{} {}",
        one.turn,
        other.turn
    );
}

#[test]
fn a_wiper_turns_at_the_frame_and_not_in_the_middle_of_the_glass() {
    // the glass goes on behind the frame, so by the glass alone the axle would be at the lower end
    let mut model = cab(&[bar([-0.3, 0.14, 0.02], [-0.38, -0.33, 0.02], 0.02)]);
    plate(&mut model, [-1.0, 1.0], [0.12, 0.6], [0.015, 0.015]);
    let (_, wipers) = found(&model);
    let [wiper] = wipers.as_slice() else {
        panic!("one wiper and not {}", wipers.len())
    };
    let pivot = (wiper.pivot - GLASS).truncate();
    assert!(pivot.y > 0.08, "{pivot}");
}

#[test]
fn on_glass_without_a_frame_a_wiper_turns_at_the_end_of_its_arm() {
    let mut model = cab(&[
        bar([0.1, -0.05, 0.03], [-0.05, 0.17, 0.03], 0.012),
        bar([-0.11, 0.258, 0.012], [0.01, 0.082, 0.012], 0.012),
    ]);
    let id = model.find("details").expect("it is there");
    model[id].name = "wycieraczka".into();
    let (_, wipers) = found(&model);
    let [wiper] = wipers.as_slice() else {
        panic!("one wiper and not {}", wipers.len())
    };
    let pivot = (wiper.pivot - GLASS).truncate();
    assert!(
        pivot.distance(rsz_core::glam::Vec2::new(0.1, -0.05)) < 0.03,
        "{pivot}"
    );
}

#[test]
fn an_arm_which_stands_out_goes_with_its_blade() {
    let bars = [
        bar([-0.45, -HALF.y + 0.02, 0.29], [-0.7, -0.02, 0.03], 0.02),
        bar([-0.7, -0.25, 0.012], [-0.7, 0.25, 0.012], 0.02),
    ];
    let (_, wipers) = found(&cab(&bars));
    let taken = |wiper: &Wiper| {
        wiper
            .pieces
            .iter()
            .map(|piece| piece.triangles.len())
            .sum::<usize>()
    };
    assert_eq!(wipers.iter().map(taken).collect::<Vec<_>>(), [24]);
    // but nothing which stands out so far is a wiper itself
    let (_, wipers) = found(&cab(&[bar([-0.7, -0.25, 0.3], [-0.7, 0.25, 0.3], 0.02)]));
    assert!(wipers.is_empty());
}

/// Two long rods from above the glass to a short blade, each with a hub around its axle, and what drives them behind the glass.
fn rods_with_hubs(is_split: bool) -> Vec<Vec<Vec3>> {
    let rod = |by: f32| {
        let at = |share: f32, z: f32| [-0.2 + by - 0.42 * share, 0.5 - 0.5 * share, z];
        let mut bars = vec![bar([-0.215 + by, 0.5, 0.05], [-0.185 + by, 0.5, 0.05], 0.03)];
        if is_split {
            bars.extend([
                bar(at(0.0, 0.05), at(0.4, 0.045), 0.012),
                bar(at(0.38, 0.058), at(1.0, 0.03), 0.012),
            ]);
        } else {
            bars.push(bar(at(0.0, 0.05), at(1.0, 0.03), 0.012));
        }
        bars
    };
    let blade = [
        bar([-0.63, 0.0, 0.03], [-0.55, 0.0, 0.03], 0.012),
        bar([-0.59, -0.2, 0.012], [-0.59, 0.2, 0.012], 0.012),
    ];
    let motor = [bar([-0.32, 0.5, -0.1], [0.0, 0.5, -0.1], 0.08)];
    [&blade[..], &rod(0.0), &rod(0.06), &motor].concat()
}

#[test]
fn rods_turn_about_their_hubs_and_never_leave_the_blade() {
    for (is_split, bars) in [(false, 6), (true, 8)] {
        let mut model = cab(&rods_with_hubs(is_split));
        let id = model.find("details").expect("it is there");
        // only their name tells that what is beside the glass belongs to them
        model[id].name = "wycieraczki".into();
        let (_, wipers) = found(&model);
        let [wiper] = wipers.as_slice() else {
            panic!("one wiper and not {}", wipers.len())
        };
        // the rods are longer than the blade, and are not taken for it
        assert!(wiper.has_rods);
        let [low, high] = wiper.blade(1.0);
        assert!(
            (low.x - high.x).abs() < 0.02 && (low.y - high.y).abs() > 0.3,
            "{low} {high}"
        );
        let pivot = (wiper.pivot - GLASS).truncate();
        assert!(
            pivot.distance(rsz_core::glam::Vec2::new(-0.17, 0.5)) < 0.01,
            "{pivot}"
        );
        assert!(
            torn(&[&model], wiper) < 0.012,
            "{} m apart",
            torn(&[&model], wiper)
        );
        // all of it goes but the motor, which is the last of the submodel
        let taken = || wiper.pieces.iter().flat_map(|piece| &piece.triangles);
        assert_eq!(taken().count(), bars * 12);
        let all = model[id].geometry().expect("triangles").indices().len() / 3;
        assert!(taken().all(|own| (*own as usize) < all - 12), "the motor moves");
    }
}
