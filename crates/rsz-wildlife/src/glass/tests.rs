// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/unit/test_glass_insects.cpp, tests/unit/test_wiper_moments.cpp
use super::*;

const FULL: f64 = 100.0 / 3.6;
const ONE: [Option<usize>; BLADES] = [Some(0), None, None, None];

fn near(value: f64, expected: f64) -> bool {
    (value - expected).abs() <= 1e-5 * (1.0 + expected.abs())
}

/// Seconds of driving, a frame of 0.1 s at a time.
fn drive(glasses: &mut GlassInsects, speed: f64, seconds: f64) {
    for _ in 0..(seconds * 10.0 + 0.5) as u32 {
        glasses.drive(true, speed, 0.1);
    }
}

/// A frame of one blade seen from a cab.
fn blade(glasses: &mut GlassInsects, cab: End, time: f64, place: f64) -> Blades {
    *glasses.wipe(time, Some(cab), &[Wiper { place, back: false }], ONE)
}

#[test]
fn only_the_end_the_vehicle_goes_towards_meets_them() {
    let mut glasses = GlassInsects::new();
    drive(&mut glasses, FULL, 60.0);
    assert!(near(glasses.met()[End::Front], 60.0));
    assert_eq!(glasses.met()[End::Rear], 0.0);
    drive(&mut glasses, -FULL, 30.0);
    assert!(near(glasses.met()[End::Front], 60.0));
    assert!(near(glasses.met()[End::Rear], 30.0));
}

#[test]
fn none_below_20_kmh() {
    let mut glasses = GlassInsects::new();
    drive(&mut glasses, 19.0 / 3.6, 60.0);
    drive(&mut glasses, -19.0 / 3.6, 60.0);
    assert_eq!(glasses.met(), ByEnd::new(0.0, 0.0));
    // at 60 km/h half as many as at 100
    drive(&mut glasses, 60.0 / 3.6, 80.0);
    assert!(near(glasses.met()[End::Front], 40.0));
}

#[test]
fn the_cab_is_the_one_the_crew_is_in_else_the_driven_one() {
    use End::{Front, Rear};
    assert_eq!(seen_cab(Some(Front), Some(Front)), Some(Front));
    assert_eq!(seen_cab(Some(Rear), Some(Rear)), Some(Rear));
    assert_eq!(seen_cab(Some(Front), Some(Rear)), Some(Rear));
    assert_eq!(seen_cab(None, Some(Rear)), Some(Rear));
    assert_eq!(seen_cab(Some(Rear), None), Some(Rear));
    assert_eq!(seen_cab(None, None), None);
}

#[test]
fn the_blades_keep_the_insects_of_both_ends_at_their_moments() {
    let mut glasses = GlassInsects::new();
    drive(&mut glasses, FULL, 12.0);
    drive(&mut glasses, -FULL, 3.0);
    let blades = blade(&mut glasses, End::Front, 5.0, 0.0);
    assert_eq!(blades.times()[0][0], 5.0);
    assert!(near(f64::from(blades.met(End::Front)[0][0]), 12.0));
    assert!(near(f64::from(blades.met(End::Rear)[0][0]), 3.0));
}

#[test]
fn each_cab_keeps_the_memory_of_its_own_blades() {
    let mut glasses = GlassInsects::new();
    drive(&mut glasses, FULL, 10.0);
    blade(&mut glasses, End::Front, 5.0, 0.0);
    assert_eq!(blade(&mut glasses, End::Front, 6.0, 0.5).times()[0][0], 6.0);
    // the blades of the rear cab never went
    let rear = blade(&mut glasses, End::Rear, 7.0, 0.5);
    assert_eq!(rear.times()[0][0], -1000.0);
    assert_eq!(rear.met(End::Front)[0][0], -1.0);
    assert_eq!(blade(&mut glasses, End::Rear, 8.0, 0.0).times()[0][0], 8.0);
    // back in the front cab: its glass as its blades left it
    let front = blade(&mut glasses, End::Front, 9.0, 0.5);
    assert_eq!(front.times()[0][0], 6.0);
    assert!(near(f64::from(front.met(End::Front)[0][0]), 10.0));
    assert_eq!(blade(&mut glasses, End::Rear, 10.0, 0.0).times()[0][0], 8.0);
}

#[test]
fn rain_or_winter_washes_them_off() {
    let mut glasses = GlassInsects::new();
    drive(&mut glasses, FULL, 10.0);
    blade(&mut glasses, End::Rear, 5.0, 0.0);
    blade(&mut glasses, End::Front, 6.0, 0.0);
    glasses.drive(false, FULL, 0.1);
    assert_eq!(glasses.met()[End::Front], 0.0);
    let front = *glasses.blades(End::Front);
    assert_eq!(front.met(End::Front)[0][0], -1.0);
    // the moments stay, for the rain
    assert_eq!(front.times()[0][0], 6.0);
    let rear = blade(&mut glasses, End::Rear, 7.0, 0.0);
    assert_eq!(rear.met(End::Front)[0][0], -1.0);
    assert_eq!(rear.met(End::Rear)[0][0], -1.0);
    let summer = Sky::default();
    assert!(meets_insects(&summer));
    assert!(!meets_insects(&Sky {
        season: Season::Winter,
        ..summer
    }));
    assert!(!meets_insects(&Sky {
        falling: Falling::Rain,
        ..summer
    }));
    assert!(!meets_insects(&Sky {
        falling: Falling::Snow,
        ..summer
    }));
}

/// A frame of blade 0 with so many insects met at the front.
fn frame(glasses: &mut GlassInsects, place: f64, time: f64, met: f64) -> Blades {
    glasses.met = ByEnd::new(met, 0.0);
    blade(glasses, End::Front, time, place)
}

#[test]
fn a_blade_resting_in_the_park_keeps_the_moment_it_came_to_rest() {
    let mut glasses = GlassInsects::new();
    for second in 1..=5 {
        frame(&mut glasses, 0.0, f64::from(second), 10.0 * f64::from(second));
    }
    let blades = glasses.blades(End::Front);
    assert_eq!(blades.times()[0][0], 1.0);
    assert_eq!(blades.met(End::Front)[0][0], 10.0);
    assert_eq!(blades.times()[1][0], -1000.0);
}

#[test]
fn a_blade_leaving_the_park_in_one_step_takes_the_moment_of_that_step() {
    let mut glasses = GlassInsects::new();
    frame(&mut glasses, 0.0, 1.0, 10.0);
    frame(&mut glasses, 0.0, 2.0, 20.0);
    let blades = frame(&mut glasses, 0.03125, 3.0, 30.0);
    assert_eq!(blades.times()[0][0], 3.0);
    assert_eq!(blades.met(End::Front)[0][0], 30.0);
}

#[test]
fn the_far_end_reached_rested_at_and_left() {
    let mut glasses = GlassInsects::new();
    assert_eq!(frame(&mut glasses, 0.5, 1.0, 10.0).times()[1][0], -1000.0);
    assert_eq!(frame(&mut glasses, 1.0, 2.0, 20.0).times()[1][0], 2.0);
    assert_eq!(frame(&mut glasses, 1.0, 3.0, 30.0).times()[1][0], 2.0);
    let blades = frame(&mut glasses, 0.96, 4.0, 40.0);
    assert_eq!(blades.times()[1][0], 4.0);
    assert_eq!(blades.met(End::Front)[1][0], 40.0);
    assert_eq!(blades.times()[0][0], -1000.0);
}

#[test]
fn a_change_below_a_millionth_counts_as_rest() {
    let mut glasses = GlassInsects::new();
    frame(&mut glasses, 0.0, 1.0, 10.0);
    assert_eq!(frame(&mut glasses, 1e-7, 2.0, 20.0).times()[0][0], 1.0);
}

#[test]
fn the_channels_follow_the_blades_and_the_empty_ones_know_nothing() {
    let wipers = [
        Wiper {
            place: 0.25,
            back: false,
        },
        Wiper {
            place: 0.75,
            back: true,
        },
    ];
    let mut glasses = GlassInsects::new();
    let blades = *glasses.wipe(1.0, Some(End::Front), &wipers, [Some(0), Some(1), None, Some(7)]);
    assert_eq!(blades.place, [0.25, 1.75, 0.0, 0.0]);
    assert_eq!(blades.times()[0][3], -1000.0);
    assert_eq!(blades.met(End::Front)[1][3], -1.0);
    assert_eq!(blades.last, [Some(0.25), Some(0.75), None, None]);
    let turned = GlassInsects::new()
        .wipe(1.0, Some(End::Front), &wipers, [Some(1), Some(0), None, None])
        .place;
    assert_eq!(turned, [1.75, 0.25, 0.0, 0.0]);
    let broken = [Wiper {
        place: f64::NAN,
        back: true,
    }];
    assert_eq!(GlassInsects::new().wipe(1.0, None, &broken, ONE).place[0], 0.0);
}

fn pane(mask: &dyn Fn(f32, f32) -> [f32; BLADES]) -> Pane<'_> {
    Pane {
        end: Some(End::Front),
        facing: 1.0,
        grid: 60.0,
        mask,
    }
}

fn marks(glasses: &GlassInsects, pane: &Pane<'_>, most: usize) -> Vec<Splat> {
    let mut out = Vec::new();
    splats(glasses, End::Front, pane, most, &mut out);
    out
}

fn no_blade(_: f32, _: f32) -> [f32; BLADES] {
    [0.0; BLADES]
}

#[test]
fn a_glass_gets_dirtier_and_keeps_its_marks() {
    let mut glasses = GlassInsects::new();
    let pane = pane(&no_blade);
    assert!(marks(&glasses, &pane, 10_000).is_empty());
    let mut last: Vec<Splat> = Vec::new();
    for quarter in 1..=4 {
        glasses.met = ByEnd::new(900.0 * f64::from(quarter), 0.0);
        let now = marks(&glasses, &pane, 10_000);
        // each mark stays where it is
        for mark in &last {
            assert!(
                now.iter()
                    .any(|other| other.center == mark.center && other.kind == mark.kind)
            );
        }
        assert!(now.len() > last.len());
        last = now;
    }
    // 3600 cells x 0.15, and 22500 x 0.12 specks
    let insects = last.iter().filter(|mark| mark.kind == MarkKind::Insect).count();
    let specks = last.iter().filter(|mark| mark.kind == MarkKind::Speck).count();
    assert!((430..650).contains(&insects), "{insects}");
    assert!((2400..3000).contains(&specks), "{specks}");
    let huge = last.iter().filter(|mark| mark.kind == MarkKind::Huge).count();
    assert!(huge <= 10);
    assert!(
        last.iter()
            .all(|mark| mark.center.iter().all(|place| (0.0..=1.01).contains(place)))
    );
    assert_eq!(
        marks(&glasses, &pane, 100).len().min(100),
        marks(&glasses, &pane, 100).len()
    );
    // a budget thins all kinds
    let few = marks(&glasses, &pane, 600);
    assert!(few.len() <= 600 && few.iter().any(|mark| mark.kind == MarkKind::Speck));
}

#[test]
fn side_windows_and_the_other_end_stay_clean() {
    let mut glasses = GlassInsects::new();
    drive(&mut glasses, FULL, 3600.0);
    let front = pane(&no_blade);
    assert!(!marks(&glasses, &front, 10_000).is_empty());
    assert!(
        marks(
            &glasses,
            &Pane {
                facing: 0.04,
                ..front
            },
            10_000
        )
        .is_empty()
    );
    assert!(
        marks(
            &glasses,
            &Pane {
                end: Some(End::Rear),
                ..front
            },
            10_000
        )
        .is_empty()
    );
    assert!(!marks(&glasses, &Pane { end: None, ..front }, 10_000).is_empty());
}

#[test]
fn a_blade_takes_the_marks_where_it_goes() {
    let mut glasses = GlassInsects::new();
    glasses.met = ByEnd::new(3600.0, 0.0);
    // the blade goes over the lower half, from the left to the right
    let mask = |x: f32, y: f32| [if y < 0.5 { x.max(0.01) } else { 0.0 }, 0.0, 0.0, 0.0];
    let pane = pane(&mask);
    let below = |marks: &[Splat], from: f32, to: f32| {
        let inside = |mark: &&Splat| {
            mark.kind == MarkKind::Insect && mark.center[1] < 0.47 && (from..to).contains(&mark.center[0])
        };
        marks.iter().filter(inside).count()
    };
    let before = marks(&glasses, &pane, 20_000);
    assert!(
        below(&before, 0.0, 1.0) > 100,
        "nobody knows of the blade: as dirty as the rest"
    );
    let wipe = |glasses: &mut GlassInsects, time, place, back| {
        glasses.wipe(time, Some(End::Front), &[Wiper { place, back }], ONE);
    };
    wipe(&mut glasses, 10.0, 0.0, false);
    wipe(&mut glasses, 10.5, 0.5, false);
    let half = marks(&glasses, &pane, 20_000);
    assert_eq!(below(&half, 0.0, 0.47), 0);
    assert!(below(&half, 0.53, 1.0) > 50, "not there yet");
    wipe(&mut glasses, 11.0, 1.0, false);
    wipe(&mut glasses, 11.5, 0.5, true);
    let after = marks(&glasses, &pane, 20_000);
    assert_eq!(below(&after, 0.0, 1.0), 0);
    let above = |marks: &[Splat]| {
        marks
            .iter()
            .filter(|mark| mark.center[1] > 0.55)
            .copied()
            .collect::<Vec<_>>()
    };
    assert_eq!(above(&before), above(&after));
    // and it gets dirty again
    glasses.met = ByEnd::new(5400.0, 0.0);
    assert!(below(&marks(&glasses, &pane, 20_000), 0.0, 1.0) > 60);
}
