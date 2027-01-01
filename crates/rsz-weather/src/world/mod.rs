// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): environment/weather.cpp, simulation/simulationenvironment.cpp
//! The one state of the weather, stepped with steps of its own.
//!
//! [`World::advance`] takes any time and does whole steps of it: a tenth of a second for the change of the weather, the
//! clouds and the wind ([`STEP`]), a second for the snow and the rails, five for the light. Machines which give the same
//! commands between the same steps therefore have the same weather to the bit, however often they draw. [`World::step`] is
//! one step of any length, for a test or a quick look ahead.

mod command;
mod setup;
mod snapshot;
mod view;

use std::sync::OnceLock;

use rsz_core::Rng;
use rsz_core::glam::{DVec2, Vec2};
use rsz_dynamics::weather::{Railhead, Settings, adhesion_factor};
use rsz_scenery::Georeference;

pub use command::{Command, CommandError, RailPart};
pub use setup::{Choice, Setup};
pub use snapshot::{Snapshot, UnsoundSnapshot};
pub use view::{Around, SkyName, Told, View};

use crate::change;
use crate::climate::Stations;
use crate::clock::Clock;
use crate::clouds::clouds_from_overcast;
use crate::conditions::{
    Conditions, Place, Precipitation, fog_range_from_visibility, visibility_from_fog_range,
};
use crate::num::{clamp, max, min, unit};
use crate::psychrometry::{self, Falling};
use crate::rails::{self, RailSurface};
use crate::sky::{Dome, Light, Moon, Observer, Sun};
use crate::snow::SnowCover;
use crate::surface::SurfaceWeather;
use crate::wind::{self, Wind};
use snapshot::{SkyMoment, State};

/// The step of the weather \[s\].
pub const STEP: f64 = 0.1;
/// The snow and the rails go every so many steps: what one of them changes in a tenth of a second would be lost in the
/// rounding of single precision.
const GROUND_STEPS: u32 = 10;
/// And the light of the sky.
const SKY_STEPS: u32 = 50;
/// The most one call of [`World::advance`] does \[s\]: a week.
const LONGEST_ADVANCE: f64 = 7.0 * 86400.0;
/// The offset of the clouds is kept within so many metres; the noise they are made of repeats long before.
const CLOUDS_PERIOD: f64 = 1024.0 * 1024.0;

/// The weather of a simulation.
#[derive(Clone, Debug)]
pub struct World {
    state: State,
    stations: Stations,
    /// Worked out of the state when somebody asks: it takes a tenth of a millisecond.
    sky: OnceLock<(Light, Dome)>,
}

impl World {
    /// The weather a simulation starts with, and what of its description wasn't understood.
    ///
    /// `stations` is the table of climates. It is no part of the state: machines of one session need the same one, or the
    /// server has to send the weather a climate made ([`Command::Weather`]) and not the name of it.
    pub fn new(setup: &Setup, stations: Stations) -> (Self, Vec<crate::section::Fault>) {
        let mut draws = Rng::named(setup.seed, "weather");
        let mut wind_draws = Rng::named(setup.seed, "weather.wind");
        let state = State {
            clock: Clock::new(setup.date, setup.seconds),
            ticks: 0,
            pending: 0.0,
            time: 0.0,
            full: setup.full || setup.choice != Choice::Scenery,
            leaves: setup.leaves(),
            place: setup.place,
            observer: setup.observer,
            ground: setup.ground,
            target: Conditions::default(),
            current: Conditions::default(),
            change: None,
            overcast: 0.1,
            fog_range: 7500.0,
            described_clouds: false,
            described_fog: false,
            temperature: setup.temperature,
            cloud_offset: DVec2::ZERO,
            wind: Wind::new(&mut wind_draws),
            snow: SnowCover {
                wire_ice_kinds: setup.wire_ice_kinds(),
                ..SnowCover::default()
            },
            rails: RailSurface::default(),
            sky: SkyMoment::default(),
            draws: draws.clone(),
            wind_draws,
        };
        let mut world = Self {
            state,
            stations,
            sky: OnceLock::new(),
        };
        world.start_atmosphere(setup.atmosphere.as_ref(), &mut draws);
        world.state.draws = draws;
        let faults = world.start_weather(setup);
        let (weather, daylight) = (world.surface_weather(), world.daylight());
        let leaves = world.leaves_falling();
        // wet in the rain, iced in a freezing rain, with the leaves of the autumn
        world.state.rails.settle(&weather, daylight, leaves);
        world.refresh_sky();
        (world, faults)
    }

    /// `seconds` later, in whole steps; what is left is kept for the next time. A time which is none does nothing.
    pub fn advance(&mut self, seconds: f64) {
        if seconds.is_nan() || seconds <= 0.0 {
            return;
        }
        self.state.pending += seconds.min(LONGEST_ADVANCE);
        // the sum of ten hundredths is a little less than a tenth
        while self.state.pending > STEP - 1e-6 {
            self.state.pending -= STEP;
            self.tick();
        }
    }

    fn tick(&mut self) {
        let ticks = self.state.ticks.wrapping_add(1);
        self.state.ticks = ticks;
        self.state.clock.advance(STEP);
        self.look(STEP);
        if ticks.is_multiple_of(GROUND_STEPS) {
            self.lie(STEP * f64::from(GROUND_STEPS));
        }
        if ticks.is_multiple_of(SKY_STEPS) {
            self.refresh_sky();
        }
        self.blow(STEP);
    }

    /// One step of any length \[s\] with all of the weather in it: the sum of many short ones, but for what the wind does
    /// in the meantime.
    pub fn step(&mut self, seconds: f64) {
        if !seconds.is_finite() || seconds < 0.0 {
            return;
        }
        self.state.clock.advance(seconds);
        self.look(seconds);
        self.lie(seconds);
        self.refresh_sky();
        self.blow(seconds);
    }

    /// The conditions, the clouds and the air.
    fn look(&mut self, dt: f64) {
        let state = &mut self.state;
        if let Some(change) = &mut state.change {
            change.done += dt;
            let t = (change.done / f64::from(change.seconds)).clamp(0.0, 1.0) as f32;
            if t >= 1.0 {
                state.change = None;
                state.current.clone_from(&state.target);
            } else {
                state.current = change::mix(&change.from, &state.target, t);
            }
        } else if state.current != state.target {
            state.current.clone_from(&state.target);
        }
        self.write_back();
        let velocity = self.cloud_velocity().as_dvec2();
        let state = &mut self.state;
        state.time += dt;
        let offset = state.cloud_offset + velocity * dt;
        state.cloud_offset = offset - (offset / CLOUDS_PERIOD).floor() * CLOUDS_PERIOD;
        if let (Some(lowest), Some(highest)) = (state.current.temperature_min, state.current.temperature_max)
        {
            let (hour, minute, second) = state.clock.time();
            let hour = f32::from(hour) + f32::from(minute) / 60.0 + f32::from(second) / 3600.0;
            state.temperature = psychrometry::diurnal_temperature(lowest, highest, hour);
        }
    }

    /// The snow and the rails.
    fn lie(&mut self, dt: f64) {
        let (weather, daylight, leaves) = (self.surface_weather(), self.daylight(), self.leaves_falling());
        let state = &mut self.state;
        state.snow.step(dt, &weather);
        state.rails.time_scale = state.snow.time_scale;
        state.rails.step(dt, &weather, daylight, leaves);
    }

    fn blow(&mut self, dt: f64) {
        let state = &mut self.state;
        state
            .wind
            .step(dt as f32, &state.current.wind, &mut state.wind_draws);
    }

    /// The light of the sky at this moment. The moment is kept in the state, so that a machine which gets the state has the
    /// same light.
    fn refresh_sky(&mut self) {
        self.state.sky = SkyMoment {
            clock: self.state.clock,
            temperature: self.temperature(),
            overcast: self.state.overcast,
            described: self.described_look(),
        };
        self.sky = OnceLock::new();
    }

    fn sky(&self) -> &(Light, Dome) {
        self.sky.get_or_init(|| self.light_up())
    }

    fn light_up(&self) -> (Light, Dome) {
        let SkyMoment {
            clock,
            temperature,
            overcast,
            described,
        } = self.state.sky;
        let sun = Sun::at(&clock, self.state.observer, temperature);
        let moon = Moon::at(&clock, self.state.observer, temperature);
        let dome = Dome::new(sun.direction, sun.height, overcast);
        (Light::new(&sun, &moon, &dome, overcast, described), dome)
    }

    /// The clouds and what falls made of the old overcast.
    fn follow_overcast(&mut self) {
        let state = &mut self.state;
        state.target.clouds = clouds_from_overcast(state.overcast);
        state.target.precipitation = Precipitation::Automatic;
        state.target.precipitation_intensity = unit(state.overcast - 1.0);
        state.target.normalize();
        state.described_clouds = false;
    }

    /// The haze made of the old range of the fog.
    fn follow_fog_range(&mut self) {
        let state = &mut self.state;
        state.target.visibility = visibility_from_fog_range(state.fog_range, state.overcast);
        state.target.groundfog_thickness = 0.0;
        state.target.haze_height = 800.0;
        state.target.normalize();
        state.described_fog = false;
    }

    /// The old overcast and range of the fog of the weather described.
    fn write_back(&mut self) {
        let state = &mut self.state;
        if state.described_clouds {
            state.overcast = state.current.overcast();
        }
        if state.described_fog {
            let weather = &state.current;
            let visibility = if weather.groundfog_thickness > 0.0 {
                min(weather.visibility, weather.groundfog_visibility)
            } else {
                weather.visibility
            };
            state.fog_range = clamp(
                fog_range_from_visibility(visibility, state.overcast),
                10.0,
                50000.0,
            );
        }
    }

    /// The date and the time.
    pub fn clock(&self) -> &Clock {
        &self.state.clock
    }

    /// The weather of now, in the middle of a change or not.
    pub fn conditions(&self) -> &Conditions {
        &self.state.current
    }

    /// The weather it changes to, or the one of now when nothing changes: what a panel edits.
    pub fn target(&self) -> &Conditions {
        &self.state.target
    }

    /// How long the change of the weather still takes \[s\]; 0 when there is none.
    pub fn change_left(&self) -> f64 {
        self.state
            .change
            .as_ref()
            .map_or(0.0, |change| (f64::from(change.seconds) - change.done).max(0.0))
    }

    /// The temperature of the air \[degrees C\], within -90 to 60.
    pub fn temperature(&self) -> f32 {
        let temperature = self.state.temperature;
        if temperature.is_finite() {
            clamp(temperature, -90.0, 60.0)
        } else {
            15.0
        }
    }

    /// The dew point the weather gives, within the same limits.
    fn described_dew_point(&self) -> Option<f32> {
        self.state
            .current
            .dew_point
            .filter(|dew| dew.is_finite())
            .map(|dew| clamp(dew, -90.0, 60.0))
    }

    /// The pressure of the air \[hPa\], where a report told it.
    pub fn pressure(&self) -> Option<f32> {
        self.state.current.pressure
    }

    /// The relative humidity of the air, 0..1: of the dew point of the weather, or what such a weather is likely to have.
    pub fn humidity(&self) -> f32 {
        if let Some(dew_point) = self.described_dew_point() {
            return psychrometry::relative_humidity(self.temperature(), dew_point);
        }
        let weather = &self.state.current;
        // saturated in a fog, nearly so while something falls, drier the clearer the sky
        if weather.groundfog_thickness > 0.0 || weather.visibility < 1000.0 {
            0.98
        } else if self.state.overcast > 1.0 {
            0.92
        } else {
            0.55 + 0.3 * unit(self.state.overcast)
        }
    }

    /// The dew point \[degrees C\].
    pub fn dew_point(&self) -> f32 {
        match self.described_dew_point() {
            Some(dew_point) => min(dew_point, self.temperature()),
            None => psychrometry::dew_point(self.temperature(), self.humidity()),
        }
    }

    /// The wet-bulb temperature \[degrees C\]: that of a thing with water drying off it, and of the flakes falling.
    pub fn wet_bulb(&self) -> f32 {
        psychrometry::wet_bulb(self.temperature(), self.humidity())
    }

    /// What falls.
    pub fn falling(&self) -> Falling {
        if self.state.overcast <= 1.0 {
            return Falling::Nothing;
        }
        let rain = match self.state.current.precipitation {
            Precipitation::Rain if self.state.described_clouds => Some(true),
            Precipitation::Snow if self.state.described_clouds => Some(false),
            _ => None,
        };
        // without a described moisture the temperature of the air decides, as it always did
        let wet_bulb = self.state.current.dew_point.is_some().then(|| self.wet_bulb());
        psychrometry::falling_kind(self.temperature(), wet_bulb, rain)
    }

    /// How hard it falls, 0..1.
    pub fn falling_intensity(&self) -> f32 {
        unit(self.state.overcast - 1.0)
    }

    /// The weather at the ground, as the snow and the rails take it.
    pub fn surface_weather(&self) -> SurfaceWeather {
        let intensity = self.falling_intensity();
        let snow = self.falling().is_snow();
        SurfaceWeather {
            temperature: self.temperature(),
            snowfall: if snow { intensity } else { 0.0 },
            rainfall: if snow { 0.0 } else { intensity },
            wind: self.state.wind.vector(),
            // thick enough to leave rime on the wires
            fog: unit(1.0 - self.state.current.visibility / 1000.0),
            humidity: self.humidity(),
            wet_bulb: self.wet_bulb(),
        }
    }

    fn daylight(&self) -> f32 {
        rails::daylight(Sun::at(&self.state.clock, self.state.observer, self.temperature()).height)
    }

    fn leaves_falling(&self) -> f32 {
        rails::leaf_season(self.state.clock.year_day()) * max(self.state.leaves, 0.0)
    }

    /// The wind the clouds go with \[m/s\], x to the west and z to the north of where it blows to.
    pub fn cloud_velocity(&self) -> Vec2 {
        let weather = &self.state.current;
        wind::from_direction(weather.cloud_wind_direction, weather.cloud_wind_speed)
    }

    /// The mean wind at the ground \[m/s\], without its gusts; of a weather which describes none, that of the clouds slowed
    /// down.
    pub fn ground_wind(&self) -> Vec2 {
        let ground = &self.state.current.wind;
        if ground.described {
            wind::from_direction(ground.direction, ground.speed)
        } else {
            self.cloud_velocity() / 1.5
        }
    }

    /// The wind at the ground at this moment, and the gusts it carries over the land.
    pub fn wind(&self) -> &Wind {
        &self.state.wind
    }

    /// The snow on the ground and the ice on the wires. `brought`, `depth` and `drift` are what a track needs to know how
    /// much snow lies on it.
    pub fn snow(&self) -> &SnowCover {
        &self.state.snow
    }

    /// What lies on the heads of the rails in the open, for [`adhesion_factor`]; it is the wetness and the ice of the
    /// roads and the platforms too. A tunnel keeps its rails dry and clean (`Railhead::default()`).
    pub fn railhead(&self) -> &Railhead {
        &self.state.rails.state
    }

    /// The light in the open. `level` is what the lamps and the drivers go by.
    pub fn light(&self) -> &Light {
        &self.sky().0
    }

    /// The mean colours of the sky.
    pub fn dome(&self) -> &Dome {
        &self.sky().1
    }

    /// The place the sky is looked at from.
    pub fn observer(&self) -> Observer {
        self.state.observer
    }

    /// Where the scenery lies, for the climate; `None` when nobody told.
    pub fn place(&self) -> Option<Place> {
        self.state.current.place.or(self.state.place)
    }

    /// The table of climates in use.
    pub fn stations(&self) -> &Stations {
        &self.stations
    }

    /// The old overcast: the clouds 0 to 1, and past it how hard something falls, up to 2.
    pub fn overcast(&self) -> f32 {
        self.state.overcast
    }

    /// The old range of the fog \[m\], 10 to 50 000, which thickens with the overcast.
    pub fn fog_range(&self) -> f32 {
        self.state.fog_range
    }

    /// Whether the weather is described in full, and drawn and lit so.
    fn described_look(&self) -> bool {
        self.state.described_clouds && self.state.full
    }

    /// The share of the adhesion the weather leaves before any wheels went over the rails: what the drivers expect, and what
    /// the roads get.
    pub fn friction(&self, settings: &Settings) -> f32 {
        if settings.enabled && settings.adhesion {
            let factor = adhesion_factor(settings, self.railhead(), 0.0, None);
            return if factor > 0.98 {
                1.0
            } else {
                clamp(factor as f32, 0.5, 1.0)
            };
        }
        match self.falling() {
            Falling::Nothing => 1.0,
            falling if falling.is_snow() => 0.75,
            _ => 0.85,
        }
    }
}

impl Setup {
    /// The place of the point 0, 0 of a scenery which lies on the map, for its climate ([`Setup::place`]).
    pub fn place_of(georeference: Georeference) -> Option<Place> {
        let origin = crate::georeference::Origin::new(georeference)?;
        Some(origin.place(rsz_core::glam::DVec3::ZERO).into())
    }
}

#[cfg(test)]
mod tests;
