// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/heightmapterrain.cpp, editor/editorTerrainStreamer.cpp
//! Corridors: the ground made even along a track or a road, with slopes from its edges to the ground there was.

use rsz_core::glam::DVec2;
use rsz_core::math;

use super::tile::Tile;
use super::{TILE, natural_noise};

/// A point of the axis of a corridor.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CorridorPoint {
    /// Where it is (x, z).
    pub position: DVec2,
    /// The height of the ground there.
    pub height: f64,
    /// From the axis to the edge of the even ground, metres.
    pub half_width: f64,
}

/// How far slopes differ from ones drawn with a ruler. All 0: not at all.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NaturalShape {
    /// Metres the foot of the slopes wanders in and out by.
    pub wander: f64,
    /// About how long its waves are along the line, metres.
    pub scale: f64,
    /// How much gentler the slopes get in places: with 0.2 up to 1:1.8 in place of 1:1.5.
    pub gentler: f64,
    /// Metres the foot is rounded off more, for each metre of the height of the slope.
    pub soften: f64,
    /// Metres the face of the slope is bumpy by.
    pub roughness: f64,
}

impl Default for NaturalShape {
    fn default() -> Self {
        Self {
            wander: 0.0,
            scale: 15.0,
            gentler: 0.0,
            soften: 0.0,
            roughness: 0.0,
        }
    }
}

impl NaturalShape {
    fn is_any(&self) -> bool {
        self.wander > 0.0 || self.gentler > 0.0 || self.soften > 0.0 || self.roughness > 0.0
    }
}

/// The ground along a line made even, at a height and a width, with slopes from its edges.
#[derive(Clone, Debug, PartialEq)]
pub struct Corridor {
    /// Its name.
    pub name: String,
    /// The run of the slopes for each metre of height.
    pub slope: f64,
    /// How far from the edge the slopes end, whether they came to the ground or not, metres.
    pub reach: f64,
    /// Over how many metres the slopes bend.
    pub rounding: f64,
    /// It ends square across its first point, as at a bridge or a tunnel, and doesn't go round it.
    pub open_start: bool,
    /// The same at its last point.
    pub open_end: bool,
    /// How natural the slopes look.
    pub natural: NaturalShape,
    /// Its axis.
    pub points: Vec<CorridorPoint>,
}

impl Default for Corridor {
    fn default() -> Self {
        Self {
            name: String::new(),
            slope: 1.5,
            reach: 60.0,
            rounding: 1.5,
            open_start: false,
            open_end: false,
            natural: NaturalShape::default(),
            points: Vec::new(),
        }
    }
}

impl Corridor {
    /// The box (x, z) it can change the ground in.
    pub fn bounds(&self) -> (DVec2, DVec2) {
        if self.points.is_empty() {
            return (DVec2::ZERO, DVec2::ZERO);
        }
        let mut bounds = (DVec2::MAX, DVec2::MIN);
        for point in &self.points {
            bounds = (bounds.0.min(point.position), bounds.1.max(point.position));
        }
        let margin = DVec2::splat(self.widest() + self.reach);
        (bounds.0 - margin, bounds.1 + margin)
    }

    fn widest(&self) -> f64 {
        self.points
            .iter()
            .fold(0.0, |widest: f64, point| widest.max(point.half_width))
    }
}

/// What a corridor makes of the ground at a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effect {
    /// The height of the ground.
    pub height: f64,
    /// How far the point is out of the even ground; 0 or less on it.
    pub outside: f64,
    /// How far it is from the axis.
    pub distance: f64,
}

/// The side of the squares the stretches of an axis are found by, metres.
const CELL: f64 = 16.0;
/// The most squares the stretches of one axis are put into; one so long isn't of this world.
const MOST_CELLS: usize = 1 << 22;

/// A corridor made ready for many questions.
#[derive(Clone, Debug)]
pub struct CorridorShape<'c> {
    corridor: &'c Corridor,
    widest: f64,
    low: DVec2,
    high: DVec2,
    /// The stretches of the axis by the squares they touch, sorted.
    grid: Vec<((i32, i32), u32)>,
}

/// The stretch of the axis nearest to a point.
struct Nearest {
    distance: f64,
    height: f64,
    half_width: f64,
    found: bool,
}

fn cell_of(along: f64) -> i32 {
    (along / CELL).floor() as i32
}

impl<'c> CorridorShape<'c> {
    /// Makes it ready.
    pub fn new(corridor: &'c Corridor) -> Self {
        let (low, high) = corridor.bounds();
        let mut grid = Vec::new();
        for (index, pair) in corridor.points.windows(2).enumerate() {
            let (a, b) = (pair[0].position, pair[1].position);
            let (from, to) = (a.min(b), a.max(b));
            for x in cell_of(from.x)..=cell_of(to.x) {
                for z in cell_of(from.y)..=cell_of(to.y) {
                    if grid.len() < MOST_CELLS {
                        grid.push(((x, z), index as u32));
                    }
                }
            }
        }
        grid.sort_unstable();
        Self {
            corridor,
            widest: corridor.widest(),
            low,
            high,
            grid,
        }
    }

    /// Whether it may change something in the box.
    pub fn reaches(&self, low: DVec2, high: DVec2) -> bool {
        !self.grid.is_empty() && high.cmpge(self.low).all() && low.cmple(self.high).all()
    }

    /// The ground at the point, where there is a height already. `None` where it changes nothing worth telling.
    pub fn apply(&self, point: DVec2, height: f32) -> Option<f32> {
        let effect = self.evaluate(point, f64::from(height))?;
        ((effect.height - f64::from(height)).abs() >= 0.001).then_some(effect.height as f32)
    }

    /// What it makes of the ground at the point. `None` out of its reach.
    pub fn evaluate(&self, point: DVec2, ground: f64) -> Option<Effect> {
        // NOTE: written so that a point which isn't one is out of reach
        if self.grid.is_empty() || !(point.cmpge(self.low).all() && point.cmple(self.high).all()) {
            return None;
        }
        let reach = self.widest + self.corridor.reach;
        let mut nearest = Nearest {
            distance: reach,
            height: 0.0,
            half_width: 0.0,
            found: false,
        };
        let (from, to) = (point - DVec2::splat(reach), point + DVec2::splat(reach));
        let rows = (cell_of(from.y), cell_of(to.y));
        for x in cell_of(from.x)..=cell_of(to.x) {
            let begin = self.grid.partition_point(|(cell, _)| *cell < (x, rows.0));
            for &(cell, stretch) in &self.grid[begin..] {
                if cell > (x, rows.1) {
                    break;
                }
                self.look_at(stretch as usize, point, &mut nearest);
            }
        }
        nearest.found.then(|| Effect {
            height: self.sloped(point, ground, &nearest),
            outside: nearest.distance - nearest.half_width,
            distance: nearest.distance,
        })
    }

    fn look_at(&self, index: usize, point: DVec2, nearest: &mut Nearest) {
        let points = &self.corridor.points;
        let [Some(a), Some(b)] = [points.get(index), points.get(index + 1)] else {
            return;
        };
        let run = b.position - a.position;
        let length = run.dot(run);
        let along = if length > 1e-12 {
            (point - a.position).dot(run) / length
        } else {
            0.0
        };
        if (self.corridor.open_start && index == 0 && along < 0.0)
            || (self.corridor.open_end && index + 2 == points.len() && along > 1.0)
        {
            return;
        }
        let t = along.clamp(0.0, 1.0);
        let distance = (point - (a.position + run * t)).length();
        if distance < nearest.distance {
            *nearest = Nearest {
                distance,
                height: a.height + (b.height - a.height) * t,
                half_width: a.half_width + (b.half_width - a.half_width) * t,
                found: true,
            };
        }
    }

    /// The height of the ground once the even ground and its slopes are cut into it.
    fn sloped(&self, point: DVec2, ground: f64, nearest: &Nearest) -> f64 {
        let natural = &self.corridor.natural;
        let formation = nearest.height;
        let mut slope = self.corridor.slope.max(0.1);
        let rounding = self.corridor.rounding.max(0.0);
        // eased in, so that the slope begins at the very edge and the foot of the ballast stands on even ground
        let mut beyond = slope_run(nearest.distance - nearest.half_width, rounding);
        // rounded off only away from the even ground, or a shallow cut would sink it
        let mut bend = rounding / slope * (beyond / rounding.max(1e-6)).clamp(0.0, 1.0);
        let fade = if natural.is_any() {
            (beyond / 3.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let noise = |scale, channel| natural_noise(point.x, point.y, scale, channel);
        if fade > 0.0 {
            let smooth = fade * fade * (3.0 - 2.0 * fade);
            beyond = (beyond - natural.wander * noise(natural.scale, 1) * smooth).max(0.0);
            slope *= 1.0 + natural.gentler.max(0.0) * (0.5 + 0.5 * noise(natural.scale * 0.7, 2)) * smooth;
            bend += natural.soften.max(0.0) * (ground - formation).abs().min(6.0) * smooth;
        }
        let mut target = if ground > formation {
            -soft_max(-ground, -(formation + beyond / slope), bend)
        } else {
            soft_max(ground, formation - beyond / slope, bend)
        };
        if fade > 0.0 && natural.roughness > 0.0 {
            // none where the slope meets the ground
            let face = ((target - ground).abs() / 0.5).clamp(0.0, 1.0);
            target += natural.roughness * noise(3.0, 3) * face * fade;
        }
        target
    }
}

/// The larger of the two, with the corner between them rounded off over `k`.
fn soft_max(a: f64, b: f64, k: f64) -> f64 {
    if k <= 1e-6 {
        return a.max(b);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    a.max(b) + h * h * k * 0.25
}

/// How far a slope has run at so many metres out of the edge.
fn slope_run(out: f64, rounding: f64) -> f64 {
    if out <= 0.0 {
        0.0
    } else if rounding <= 1e-6 {
        out
    } else if out < rounding {
        out * out / (2.0 * rounding)
    } else {
        out - 0.5 * rounding
    }
}

/// Cuts the corridors into a square, on top of the ground it had before any (`base`), or of what it has. The order of the
/// corridors doesn't matter: on the even ground of one the nearest counts, elsewhere the highest fill and the lowest cut. Returns
/// whether a height changed.
pub fn carve(tile: &mut Tile, corridors: &[CorridorShape<'_>]) -> bool {
    let low = tile.key.corner();
    let high = low + DVec2::splat(TILE);
    let near: Vec<_> = corridors
        .iter()
        .filter(|shape| shape.reaches(low, high))
        .collect();
    if near.is_empty() {
        return false;
    }
    let (side, step) = (tile.side(), tile.spacing());
    let mut changed = false;
    for index in 0..tile.heights.len() {
        let point = low + DVec2::new((index % side) as f64, (index / side) as f64) * step;
        let ground = tile.base.get(index).or(tile.heights.get(index));
        let ground = f64::from(ground.copied().unwrap_or_default());
        let mut height = carved(&near, point, ground);
        height += f64::from(tile.adjust.get(index).copied().unwrap_or_default());
        if let Some(known) = tile.heights.get_mut(index)
            && *known != height as f32
        {
            *known = height as f32;
            changed = true;
        }
    }
    changed
}

fn carved(corridors: &[&CorridorShape<'_>], point: DVec2, ground: f64) -> f64 {
    let (mut bed, mut fill, mut cut): (Option<Effect>, Option<Effect>, Option<Effect>) = (None, None, None);
    for effect in corridors.iter().filter_map(|shape| shape.evaluate(point, ground)) {
        if effect.outside <= 0.0 {
            if bed.is_none_or(|bed| effect.distance < bed.distance) {
                bed = Some(effect);
            }
        } else if effect.height > ground {
            if fill.is_none_or(|fill| effect.height > fill.height) {
                fill = Some(effect);
            }
        } else if effect.height < ground && cut.is_none_or(|cut| effect.height < cut.height) {
            cut = Some(effect);
        }
    }
    match (bed, fill, cut) {
        (Some(bed), _, _) => bed.height,
        (None, Some(fill), Some(cut)) if fill.outside <= cut.outside => fill.height,
        (None, _, Some(cut)) => cut.height,
        (None, Some(fill), None) => fill.height,
        (None, None, None) => ground,
    }
}

/// The turn of a texture, as its cosine and its sine.
pub(super) fn turned(degrees: f32) -> DVec2 {
    let angle = f64::from(degrees).to_radians();
    DVec2::new(math::cos(angle), math::sin(angle))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::heightmap::TileKey;

    fn corridor(points: &[(f64, f64, f64, f64)]) -> Corridor {
        let points = points.iter().map(|&(x, z, height, half_width)| CorridorPoint {
            position: DVec2::new(x, z),
            height,
            half_width,
        });
        Corridor {
            points: points.collect(),
            ..Corridor::default()
        }
    }

    // test_heightmap_modifier_characterisation.cpp
    fn kind(kind: usize) -> Corridor {
        let mut made = corridor(&[
            (0.0, 0.0, 10.0, 3.5),
            (40.0, 5.0, 12.0, 4.0),
            (80.0, 40.0, 9.0, 5.0),
            (120.0, 45.0, 9.5, 3.0),
        ]);
        match kind {
            1 => (made.open_start, made.open_end) = (true, true),
            2 => (made.rounding, made.slope) = (0.0, 0.05),
            3 => (made.rounding, made.slope, made.reach) = (6.0, 2.5, 25.0),
            4 => {
                made.natural = NaturalShape {
                    wander: 2.0,
                    scale: 12.0,
                    gentler: 0.3,
                    soften: 0.4,
                    roughness: 0.5,
                }
            }
            5 => {
                made.natural = NaturalShape {
                    wander: 1.0,
                    scale: 20.0,
                    ..NaturalShape::default()
                };
                made.open_start = true;
            }
            6 => made.points = corridor(&[(0.0, 0.0, 5.0, 2.0), (0.0, 0.0, 5.0, 2.0)]).points,
            _ => {}
        }
        made
    }

    #[test]
    fn heights_over_a_grid_are_those_of_the_original() {
        let expected = [
            (3435, 14_401_886_570_211_564_182),
            (2350, 8_430_318_391_988_957_180),
            (3435, 17_819_950_502_629_873_010),
            (1225, 13_404_065_309_219_455_510),
            (3435, 10_396_021_175_551_178_853),
            (2905, 5_356_186_972_202_585_410),
            (1370, 3_547_625_243_755_838_897),
        ];
        for (number, expected) in expected.into_iter().enumerate() {
            let corridor = kind(number);
            let shape = CorridorShape::new(&corridor);
            let (mut hash, mut found) = (1_469_598_103_934_665_603_u64, 0);
            let mut mix = |value: f64| {
                hash = (hash ^ (value * 1e5).round() as i64 as u64).wrapping_mul(1_099_511_628_211);
            };
            let mut x = -80.0;
            for _ in 0..39 {
                let mut z = -80.0;
                for _ in 0..35 {
                    for ground in [2.0, 9.7, 10.0, 11.5, 30.0] {
                        let point = DVec2::new(x, z);
                        if let Some(effect) = shape.evaluate(point, ground) {
                            found += 1;
                            [effect.height, effect.outside, effect.distance]
                                .into_iter()
                                .for_each(&mut mix);
                        }
                        mix(shape.apply(point, ground as f32).map_or(-1.0, f64::from));
                    }
                    z += 6.1;
                }
                x += 7.3;
            }
            assert_eq!((found, hash), expected, "kind {number}");
        }
    }

    #[test]
    fn single_points() {
        let corridor = kind(0);
        let shape = CorridorShape::new(&corridor);
        let at = |x, z, ground| {
            let effect = shape.evaluate(DVec2::new(x, z), ground)?;
            Some(format!(
                "{:.9} {:.9} {:.9}",
                effect.height, effect.outside, effect.distance
            ))
        };
        let expected = "11.000000000 -3.750000000 0.000000000";
        assert_eq!(at(20.0, 2.5, 20.0).as_deref(), Some(expected));
        let expected = "7.783778576 5.662024444 9.426639829";
        assert_eq!(at(20.0, 12.0, 3.0).as_deref(), Some(expected));
        assert_eq!(at(20.0, 100.0, 3.0), None);
        assert_eq!(at(-100.0, 0.0, 3.0), None);
        assert_eq!(at(f64::NAN, 0.0, 3.0), None);
        assert!(shape.reaches(DVec2::splat(-10.0), DVec2::splat(10.0)));
        assert!(!shape.reaches(DVec2::splat(500.0), DVec2::splat(510.0)));
    }

    #[test]
    fn a_track_is_carved_into_a_square() {
        let mut tile = Tile::flat(TileKey { x: 0, z: 0 }, 5.0, 10.0);
        let track = corridor(&[(-50.0, 100.0, 13.0, 4.0), (300.0, 100.0, 13.0, 4.0)]);
        let road = corridor(&[(101.0, -50.0, 8.0, 4.0), (101.0, 300.0, 8.0, 4.0)]);
        let of = |corridors: &[&Corridor]| {
            let mut tile = tile.clone();
            let shapes: Vec<_> = corridors
                .iter()
                .map(|corridor| CorridorShape::new(corridor))
                .collect();
            assert!(carve(&mut tile, &shapes));
            tile
        };
        let (one, other) = (of(&[&track, &road]), of(&[&road, &track]));
        assert_eq!(one, other);
        let height = |x, z| one.height(DVec2::new(x, z)).unwrap();
        assert_eq!((height(20.0, 100.0), height(100.0, 20.0)), (13.0, 8.0));
        // on both of them the one whose axis is nearer counts
        assert_eq!(height(100.0, 100.0), 13.0);
        assert_eq!(height(20.0, 200.0), 10.0);
        assert!(!carve(
            &mut tile,
            &[CorridorShape::new(&corridor(&[(5000.0, 0.0, 1.0, 1.0); 2]))]
        ));
        // what was touched up by hand stays on top
        tile.base = tile.heights.clone();
        tile.adjust = vec![0.5; tile.heights.len()];
        carve(&mut tile, &[CorridorShape::new(&track)]);
        assert_eq!(tile.height(DVec2::new(20.0, 100.0)), Some(13.5));
    }
}
