// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/SleeperFeatures.cpp
//! The frogs of the switches and the crossings of the tracks, which the timbers about them turn to.

use rsz_core::glam::{DVec2, DVec3};

use super::super::gauge::{meet, plan, unit};
use super::super::knots::{mix, smoothstep};
use super::super::rules::{END_GAP, FROG_RAMP, GRID_ANGLE, LEVEL_TOLERANCE, PITCH, TURN_MAX};
use super::paths::{Sampled, angle_between};

/// Where two paths meet at an angle, the timbers which carry both lie square to the bisector. Distances are along it from the point.
#[derive(Clone, Debug)]
pub(super) struct Feature {
    pub point: DVec2,
    pub bisector: DVec2,
    /// Of half the angle.
    pub sine: f64,
    /// How far apart the paths run at the point.
    spacing: f64,
    /// Where the timbers begin to turn, where they are square to the bisector, until where, and where square to the tracks again.
    from: f64,
    full: f64,
    until: f64,
    back: f64,
    /// Numbers of the paths, and the distance along each.
    pub paths: [usize; 2],
    pub at: [f64; 2],
    /// The paths go apart from here, rather than cross.
    pub frog: bool,
    /// They cross so wide that the timbers stay square to each.
    pub grid: bool,
    /// The frog of a switch which leads to another track alongside: the timbers stay square to the tracks.
    crossover: bool,
}

/// How far past the timbers the sleepers turn back.
fn turn_length(angle: f64) -> f64 {
    if angle <= TURN_MAX {
        0.05 * PITCH
    } else {
        PITCH * (angle / TURN_MAX).ceil()
    }
}

/// Where the paths of a switch are a gauge apart.
fn frog(paths: &[Sampled], main: usize, branch: usize) -> Option<Feature> {
    let (one, other) = (&paths[main], &paths[branch]);
    let mut last_gap = 0.0;
    for i in 1..other.points.len() {
        let (gap, _) = one.beside(other.points[i], one.gauge + 1.0)?;
        if gap < one.gauge {
            last_gap = gap;
            continue;
        }
        let share = (one.gauge - last_gap) / (gap - last_gap).max(1e-6);
        let distance = mix(other.distances[i - 1], other.distances[i], share);
        let point = plan(other.points[i - 1].lerp(other.points[i], share));
        let (main_at, main_point, main_way) = one.nearest_on(point);
        let way = other.heading(distance);
        let main_way = if main_way.dot(way) < 0.0 {
            -main_way
        } else {
            main_way
        };
        let half = 0.5 * angle_between(main_way, way);
        if half < 0.002 {
            return None;
        }
        let sine = half.sin();
        // until the plain sleepers of the paths wouldn't touch any more
        let until = ((one.half + other.half + END_GAP - one.gauge) / (2.0 * sine)).max(0.0);
        return Some(Feature {
            point: 0.5 * (main_point + point),
            bisector: unit(main_way + way),
            sine,
            spacing: one.gauge,
            from: -FROG_RAMP,
            full: 0.0,
            until,
            back: until + turn_length(half),
            paths: [main, branch],
            at: [main_at, distance],
            frog: true,
            grid: false,
            crossover: false,
        });
    }
    None
}

/// Where two paths of different tracks cross.
fn cross(paths: &[Sampled], left: usize, right: usize, found: &mut Vec<Feature>) {
    let (one, other) = (&paths[left], &paths[right]);
    if one.low.cmpgt(other.high).any() || other.low.cmpgt(one.high).any() {
        return;
    }
    for i in 1..one.points.len() {
        let a0 = plan(one.points[i - 1]);
        let a = plan(one.points[i]) - a0;
        if a0.max(a0 + a).cmplt(other.low).any() || a0.min(a0 + a).cmpgt(other.high).any() {
            continue;
        }
        for j in 1..other.points.len() {
            let b0 = plan(other.points[j - 1]);
            let b = plan(other.points[j]) - b0;
            let Some((u, v)) = meet(a0, a, b0, b, 1e-9) else {
                continue;
            };
            if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                continue;
            }
            let at = [
                mix(one.distances[i - 1], one.distances[i], u),
                mix(other.distances[j - 1], other.distances[j], v),
            ];
            let inside = |at: f64, length: f64| at >= 0.05 && at <= length - 0.05;
            let level = mix(one.points[i - 1].y, one.points[i].y, u)
                - mix(other.points[j - 1].y, other.points[j].y, v);
            // not tracks joined end to end, nor a bridge
            if !inside(at[0], one.length) || !inside(at[1], other.length) || level.abs() > LEVEL_TOLERANCE {
                continue;
            }
            let (way, their_way) = (unit(a), unit(b));
            let their_way = if way.dot(their_way) < 0.0 {
                -their_way
            } else {
                their_way
            };
            let angle = angle_between(way, their_way);
            if angle < 0.01 {
                continue;
            }
            let sine = (0.5 * angle).sin();
            let until = one.touching(other, angle).max(other.touching(one, angle)) / (2.0 * sine);
            let back = until + turn_length(0.5 * angle);
            found.push(Feature {
                point: a0 + a * u,
                bisector: unit(way + their_way),
                sine,
                spacing: 0.0,
                from: -back,
                full: -until,
                until,
                back,
                paths: [left, right],
                at,
                frog: false,
                grid: angle >= GRID_ANGLE,
                crossover: false,
            });
        }
    }
}

/// The stretch square to the bisector ends where either path ends with nothing going on from it.
fn clamp_to_ends(feature: &mut Feature, paths: &[Sampled]) {
    for path in feature.paths {
        let path = &paths[path];
        for end in [path.points[0], path.points[path.points.len() - 1]] {
            let goes_on = paths.iter().any(|other| {
                other.track != path.track
                    && [other.points[0], other.points[other.points.len() - 1]]
                        .iter()
                        .any(|point| plan(*point - end).length() < 0.05)
            });
            if goes_on {
                continue;
            }
            let along = (plan(end) - feature.point).dot(feature.bisector);
            if along > 0.0 {
                feature.until = feature.full.max(feature.until.min(along));
            } else if !feature.frog {
                feature.full = feature.until.min(feature.full.max(along));
            }
        }
    }
    let turn = turn_length(feature.sine.asin());
    feature.back = feature.until + turn;
    if !feature.frog {
        feature.from = feature.full - turn;
    }
}

pub(super) fn find(paths: &[Sampled]) -> Vec<Feature> {
    let mut found = Vec::new();
    for (i, path) in paths.iter().enumerate() {
        if path.switch && path.path == 0 && paths.get(i + 1).is_some_and(|next| next.track == path.track) {
            found.extend(frog(paths, i, i + 1));
        }
        for j in i + 1..paths.len() {
            if paths[j].track != path.track {
                cross(paths, i, j, &mut found);
            }
        }
    }
    for feature in &mut found {
        clamp_to_ends(feature, paths);
    }
    // the two switches of a crossover: the branches of both lie on one line, the main paths side by side
    let ways = |feature: &Feature| [0, 1].map(|i| paths[feature.paths[i]].heading(feature.at[i]));
    let crossovers: Vec<bool> = (found.iter())
        .map(|one| {
            let [main, branch] = ways(one);
            one.frog
                && found.iter().any(|other| {
                    let [their_main, their_branch] = ways(other);
                    let across = main.perp_dot(other.point - one.point).abs();
                    other.frog
                        && paths[one.paths[0]].track != paths[other.paths[0]].track
                        && angle_between(main, their_main) < 0.035
                        && angle_between(branch, their_branch) < 0.035
                        && across > 3.0
                        && across < 8.0
                })
        })
        .collect();
    for (feature, crossover) in found.iter_mut().zip(crossovers) {
        feature.crossover = crossover;
    }
    found
}

/// Which way the beam at a point lies square to: that of the path, turned towards the bisectors of the features about it.
pub(super) fn direction(paths: &[Sampled], features: &[Feature], point: DVec3, forward: DVec2) -> DVec2 {
    let mut weight = 0.0_f64;
    let mut bisectors = DVec2::ZERO;
    for feature in features
        .iter()
        .filter(|feature| !feature.grid && !feature.crossover)
    {
        let offset = plan(point) - feature.point;
        let along = offset.dot(feature.bisector);
        if along <= feature.from || along >= feature.back {
            continue;
        }
        let mut turned = if along < feature.full {
            smoothstep(feature.from, feature.full, along)
        } else if along > feature.until {
            1.0 - smoothstep(feature.until, feature.back, along)
        } else {
            1.0
        };
        // only the beams under these paths turn, not those of the tracks beside
        let out = if feature.frog { along.max(0.0) } else { along.abs() };
        let spacing = feature.spacing + 2.0 * feature.sine * out;
        let reach = 0.5 * spacing + paths[feature.paths[0]].reach + 0.3;
        turned *= 1.0 - smoothstep(reach, reach + 0.5, feature.bisector.perp_dot(offset).abs());
        if turned > 0.0 {
            weight = weight.max(turned);
            bisectors += turned
                * feature.bisector
                * if feature.bisector.dot(forward) >= 0.0 {
                    1.0
                } else {
                    -1.0
                };
        }
    }
    if weight <= 0.0 || bisectors.length() < 1e-9 {
        return forward;
    }
    unit(forward * (1.0 - weight) + unit(bisectors) * weight)
}
