// SPDX-License-Identifier: MPL-2.0
use rsz_core::glam::DVec3;

use super::*;
use crate::input::{Falling, NoWay, Points, Season};
use crate::stance::{Clip, Instance, Stance};

const DT: f64 = 1.0 / 60.0;

fn line() -> Vec<DVec3> {
    (0..300).map(|i| DVec3::Z * (f64::from(i) * 10.0)).collect()
}

fn catenary() -> Vec<Wire> {
    (0..40)
        .map(|i| Wire {
            start: DVec3::new(0.2, 5.7, f64::from(i) * 60.0),
            end: DVec3::new(-0.2, 5.7, f64::from(i + 1) * 60.0),
        })
        .collect()
}

fn clip_of(instance: &Instance) -> Clip {
    match instance.stance {
        Stance::Clip { clip, .. } => clip,
        Stance::Wings(_) => panic!("a bird has clips"),
    }
}

/// Runs the sparrows for so many seconds.
fn run(
    sparrows: &mut Sparrows,
    seconds: f64,
    dt: f64,
    air: &Air<'_>,
    mut watch: impl FnMut(f64, &[Instance]),
) {
    let mut shown = Vec::new();
    for step in 1..=(seconds / dt).round() as u32 {
        sparrows.update(dt, air);
        shown.clear();
        sparrows.show(&mut shown);
        watch(f64::from(step) * dt, &shown);
    }
}

#[test]
fn the_horn_flushes_them_off_the_wires_and_away() {
    let points = line();
    let way = Points {
        points: &points,
        step: 10.0,
        plain: 0.0,
    };
    let wires = catenary();
    let sky = Sky::default();
    let mut flushed = 0;
    for seed in 0..200 {
        let settings = SparrowSettings {
            cross_interval: 0.0,
            ..SparrowSettings::default()
        };
        let mut sparrows = Sparrows::new(seed, settings);
        let train = Train {
            horn: true,
            ..Train::new(1, DVec3::ZERO, DVec3::Z, 0.0, &way)
        };
        let air = Air {
            train: Some(&train),
            wires: &wires,
            camera: DVec3::ZERO,
            sky: &sky,
        };
        // one sounding of the horn is one chance, however long it is
        run(&mut sparrows, 0.2, DT, &air, |_, _| ());
        let count = sparrows.count();
        flushed += u32::from(count > 0);
        if count == 0 {
            continue;
        }
        assert!((15..=30).contains(&count), "{count}");
        if seed > 40 {
            continue;
        }
        let mut most_aside = 0.0_f64;
        run(&mut sparrows, 25.0, DT, &air, |time, shown| {
            for bird in shown {
                assert!(bird.position.is_finite() && bird.position.y > 0.09);
                assert!(bird.roll.abs() <= 50.01_f64.to_radians());
                if time > 1.8 {
                    assert!(
                        (4.0..16.0).contains(&bird.position.y),
                        "{time}: {}",
                        bird.position
                    );
                }
                if time < 1.7 {
                    assert_eq!(clip_of(bird), Clip::SparrowBeating);
                }
                most_aside = most_aside.max(bird.position.x.abs());
            }
        });
        assert!(most_aside > 70.0, "{most_aside}");
        assert_eq!(sparrows.count(), 0, "out of sight");
    }
    // the chance is 0.35
    assert!((50..90).contains(&flushed), "{flushed} of 200");
}

#[test]
fn no_wires_no_day_no_train() {
    let points = line();
    let way = Points {
        points: &points,
        step: 10.0,
        plain: 0.0,
    };
    let wires = catenary();
    let always = SparrowSettings {
        flush_chance: 1.0,
        ..SparrowSettings::default()
    };
    let count = |wires: &[Wire], sky: &Sky, way: &dyn crate::Way| {
        let mut sparrows = Sparrows::new(1, always);
        let train = Train {
            horn: true,
            ..Train::new(1, DVec3::ZERO, DVec3::Z, 0.0, way)
        };
        let air = Air {
            train: Some(&train),
            wires,
            camera: DVec3::ZERO,
            sky,
        };
        sparrows.update(DT, &air);
        let count = sparrows.count();
        sparrows.update(DT, &Air { train: None, ..air });
        assert_eq!(sparrows.count(), 0);
        count
    };
    let day = Sky::default();
    assert!(count(&wires, &day, &way) > 0);
    assert_eq!(count(&[], &day, &way), 0);
    assert_eq!(count(&wires, &Sky { sun: -10.0, ..day }, &way), 0);
    assert_eq!(
        count(
            &wires,
            &Sky {
                falling: Falling::Rain,
                overcast: 1.8,
                ..day
            },
            &way
        ),
        0
    );
    assert_eq!(count(&wires, &day, &NoWay), 0);
    // a wire over the third track or too low isn't one
    let moved = |by: DVec3| -> Vec<Wire> {
        wires
            .iter()
            .map(|wire| Wire {
                start: wire.start + by,
                end: wire.end + by,
            })
            .collect()
    };
    assert!(count(&moved(DVec3::X * 4.5), &day, &way) > 0);
    assert_eq!(count(&moved(DVec3::X * 9.0), &day, &way), 0);
    assert_eq!(count(&moved(DVec3::Y * -2.0), &day, &way), 0);
}

#[test]
fn a_flock_crosses_before_the_train_and_flies_away() {
    let points = line();
    let way = Points {
        points: &points,
        step: 10.0,
        plain: 0.0,
    };
    let sky = Sky::default();
    for (seed, winter) in [(1, false), (2, false), (3, true), (4, true)] {
        let mut sparrows = Sparrows::new(seed, SparrowSettings::default());
        let train = Train::new(1, DVec3::ZERO, DVec3::Z, 20.0, &way);
        assert!(sparrows.cross(&train, winter));
        let count = sparrows.count();
        assert!(if winter {
            (10..=18).contains(&count)
        } else {
            (6..=12).contains(&count)
        });
        let still = Train { speed: 0.0, ..train };
        let air = Air {
            train: Some(&still),
            wires: &[],
            camera: DVec3::ZERO,
            sky: &sky,
        };
        let (mut first, mut over) = (None, None);
        let (mut speed, mut beating, mut bounding) = (0.0_f64, 0, 0);
        let mut last: Vec<DVec3> = Vec::new();
        run(&mut sparrows, 24.0, DT, &air, |time, shown| {
            for (index, bird) in shown.iter().enumerate() {
                if let Some(before) = last.get(index) {
                    speed = speed.max((bird.position - *before).length() / DT);
                }
                *if clip_of(bird) == Clip::SparrowBeating {
                    &mut beating
                } else {
                    &mut bounding
                } += 1;
            }
            last = shown.iter().map(|bird| bird.position).collect();
            if let Some(lead) = shown.first() {
                let side = lead.position.x.signum();
                let start = *first.get_or_insert(side);
                if side != start && over.is_none() {
                    over = Some((time, lead.position));
                }
            }
        });
        // 35 m at 6.5 m/s, about a second before a train at 20 m/s
        let (time, place) = over.expect("it crosses the line");
        assert!((4.0..7.5).contains(&time), "{time}");
        assert!((120.0..200.0).contains(&place.z), "{place}");
        assert!(speed <= 9.0 + 1e-6);
        assert!(beating > 50 && bounding > 50, "{beating} {bounding}");
        assert_eq!(sparrows.count(), 0);
    }
}

#[test]
fn a_flock_flies_alike_at_any_frame_rate() {
    let points = line();
    let way = Points {
        points: &points,
        step: 10.0,
        plain: 0.0,
    };
    let sky = Sky::default();
    let train = Train::new(1, DVec3::ZERO, DVec3::Z, 0.0, &way);
    let air = Air {
        train: Some(&train),
        wires: &[],
        camera: DVec3::ZERO,
        sky: &sky,
    };
    for rate in [15.0, 60.0, 240.0] {
        let mut sparrows = Sparrows::new(5, SparrowSettings::default());
        sparrows.cross(&train, true);
        let mut spread = 0.0_f64;
        run(&mut sparrows, 6.0, 1.0 / rate, &air, |time, shown| {
            if time > 2.0 {
                let middle = shown.iter().map(|bird| bird.position).sum::<DVec3>() / shown.len() as f64;
                spread = shown
                    .iter()
                    .fold(spread, |most, bird| most.max(bird.position.distance(middle)));
            }
        });
        assert!((2.0..9.0).contains(&spread), "{rate}: {spread}");
    }
}

#[test]
fn never_more_birds_than_the_budget() {
    let points = line();
    let way = Points {
        points: &points,
        step: 10.0,
        plain: 0.0,
    };
    let train = Train::new(1, DVec3::ZERO, DVec3::Z, 0.0, &way);
    let wires = catenary();
    let mut sparrows = Sparrows::new(
        1,
        SparrowSettings {
            birds: 32,
            ..SparrowSettings::default()
        },
    );
    for _ in 0..20 {
        sparrows.flush(&train, &wires);
        assert!(sparrows.count() <= 32);
    }
    assert_eq!(sparrows.count(), 32);
    assert!(!sparrows.cross(&train, false));
    let mut ravens = Ravens::new(
        1,
        RavenSettings {
            birds: 20,
            ..RavenSettings::default()
        },
    );
    while ravens.appear(&way, 20.0) {}
    assert!(ravens.count() <= 20);
}

#[test]
fn ravens_cross_the_sky() {
    let points = line();
    let way = Points {
        points: &points,
        step: 10.0,
        plain: 0.0,
    };
    let sky = Sky::default();
    let mut most = 0;
    let (mut beating, mut gliding, mut seen) = (0_u32, 0_u32, 0_u32);
    for seed in 0..5 {
        let mut ravens = Ravens::new(seed, RavenSettings::default());
        let train = Train::new(1, DVec3::ZERO, DVec3::Z, 20.0, &way);
        let air = Air {
            train: Some(&train),
            wires: &[],
            camera: DVec3::Y * 3.0,
            sky: &sky,
        };
        let mut shown: Vec<Instance> = Vec::new();
        for step in 0..60 * 300 {
            ravens.update(DT, &air);
            if step < 60 * 2 {
                assert_eq!(ravens.count(), 0, "the first after 3 s");
            }
            shown.clear();
            ravens.show(&mut shown);
            most = most.max(shown.len());
            for raven in &shown {
                // 15 to 30 m over the line, 4 m up or down in the flock, weaving 0.75 m
                assert!((10.2..34.8).contains(&raven.position.y), "{}", raven.position);
                assert!(raven.roll.abs() < 3.0_f64.to_radians());
                let near = raven.position.length() < 1700.0;
                assert!(near, "{}", raven.position);
                seen += 1;
                match clip_of(raven) {
                    Clip::RavenGliding => gliding += 1,
                    _ => beating += 1,
                }
            }
        }
    }
    assert!((12..=48).contains(&most), "{most}");
    // 9 s of beats and 2.5 s of a glide
    let share = f64::from(gliding) / f64::from(seen);
    assert!((0.15..0.30).contains(&share), "{share}");
    assert!(beating > 0);
}

#[test]
fn ravens_go_away_from_the_train_and_not_at_night() {
    let points = line();
    let way = Points {
        points: &points,
        step: 10.0,
        plain: 0.0,
    };
    let mut away = 0;
    for seed in 0..200 {
        let mut ravens = Ravens::new(seed, RavenSettings::default());
        assert!(ravens.appear(&way, 20.0));
        let mut shown = Vec::new();
        ravens.show(&mut shown);
        away += u32::from(shown[0].yaw.cos() > 0.5);
        assert!((5..=12).contains(&shown.len()));
    }
    // 0.85 x 0.75 of them slant by 35 to 60 degrees
    assert!((105..150).contains(&away), "{away}");
    assert!(!Ravens::new(1, RavenSettings::default()).appear(&NoWay, 20.0));
    let night = Sky {
        sun: -20.0,
        season: Season::Autumn,
        ..Sky::default()
    };
    let train = Train::new(1, DVec3::ZERO, DVec3::Z, 20.0, &way);
    let mut ravens = Ravens::new(1, RavenSettings::default());
    for _ in 0..2000 {
        ravens.update(
            0.05,
            &Air {
                train: Some(&train),
                wires: &[],
                camera: DVec3::ZERO,
                sky: &night,
            },
        );
    }
    assert_eq!(ravens.count(), 0);
}

#[test]
fn a_glide_follows_a_beat_where_the_wings_are() {
    let points = line();
    let way = Points {
        points: &points,
        step: 10.0,
        plain: 0.0,
    };
    let sky = Sky::default();
    let train = Train::new(1, DVec3::ZERO, DVec3::Z, 0.0, &way);
    let air = Air {
        train: Some(&train),
        wires: &[],
        camera: DVec3::ZERO,
        sky: &sky,
    };
    let mut ravens = Ravens::new(
        7,
        RavenSettings {
            flocks: 1,
            ..RavenSettings::default()
        },
    );
    ravens.appear(&way, 0.0);
    let mut last: Vec<Instance> = Vec::new();
    let mut changes = 0;
    for _ in 0..60 * 30 {
        ravens.update(DT, &air);
        let mut shown = Vec::new();
        ravens.show(&mut shown);
        if last.len() == shown.len() {
            for (before, after) in last.iter().zip(&shown) {
                if clip_of(before) == Clip::RavenBeating && clip_of(after) == Clip::RavenGliding {
                    let Stance::Clip { seconds, .. } = before.stance else {
                        unreachable!()
                    };
                    let off = (f64::from(seconds) - 4.16 / 60.0).rem_euclid(1.0 / 3.0);
                    assert!(off > 1.0 / 3.0 - DT - 1e-6 || off < 1e-6, "{off}");
                    changes += 1;
                }
            }
        }
        last = shown;
    }
    assert!(changes > 5);
}
