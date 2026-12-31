// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/RoadRough.cpp, tests/unit/test_road_rough.cpp
//! The stripes of a median closed to the traffic, cut into pieces on an uneven road.

use rsz_core::glam::DVec3;

/// The most pieces a stripe is cut into each way. The original has no such limit.
const MOST: f64 = 200.0;

/// A piece of a stripe: its corners one after another round it, and where they are in the texture.
pub(super) type Piece = ([DVec3; 4], [[f64; 2]; 4]);

/// Puts down a stripe led from one edge line of a median to the other, each end given by its two corners. It has as many pieces along
/// and across as leave none longer than `step`, so that it can rise and fall with the surface under it. 0: one piece.
pub(super) fn stripe(start: [DVec3; 2], end: [DVec3; 2], step: f64) -> impl Iterator<Item = Piece> {
    // the longer one of two opposite edges tells
    let pieces = |first: f64, second: f64| {
        if step > 0.0 {
            (first.max(second) / step).ceil().clamp(1.0, MOST) as usize
        } else {
            1
        }
    };
    let along = pieces(start[0].distance(end[0]), start[1].distance(end[1]));
    let wide = pieces(start[0].distance(start[1]), end[0].distance(end[1]));
    let corner = move |[u, v]: [f64; 2]| {
        let sides = [0, 1].map(|side| start[side] * (1.0 - u) + end[side] * u);
        sides[0] * (1.0 - v) + sides[1] * v
    };
    (0..along).flat_map(move |piece| {
        let [from, to] = [piece, piece + 1].map(|at| at as f64 / along as f64);
        (0..wide).map(move |row| {
            let [inner, outer] = [row, row + 1].map(|at| at as f64 / wide as f64);
            let uvs = [[from, inner], [to, inner], [to, outer], [from, outer]];
            (uvs.map(corner), uvs)
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One of 3 m and half a metre.
    fn cut(step: f64) -> Vec<Piece> {
        let end = |x: f64| [DVec3::new(x, 0.0, 0.0), DVec3::new(x, 0.0, 0.5)];
        stripe(end(0.0), end(3.0), step).collect()
    }

    #[test]
    fn a_stripe_is_put_down_in_pieces_no_longer_than_the_step() {
        let pieces = cut(0.75);
        assert_eq!(pieces.len(), 4);
        for (index, (points, uvs)) in pieces.iter().enumerate() {
            let at = index as f64;
            assert!((points[0].x - 0.75 * at).abs() < 1e-12);
            assert!((points[1].x - 0.75 * (at + 1.0)).abs() < 1e-12);
            assert!((uvs[0][0] - 0.25 * at).abs() < 1e-12);
            assert!((points[3].z - 0.5).abs() < 1e-12);
        }
    }

    #[test]
    fn on_an_even_road_it_is_in_one_piece_with_the_corners_it_had() {
        let far = [DVec3::new(3.0, 0.0, 0.0), DVec3::new(3.0, 0.0, 0.5)];
        let points = [DVec3::ZERO, far[0], far[1], DVec3::new(0.0, 0.0, 0.5)];
        let uvs = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
        assert_eq!(cut(0.0), [(points, uvs)]);
    }

    #[test]
    fn it_is_split_across_too_when_the_step_is_shorter_than_that() {
        let pieces = cut(0.25);
        assert_eq!(pieces.len(), 12 * 2);
        assert!((pieces[0].0[3].z - 0.25).abs() < 1e-12);
        assert!((pieces[1].0[0].z - 0.25).abs() < 1e-12);
        assert!((pieces[1].0[3].z - 0.5).abs() < 1e-12);
        assert!((pieces[1].1[3][1] - 1.0).abs() < 1e-12);
    }

    #[test]
    fn broken_numbers_make_no_endless_stripe() {
        let far = [DVec3::splat(1e300); 2];
        assert_eq!(stripe([DVec3::ZERO; 2], far, 0.125).count(), 200);
        assert_eq!(stripe([DVec3::NAN; 2], far, f64::NAN).count(), 1);
    }
}
