// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/SleeperLines.cpp
//! The lines of beams across the tracks: where they go along the paths, which rails a line takes, and where the beams on it part and end.

use rsz_core::glam::{DVec2, DVec3};

use super::super::gauge::{plan, unit};
use super::super::knots::mix;
use super::super::rules::{
    BEAM_OVERHANG, BEAM_OVERHANG_MIN, COPLANAR, CROSSING_SINE_MIN, END_GAP, GRID_ANGLE, LENGTH_CAP,
    LEVEL_TOLERANCE, PITCH, PITCH_MAX,
};
use super::super::world::World;
use super::paths::{Sampled, angle_between};

/// A place beams are spread from. `offset`: how many steps the first beam is from it: 0 at a beam, 0.5 at a free end, 1 at a timber.
#[derive(Clone, Copy, Debug)]
pub(super) struct Anchor {
    pub at: f64,
    pub offset: f64,
}

/// Where another path crosses the line of a beam.
#[derive(Clone, Copy, Debug)]
pub(super) struct Crossed<'a> {
    pub path: &'a Sampled,
    /// Its number among the paths looked at.
    pub index: usize,
    point: DVec3,
    pub direction: DVec2,
    pub at: f64,
    /// Along the beam, from the path laying it.
    pub across: f64,
    /// Of the angle between the path and the beam.
    pub sine: f64,
    pub carried: bool,
}

/// The stretch of a line the rails of a path take, and how far the beam may reach past them.
#[derive(Clone, Copy, Debug)]
pub(super) struct Band<'a> {
    pub from: f64,
    pub to: f64,
    overhang: f64,
    overhang_min: f64,
    /// Its rails are laid on the line. Else the beam keeps clear of them.
    pub carried: bool,
    pub path: &'a Sampled,
    pub centre: f64,
    pub direction: DVec2,
    pub sine: f64,
}

/// A beam on a line.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Piece {
    pub from: f64,
    pub to: f64,
    /// An end is cut short.
    pub clipped: bool,
    /// The stretch the feet of the rails take.
    pub core: [f64; 2],
    /// The number of the only band it carries.
    pub single: Option<usize>,
}

/// Beams spread evenly between two anchors, one at the first included, one at the last not.
pub(super) fn spread(from: Anchor, to: Anchor, stations: &mut Vec<f64>) {
    let span = to.at - from.at;
    if !(1e-9..1e6).contains(&span) {
        return;
    }
    let ends = from.offset + to.offset;
    let mut count = (span / PITCH + 1.0 - ends).round() as i64;
    if from.offset == 0.5 && to.offset == 0.5 {
        // a track between two others gets a beam however short it is
        count = count.max(1);
    }
    let intervals = |count: i64| (count - 1) as f64 + ends;
    // the rails are carried so far apart at most
    while span / intervals(count) > PITCH_MAX {
        count += 1;
    }
    if count < 1 || intervals(count) <= 0.0 {
        if from.offset == 0.0 {
            stations.push(from.at);
        }
        return;
    }
    let step = span / intervals(count);
    let last = if to.offset == 0.0 { count - 1 } else { count };
    stations.extend((0..last).map(|i| from.at + (from.offset + i as f64) * step));
}

/// The other paths crossing the line through a point. `line`: along the tracks and along the beam.
pub(super) fn crossings<'a>(
    own: Option<usize>,
    point: DVec3,
    line: [DVec2; 2],
    reach: f64,
    paths: &'a [Sampled],
) -> Vec<Crossed<'a>> {
    let [along, across] = line;
    let mut found = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        if own == Some(index) || !path.near(point, reach) {
            continue;
        }
        for (i, pair) in path.points.windows(2).enumerate() {
            let sides = [0, 1].map(|end| plan(pair[end] - point).dot(along));
            if (sides[0] < 0.0) == (sides[1] < 0.0) {
                continue;
            }
            let share = sides[0] / (sides[0] - sides[1]);
            let place = pair[0].lerp(pair[1], share);
            let out = plan(place - point).dot(across);
            let direction = plan(pair[1] - pair[0]);
            if out.abs() > reach
                || (place.y - point.y).abs() > LEVEL_TOLERANCE
                || direction.length_squared() < 1e-12
            {
                continue;
            }
            let direction = unit(direction);
            found.push(Crossed {
                path,
                index,
                point: place,
                direction,
                at: mix(path.distances[i], path.distances[i + 1], share),
                across: out,
                sine: direction.dot(along).abs(),
                carried: false,
            });
        }
    }
    found
}

/// Marks the paths whose rails a line takes: those whose plain sleepers would meet the sleepers of a path it takes already, at a narrow
/// enough angle and in one plane, or too close to be parted. `tight`: only where the sleepers couldn't be laid apart even cut short.
pub(super) fn carry(
    world: &World,
    path: &Sampled,
    line: [DVec2; 2],
    crossed: &mut [Crossed<'_>],
    tight: bool,
) {
    let [forward, along] = line;
    let takes_some =
        |c: &Crossed<'_>| c.sine >= CROSSING_SINE_MIN && angle_between(c.direction, forward) < GRID_ANGLE;
    let mut taken = vec![(
        0.0,
        path.half,
        path.rails,
        forward.dot(along).abs().max(CROSSING_SINE_MIN),
    )];
    loop {
        let mut added = false;
        for crossing in crossed.iter_mut() {
            if crossing.carried || !takes_some(crossing) {
                continue;
            }
            let meets = taken
                .iter()
                .any(|(across, half, rails, sine): &(f64, f64, f64, f64)| {
                    let reach = if tight {
                        crossing.path.rails + rails + 2.0 * BEAM_OVERHANG_MIN + END_GAP
                    } else {
                        crossing.path.half + half + END_GAP
                    };
                    (crossing.across - across).abs() * crossing.sine.min(*sine) < reach
                });
            if !meets
                || (crossing.across.abs() * crossing.sine >= crossing.path.shared_spacing(path)
                    && world.off_plane(crossing.path, crossing.point, path) > COPLANAR)
            {
                continue;
            }
            crossing.carried = true;
            added = true;
            taken.push((
                crossing.across,
                crossing.path.half,
                crossing.path.rails,
                crossing.sine,
            ));
        }
        if !added {
            break;
        }
    }
    // not the rails of a track past those of one it doesn't carry
    loop {
        let blocked = crossed.iter().position(|crossing| {
            crossing.carried
                && crossed.iter().any(|other| {
                    !other.carried
                        && takes_some(other)
                        && other.across * crossing.across > 0.0
                        && other.across.abs() < crossing.across.abs()
                })
        });
        let Some(blocked) = blocked else { break };
        crossed[blocked].carried = false;
    }
}

impl<'a> Band<'a> {
    pub fn new(path: &'a Sampled, across: f64, sine: f64, direction: DVec2, carried: bool) -> Self {
        Self {
            from: across - path.rails / sine,
            to: across + path.rails / sine,
            overhang: BEAM_OVERHANG / sine,
            overhang_min: BEAM_OVERHANG_MIN / sine,
            carried,
            path,
            centre: across,
            direction,
            sine,
        }
    }
}

/// A clamp which takes bounds the wrong way round.
fn clamp(value: f64, low: f64, high: f64) -> f64 {
    value.max(low).min(high)
}

/// The beams on a line: one under all the rails it carries, the ends clear of those it doesn't and of their sleepers. It is parted between
/// two tracks where each keeps its least overhang, unless it is `whole`: about a crossing.
pub(super) fn beams_on(bands: &mut [Band<'_>], whole: bool) -> Vec<Piece> {
    bands.sort_by(|a, b| a.from.total_cmp(&b.from));
    let mut pieces = Vec::new();
    // the beam being laid, with the end of its rails and the overhangs there
    let mut open: Option<(Piece, f64, f64, f64)> = None;
    // the far side of the last rails not carried, and of their sleepers
    let mut fence: Option<(f64, f64)> = None;
    for (index, next) in bands.iter().enumerate() {
        if !next.carried {
            if let Some((mut piece, end, overhang, least)) = open.take() {
                let room = next.from - end - END_GAP;
                let kept = clamp(room - next.overhang, least.min(room), overhang).max(0.0);
                piece.clipped |= kept < overhang;
                piece.to = end + kept;
                piece.core[1] = end;
                pieces.push(piece);
            }
            if fence.is_none_or(|(rails, _)| next.to > rails) {
                fence = Some((next.to, next.to + next.overhang));
            }
            continue;
        }
        let begun = |overhang: f64, clipped: bool| Piece {
            from: next.from - overhang,
            core: [next.from, next.to],
            clipped,
            single: Some(index),
            to: next.to,
        };
        let Some((piece, end, overhang, least)) = &mut open else {
            let start = fence.map_or(next.overhang, |(rails, reach)| {
                let room = next.from - rails - END_GAP;
                clamp(
                    next.from - reach - END_GAP,
                    next.overhang_min.min(room),
                    next.overhang,
                )
                .max(0.0)
            });
            open = Some((
                begun(start, start < next.overhang),
                next.to,
                next.overhang,
                next.overhang_min,
            ));
            continue;
        };
        if !whole && next.from - *end >= *least + next.overhang_min + END_GAP {
            // the room between them shared by their overhangs
            let room = next.from - *end - END_GAP;
            let ours = overhang.min(room * *overhang / (*overhang + next.overhang));
            let theirs = next.overhang.min(room - ours);
            piece.to = *end + ours;
            piece.core[1] = *end;
            piece.clipped |= ours < *overhang;
            pieces.push(*piece);
            open = Some((
                begun(theirs, theirs < next.overhang),
                next.to,
                next.overhang,
                next.overhang_min,
            ));
            continue;
        }
        piece.single = None;
        if next.to > *end {
            (*end, *overhang, *least) = (next.to, next.overhang, next.overhang_min);
        }
    }
    if let Some((mut piece, end, overhang, _)) = open {
        piece.to = end + overhang;
        piece.core[1] = end;
        pieces.push(piece);
    }
    pieces
}

/// Timbers longer than the longest there are cut where the rails they carry are furthest apart.
pub(super) fn cut_long(bands: &[Band<'_>], pieces: &mut Vec<Piece>) {
    let mut index = 0;
    while index < pieces.len() && pieces.len() < 100 {
        let whole = pieces[index];
        let mut widest: Option<(f64, &Band<'_>, &Band<'_>)> = None;
        if whole.to - whole.from > LENGTH_CAP {
            let mut last: Option<&Band<'_>> = None;
            for band in (bands.iter()).filter(|b| b.carried && b.from >= whole.from && b.to <= whole.to) {
                if let Some(last) = last {
                    let gap = band.from - last.to;
                    if gap > widest.map_or(0.0, |(gap, ..)| gap) {
                        widest = Some((gap, last, band));
                    }
                }
                if last.is_none_or(|last| band.to > last.to) {
                    last = Some(band);
                }
            }
        }
        let Some((gap, left, right)) = widest else {
            index += 1;
            continue;
        };
        let room = (gap - END_GAP).max(0.0);
        let ours = left
            .overhang
            .min(room * left.overhang / (left.overhang + right.overhang));
        let theirs = right.overhang.min(room - ours);
        pieces[index] = Piece {
            to: left.to + ours,
            core: [whole.core[0], left.to],
            clipped: true,
            ..whole
        };
        pieces.insert(
            index + 1,
            Piece {
                from: right.from - theirs,
                to: whole.to,
                clipped: true,
                core: [right.from, whole.core[1]],
                single: None,
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beams_keep_the_pitch_between_anchors() {
        for (from, to) in [
            (0.5, 0.5),
            (1.0, 0.5),
            (1.0, 1.0),
            (0.0, 0.5),
            (0.0, 0.0),
            (0.5, 1.0),
        ] {
            for length in [0.05, 0.4, 0.7, 1.9, 7.3, 60.0, 333.3] {
                let mut stations = Vec::new();
                let anchor = |at: f64, offset: f64| Anchor { at, offset };
                spread(anchor(10.0, from), anchor(10.0 + length, to), &mut stations);
                assert!(
                    stations
                        .iter()
                        .all(|at| *at >= 10.0 && *at < 10.0 + length + 1e-9),
                    "{stations:?}"
                );
                assert!(
                    stations
                        .windows(2)
                        .all(|pair| pair[1] - pair[0] <= PITCH_MAX + 1e-9),
                    "{length} {stations:?}"
                );
                if length > 3.0 {
                    assert!(
                        stations.windows(2).all(|pair| pair[1] - pair[0] >= 0.9 * PITCH),
                        "{stations:?}"
                    );
                }
                if from == 0.5 && to == 0.5 {
                    assert!(!stations.is_empty());
                }
            }
        }
        let mut none = Vec::new();
        spread(
            Anchor { at: 1.0, offset: 0.5 },
            Anchor {
                at: f64::NAN,
                offset: 0.5,
            },
            &mut none,
        );
        assert!(none.is_empty());
    }
}
