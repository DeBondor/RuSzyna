// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/worldimport.cpp
//! The grid of a map: a transverse Mercator projection by the series of Krüger to the fourth power of the third flattening
//! (C. F. F. Karney, "Transverse Mercator with an accuracy of a few nanometers", 2011).

use std::f64::consts::PI;

use rsz_core::glam::DVec2;
use rsz_core::math::{asin, atan, atan2, cos, cosh, ln, sin, sinh, tan, tanh};

/// A transverse Mercator projection of an ellipsoid whose latitudes count from the equator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projection {
    /// From the middle to the equator \[m\].
    pub semi_major: f64,
    /// How much less it is to a pole.
    pub flattening: f64,
    /// Radians.
    pub central_meridian: f64,
    /// The scale on the central meridian.
    pub scale: f64,
    /// Added to the east \[m\].
    pub false_easting: f64,
    /// Added to the north \[m\].
    pub false_northing: f64,
}

/// A point of a grid on the ellipsoid, radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridPlace {
    /// To the north.
    pub latitude: f64,
    /// To the east.
    pub longitude: f64,
    /// How far the north of the grid is turned clockwise from the true one: more than 0 to the east of the central meridian.
    pub convergence: f64,
}

struct Series {
    /// Of the ball with meridians as long.
    radius: f64,
    /// The way to the grid.
    alpha: [f64; 4],
    /// The way back.
    beta: [f64; 4],
    /// From the conformal latitude.
    delta: [f64; 4],
    eccentricity: f64,
}

fn atanh(x: f64) -> f64 {
    0.5 * ln((1.0 + x) / (1.0 - x))
}

/// The terms of a series with twice, four, six and eight times the argument.
fn terms(series: [f64; 4]) -> impl Iterator<Item = (f64, f64)> {
    [2.0, 4.0, 6.0, 8.0].into_iter().zip(series)
}

impl Projection {
    /// PUWG 1992 (EPSG:2180), of the maps of Poland.
    pub const PUWG_1992: Self = Self {
        semi_major: 6_378_137.0,
        flattening: 1.0 / 298.257_222_101,
        central_meridian: 19.0 * PI / 180.0,
        scale: 0.9993,
        false_easting: 500_000.0,
        false_northing: -5_300_000.0,
    };

    fn series(&self) -> Series {
        let n = self.flattening / (2.0 - self.flattening);
        let (n2, n3) = (n * n, n * n * n);
        let n4 = n3 * n;
        Series {
            radius: self.semi_major / (1.0 + n) * (1.0 + n2 / 4.0 + n4 / 64.0),
            alpha: [
                n / 2.0 - 2.0 * n2 / 3.0 + 5.0 * n3 / 16.0 + 41.0 * n4 / 180.0,
                13.0 * n2 / 48.0 - 3.0 * n3 / 5.0 + 557.0 * n4 / 1440.0,
                61.0 * n3 / 240.0 - 103.0 * n4 / 140.0,
                49_561.0 * n4 / 161_280.0,
            ],
            beta: [
                n / 2.0 - 2.0 * n2 / 3.0 + 37.0 * n3 / 96.0 - n4 / 360.0,
                n2 / 48.0 + n3 / 15.0 - 437.0 * n4 / 1440.0,
                17.0 * n3 / 480.0 - 37.0 * n4 / 840.0,
                4397.0 * n4 / 161_280.0,
            ],
            delta: [
                2.0 * n - 2.0 * n2 / 3.0 - 2.0 * n3 + 116.0 * n4 / 45.0,
                7.0 * n2 / 3.0 - 8.0 * n3 / 5.0 - 227.0 * n4 / 45.0,
                56.0 * n3 / 15.0 - 136.0 * n4 / 35.0,
                4279.0 * n4 / 630.0,
            ],
            eccentricity: (self.flattening * (2.0 - self.flattening)).sqrt(),
        }
    }

    /// Where a point of the grid is, metres to the east and to the north.
    pub fn to_geodetic(&self, east: f64, north: f64) -> GridPlace {
        let series = self.series();
        let xi = (north - self.false_northing) / (self.scale * series.radius);
        let eta = (east - self.false_easting) / (self.scale * series.radius);
        // back to the projection of the conformal ball, and the derivative of that step, which turns the north of the grid
        let (mut xi_ball, mut eta_ball, mut p, mut q) = (xi, eta, 1.0, 0.0);
        for (k, beta) in terms(series.beta) {
            xi_ball -= beta * sin(k * xi) * cosh(k * eta);
            eta_ball -= beta * cos(k * xi) * sinh(k * eta);
            p -= k * beta * cos(k * xi) * cosh(k * eta);
            q += k * beta * sin(k * xi) * sinh(k * eta);
        }
        let conformal = asin(sin(xi_ball) / cosh(eta_ball));
        let mut latitude = conformal;
        for (k, delta) in terms(series.delta) {
            latitude += delta * sin(k * conformal);
        }
        GridPlace {
            latitude,
            longitude: self.central_meridian + atan2(sinh(eta_ball), cos(xi_ball)),
            convergence: atan(tan(xi_ball) * tanh(eta_ball)) + atan2(q, p),
        }
    }

    /// The point of the grid of a place, in radians: metres to the east (x) and to the north (y).
    pub fn to_grid(&self, latitude: f64, longitude: f64) -> DVec2 {
        let series = self.series();
        let (e, sine) = (series.eccentricity, sin(latitude));
        let t = sinh(atanh(sine) - e * atanh(e * sine));
        let lambda = longitude - self.central_meridian;
        let xi_ball = atan2(t, cos(lambda));
        let eta_ball = atanh(sin(lambda) / (1.0 + t * t).sqrt());
        let (mut xi, mut eta) = (xi_ball, eta_ball);
        for (k, alpha) in terms(series.alpha) {
            xi += alpha * sin(k * xi_ball) * cosh(k * eta_ball);
            eta += alpha * cos(k * xi_ball) * sinh(k * eta_ball);
        }
        let scale = self.scale * series.radius;
        DVec2::new(self.false_easting + scale * eta, self.false_northing + scale * xi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEGREE: f64 = PI / 180.0;
    const PUWG: Projection = Projection::PUWG_1992;

    fn e2() -> f64 {
        PUWG.flattening * (2.0 - PUWG.flattening)
    }

    // the cases of tests/unit/test_world_import.cpp

    /// EPSG Guidance Note 7-2: OSGB 1936 / British National Grid. Its latitudes count from 49 N, so the north of that is taken off.
    #[test]
    fn the_example_of_the_epsg_comes_out_to_the_centimetre() {
        let osgb = Projection {
            semi_major: 6_377_563.396,
            flattening: 1.0 / 299.324_964_6,
            central_meridian: -2.0 * DEGREE,
            scale: 0.999_601_271_7,
            false_easting: 400_000.0,
            false_northing: 0.0,
        };
        let origin = osgb.to_grid(49.0 * DEGREE, -2.0 * DEGREE);
        let point = osgb.to_grid(50.5 * DEGREE, 0.5 * DEGREE);
        assert!((point.x - 577_274.99).abs() < 0.012, "{}", point.x);
        let north = point.y - origin.y - 100_000.0;
        assert!((north - 69_740.50).abs() < 0.014, "{north}");
    }

    #[test]
    fn the_central_meridian_of_puwg_is_the_arc_scaled_and_the_grid_goes_there_and_back() {
        const PIECES: u32 = 1_000_000;
        let mut meridian = 0.0;
        for k in 0..PIECES {
            let sine = ((f64::from(k) + 0.5) * 52.0 * DEGREE / f64::from(PIECES)).sin();
            let w = 1.0 - e2() * sine * sine;
            meridian += PUWG.semi_major * (1.0 - e2()) / (w * w.sqrt()) * 52.0 * DEGREE / f64::from(PIECES);
        }
        let centre = PUWG.to_grid(52.0 * DEGREE, 19.0 * DEGREE);
        assert!((centre.x - 500_000.0).abs() < 5e-7);
        assert!((centre.y - (PUWG.false_northing + PUWG.scale * meridian)).abs() < 1e-3);
        let back = PUWG.to_geodetic(centre.x, centre.y);
        assert!((back.latitude - 52.0 * DEGREE).abs() < 1e-13);
        assert!((back.longitude - 19.0 * DEGREE).abs() < 1e-13);
        assert!(back.convergence.abs() < 1e-12);
        // the corners of Poland and the zeros of sceneries
        for (east, north) in [
            (488_000.0, 320_000.0),
            (464_000.0, 368_000.0),
            (172_000.0, 470_000.0),
            (860_000.0, 760_000.0),
            (240_000.0, 140_000.0),
            (820_000.0, 160_000.0),
        ] {
            let place = PUWG.to_geodetic(east, north);
            let grid = PUWG.to_grid(place.latitude, place.longitude);
            assert!(
                (grid - DVec2::new(east, north)).abs().max_element() < 1e-5,
                "{east} {north}"
            );
        }
    }

    #[test]
    fn the_convergence_is_the_turn_of_the_north_of_the_grid() {
        for (east, north) in [
            (672_000.0, 208_000.0),
            (464_000.0, 368_000.0),
            (230_000.0, 600_000.0),
        ] {
            let place = PUWG.to_geodetic(east, north);
            let apart = place.longitude - PUWG.central_meridian;
            assert_eq!(place.convergence > 0.0, apart > 0.0);
            assert!((place.convergence - (apart.tan() * place.latitude.sin()).atan()).abs() < 2e-5);
            // the azimuth of a step of 1 m to the north of the grid
            let ahead = PUWG.to_geodetic(east, north + 1.0);
            let w = (1.0 - e2() * place.latitude.sin().powi(2)).sqrt();
            let to_east = (ahead.longitude - place.longitude) * PUWG.semi_major / w * place.latitude.cos();
            let to_north = (ahead.latitude - place.latitude) * PUWG.semi_major * (1.0 - e2()) / (w * w * w);
            assert!((to_east.atan2(to_north) - place.convergence).abs() < 1e-7);
        }
    }
}
