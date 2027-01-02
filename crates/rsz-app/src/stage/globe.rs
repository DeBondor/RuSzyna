// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scene/placedblocks.h, environment/sun.cpp, environment/moon.cpp in what the
// place of the camera does
//! How a scenery on a globe is seen from a place.
//!
//! The world stays on the plane of the scenery. The renderer lays what it draws on the globe around the camera, so ground, rails, models,
//! vehicles and people need nothing here; it only has to know how the globe is bent there and which sky is over it.

use rsz_core::glam::DVec3;
use rsz_render::sky::{Place, Sky};
use rsz_sim::planet::Planet;

/// The radius of the globe under a place, metres: that of the ball which is bent there as the ellipsoid is on the average of all ways.
pub fn radius(planet: &Planet, place: DVec3) -> f64 {
    let body = &planet.placement.body;
    let across = body.up(planet.placement.place(place)).z;
    let (_, minor) = body.semi_axes();
    minor / (1.0 - body.eccentricity_squared() * across * across)
}

/// How far the north of the globe is turned at a place from the `z` of the scenery towards its `x`, radians.
pub fn north(planet: &Planet, place: DVec3) -> f64 {
    let placement = &planet.placement;
    let way = placement.body.local_frame(placement.place(place)) * placement.frame(place);
    way.x_axis.z.atan2(way.z_axis.z)
}

/// The sky as the camera sees it from its place on the globe.
pub fn sky(planet: &Planet, place: DVec3, sky: Sky) -> Sky {
    let observer = planet.observer(place);
    Sky {
        place: Place {
            longitude: observer.longitude,
            latitude: observer.latitude,
        },
        north: north(planet, place) as f32,
        ..sky
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_scenery::Georeference;
    use rsz_scenery::planet::{Body, SceneryPlacement};
    use rsz_sim::planet::PlanetSettings;

    fn planet(mark: &str) -> Planet {
        let text = format!("//$g {mark}\n");
        let header =
            rsz_scenery::read_header(text.as_bytes(), "made-up.scn", &rsz_text::Diagnostics::default());
        let settings = PlanetSettings {
            enabled: true,
            ..PlanetSettings::default()
        };
        Planet::new(&settings, &header).expect("a globe is wanted")
    }

    #[test]
    fn the_globe_is_bent_as_the_earth_is() {
        let planet = planet("PUWG1992 500 500");
        let radius = radius(&planet, DVec3::ZERO);
        // at 52 degrees: the mean of 6375 km along the meridian and 6391 km across it
        assert!((6_375_000.0..6_391_000.0).contains(&radius), "{radius}");
        // what the renderer makes of it is where the placement has the place, to a hand at 20 km
        let (here, there) = (DVec3::ZERO, DVec3::new(12_000.0, 0.0, 16_000.0));
        let placement = &planet.placement;
        let seen = placement.frame(here).transpose() * (placement.place(there) - placement.place(here));
        let fall = -20_000.0_f64.powi(2) / (2.0 * radius);
        assert!((seen.y - fall).abs() < 0.1, "{} {fall}", seen.y);
    }

    #[test]
    fn the_north_of_the_grid_is_not_that_of_the_earth() {
        let georeference = Georeference::Puwg1992 {
            east: 250_000.0,
            north: 500_000.0,
        };
        let placement = SceneryPlacement::new(Body::FICTIONAL, Some(georeference));
        let mut planet = planet("none");
        assert!(north(&planet, DVec3::ZERO).abs() < 1e-6);
        planet.placement = placement;
        let turn = north(&planet, DVec3::ZERO);
        // west of the middle of the grid its north points west of the true one by the convergence
        assert!(
            (turn.abs() - placement.placement.azimuth.abs()).abs() < 1e-5,
            "{turn}"
        );
        // the way to the pole, as the scenery has it
        let pole = placement.frame(DVec3::ZERO).transpose() * DVec3::Z;
        assert!((pole.x.atan2(pole.z) - turn).abs() < 1e-6, "{pole} {turn}");
        let seen = sky(&planet, DVec3::ZERO, Sky::default());
        assert!(
            (seen.place.longitude - 15.4).abs() < 0.3,
            "{}",
            seen.place.longitude
        );
        assert_eq!(seen.moment, Sky::default().moment);
    }
}
