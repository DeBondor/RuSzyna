// SPDX-License-Identifier: MPL-2.0
//! A scenery on a globe: the same simulation, under the sky of its place.

mod common;

use std::fs;
use std::sync::Arc;

use common::{DRIVE, files, run, speed, vehicle, wish};
use rsz_core::glam::DVec3;
use rsz_scenery::planet::Body;
use rsz_sim::load::{Content, Watch, Wish};
use rsz_sim::planet::PlanetSettings;
use rsz_sim::{Rules, Simulation};
use rsz_vfs::{Layer, LayerSource, Vfs};
use rsz_weather::Observer;

const ON: PlanetSettings = PlanetSettings {
    enabled: true,
    radius: 0.0,
    sky_of_place: true,
};

/// The head of a scenery at noon in the west of Poland, 250 km from the meridian everybody has the sun of. Its first camera is 60 km farther
/// to the west.
const WEST: &str = "//$g PUWG1992 250000 600000
time 12:00 4:00 20:00 endtime
camera 60000 103 0 0 0 0 1 endcamera
node -1 0 line track normal 500 1.435 0.25 25 20 0 flat unvis 0 0 0 0 0 0 0 0 0 0 0 500 0 0 0 0 endtrack
";

fn simulation(text: &str, planet: PlanetSettings) -> Simulation {
    let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    fs::create_dir_all(folder.path().join("scenery")).unwrap();
    fs::write(folder.path().join("scenery/west.scn"), text).unwrap();
    let layer = Layer::scan(LayerSource::installation(folder.path())).unwrap();
    let wish = Wish {
        scenery: "west.scn".into(),
        planet,
        ..Wish::default()
    };
    let files = Vfs::new(vec![Arc::new(layer)]).unwrap();
    let content = Content::load(files, &wish, &Watch::new()).unwrap();
    Simulation::new(&content, Rules::default())
}

#[test]
fn a_scenery_stays_on_its_plane_unless_the_player_wants_a_globe() {
    assert!(!PlanetSettings::default().enabled && PlanetSettings::default().sky_of_place);
    let flat = simulation(WEST, PlanetSettings::default());
    assert!(flat.view().planet().is_none());
    assert_eq!(flat.sky().world().observer(), Observer::default());
}

#[test]
fn the_sun_is_that_of_the_place() {
    let (flat, round) = (simulation(WEST, PlanetSettings::default()), simulation(WEST, ON));
    let planet = round.view().planet().unwrap();
    // PUWG 1992: 190 km and 250 km to the east, 600 km to the north
    let begins = round.sky().world().observer();
    assert!((begins.longitude - 14.45).abs() < 0.1, "{begins:?}");
    assert!((begins.latitude - 53.17).abs() < 0.1, "{begins:?}");
    let zero = planet.observer(DVec3::ZERO);
    assert!((zero.longitude - 15.31).abs() < 0.1, "{zero:?}");
    // the sun of a summer's noon by the clock hasn't come as far there, and it is lower
    let sun = |simulation: &Simulation| simulation.sky().world().view().sun.height;
    assert!(sun(&round) < sun(&flat) - 0.5, "{} {}", sun(&round), sun(&flat));
    let (at_zero, _) = planet.sky(round.sky().world(), DVec3::ZERO);
    let (at_camera, _) = planet.sky(round.sky().world(), DVec3::new(60_000.0, 0.0, 0.0));
    assert!((at_camera.height - sun(&round)).abs() < 1e-3);
    assert!(at_zero.height > at_camera.height);
    // the sky can stay that of the plane
    let same_sky = PlanetSettings {
        sky_of_place: false,
        ..ON
    };
    let same_sky = simulation(WEST, same_sky);
    assert_eq!(same_sky.sky().world().observer(), Observer::default());
    assert!(same_sky.view().planet().is_some());
}

#[test]
fn a_ball_of_a_size_that_makes_sense_is_taken() {
    let body = |radius| {
        let settings = PlanetSettings { radius, ..ON };
        simulation(WEST, settings).view().planet().unwrap().placement.body
    };
    assert_eq!(body(500_000.0), Body::ball(500_000.0).unwrap());
    for radius in [0.0, 999.0, -5.0, f64::NAN, f64::INFINITY] {
        assert_eq!(body(radius), Body::FICTIONAL, "{radius}");
    }
}

#[test]
fn trains_run_the_same_to_the_bit_and_feel_the_same_slope() {
    let begin = |planet| {
        let wish = Wish {
            planet,
            ..wish(DRIVE)
        };
        let content = Content::load(files(), &wish, &Watch::new()).unwrap();
        Simulation::new(&content, Rules::default())
    };
    let (mut flat, mut round) = (begin(PlanetSettings::default()), begin(ON));
    let engine = vehicle(&flat, "TEK4-007");
    for simulation in [&mut flat, &mut round] {
        simulation.push_train(engine, 15.0);
        run(simulation, 20.0);
    }
    assert!(speed(&round, engine).abs() > 5.0, "{}", speed(&round, engine));
    let poses = |simulation: &Simulation| -> Vec<_> {
        let bits = |numbers: &[f64]| numbers.iter().map(|number| number.to_bits()).collect::<Vec<_>>();
        let vehicles = simulation.view().vehicles();
        vehicles
            .map(|vehicle| {
                let pose = vehicle.pose;
                [bits(&pose.position.to_array()), bits(&pose.rotation.to_array())]
            })
            .collect()
    };
    assert_eq!(poses(&flat), poses(&round));
    let view = round.view();
    let planet = view.planet().unwrap();
    for vehicle in view.vehicles() {
        let placed = planet.pose(vehicle.pose);
        // it stands on the globe where the scenery puts it, with the slope it has on the plane
        let back = planet.placement.locate(placed.position);
        assert!((back - vehicle.pose.position).length() < 1e-4);
        let slope = (vehicle.pose.rotation * DVec3::Z).y;
        let up = planet.up(vehicle.pose.position);
        assert!(((placed.rotation * DVec3::Z).dot(up) - slope).abs() < 1e-9);
    }
}
