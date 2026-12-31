// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationstateserializer.cpp (place_on_planet), simulation/simulationenvironment.cpp (world_environment::update), utilities/Globals.cpp (world.planet, sky.cameraplace)
//! A scenery on a globe, for who draws it and looks at its sky.
//!
//! The simulation goes by the plane of the scenery with a globe as without one, so a train runs the same to the bit: the globe keeps the
//! heights and the slopes against the vertical of the place, and so what gravity does to a train. Only the sun and the moon of the
//! simulation are those of the place where the scenery begins. All machines of a session have the sky of the host, whatever globe each
//! of them draws.

use rsz_core::Pose;
use rsz_core::glam::{DQuat, DVec3};
use rsz_scenery::planet::{Body, SceneryPlacement, georeference_of};
use rsz_scenery::{Entry, Header, Item};
use rsz_weather::{Moon, Observer, Setup, Sun, World};

/// A ball smaller than this isn't one \[m\].
const LEAST_RADIUS: f64 = 1000.0;

/// What the player wants of a globe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlanetSettings {
    /// `world.planet`: whether there is one.
    pub enabled: bool,
    /// `world.planet.radius`: it is a ball of so many metres. As large as the Earth, and as flat, for less than 1000.
    pub radius: f64,
    /// `sky.cameraplace`: the sun and the moon are those of the place, not of the middle of Poland.
    pub sky_of_place: bool,
}

impl Default for PlanetSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            radius: 0.0,
            sky_of_place: true,
        }
    }
}

/// Where a scenery lies on a globe. All places given to it are those of the simulation, on the plane of the scenery.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Planet {
    /// The way from the plane to the world of the globe, for the ground and whatever else is placed once.
    pub placement: SceneryPlacement,
    sky_of_place: bool,
}

impl Planet {
    /// For a scenery, by its mark on the map. `None` if the player doesn't want any.
    pub fn new(settings: &PlanetSettings, header: &Header) -> Option<Self> {
        if !settings.enabled {
            return None;
        }
        let ball = Some(settings.radius).filter(|radius| *radius >= LEAST_RADIUS);
        let body = ball.and_then(Body::ball).unwrap_or(Body::FICTIONAL);
        Some(Self {
            placement: SceneryPlacement::new(body, georeference_of(header)),
            sky_of_place: settings.sky_of_place,
        })
    }

    /// A pose in the world of the globe: at its place, and standing there as it stands on the plane.
    pub fn pose(&self, pose: Pose) -> Pose {
        let turn = DQuat::from_mat3(&self.placement.frame(pose.position));
        Pose {
            position: self.placement.place(pose.position),
            rotation: (turn * pose.rotation).normalize(),
        }
    }

    /// The way up at a place, in the world of the globe. Gravity pulls against it.
    pub fn up(&self, place: DVec3) -> DVec3 {
        self.placement.body.up(self.placement.place(place))
    }

    /// Where the sky is looked at from at a place.
    pub fn observer(&self, place: DVec3) -> Observer {
        if !self.sky_of_place {
            return Observer::default();
        }
        let place = self.placement.geodetic(place);
        Observer {
            latitude: place.latitude.to_degrees(),
            longitude: place.longitude.to_degrees(),
        }
    }

    /// The sun and the moon as the camera sees them at a place, in the axes of the body there: x to the west, y up, z to the north.
    pub fn sky(&self, world: &World, camera: DVec3) -> (Sun, Moon) {
        let observer = self.observer(camera);
        let (clock, temperature) = (world.clock(), world.temperature());
        (
            Sun::at(clock, observer, temperature),
            Moon::at(clock, observer, temperature),
        )
    }

    /// Gives the weather the sky of the place the scenery begins at, that of its first camera.
    pub(crate) fn set_sky(&self, weather: &mut Setup, entries: &[Entry]) {
        if !self.sky_of_place {
            return;
        }
        let camera = entries.iter().find_map(|entry| match &entry.item {
            Item::Camera(camera) => Some(camera.position),
            _ => None,
        });
        weather.observer = self.observer(camera.unwrap_or(DVec3::ZERO));
    }
}
