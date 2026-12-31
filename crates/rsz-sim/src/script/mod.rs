// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): scripting/lua.cpp, world/Event.cpp, world/EvLaunch.cpp
//! What the scripts of a scenery can ask of the simulation and be told by it, besides the events they make.
//!
//! `sim/scripts.rs` runs them. Here is what stands behind the functions of `docs/SCENERY-LUA.md`:
//!
//! - [`Asked`] answers a [`Request`]: `answers` has the objects of the scenery, `trains` the vehicles and their drivers. Whatever changes the
//!   world goes out as an [`Effect`](rsz_events::Effect), as if an event of the scenery had done it, so the other machines of a session and a
//!   saved drive have it the same way.
//! - [`Watches`] are the launchers the scripts made.
//! - [`Work`] is all of that which is saved.

mod answers;
mod trains;
mod watches;

use std::collections::VecDeque;

use rsz_core::{VehicleId, math};
use rsz_events::{Events, Heard, LooseParts, Observer};
use rsz_script::request::{Kind, Reply, Request, Told};
use rsz_script::{HandlerCall, ScriptEvents};
use rsz_weather::Command;
use serde::{Deserialize, Serialize};

pub(crate) use watches::Watches;

use crate::happening::Happening;
use crate::sim::Simulation;
use crate::sim::railway::Railway;
use crate::sim::sky::Sky;

/// So many calls of functions of scripts wait for a step with room for them at most.
const MOST_CALLS: usize = 1 << 16;

/// What the scripts have in the simulation beside their events.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Work {
    pub watches: Watches,
    /// The submodels they moved which no event of the scenery moves.
    pub parts: LooseParts,
    /// What was heard of the scenery and not looked at yet.
    heard: VecDeque<Heard>,
    /// Functions to be called.
    calls: VecDeque<HandlerCall>,
}

impl Work {
    /// Takes over what the events of the scenery have to tell.
    pub fn hear(&mut self, events: &mut Events) {
        self.heard.extend(events.take_heard());
    }

    /// A step begins: the parts move, and the launchers are looked at. All of them see the world as it is before any function is called.
    pub fn begin_step(&mut self, rail: &mut Railway, events: &mut Events, observers: &[Observer], now: f64) {
        for (model, submodel) in self.parts.step(events.state().moment().dt) {
            let name = rail.content.places.models.get(model.index());
            if let Some(name) = name.and_then(|place| place.name.clone()) {
                events.launch_named(rail, &format!("{name}.{submodel}:done"), None);
            }
        }
        rail.objects.follow_parts(self.parts.iter());
        self.hear(events);
        let calls = self.watches.poll(rail, events, observers, now);
        self.push(calls);
    }

    /// Functions to be called, one after another.
    fn push(&mut self, calls: impl IntoIterator<Item = HandlerCall>) {
        for call in calls {
            if self.calls.len() >= MOST_CALLS {
                tracing::warn!("too many functions of scripts wait to be called, the rest is dropped");
                return;
            }
            self.calls.push_back(call);
        }
    }

    /// An event of the scripts runs: whoever waits for it is called after it.
    pub fn ran(&mut self, call: &HandlerCall) {
        let calls = self.watches.ran(call);
        self.calls.extend(calls);
    }

    /// The next function to be called: those which wait first, then what is heard, in the order it was.
    pub fn next(&mut self, own: &mut ScriptEvents, events: &Events, now: f64) -> Option<HandlerCall> {
        loop {
            if let Some(call) = self.calls.pop_front() {
                return Some(call);
            }
            let calls = match self.heard.pop_front()? {
                Heard::Called {
                    name,
                    by,
                    more_delay,
                    most_delay,
                } => {
                    let mut calls = Vec::new();
                    if let Some(event) = own.find(&name)
                        && most_delay.is_none_or(|most| own.delay(event).is_some_and(|delay| delay <= most))
                    {
                        own.dispatch(event, by, more_delay, now, &mut calls);
                    }
                    calls
                }
                heard => self.watches.hear(&heard, events),
            };
            self.push(calls);
        }
    }

    /// How many functions wait.
    pub fn waiting(&self) -> usize {
        self.calls.len() + self.heard.len()
    }

    /// The same with what the events have still to tell: a state to be saved.
    pub fn to_be_saved(&self, events: &Events) -> Self {
        let mut work = self.clone();
        work.heard.extend(events.heard().iter().cloned());
        work
    }

    /// Whether it can be gone on from, for a state from a file.
    pub fn is_sound(&self) -> bool {
        self.parts.is_sound() && self.watches.is_sound()
    }

    /// Puts the world back to where the state was saved.
    pub fn put_back(&self, rail: &mut Railway, events: &mut Events) {
        rail.objects.follow_parts(self.parts.iter());
        events.hear_of(self.watches.events());
    }
}

/// The simulation, for one request of a script.
pub(crate) struct Asked<'a> {
    pub rail: &'a mut Railway,
    pub events: &'a mut Events,
    /// The events of the scripts.
    pub own: &'a ScriptEvents,
    pub work: &'a mut Work,
    /// The circuits they asked for which the scenery hasn't got.
    pub circuits: &'a [String],
    pub sky: &'a Sky,
    /// The weather they ask for.
    pub weather: &'a mut Vec<Command>,
    pub now: f64,
}

/// Nothing to tell: it was done.
fn done() -> Reply {
    Ok(Vec::new())
}

/// One thing told.
fn one(told: impl Into<Told>) -> Reply {
    Ok(vec![told.into()])
}

fn vehicle(id: VehicleId) -> Told {
    Told::Object(Kind::Vehicle, id.0)
}

impl Asked<'_> {
    /// Does what is asked for, or answers it.
    pub fn answer(&mut self, request: &Request) -> Reply {
        match request {
            Request::Watch(watch, handler) => {
                let at = rsz_script::LauncherId(handler.0);
                let waiting = watches::Waiting::new(watch, self.rail, self.events, self.now);
                self.work.watches.add(at, waiting)?;
                self.events.hear_of(self.work.watches.events());
                Ok(vec![Told::Object(Kind::Launcher, at.0)])
            }
            Request::StopWatch(launcher) => {
                self.work.watches.remove(*launcher);
                let own = rsz_script::Cause::Launcher(*launcher);
                self.work.calls.retain(|call| call.by != own);
                self.events.hear_of(self.work.watches.events());
                done()
            }
            Request::Weather => self.weather_now(),
            Request::SetOvercast(overcast) => self.change_weather(Command::Overcast(*overcast as f32)),
            Request::SetVisibility(range) => self.change_weather(Command::FogRange(*range as f32)),
            Request::SetWeather(text, seconds) => self.change_weather(Command::Text {
                text: text.clone(),
                seconds: *seconds as f32,
            }),
            request => match self.of_scenery(request) {
                Some(reply) => reply,
                None => self.of_vehicles(request),
            },
        }
    }

    fn weather_now(&self) -> Reply {
        let world = self.sky.world();
        let (told, around, snow) = (world.told(), world.around(), world.snow());
        // the wind is said by where it blows from, clockwise from the north; x goes to the west and z to the north
        let (west, north) = (f64::from(around.wind.x), f64::from(around.wind.y));
        let speed = math::hypot(west, north);
        let from = math::atan2(west, -north).to_degrees();
        one(Told::table([
            ("kind", told.sky.name().into()),
            ("overcast", f64::from(told.overcast).into()),
            ("visibility", f64::from(told.fog_range).into()),
            ("temperature", f64::from(world.temperature()).into()),
            ("rain", around.rain.into()),
            ("snow", around.snow.into()),
            ("snow_depth", f64::from(snow.depth).into()),
            ("wind", speed.into()),
            ("wind_from", from.rem_euclid(360.0).into()),
            ("season", told.season.name().into()),
            ("is_day", told.day.into()),
            ("report", told.report.into()),
        ]))
    }

    /// It is tried on a copy, so that the script hears what is wrong with it. In a session the host tells it to all.
    fn change_weather(&mut self, command: Command) -> Reply {
        let mut trial = self.sky.world().clone();
        trial.apply(&command).map_err(|error| error.to_string())?;
        self.weather.push(command);
        done()
    }
}

impl Simulation {
    /// Changes the weather as the scripts asked in this step.
    pub(crate) fn weather_of_scripts(&mut self) {
        let Some(scripts) = &mut self.scripts else { return };
        for command in scripts.take_weather() {
            if self.sky.is_of_session() {
                self.rail.out.push(Happening::WeatherAsked(command));
            } else if let Err(error) = self.sky.apply(&command) {
                tracing::warn!("a script changed the weather: {error}");
            }
        }
    }
}
