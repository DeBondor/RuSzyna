// SPDX-License-Identifier: MPL-2.0
//! The sky: sun, moon and stars by the time and the place, the light the air scatters, and what all that gives to the scene.

pub mod atmosphere;
pub mod bodies;
pub(crate) mod discs;
pub mod light;
pub mod stars;

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};

use glam::Vec3;

pub use atmosphere::Aerosol;
use atmosphere::{Air, AirTables, ClearSky};
pub use bodies::{Bodies, Moment, Place};
use light::SkyLight;

/// The sky over the scene, as the application describes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sky {
    /// The moment.
    pub moment: Moment,
    /// The place.
    pub place: Place,
    /// Degrees Celsius.
    pub temperature: f32,
    /// Cover of the clouds, 0 to 1. Over 1, up to 2, as in MaSzyna, something falls from them.
    pub overcast: f32,
    /// How hazy the air is, 3 to 9. `None`: by the clouds, as in MaSzyna.
    pub turbidity: Option<f32>,
    /// What floats in the air.
    pub aerosol: Aerosol,
    /// Snow lies on the land and gives more light back.
    pub snow: bool,
    /// Height of the land over the sea, metres.
    pub altitude: f32,
    /// How far the north of the earth is turned from the `z` of the world towards its `x`, radians: for a scenery on a globe.
    pub north: f32,
}

impl Default for Sky {
    /// A clear summer noon in the middle of Poland.
    fn default() -> Self {
        Self {
            moment: Moment {
                year: 2024,
                month: 6,
                day: 21,
                hours: 10.0,
            },
            place: Place::default(),
            temperature: 15.0,
            overcast: 0.0,
            turbidity: None,
            aerosol: Aerosol::Rural,
            snow: false,
            altitude: 200.0,
            north: 0.0,
        }
    }
}

impl Sky {
    /// The bodies on this sky.
    pub fn bodies(&self) -> Bodies {
        let bodies = Bodies::at(self.moment, self.place, f64::from(self.temperature));
        if self.north == 0.0 {
            bodies
        } else {
            bodies.turned(self.north)
        }
    }

    fn air(&self) -> Air {
        Air {
            aerosol: self.aerosol,
            turbidity: self.turbidity.unwrap_or_else(|| turbidity(self.overcast)),
            year_day: self.moment.year_day() as f32,
            latitude: self.place.latitude as f32,
            ground_albedo: if self.snow { 0.6 } else { 0.1 },
            altitude: self.altitude,
        }
        .rounded()
    }
}

/// How hazy the air is under the given cover of clouds.
pub fn turbidity(overcast: f32) -> f32 {
    match overcast {
        x if x <= 0.1 => 3.0,
        x if x <= 0.2 => 4.0,
        x if x <= 0.6 => 5.0,
        x if x <= 0.7 => 6.0,
        x if x <= 0.8 => 7.0,
        x if x <= 0.9 => 8.0,
        _ => 9.0,
    }
}

/// Brightness of a linear colour.
pub(crate) fn luminance(colour: Vec3) -> f32 {
    colour.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

fn desaturate(colour: Vec3, amount: f32) -> Vec3 {
    colour.lerp(Vec3::splat(luminance(colour)), amount)
}

/// Keeps the tables of the sky up to date, on a thread of its own, so that no frame waits for them.
#[derive(Debug, Default)]
pub struct SkyKeeper {
    tables: Option<Arc<AirTables>>,
    clear: Option<Arc<ClearSky>>,
    pending: Option<Receiver<(Arc<AirTables>, Arc<ClearSky>)>>,
    generation: u64,
}

/// The sun moves by a twentieth of a degree before the tables are made again.
const SUN_STEP: f32 = 0.999_999_5;

impl SkyKeeper {
    /// The clear sky for `sky`: exact when `wait` is set or nothing is known yet, else the last one that is ready.
    pub fn update(&mut self, sky: &Sky, bodies: &Bodies, wait: bool) -> Arc<ClearSky> {
        if let Some(pending) = &self.pending {
            match pending.try_recv() {
                Ok((tables, clear)) => {
                    self.take(tables, clear);
                    self.pending = None;
                }
                Err(TryRecvError::Disconnected) => self.pending = None,
                Err(TryRecvError::Empty) => {}
            }
        }
        let (air, sun) = (sky.air(), bodies.sun.direction);
        if let Some(clear) = &self.clear {
            let same_air = self.tables.as_ref().is_some_and(|tables| tables.air() == air);
            if same_air && clear.sun.dot(sun) >= SUN_STEP {
                return Arc::clone(clear);
            }
            if !wait {
                let clear = Arc::clone(clear);
                if self.pending.is_none() {
                    self.start(air, sun);
                }
                return clear;
            }
        }
        // what a thread still works on is for a sky from before the cut: it must not come after this one
        self.pending = None;
        let (tables, clear) = work_out(self.tables.clone(), air, sun);
        self.take(tables, Arc::clone(&clear));
        clear
    }

    /// Changes whenever the tables do.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    fn take(&mut self, tables: Arc<AirTables>, clear: Arc<ClearSky>) {
        self.tables = Some(tables);
        self.clear = Some(clear);
        self.generation += 1;
    }

    fn start(&mut self, air: Air, sun: Vec3) {
        let (sender, receiver) = sync_channel(1);
        let tables = self.tables.clone();
        let started = std::thread::Builder::new().name("rsz-sky".into()).spawn(move || {
            // the renderer may be gone by then
            let _ = sender.send(work_out(tables, air, sun));
        });
        match started {
            Ok(_) => self.pending = Some(receiver),
            Err(error) => tracing::warn!(%error, "no thread for the sky, it stays as it is"),
        }
    }
}

fn work_out(tables: Option<Arc<AirTables>>, air: Air, sun: Vec3) -> (Arc<AirTables>, Arc<ClearSky>) {
    let tables = tables
        .filter(|tables| tables.air() == air)
        .unwrap_or_else(|| Arc::new(AirTables::new(air)));
    let clear = Arc::new(tables.sky(sun));
    (tables, clear)
}

/// The light of `sky` in one go, for whoever needs it without drawing.
pub fn light_of(sky: &Sky) -> SkyLight {
    let bodies = sky.bodies();
    let clear = SkyKeeper::default().update(sky, &bodies, true);
    SkyLight::new(&clear, &bodies, sky.overcast)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keeper_works_only_when_the_sky_changes() {
        let mut keeper = SkyKeeper::default();
        let mut sky = Sky::default();
        let first = keeper.update(&sky, &sky.bodies(), true);
        let again = keeper.update(&sky, &sky.bodies(), true);
        assert!(Arc::ptr_eq(&first, &again));
        assert_eq!(keeper.generation(), 1);

        sky.moment.hours += 1.0;
        let bodies = sky.bodies();
        // not waited for: the old one comes back at once, the new one a little later
        assert!(Arc::ptr_eq(&first, &keeper.update(&sky, &bodies, false)));
        for _ in 0..2000 {
            if keeper.update(&sky, &bodies, false).sun.dot(bodies.sun.direction) >= SUN_STEP {
                assert_eq!(keeper.generation(), 2);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("the thread never answered");
    }

    #[test]
    fn a_sky_from_before_a_cut_does_not_come_back() {
        let mut keeper = SkyKeeper::default();
        let at = |hours: f64| {
            let mut sky = Sky::default();
            sky.moment.hours = hours;
            (sky, sky.bodies())
        };
        let (morning, noon, night) = (at(7.0), at(10.0), at(23.0));
        keeper.update(&morning.0, &morning.1, true);
        // a thread begins with noon, and the camera is cut to the night before it is done
        keeper.update(&noon.0, &noon.1, false);
        let exact = keeper.update(&night.0, &night.1, true);
        for _ in 0..100 {
            assert!(Arc::ptr_eq(&exact, &keeper.update(&night.0, &night.1, false)));
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
}
