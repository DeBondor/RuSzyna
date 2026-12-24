// SPDX-License-Identifier: MPL-2.0
//! Ballast without the sleepers painted on it. The textures of classic sceneries show stones with sleepers across; where real sleepers are
//! laid, those would show between them. The stones beside the sleepers are laid over the whole width in their place.

use rsz_track::look::SleeperKind;

/// Cells a picture is looked at in, along its width.
const CELLS: usize = 32;
/// A column of cells is of stones when it changes along the track less than this share of the one which changes most.
const CALM: f32 = 0.3;
/// Fewer columns than this aren't enough to lay stones from.
const LEAST: usize = 3;
/// A picture whose columns all change less than this, of a brightness of 255, has no sleepers on it.
const PLAIN: f32 = 5.0;

/// The columns of a picture which show nothing but stones: the first one and how many, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stones {
    /// There are no sleepers on it.
    Everywhere,
    /// These columns.
    Strip(usize, usize),
    /// It shows sleepers from edge to edge.
    Nowhere,
}

/// Looks for the stones on a picture with four bytes a pixel.
pub fn find(rgba: &[u8], width: usize, height: usize) -> Stones {
    let side = (width / CELLS).max(1);
    let (columns, rows) = (width / side, height / side);
    if columns < LEAST || rows < 4 || rgba.len() < width * height * 4 {
        return Stones::Nowhere;
    }
    let brightness = |x: usize, y: usize| {
        let mut sum = 0_u32;
        for row in y * side..(y + 1) * side {
            let from = (row * width + x * side) * 4;
            for pixel in rgba[from..from + side * 4].as_chunks::<4>().0 {
                sum += u32::from(pixel[0]) + 2 * u32::from(pixel[1]) + u32::from(pixel[2]);
            }
        }
        sum as f32 / (4 * side * side) as f32
    };
    let changes: Vec<f32> = (0..columns)
        .map(|x| {
            let cells: Vec<f32> = (0..rows).map(|y| brightness(x, y)).collect();
            let mean = cells.iter().sum::<f32>() / rows as f32;
            let spread = cells.iter().map(|cell| (cell - mean).powi(2)).sum::<f32>();
            (spread / rows as f32).sqrt()
        })
        .collect();
    let most = changes.iter().copied().fold(0.0, f32::max);
    if most < PLAIN {
        return Stones::Everywhere;
    }
    // the edge of the ballast is often cut out of the picture
    let whole = |x: usize| {
        let cell = |row: usize| &rgba[(row * width + x * side) * 4..][..side * 4];
        let clear = |cell: &[u8]| cell.iter().skip(3).step_by(4).filter(|alpha| **alpha < 200).count();
        (0..height).map(|row| clear(cell(row))).sum::<usize>() * 100 < height * side
    };
    let (mut best, mut start) = ((0, 0), 0);
    for x in 0..=columns {
        if x < columns && changes[x] < most * CALM && whole(x) {
            continue;
        }
        if x - start > best.1 {
            best = (start, x - start);
        }
        start = x + 1;
    }
    // the ends of the sleepers reach a little into the last column
    let (first, count) = best;
    let from = first + usize::from(first > 0);
    let to = (first + count).saturating_sub(usize::from(first + count < columns));
    if to >= from + LEAST {
        Stones::Strip(from * side, (to - from) * side)
    } else {
        Stones::Nowhere
    }
}

/// What the sleepers painted beside the stones of a picture are made of: concrete is lighter than the stones, tarred wood darker.
/// Nothing for a picture without stones beside them, as that of a level crossing.
pub fn sleepers(rgba: &[u8], width: usize, height: usize) -> Option<SleeperKind> {
    let Stones::Strip(from, count) = find(rgba, width, height) else {
        return None;
    };
    let mean = |inside: bool| {
        let (mut sum, mut pixels) = (0_u64, 0_u64);
        for (at, pixel) in rgba.as_chunks::<4>().0.iter().enumerate() {
            if (from..from + count).contains(&(at % width)) == inside && pixel[3] > 200 {
                let shade = (u64::from(pixel[0]) + 2 * u64::from(pixel[1]) + u64::from(pixel[2])) / 4;
                (sum, pixels) = (sum + shade, pixels + 1);
            }
        }
        sum as f64 / pixels.max(1) as f64
    };
    // the middle of the picture has about half of each
    let (stones, mixed) = (mean(true), mean(false));
    Some(if mixed > stones {
        SleeperKind::Concrete
    } else {
        SleeperKind::Timber
    })
}

/// Lays the stones of a strip over the whole picture, there and back, so that no edge shows. `normals`: the picture has the directions of the
/// surface, which turn round on the way back.
pub fn lay(rgba: &mut [u8], width: usize, stones: Stones, normals: bool) {
    match stones {
        Stones::Everywhere => {}
        Stones::Strip(from, count) if count > 0 && from + count <= width => {
            for row in rgba.chunks_exact_mut(width * 4) {
                let strip = row[from * 4..(from + count) * 4].to_vec();
                for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                    let at = (x + 2 * count - from % (2 * count)) % (2 * count);
                    let back = at >= count;
                    let at = if back { 2 * count - 1 - at } else { at };
                    // what was cut out stays cut out
                    pixel[..3].copy_from_slice(&strip[at * 4..at * 4 + 3]);
                    if back && normals {
                        pixel[0] = 255 - pixel[0];
                    }
                }
            }
        }
        _ if normals => {
            for pixel in rgba.as_chunks_mut::<4>().0 {
                *pixel = [128, 128, pixel[2], pixel[3]];
            }
        }
        // stones of its mean colour
        _ => {
            let pixels = (rgba.len() / 4).max(1) as u64;
            let mut mean = [0_u64; 4];
            for pixel in rgba.as_chunks::<4>().0 {
                mean.iter_mut().zip(pixel).for_each(|(sum, part)| *sum += u64::from(*part));
            }
            let mean = mean.map(|sum| (sum / pixels) as f32);
            for (number, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (number % width, number / width);
                let shade = 0.65 + 0.45 * grain(x / 7 + y / 11, y / 6) + 0.25 * grain(x, y);
                for part in 0..3 {
                    pixel[part] = (mean[part] * shade).min(255.0) as u8;
                }
            }
        }
    }
}

fn grain(x: usize, y: usize) -> f32 {
    let mut state = (x as u32).wrapping_mul(0x9e37_79b1) ^ (y as u32).wrapping_mul(0x85eb_ca77);
    state = (state ^ (state >> 15)).wrapping_mul(0x2c1b_3c6d);
    (state >> 24) as f32 / 255.0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Grey stones with bright sleepers from 0.3 to 0.7 of the width, every 32 rows.
    fn painted(width: usize, height: usize) -> Vec<u8> {
        let pixel = |at: usize| {
            let (x, y) = (at % width, at / width);
            let sleeper = (3 * width / 10..7 * width / 10).contains(&x) && y % 32 < 12;
            let shade = if sleeper { 220 } else { 90 + (grain(x, y) * 40.0) as u8 };
            [shade, shade, shade, 255]
        };
        (0..width * height).flat_map(pixel).collect()
    }

    #[test]
    fn the_sleepers_go_and_the_stones_stay() {
        let (width, height) = (256, 128);
        let mut picture = painted(width, height);
        let stones = find(&picture, width, height);
        let Stones::Strip(from, count) = stones else {
            panic!("{stones:?}")
        };
        assert!(from + count <= 77 || from >= 179, "{from} {count}");
        let before = picture.clone();
        lay(&mut picture, width, stones, false);
        assert!(picture.as_chunks::<4>().0.iter().all(|pixel| pixel[0] < 140));
        // the strip itself stays where it was
        let row = |picture: &[u8]| picture[from * 4..(from + count) * 4].to_vec();
        assert_eq!(row(&picture), row(&before));
        assert_eq!(find(&picture, width, height), Stones::Everywhere);
    }

    #[test]
    fn light_sleepers_are_of_concrete() {
        let mut picture = painted(256, 128);
        assert_eq!(sleepers(&picture, 256, 128), Some(SleeperKind::Concrete));
        for pixel in picture.as_chunks_mut::<4>().0 {
            pixel[..3].iter_mut().for_each(|part| *part = 255 - *part);
        }
        assert_eq!(sleepers(&picture, 256, 128), Some(SleeperKind::Timber));
        assert_eq!(sleepers(&[90; 256 * 128 * 4], 256, 128), None);
    }

    #[test]
    fn a_cut_out_edge_is_no_stone() {
        let (width, height) = (256, 128);
        let mut picture = painted(width, height);
        for (at, pixel) in picture.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = at % width;
            pixel[3] = if x < 16 || x >= 176 { 0 } else { 255 };
        }
        let stones = find(&picture, width, height);
        let Stones::Strip(from, count) = stones else {
            panic!("{stones:?}")
        };
        assert!(from >= 16 && from + count <= 77, "{from} {count}");
        lay(&mut picture, width, stones, false);
        assert_eq!((picture[3], picture[100 * 4 + 3]), (0, 255));
    }

    #[test]
    fn directions_turn_round_on_the_way_back() {
        let mut picture = [[200, 128, 0, 255]; 8].concat();
        lay(&mut picture, 8, Stones::Strip(0, 2), true);
        let across: Vec<u8> = picture.iter().step_by(4).copied().collect();
        assert_eq!(across, [200, 200, 55, 55, 200, 200, 55, 55]);
    }

    #[test]
    fn a_picture_of_sleepers_alone_gets_stones_of_its_colour() {
        let mut picture = painted(256, 128);
        // sleepers from edge to edge
        for (at, pixel) in picture.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let shade = if (at / 256) % 32 < 12 { 220 } else { 90 };
            *pixel = [shade, shade, shade, 255];
        }
        assert_eq!(find(&picture, 256, 128), Stones::Nowhere);
        lay(&mut picture, 256, Stones::Nowhere, false);
        assert_ne!(picture[0], picture[4]);
        assert_eq!(find(&[], 0, 0), Stones::Nowhere);
    }
}
