// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulation.cpp (update_scripting_interface), vehicle/dynamic/weather.cpp in what the vehicles get of the weather
//! The weather, the clock and the light of a simulation, and who gets what of them.

use rsz_core::PHYSICS_DT;
use rsz_core::glam::{DVec3, Vec2};
use rsz_dynamics::weather::{Settings as WeatherPhysics, sway_profile, wire_sway};
use rsz_events::{Environment, EnvironmentChange, Moment};
#[cfg(feature = "net")]
use rsz_net::weather::{WeatherKeeper, WeatherNews, WeatherState};
use rsz_track::{Snowfall, Wire};
use rsz_vehicle::world::WeatherAround;
use rsz_weather::{Command, CommandError, Snapshot, World};

/// The hour the clock stood at, as the events and the drivers have it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Time {
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
    /// 0 to 60.
    pub second: f64,
}

/// Where the weather comes from.
#[derive(Debug)]
enum Source {
    /// It is stepped here, and so many steps of the physics were done.
    Own(Box<World>, u64),
    /// Of a session: its commands hold from steps of their own, and what came late is made up for.
    #[cfg(feature = "net")]
    Session {
        keeper: Box<WeatherKeeper>,
        /// The steps done before the clock of the session began.
        begun: u64,
    },
}

/// The weather of a simulation.
#[derive(Debug)]
pub struct Sky(Source);

impl Sky {
    /// A weather of this simulation alone, after so many steps of the physics.
    pub fn new(world: World, step: u64) -> Self {
        Self(Source::Own(Box::new(world), step))
    }

    /// The weather as it is now.
    pub fn world(&self) -> &World {
        match &self.0 {
            Source::Own(world, _) => world,
            #[cfg(feature = "net")]
            Source::Session { keeper, .. } => keeper.world(),
        }
    }

    /// Goes on to a step of the physics.
    pub(crate) fn advance_to(&mut self, step: u64) {
        match &mut self.0 {
            Source::Own(world, done) => {
                while *done < step {
                    world.advance(PHYSICS_DT);
                    *done += 1;
                }
            }
            #[cfg(feature = "net")]
            Source::Session { keeper, begun } => keeper.advance_to(step.saturating_sub(*begun)),
        }
    }

    /// Changes the weather or the clock. In a session it has to go by the host: then this does nothing.
    pub fn apply(&mut self, command: &Command) -> Result<(), CommandError> {
        match &mut self.0 {
            Source::Own(world, _) => {
                for fault in world.apply(command)? {
                    tracing::warn!("a word of the weather: {fault:?}");
                }
                Ok(())
            }
            #[cfg(feature = "net")]
            Source::Session { .. } => Ok(()),
        }
    }

    /// The state to be saved.
    pub fn snapshot(&self) -> Snapshot {
        self.world().snapshot()
    }

    /// From now on it is the weather of a session, which goes by its news.
    #[cfg(feature = "net")]
    pub(crate) fn join(&mut self, keeper: WeatherKeeper, begun: u64) {
        let keeper = Box::new(keeper);
        self.0 = Source::Session { keeper, begun };
    }

    /// The clock of the session began after so many steps of this simulation.
    #[cfg(feature = "net")]
    pub(crate) fn begin_at(&mut self, steps: u64) {
        if let Source::Session { begun, .. } = &mut self.0 {
            *begun = steps;
        }
    }

    /// Whether the weather is that of the machine which leads, as far as this one can know.
    #[cfg(feature = "net")]
    pub(crate) fn is_in_step(&self) -> bool {
        match &self.0 {
            Source::Session { keeper, .. } => keeper.is_in_step(),
            Source::Own(..) => true,
        }
    }

    /// Takes news of the weather of the session.
    #[cfg(feature = "net")]
    pub(crate) fn take(&mut self, news: &WeatherNews) {
        if let WeatherNews::Setup(setup) = news {
            let begun = match self.0 {
                Source::Session { begun, .. } => begun,
                Source::Own(..) => 0,
            };
            // the table of climates is that of the scenery's files, as on all machines
            let stations = self.world().stations().clone();
            self.join(WeatherKeeper::of(setup, stations), begun);
        }
        if let Source::Session { keeper, .. } = &mut self.0 {
            keeper.take(news.clone());
        }
    }

    /// The state for who joins the session, if it is the weather of one.
    #[cfg(feature = "net")]
    pub(crate) fn session_state(&self) -> Option<WeatherState> {
        match &self.0 {
            Source::Session { keeper, .. } => Some(keeper.state()),
            Source::Own(..) => None,
        }
    }

    /// Whether the commands of a session change it.
    pub fn is_of_session(&self) -> bool {
        !matches!(self.0, Source::Own(..))
    }

    /// What time it is.
    pub fn time(&self) -> Time {
        let seconds = self.world().clock().seconds();
        let whole = seconds.floor().clamp(0.0, 86_399.0) as u32;
        Time {
            hour: (whole / 3600) as u8,
            minute: (whole / 60 % 60) as u8,
            second: f64::from(whole % 60) + (seconds - seconds.floor()),
        }
    }

    /// The moment of a step, for the events.
    pub(crate) fn moment(&self, now: f64, dt: f64) -> Moment {
        let time = self.time();
        Moment {
            now,
            dt,
            hour: time.hour.into(),
            minute: time.minute.into(),
            second: time.second,
        }
    }

    /// What the memory cells of the scenery are told.
    pub(crate) fn environment(&self) -> Environment {
        let told = self.world().told();
        Environment {
            // with the colon the sceneries compare them with
            weather: format!("{}:", told.sky.name()).into(),
            overcast: told.overcast.into(),
            visibility: told.fog_range.into(),
            period: if told.day { "day:" } else { "night:" }.into(),
            hour: told.hour.into(),
            minute: told.minute.into(),
            season: format!("{}:", told.season.name()).into(),
            day: told.year_day.into(),
            report: told.report.into(),
        }
    }

    /// What the vehicles feel of it.
    pub(crate) fn around(&self, physics: &WeatherPhysics) -> WeatherAround {
        let world = self.world();
        let around = world.around();
        let snow = world.snow();
        let falling = world.falling();
        WeatherAround {
            temperature: around.temperature,
            air_pressure: world.pressure().map(f64::from),
            falling: world.falling_intensity().into(),
            snowing: falling.is_snow(),
            blowing: snow.blowing.into(),
            wind: level(around.wind),
            snowfall: Snowfall {
                brought: snow.brought,
                depth: snow.depth.into(),
                drift: snow.drift.into(),
            },
            snow_density: snow.density.into(),
            loose: snow.fresh,
            wetness: snow.wetness,
            rails: *world.railhead(),
            wire_ice: snow.wire_ice_for_contact(),
            plaster: snow.plaster.into(),
            friction: world.friction(physics),
        }
    }
}

/// A wind over the ground.
fn level(wind: Vec2) -> DVec3 {
    DVec3::new(wind.x.into(), 0.0, wind.y.into())
}

/// The command which does what an event asks of the weather.
pub(crate) fn command_of(change: EnvironmentChange) -> Command {
    match change {
        EnvironmentChange::Overcast(overcast) => Command::Overcast(overcast),
        EnvironmentChange::Visibility(range) => Command::FogRange(range),
        EnvironmentChange::Report { text, seconds } => Command::Text {
            text: text.to_string(),
            seconds,
        },
    }
}

/// How the wind blows the wires aside.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Sway {
    settings: WeatherPhysics,
    wind: DVec3,
    ice: f64,
    density: f64,
}

impl Sway {
    pub fn new(sky: &Sky, settings: &WeatherPhysics) -> Self {
        let world = sky.world();
        Self {
            settings: *settings,
            wind: level(world.around().wind),
            ice: world.snow().wire_ice_total().into(),
            density: world.around().air_density,
        }
    }

    /// How far a wire is moved at a place along it, from 0 to 1.
    pub fn at(&self, wire: &Wire, along: f64) -> DVec3 {
        if !self.settings.wires_sway() {
            return DVec3::ZERO;
        }
        let level = DVec3::new(wire.along.x, 0.0, wire.along.z);
        let length = level.length();
        if length < 1.0 {
            return DVec3::ZERO;
        }
        let across = DVec3::new(-level.z, 0.0, level.x) / length;
        let sway = wire_sway(
            &self.settings,
            length,
            self.wind.dot(across),
            self.ice,
            self.density,
        );
        across * sway * sway_profile(along)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rsz_weather::{Setup, Stations};

    fn sky(seconds: f64) -> Sky {
        let setup = Setup {
            seconds,
            ..Setup::default()
        };
        Sky::new(World::new(&setup, Stations::builtin()).0, 0)
    }

    #[test]
    fn the_clock_goes_with_the_steps() {
        let mut sky = sky(86_399.0);
        assert_eq!((sky.time().hour, sky.time().minute), (23, 59));
        sky.advance_to(250);
        let time = sky.time();
        assert_eq!((time.hour, time.minute), (0, 0));
        assert!((time.second - 1.5).abs() < 1e-6, "{time:?}");
        let moment = sky.moment(2.5, 0.02);
        assert_eq!((moment.hour, moment.now), (0, 2.5));
    }

    #[test]
    fn events_change_the_weather_through_commands() {
        let mut sky = sky(43_200.0);
        for change in [
            EnvironmentChange::Overcast(1.5),
            EnvironmentChange::Visibility(700.0),
        ] {
            sky.apply(&command_of(change)).expect("a sound command");
        }
        let environment = sky.environment();
        assert!((environment.overcast - 1.5).abs() < 1e-3, "{environment:?}");
        assert!((environment.visibility - 700.0).abs() < 1.0, "{environment:?}");
        assert_eq!(&*environment.period, "day:");
        let text = command_of(EnvironmentChange::Report {
            text: "nonsense".into(),
            seconds: 5.0,
        });
        assert!(sky.apply(&text).is_err());
    }
}
