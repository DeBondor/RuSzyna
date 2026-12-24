// SPDX-License-Identifier: MPL-2.0
//! Ballast without the sleepers painted on it. The textures of classic sceneries show stones with sleepers across; where real sleepers are
//! laid, those would show between them. They are found by coming again and again along the track, and the stones between them are laid
//! over them, with all that grows there.

use rsz_track::look::SleeperKind;

/// Columns a picture is looked at in, along its width.
const COLUMNS: usize = 32;
/// Parts of the way from one sleeper to the next.
const PARTS: usize = 24;
/// The most sleepers along a picture, and the least.
const MOST: usize = 40;
const LEAST: usize = 2;
/// So much of the changes along the picture has to come from sleepers, and of a brightness of 255 they change at least the second.
const SHARE: f32 = 0.3;
const VISIBLE: f32 = 2.5;

/// The sleepers painted on a picture. All places are shares of its width or of its height, so that they hold for the other pictures of a
/// material as well.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Painted {
    /// How many there are along the picture.
    count: usize,
    /// Where one begins on the way from one to the next, and how wide it is.
    from: f32,
    width: f32,
    /// The columns they lie in.
    across: [f32; 2],
    /// They are lighter than the stones.
    light: bool,
}

/// The mean brightness of each row between two columns.
fn rows(rgba: &[u8], width: usize, from: usize, to: usize) -> Vec<f32> {
    let row = |row: &[u8]| {
        let (mut sum, mut count) = (0_u32, 0_u32);
        for pixel in row[from * 4..to * 4].as_chunks::<4>().0 {
            if pixel[3] > 100 {
                sum += u32::from(pixel[0]) + 2 * u32::from(pixel[1]) + u32::from(pixel[2]);
                count += 4;
            }
        }
        if count == 0 {
            f32::NAN
        } else {
            sum as f32 / count as f32
        }
    };
    rgba.chunks_exact(width * 4).map(row).collect()
}

/// The mean of each part of the way from one sleeper to the next, if there were so many.
fn folded(rows: &[f32], count: usize) -> [f32; PARTS] {
    let mut sums = [(0.0_f32, 0.0_f32); PARTS];
    for (at, value) in rows.iter().enumerate().filter(|(_, value)| value.is_finite()) {
        let along = at as f32 * count as f32 / rows.len() as f32;
        let sum = &mut sums[((along.fract() * PARTS as f32) as usize).min(PARTS - 1)];
        *sum = (sum.0 + value, sum.1 + 1.0);
    }
    sums.map(|(sum, count)| if count > 0.0 { sum / count } else { f32::NAN })
}

fn spread(values: &[f32]) -> (f32, f32) {
    let known = || values.iter().copied().filter(|value| value.is_finite());
    let count = known().count().max(1) as f32;
    let mean = known().sum::<f32>() / count;
    (
        mean,
        known().map(|value| (value - mean).powi(2)).sum::<f32>() / count,
    )
}

/// Looks for sleepers on a picture with four bytes a pixel.
pub fn find(rgba: &[u8], width: usize, height: usize) -> Option<Painted> {
    if width < COLUMNS || height < 4 * LEAST || rgba.len() < width * height * 4 {
        return None;
    }
    let rgba = &rgba[..width * height * 4];
    let column = |share: f32| (share * width as f32) as usize;
    // whatever the picture is laid out like, the middle of the track is in its middle
    let middle = rows(rgba, width, column(0.42), column(0.58));
    let (_, all) = spread(&middle);
    let most = MOST.min(height / 6);
    let strength: Vec<f32> = (LEAST..=most)
        .map(|count| spread(&folded(&middle, count)).1)
        .collect();
    let best = strength.iter().copied().fold(0.0, f32::max);
    if best < all * SHARE || best.sqrt() < VISIBLE {
        return None;
    }
    // half as many come again as well, so the most of those as strong as the strongest are meant
    let count = LEAST + strength.iter().rposition(|own| *own >= best * 0.8)?;
    let parts = folded(&middle, count);
    let (mut low, mut high) = (f32::INFINITY, f32::NEG_INFINITY);
    for part in parts.iter().filter(|part| part.is_finite()) {
        (low, high) = (low.min(*part), high.max(*part));
    }
    let limit = (low + high) * 0.5;
    // the stones are those which look like what is beside the sleepers
    let beside = [
        rows(rgba, width, 0, column(0.12)),
        rows(rgba, width, column(0.88), width),
    ]
    .concat();
    let beside = spread(&beside).0;
    let lighter = parts.iter().filter(|part| **part > limit).count();
    let light = if beside.is_finite() && (beside - limit).abs() > (high - low) * 0.1 {
        beside < limit
    } else {
        // a sleeper is narrower than the way to the next one
        lighter * 2 <= PARTS
    };
    let is_sleeper = |part: usize| (parts[part % PARTS] > limit) == light;
    // the longest run, which may go over the end of the way
    let (mut from, mut wide) = (0, 0);
    for start in (0..PARTS).filter(|start| !is_sleeper(start + PARTS - 1)) {
        let run = (0..PARTS).take_while(|at| is_sleeper(start + at)).count();
        if run > wide {
            (from, wide) = (start, run);
        }
    }
    if wide == 0 || wide * 4 > PARTS * 3 {
        return None;
    }
    // how far to each side: as far as the columns change as those in the middle do
    let step = width / COLUMNS;
    let changes = |number: usize| {
        let own = folded(&rows(rgba, width, number * step, (number + 1) * step), count);
        let part = |of: bool| {
            let some: Vec<f32> = (0..PARTS)
                .filter(|part| {
                    let run = (0..wide).any(|at| (from + at) % PARTS == *part);
                    run == of
                })
                .map(|part| own[part])
                .collect();
            spread(&some).0
        };
        (part(true) - part(false)) * if light { 1.0 } else { -1.0 }
    };
    let shown: Vec<bool> = (0..COLUMNS)
        .map(|number| changes(number) > (high - low) * 0.25)
        .collect();
    let half = COLUMNS / 2;
    // under the rails, whose shadow is painted as well, they are hard to see
    let reach = |columns: &mut dyn Iterator<Item = usize>| {
        let (mut last, mut gap) = (None, 0);
        for at in columns {
            (last, gap) = if shown[at] { (Some(at), 0) } else { (last, gap + 1) };
            if gap > 4 {
                break;
            }
        }
        last
    };
    let (left, right) = (reach(&mut (0..half).rev())?, reach(&mut (half..COLUMNS))?);
    let edge = 1.0 / PARTS as f32;
    Some(Painted {
        count,
        // their shadows and rounded edges go with them
        from: from as f32 * edge - edge,
        width: (wide as f32 * edge + 2.0 * edge).min(0.8),
        across: [
            left.saturating_sub(1) as f32 / COLUMNS as f32,
            (right + 2).min(COLUMNS) as f32 / COLUMNS as f32,
        ],
        light,
    })
}

impl Painted {
    /// What they are made of: concrete is lighter than the stones, tarred wood darker.
    pub fn kind(&self) -> SleeperKind {
        if self.light {
            SleeperKind::Concrete
        } else {
            SleeperKind::Timber
        }
    }

    /// Lays the stones on both sides of each sleeper over it, turned over, so that no edge shows. `normals`: the picture has the directions
    /// of the surface, which turn round with it.
    pub fn cover(&self, rgba: &mut [u8], width: usize, height: usize, normals: bool) {
        if rgba.len() < width * height * 4 || height == 0 {
            return;
        }
        let source = rgba.to_vec();
        let way = height as f32 / self.count as f32;
        let columns = self
            .across
            .map(|share| ((share * width as f32) as usize).min(width));
        // what is left between two of them, in rows
        let between = (way * (1.0 - self.width)).max(1.0);
        for y in 0..height {
            let along = (y as f32 / way - self.from).rem_euclid(1.0);
            if along >= self.width {
                continue;
            }
            let (behind, ahead) = (along * way, (self.width - along) * way);
            // there and back over the stones, if they are fewer than the sleeper is wide
            let fold = |away: f32| {
                let turn = away.rem_euclid(2.0 * between);
                if turn > between {
                    2.0 * between - turn
                } else {
                    turn
                }
            };
            let row = |by: f32| (y as f32 + by).round().rem_euclid(height as f32) as usize % height;
            let sources = [row(-behind - 1.0 - fold(behind)), row(ahead + 1.0 + fold(ahead))];
            // over the middle third the one goes over into the other
            let share = ((along / self.width - 0.35) / 0.3).clamp(0.0, 1.0);
            for x in columns[0]..columns[1] {
                let [a, b] = sources.map(|row| (row * width + x) * 4);
                let at = (y * width + x) * 4;
                for part in 0..3 {
                    let (a, b) = (f32::from(source[a + part]), f32::from(source[b + part]));
                    let mixed = (a + (b - a) * share).round() as u8;
                    rgba[at + part] = if normals && part == 1 { 255 - mixed } else { mixed };
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grain(x: usize, y: usize) -> f32 {
        let mut state = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
        state = (state ^ (state >> 15)).wrapping_mul(0x2c1b_3c6d);
        (state >> 24) as f32 / 255.0
    }

    const SIZE: (usize, usize) = (256, 256);

    /// Stones of all shades with sleepers from 0.25 to 0.75 of the width, 8 of them, 14 of 32 rows wide.
    fn painted(sleeper: u8, stones: u8) -> Vec<u8> {
        let pixel = |at: usize| {
            let (x, y) = (at % SIZE.0, at / SIZE.0);
            let is_sleeper = (64..192).contains(&x) && (y + 5) % 32 < 14;
            let shade = if is_sleeper {
                sleeper
            } else {
                stones + (grain(x / 3, y / 3) * 60.0) as u8
            };
            [shade, shade, shade, 255]
        };
        (0..SIZE.0 * SIZE.1).flat_map(pixel).collect()
    }

    #[test]
    fn sleepers_are_found_and_covered() {
        for (sleeper, stones, kind) in [(210, 70, SleeperKind::Concrete), (40, 110, SleeperKind::Timber)] {
            let mut picture = painted(sleeper, stones);
            let found = find(&picture, SIZE.0, SIZE.1).expect("they are plain to see");
            assert_eq!((found.count, found.kind()), (8, kind));
            assert!(found.across[0] <= 0.25 && found.across[1] >= 0.75, "{found:?}");
            let before = picture.clone();
            found.cover(&mut picture, SIZE.0, SIZE.1, false);
            let left = picture
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|pixel| pixel[0] == sleeper);
            assert_eq!(left.count(), 0);
            // what lies beside them stays as it was
            let edge = |picture: &[u8]| {
                let rows = picture.as_chunks::<{ SIZE.0 * 4 }>().0.iter();
                rows.flat_map(|row| row[..40 * 4].to_vec()).collect::<Vec<_>>()
            };
            assert_eq!(edge(&picture), edge(&before));
            assert_eq!(find(&picture, SIZE.0, SIZE.1), None);
        }
    }

    #[test]
    fn stones_alone_have_no_sleepers() {
        let picture: Vec<u8> = (0..SIZE.0 * SIZE.1)
            .flat_map(|at| {
                let shade = 60 + (grain(at % SIZE.0 / 2, at / SIZE.0 / 2) * 120.0) as u8;
                [shade, shade, shade, 255]
            })
            .collect();
        assert_eq!(find(&picture, SIZE.0, SIZE.1), None);
        assert_eq!(find(&[90; 256 * 256 * 4], 256, 256), None);
        assert_eq!(find(&[], 0, 0), None);
    }

    #[test]
    fn directions_turn_round_and_holes_stay() {
        let found = find(&painted(210, 70), SIZE.0, SIZE.1).expect("they are plain to see");
        let mut normals = [[100, 200, 255, 0]; SIZE.0 * SIZE.1].concat();
        found.cover(&mut normals, SIZE.0, SIZE.1, true);
        let at = |x: usize, y: usize| normals[(y * SIZE.0 + x) * 4..][..4].to_vec();
        assert_eq!(at(128, 3), [100, 55, 255, 0], "over a sleeper");
        assert_eq!(at(128, 20), [100, 200, 255, 0], "between two");
        // a picture of another size takes the same places
        let mut small = vec![7; 64 * 32 * 4];
        found.cover(&mut small, 64, 32, false);
        assert_eq!(small.len(), 64 * 32 * 4);
    }
}
