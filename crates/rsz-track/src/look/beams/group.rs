// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/SleeperLayout.cpp
//! The beams of a group of tracks laid together.

use rsz_core::glam::{DVec2, DVec3, dvec2};

use super::super::gauge::{plan, unit};
use super::super::rules::{
    BEAM_OVERHANG_MIN, CROSSING_SINE_MIN, END_GAP, FLANGEWAY, GRID_ANGLE, GUARD_REACH, HALF_WIDTH,
    LENGTH_CAP, PANEL_REACH, PITCH, PITCH_MAX, PITCH_MIN, RAIL_HEAD, RAIL_WEB, SLEEPER_TURN, TIMBER_TURN,
    WIDE_ANGLE,
};
use super::super::world::World;
use super::features::{self, Feature};
use super::lines::{self, Anchor, Band, Crossed, Piece};
use super::paths::{Sampled, angle_between, rotated, turn_off};
use super::{Beam, BeamBox, Laid, PlanGrid};

/// A line of timbers carrying a path: where along it, and which way the line runs.
#[derive(Clone, Copy, Debug)]
struct Line {
    at: f64,
    along: DVec2,
}

struct Group<'a> {
    world: &'a World,
    paths: Vec<Sampled>,
    /// Those of the tracks about them, whose rails and sleepers the beams keep clear of.
    context: Vec<Sampled>,
    features: Vec<Feature>,
    /// The lines carrying each path.
    lines: Vec<Vec<Line>>,
    /// The stretches of each path lines were led along.
    done: Vec<Vec<DVec2>>,
    beams: Vec<(usize, Beam)>,
}

pub(super) fn lay(world: &World, tracks: &[usize]) -> Laid {
    let paths: Vec<Sampled> = tracks.iter().flat_map(|track| world.sampled(*track)).collect();
    let mut around: Vec<usize> = (tracks.iter())
        .flat_map(|track| world.near(*track, 0.5 * LENGTH_CAP + 4.0))
        .filter(|other| !tracks.contains(other) && world.rails[*other].beams.is_some())
        .collect();
    around.sort_unstable();
    around.dedup();
    let context: Vec<Sampled> = around.iter().flat_map(|track| world.sampled(*track)).collect();
    let count = paths.len();
    let mut group = Group {
        world,
        features: features::find(&paths),
        paths,
        context,
        lines: vec![Vec::new(); count],
        done: vec![Vec::new(); count],
        beams: Vec::new(),
    };
    if count > 1 {
        let zones: Vec<_> = (0..count).map(|index| group.zones(index)).collect();
        group.lead_lines(&zones);
    }
    for index in 0..count {
        group.lay_plain(index);
    }
    group.keep_apart();
    group.fill_gaps();
    group.keep_apart();
    group.share_panels();
    let mut laid = Laid::default();
    for track in tracks {
        laid.beams.insert(*track, Vec::new());
    }
    for (owner, beam) in group.beams {
        laid.beams.entry(owner).or_default().push(beam);
    }
    laid
}

/// What is left of stretches once others are taken out, without those shorter than `least`.
fn without(stretches: &[DVec2], taken: &[DVec2], least: f64) -> Vec<DVec2> {
    let mut left = stretches.to_vec();
    for gone in taken {
        left = (left.into_iter())
            .flat_map(|one| {
                if one.y <= gone.x || one.x >= gone.y {
                    return [Some(one), None];
                }
                [
                    (one.x < gone.x).then(|| dvec2(one.x, gone.x)),
                    (one.y > gone.y).then(|| dvec2(gone.y, one.y)),
                ]
            })
            .flatten()
            .collect();
    }
    left.retain(|one| one.y - one.x >= least);
    left
}

impl Group<'_> {
    fn crossings(&self) -> impl Iterator<Item = &Feature> {
        self.features
            .iter()
            .filter(|feature| !feature.frog && !feature.grid)
    }

    /// The stretches of a path where another one runs so near that their plain sleepers would meet. Tracks which cross share the
    /// timbers there, others only where they are too close to part them.
    fn zones(&self, index: usize) -> Vec<DVec2> {
        let path = &self.paths[index];
        path.stretches(|point, direction| {
            self.paths.iter().enumerate().any(|(other_index, other)| {
                if other_index == index || !other.near(point, path.half + other.half + 1.0) {
                    return false;
                }
                let cross = (self.crossings())
                    .any(|f| f.paths == [index, other_index] || f.paths == [other_index, index]);
                if cross {
                    self.world.shares_with(path, point, direction, other)
                } else {
                    other.beside(point, path.shared_spacing(other)).is_some()
                }
            })
        })
    }

    /// Lines of timbers led along the path first by priority with a stretch near another path which no line carries yet.
    fn lead_lines(&mut self, zones: &[Vec<DVec2>]) {
        for _ in 0..1000 {
            let mut best: Option<(usize, DVec2)> = None;
            for (index, zone) in zones.iter().enumerate() {
                let left = without(zone, &self.covered(index), 0.3);
                let longest = left
                    .into_iter()
                    .max_by(|a, b| (a.y - a.x).total_cmp(&(b.y - b.x)));
                if let Some(longest) = longest
                    && best.is_none_or(|(best, _)| self.paths[index].before(&self.paths[best]))
                {
                    best = Some((index, longest));
                }
            }
            let Some((index, stretch)) = best else { break };
            self.lead(index, stretch);
            self.done[index].push(stretch);
        }
    }

    /// Where along a path lines carry it.
    fn distances(&self, index: usize) -> Vec<f64> {
        let mut at: Vec<f64> = self.lines[index].iter().map(|line| line.at).collect();
        at.sort_by(f64::total_cmp);
        at.dedup_by(|next, last| *next - *last < 0.05);
        at
    }

    /// The stretches of a path which are carried, or along which lines were led.
    fn covered(&self, index: usize) -> Vec<DVec2> {
        let mut result = self.done[index].clone();
        let at = self.distances(index);
        for run in at.chunk_by(|a, b| b - a <= 1.6 * PITCH) {
            result.push(dvec2(run[0] - 0.5 * PITCH, run[run.len() - 1] + 0.5 * PITCH));
        }
        result
    }

    /// Where beams must lie: under the rails of a path crossing this one so wide that they lie along the beams.
    fn pins(&self, index: usize) -> Vec<f64> {
        let mut pins = Vec::new();
        for feature in self.features.iter().filter(|feature| feature.grid) {
            for side in (0..2).filter(|side| feature.paths[*side] == index) {
                let other = &self.paths[feature.paths[1 - side]];
                let rail = (0.5 * other.gauge + RAIL_WEB) / grid_sine(feature);
                pins.extend([feature.at[side] - rail, feature.at[side] + rail]);
            }
        }
        pins.sort_by(f64::total_cmp);
        pins
    }

    /// Whether a beam at a distance is a timber of a crossing at a wide angle: laid as a grid, or under its guard rails.
    fn is_crossing_timber(&self, index: usize, distance: f64) -> bool {
        self.features
            .iter()
            .filter(|feature| !feature.frog)
            .any(|feature| {
                let angle = 2.0 * feature.sine.min(1.0).asin();
                let acute = angle.min(std::f64::consts::PI - angle);
                (0..2).filter(|side| feature.paths[*side] == index).any(|side| {
                    let other = &self.paths[feature.paths[1 - side]];
                    let mut reach = 0.0;
                    if feature.grid {
                        reach = (other.half + HALF_WIDTH + END_GAP) / grid_sine(feature);
                    }
                    if acute > WIDE_ANGLE {
                        let gauges = 0.5 * other.gauge + 0.5 * self.paths[index].gauge * acute.cos();
                        reach = reach
                            .max((gauges + FLANGEWAY + RAIL_HEAD + GUARD_REACH) / acute.sin() + HALF_WIDTH);
                    }
                    (distance - feature.at[side]).abs() < reach
                })
            })
    }

    /// The line carrying a path nearest to a distance on a side of it.
    fn line_near(&self, index: usize, distance: f64, side: f64, reach: f64) -> Option<Line> {
        (self.lines[index].iter())
            .filter(|line| (-0.25 * PITCH..=reach).contains(&((line.at - distance) * side)))
            .min_by(|a, b| (a.at - distance).abs().total_cmp(&(b.at - distance).abs()))
            .copied()
    }

    fn frame(&self, index: usize, distance: f64) -> Option<(DVec3, DVec2)> {
        let path = &self.paths[index];
        let segment = &self.world.rails[path.track].paths[path.path];
        let at = |d: f64| segment.point_at(d.clamp(0.0, path.length));
        let forward = plan(at(distance + 0.1) - at(distance - 0.1));
        (forward.length() >= 1e-6).then(|| (at(distance), unit(forward)))
    }

    /// The lines of timbers along a stretch of a path, spread between those carrying it at either end and the pins.
    fn lead(&mut self, index: usize, stretch: DVec2) {
        let length = self.paths[index].length;
        let back = self.line_near(index, stretch.x, -1.0, 2.0 * PITCH);
        let fore = self.line_near(index, stretch.y, 1.0, 2.0 * PITCH);
        // the free ends of the stretch are taken to the ends of the path close to them
        let free = [
            if stretch.x <= 0.01 { 0.0 } else { stretch.x },
            if stretch.y >= length - 0.01 {
                length
            } else {
                stretch.y
            },
        ];
        let anchor = |line: Option<Line>, free: f64| {
            line.map_or(
                Anchor {
                    at: free,
                    offset: 0.5,
                },
                |line| Anchor {
                    at: line.at,
                    offset: 1.0,
                },
            )
        };
        let (start, end) = (anchor(back, free[0]), anchor(fore, free[1]));
        if end.at <= start.at {
            return;
        }
        let mut anchors = vec![start];
        for pin in self.pins(index) {
            // two timbers side by side under a rail running along them, its fastenings on both
            if pin - HALF_WIDTH > start.at + 0.5 * PITCH_MIN
                && pin + HALF_WIDTH < end.at - 0.5 * PITCH_MIN
                && pin - HALF_WIDTH - anchors[anchors.len() - 1].at >= PITCH_MIN
            {
                anchors.extend([-HALF_WIDTH, HALF_WIDTH].map(|off| Anchor {
                    at: pin + off,
                    offset: 0.0,
                }));
            }
        }
        anchors.push(end);
        let mut stations = Vec::new();
        for pair in anchors.windows(2) {
            lines::spread(pair[0], pair[1], &mut stations);
        }
        self.lay_lines(index, &stations, [back, fore], TIMBER_TURN, true);
    }

    /// The lines at distances along a path, turned as the features about them ask, but by no more than the rate from one to the next, nor
    /// from those carrying the path at either end.
    fn lay_lines(&mut self, index: usize, stations: &[f64], ends: [Option<Line>; 2], rate: f64, led: bool) {
        let mut places: Vec<(f64, DVec2, f64)> = Vec::with_capacity(stations.len());
        for station in stations {
            let Some((point, forward)) = self.frame(index, *station) else {
                continue;
            };
            let mut along = forward;
            if led {
                along = features::direction(&self.paths, &self.features, point, forward);
                along = self.whole_at(index, point, [forward, along]).unwrap_or(along);
            }
            places.push((*station, forward, turn_off(forward, along)));
        }
        let limit = |places: &mut dyn Iterator<Item = &mut (f64, DVec2, f64)>, seed: Option<Line>| {
            let mut last: Option<f64> = None;
            let mut rate = rate;
            for (_, forward, turn) in places {
                if last.is_none()
                    && let Some(seed) = seed
                {
                    let turned = turn_off(*forward, seed.along);
                    if !led {
                        // square after three sleepers
                        rate = (turned.abs() / 3.0).max(0.004);
                    }
                    last = Some(turned);
                }
                if let Some(last) = last {
                    *turn = turn.max(last - rate).min(last + rate);
                }
                last = Some(*turn);
            }
        };
        limit(&mut places.iter_mut(), ends[0]);
        limit(&mut places.iter_mut().rev(), ends[1]);
        for (station, forward, turn) in places {
            self.lay_line(index, station, led, rotated(forward, turn));
        }
    }

    /// Whether the paths a line carries are both of a crossing: it lies whole under them then.
    fn is_whole(&self, index: usize, crossed: &[Crossed<'_>]) -> bool {
        let carries = |path: usize| path == index || crossed.iter().any(|c| c.carried && c.index == path);
        self.crossings()
            .any(|feature| carries(feature.paths[0]) && carries(feature.paths[1]))
    }

    /// The way a timber which carries both tracks of a crossing lies: square to the middle between the outermost tracks it carries.
    fn whole_at(&self, index: usize, point: DVec3, line: [DVec2; 2]) -> Option<DVec2> {
        self.crossings().next()?;
        let path = &self.paths[index];
        let [forward, along] = line;
        let across = dvec2(-along.y, along.x);
        let reach = 0.5 * LENGTH_CAP + path.reach;
        let mut crossed = lines::crossings(Some(index), point, [along, across], reach, &self.paths);
        lines::carry(self.world, path, line, &mut crossed, false);
        if !self.is_whole(index, &crossed) {
            return None;
        }
        let (mut low, mut high) = ((0.0, forward), (0.0, forward));
        for crossing in crossed.iter().filter(|crossing| crossing.carried) {
            if crossing.across < low.0 {
                low = (crossing.across, crossing.direction);
            }
            if crossing.across > high.0 {
                high = (crossing.across, crossing.direction);
            }
        }
        Some(rotated(
            forward,
            0.5 * (turn_off(forward, low.1) + turn_off(forward, high.1)),
        ))
    }

    /// The plain sleepers of a path where no timber carries it.
    fn lay_plain(&mut self, index: usize) {
        let length = self.paths[index].length;
        let at = self.distances(index);
        let free = |at: f64| Anchor { at, offset: 0.5 };
        let timber = |at: f64| Anchor { at, offset: 1.0 };
        let mut stretches = Vec::new();
        if let (Some(first), Some(last)) = (at.first(), at.last()) {
            stretches.push((free(0.0), timber(*first)));
            for pair in at.windows(2).filter(|pair| pair[1] - pair[0] > 1.6 * PITCH) {
                stretches.push((timber(pair[0]), timber(pair[1])));
            }
            stretches.push((timber(*last), free(length)));
        } else {
            stretches.push((free(0.0), free(length)));
        }
        for (from, to) in stretches {
            let span = to.at - from.at;
            if span <= 0.0 || span < (from.offset + to.offset - 1.0) * PITCH + 0.5 * PITCH_MIN {
                continue;
            }
            let mut stations = Vec::new();
            lines::spread(from, to, &mut stations);
            let seed = |anchor: Anchor, side: f64| {
                (anchor.offset == 1.0)
                    .then(|| self.line_near(index, anchor.at, side, 0.05))
                    .flatten()
            };
            let ends = [seed(from, 1.0), seed(to, -1.0)];
            self.lay_lines(index, &stations, ends, SLEEPER_TURN, false);
        }
    }

    /// The beams on the line through a point of a path: the timber of a line led along it, or its plain sleeper.
    fn lay_line(&mut self, index: usize, distance: f64, led: bool, along: DVec2) {
        let Some((point, forward)) = self.frame(index, distance) else {
            return;
        };
        let path = &self.paths[index];
        let across = dvec2(-along.y, along.x);
        let reach = 0.5 * LENGTH_CAP + path.reach;
        let line = [along, across];
        let mut members = lines::crossings(Some(index), point, line, reach, &self.paths);
        let others = lines::crossings(None, point, line, reach, &self.context);
        if led {
            // about a crossing all the tracks whose sleepers would meet, elsewhere only those too close to part
            lines::carry(self.world, path, [forward, along], &mut members, false);
            if !self.is_whole(index, &members) {
                members.iter_mut().for_each(|crossing| crossing.carried = false);
                lines::carry(self.world, path, [forward, along], &mut members, true);
            }
        }
        let own_sine = forward.dot(along).abs().max(CROSSING_SINE_MIN);
        let mut bands = vec![Band::new(path, 0.0, own_sine, forward, true)];
        for crossing in members.iter().chain(&others) {
            if crossing.carried
                || (crossing.sine >= CROSSING_SINE_MIN
                    && angle_between(crossing.direction, forward) < GRID_ANGLE)
            {
                bands.push(Band::new(
                    crossing.path,
                    crossing.across,
                    crossing.sine,
                    crossing.direction,
                    crossing.carried,
                ));
            }
        }
        let whole = led && self.is_whole(index, &members);
        let mut pieces = lines::beams_on(&mut bands, whole);
        lines::cut_long(&bands, &mut pieces);
        let ways = ways(&bands, &pieces, along);
        // the way the beam carrying a path alone lies
        let way_for = |path: &Sampled| {
            let of = |piece: &Piece| {
                piece
                    .single
                    .is_some_and(|band| std::ptr::eq(bands[band].path, path))
            };
            pieces.iter().position(of).map_or(along, |i| ways[i])
        };
        let mut laid_lines = Vec::new();
        if led {
            laid_lines.push((index, distance, way_for(path)));
            for crossing in members.iter().filter(|crossing| crossing.carried) {
                laid_lines.push((crossing.index, crossing.at, way_for(crossing.path)));
            }
        }
        // tilted with the cant of the path
        let segment = &self.world.rails[path.track].paths[path.path];
        let (sin, cos) = f64::from(segment.roll_at(distance)).sin_cos();
        let level = |v: DVec2| DVec3::new(v.x, 0.0, v.y);
        let top = point - (level(across) * sin + DVec3::Y * cos) * self.world.seat(path.track);
        let carried = bands.iter().filter(|band| band.carried).count();
        let plain = !path.switch
            && carried == 1
            && pieces.len() == 1
            && !pieces[0].clipped
            && forward.dot(along).abs() > 0.9998
            && !self.is_crossing_timber(index, distance);
        let track = path.track;
        let on = path.path;
        let panel = (bands.iter().filter(|band| band.carried))
            .map(|band| band.path.track)
            .find(|track| self.world.rails[*track].own.names_timbers);
        let mut beams = Vec::new();
        for (piece, way) in pieces.iter().zip(&ways) {
            // turned about where the middle of its track crosses the line
            let centre = piece
                .single
                .filter(|_| *way != along)
                .map_or(0.0, |band| bands[band].centre);
            let tilted = |across: DVec2| level(across) * cos - DVec3::Y * sin;
            let middle = top + tilted(across) * centre;
            let axis = tilted(dvec2(-way.y, way.x));
            beams.push(Beam {
                from: middle + axis * (piece.from - centre),
                to: middle + axis * (piece.to - centre),
                along: level(*way),
                plain: plain && *way == along,
                core: piece.core.map(|core| core - piece.from),
                path: on,
                at: distance,
                panel,
            });
        }
        for (index, at, along) in laid_lines {
            self.lines[index].push(Line { at, along });
        }
        self.beams.extend(beams.into_iter().map(|beam| (track, beam)));
    }

    /// A sleeper put in where a rail goes further without a beam than the pitch lets it.
    fn fill_gaps(&mut self) {
        let boxes: Vec<BeamBox> = self.beams.iter().map(|(_, beam)| BeamBox::of(beam)).collect();
        let mut grid = PlanGrid::new(2.0);
        for (index, beam) in boxes.iter().enumerate() {
            grid.insert(beam.centre, beam.half + HALF_WIDTH, &index);
        }
        let way_at = |rail: DVec2| {
            (grid.at(rail).iter().map(|index| &boxes[*index]))
                .find(|beam| 2.0 * beam.half >= 0.1 && beam.holds(rail))
                .map(|beam| dvec2(-beam.axis.y, beam.axis.x))
        };
        let mut wanted = Vec::new();
        for (index, path) in self.paths.iter().enumerate() {
            let segment = &self.world.rails[path.track].paths[path.path];
            let steps = (path.length / 0.05).ceil().clamp(2.0, 2e6) as usize;
            let mut gaps: Vec<(f64, DVec2)> = Vec::new();
            for side in [-0.5, 0.5] {
                let mut last: Option<(f64, DVec2)> = None;
                for step in 0..=steps {
                    let distance = path.length * step as f64 / steps as f64;
                    let (point, across) = segment.plan_frame(distance);
                    let Some(way) = way_at(plan(point + across * (side * path.gauge))) else {
                        continue;
                    };
                    if let Some((from, their_way)) = last
                        && distance - from > 0.06
                        && distance - from + 2.0 * HALF_WIDTH > 1.25 * PITCH_MAX
                    {
                        let middle = 0.5 * (distance + from);
                        let turned = if their_way.dot(way) < 0.0 { -way } else { way };
                        let along = (their_way + turned).normalize_or(path.heading(middle));
                        if gaps.iter().all(|(at, _)| (at - middle).abs() >= 0.3) {
                            gaps.push((middle, along));
                        }
                    }
                    last = Some((distance, way));
                }
            }
            wanted.extend(gaps.into_iter().map(|(at, along)| (index, at, along)));
        }
        for (index, at, along) in wanted {
            self.lay_line(index, at, false, along);
        }
    }

    /// The timbers whose lines carry no track with a model of timbers of its own are of that of the nearest one with one.
    fn share_panels(&mut self) {
        let middle = |beam: &Beam| plan(0.5 * (beam.from + beam.to));
        let timbers = self.beams.iter().filter(|(_, beam)| !beam.plain);
        let panels: Vec<(DVec2, usize)> = timbers
            .filter_map(|(_, beam)| Some((middle(beam), beam.panel?)))
            .collect();
        if panels.is_empty() {
            return;
        }
        let mut grid: PlanGrid<(DVec2, usize)> = PlanGrid::new(3.0);
        for own in &panels {
            grid.insert(own.0, PANEL_REACH, own);
        }
        for (_, beam) in &mut self.beams {
            if beam.plain || beam.panel.is_some() {
                continue;
            }
            let here = middle(beam);
            beam.panel = (grid.at(here).iter())
                .map(|(at, panel)| (at.distance(here), *panel))
                .filter(|(away, _)| *away < PANEL_REACH)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, panel)| panel);
        }
    }

    /// A beam over one laid before it is shortened, or left out.
    fn keep_apart(&mut self) {
        let mut grid: PlanGrid<BeamBox> = PlanGrid::new(3.0);
        let mut kept = Vec::with_capacity(self.beams.len());
        for (owner, beam) in std::mem::take(&mut self.beams) {
            let length = beam.from.distance(beam.to);
            // nor one of broken numbers
            if length.is_nan() || length < 0.1 {
                continue;
            }
            let clear = |beam: &Beam| {
                let own = BeamBox::of(beam);
                grid.all_about(own.centre, own.half + HALF_WIDTH, |other| own.apart(other))
            };
            let Some(beam) = Some(beam)
                .filter(clear)
                .or_else(|| shortened(&beam, length, &clear))
            else {
                continue;
            };
            let own = BeamBox::of(&beam);
            grid.insert(own.centre, own.half + HALF_WIDTH, &own);
            kept.push((owner, beam));
        }
        self.beams = kept;
    }
}

/// A beam shortened at either end or both, down to the least overhang past the rails it carries, till it is clear of others.
fn shortened(beam: &Beam, length: f64, clear: &dyn Fn(&Beam) -> bool) -> Option<Beam> {
    let direction = (beam.to - beam.from) / length;
    let most = [
        (beam.core[0] - BEAM_OVERHANG_MIN).max(0.0),
        (length - beam.core[1] - BEAM_OVERHANG_MIN).max(0.0),
    ];
    (1..=20)
        .map(|step| most.map(|most| most * f64::from(step) / 20.0))
        .flat_map(|[from, to]| [[0.0, to], [from, 0.0], [from, to]])
        .map(|[from, to]| Beam {
            from: beam.from + direction * from,
            to: beam.to - direction * to,
            core: beam.core.map(|core| core - from),
            plain: false,
            ..*beam
        })
        .find(|beam| clear(beam))
}

/// Of the angle the paths of a grid cross at, no less than that of 30 degrees.
fn grid_sine(feature: &Feature) -> f64 {
    (2.0 * feature.sine.min(1.0).asin()).sin().max(0.5)
}

/// Which way each beam of a line lies. The parts of a timber parted between tracks going apart turn square to their own track, the more
/// the further apart the tracks run.
fn ways(bands: &[Band<'_>], pieces: &[Piece], along: DVec2) -> Vec<DVec2> {
    let way = |piece: &Piece| {
        let own = piece.single?;
        let nearest = (bands.iter().enumerate())
            .filter(|(index, band)| *index != own && band.carried)
            .map(|(_, band)| band)
            .min_by(|a, b| {
                let far = |band: &Band<'_>| (band.centre - bands[own].centre).abs();
                far(a).total_cmp(&far(b))
            })?;
        let own = &bands[own];
        let spacing = (nearest.centre - own.centre).abs() * own.sine.min(nearest.sine);
        let parted = own.path.shared_spacing(nearest.path);
        let touching = own.path.half + nearest.path.half + END_GAP;
        let share = if touching > parted {
            ((spacing - parted) / (touching - parted)).clamp(0.0, 1.0)
        } else {
            1.0
        };
        Some(rotated(along, share * turn_off(along, own.direction)))
    };
    pieces
        .iter()
        .map(|piece| (if pieces.len() < 2 { None } else { way(piece) }).unwrap_or(along))
        .collect()
}
