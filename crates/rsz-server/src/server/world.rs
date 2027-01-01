// SPDX-License-Identifier: MPL-2.0
//! The commands which change the world: the clock, the weather, events, trains and the radio-stop.

use std::path::Path;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, PlayerId, TrackId, VehicleId};
use rsz_net::HOST;
use rsz_net::message::RadioSignal;
use rsz_net::radio::{CHANNELS, RadioKind};
use rsz_sim::Action;
use rsz_sim::signals::Instruction;
use rsz_weather::Command;

use super::run::ServerLoop;
use super::setup::read_vehicle_set;
use crate::command::{ObstacleCommand, RadioStopTarget, TimeCommand, TrainCommand, WeatherCommand};

/// Trains nearer to each other than this get one radio-stop \[m\]. It reaches 2 km.
const ONE_STOP: f64 = 500.0;

impl ServerLoop {
    pub(super) fn time(&mut self, command: TimeCommand) -> Result<String, String> {
        let clock = |server: &Self| {
            let live = server.live.as_ref().ok_or("there is no session")?;
            Ok::<_, String>(live.host.lock().world_clock())
        };
        let set = |server: &Self, speed: f64, paused: bool| {
            if let Some(live) = &server.live {
                live.host.lock().set_clock(speed, paused, None);
            }
        };
        let now = clock(self)?;
        Ok(match command {
            TimeCommand::Show => {
                let time = self.simulation.sky().time();
                format!(
                    "time {:02}:{:02}:{:02} speed={} paused={} frame={}",
                    time.hour,
                    time.minute,
                    time.second as u32,
                    now.speed,
                    now.paused,
                    self.simulation.frames()
                )
            }
            TimeCommand::SetSeconds(seconds) => {
                let date = self.simulation.sky().world().clock().date();
                self.act(&Action::Weather(Box::new(Command::Clock { date, seconds })))?;
                let whole = seconds as u32;
                format!(
                    "it's {:02}:{:02}:{:02}",
                    whole / 3600,
                    whole / 60 % 60,
                    whole % 60
                )
            }
            TimeCommand::Speed(speed) => {
                set(self, speed, now.paused);
                format!("the time goes {speed} times as fast")
            }
            TimeCommand::Pause => {
                set(self, now.speed, true);
                "the time stands still".into()
            }
            TimeCommand::Resume => {
                set(self, now.speed, false);
                "the time goes on".into()
            }
        })
    }

    pub(super) fn weather(&mut self, command: WeatherCommand) -> Result<String, String> {
        let command = match command {
            WeatherCommand::Show => {
                let world = self.simulation.sky().world();
                let told = world.told();
                return Ok(format!(
                    "sky={} overcast={:.2} fog={:.0}m temperature={:.1}C snow={:.2}m",
                    told.sky.name(),
                    told.overcast,
                    told.fog_range,
                    world.temperature(),
                    world.snow().depth
                ));
            }
            WeatherCommand::Preset { kind, seconds } => Command::Preset { kind, seconds },
            WeatherCommand::Overcast(value) => Command::Overcast(value),
            WeatherCommand::Fog(range) => Command::FogRange(range),
            WeatherCommand::Temperature(degrees) => Command::Temperature(degrees),
            WeatherCommand::Text { text, seconds } => Command::Text { text, seconds },
        };
        self.act(&Action::Weather(Box::new(command)))?;
        Ok("the weather changes".into())
    }

    pub(super) fn event(&mut self, wanted: &str) -> Result<String, String> {
        let program = &self.setup.content.program;
        let numbered = || {
            let id = wanted.parse().ok().map(EventId)?;
            program.event_name(id).map(|_| id)
        };
        let id = program
            .event(wanted)
            .or_else(|| program.event(&wanted.to_lowercase()))
            .or_else(numbered)
            .ok_or_else(|| format!("no event matching '{wanted}'"))?;
        let name = program
            .event_name(id)
            .map(ToString::to_string)
            .unwrap_or_default();
        self.act(&Action::Event(id))?;
        tracing::info!(%name, "event launched by a command");
        Ok(format!("launched {name}"))
    }

    fn find_vehicle(&self, wanted: &str) -> Result<VehicleId, String> {
        let vehicles = self.simulation.vehicles();
        let numbered = || {
            let number = wanted.strip_prefix('#').unwrap_or(wanted);
            let id = number.parse().ok().map(VehicleId)?;
            vehicles.vehicle(id).map(|_| id)
        };
        vehicles
            .find(wanted)
            .or_else(|| vehicles.find(&wanted.to_lowercase()))
            .or_else(numbered)
            .or_else(|| {
                let mut all = vehicles.vehicles();
                all.find(|vehicle| vehicle.name().eq_ignore_ascii_case(wanted))
                    .map(|vehicle| vehicle.id())
            })
            .ok_or_else(|| format!("no vehicle matching '{wanted}'"))
    }

    fn find_track(&self, wanted: &str) -> Result<TrackId, String> {
        let network = self.simulation.network();
        // names of tracks are often numbers, so the name comes first
        let named = network.tracks().iter().position(|track| {
            let name = track.name.as_deref();
            name.is_some_and(|name| name.eq_ignore_ascii_case(wanted))
        });
        let numbered = || {
            let id = wanted.strip_prefix('#')?.parse().ok().map(TrackId)?;
            network.track(id).map(|_| id)
        };
        named
            .map(TrackId::from)
            .or_else(numbered)
            .ok_or_else(|| format!("no track matching '{wanted}'"))
    }

    pub(super) fn train(&mut self, command: TrainCommand) -> Result<String, String> {
        match command {
            TrainCommand::List => self.list_vehicles(),
            TrainCommand::Put(text) => {
                let path = Path::new(text.trim());
                let text = if !text.contains('\n') && path.is_file() {
                    read_vehicle_set(path).map_err(|error| error.to_string())?
                } else {
                    text
                };
                let before = self.simulation.vehicles().ids();
                self.act(&Action::Spawn(text))?;
                let new = self
                    .simulation
                    .vehicles()
                    .vehicles()
                    .filter(|vehicle| !before.contains(&vehicle.id()));
                let names: Vec<&str> = new.map(|vehicle| vehicle.name()).collect();
                Ok(format!("placed {}: {}", names.len(), names.join(" ")))
            }
            TrainCommand::Move {
                vehicle,
                track,
                offset,
            } => {
                let (vehicle, track) = (self.find_vehicle(&vehicle)?, self.find_track(&track)?);
                self.act(&Action::Move {
                    vehicle,
                    track,
                    offset,
                })?;
                Ok(format!("moved to track #{} at {offset} m", track.0))
            }
            TrainCommand::Remove { vehicle } => {
                let vehicle = self.find_vehicle(&vehicle)?;
                self.send_out_of(vehicle)?;
                self.act(&Action::Remove(vehicle))?;
                Ok("the train is taken away".into())
            }
        }
    }

    fn list_vehicles(&self) -> Result<String, String> {
        let live = self.live.as_ref().ok_or("there is no session")?;
        let session = live.host.lock();
        let vehicles = self.simulation.vehicles();
        let ids = vehicles.ids();
        let mut lines = vec![format!("{} vehicle(s)", ids.len())];
        for id in ids {
            let Some(vehicle) = vehicles.vehicle(id) else {
                continue;
            };
            let simulator = session.simulator(id);
            let (speed, driver) = if simulator == HOST {
                let body = vehicles.fleet().vehicle(id);
                let speed = body.map_or(0.0, |body| body.state.body.velocity);
                let driver = self.simulation.driver(id);
                let driver = if driver.is_some_and(|driver| !driver.person) {
                    "computer".to_owned()
                } else {
                    "nobody".to_owned()
                };
                (speed, driver)
            } else {
                // here it is only shown
                let train = session.fleet().train_of(id).unwrap_or(id);
                let shown = session.replicas().trains().find(|(one, _)| *one == train);
                let speed = shown.map_or(0.0, |(_, shown)| shown.speed);
                (speed, format!("player#{}", simulator.0))
            };
            lines.push(format!(
                "  #{} {} speed={:.1}km/h driver={driver}",
                id.0,
                vehicle.name(),
                speed.abs() * 3.6
            ));
        }
        Ok(lines.join("\n"))
    }

    /// Everybody who sits at a desk of the train gets up, and the train comes back to this machine.
    fn send_out_of(&mut self, vehicle: VehicleId) -> Result<(), String> {
        let live = self.live.as_mut().ok_or("there is no session")?;
        let mut session = live.host.lock();
        let seated: Vec<PlayerId> = session
            .seats()
            .iter()
            .filter(|seat| session.fleet().are_together(seat.vehicle, vehicle))
            .map(|seat| seat.player)
            .collect();
        for player in &seated {
            session.unseat(*player);
        }
        if !seated.is_empty() {
            live.bridge.step(&mut self.simulation, &mut session);
        }
        Ok(())
    }

    /// `setlight` of the original.
    pub(super) fn lamp(&mut self, wanted: &str, lamp: u8, state: u8) -> Result<String, String> {
        let names = &self.setup.content.model_names;
        let model = names
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(wanted))
            .map(|(_, model)| *model)
            .ok_or_else(|| format!("no model matching '{wanted}'"))?;
        self.act(&Action::Instruct(Instruction::Lamp { model, lamp, state }))?;
        let state = ["off", "on", "blinking"][usize::from(state.min(2))];
        Ok(format!("lamp {lamp} of {wanted} is {state}"))
    }

    /// `insertmodel` and `deletemodel` of the original.
    pub(super) fn obstacle(&mut self, command: ObstacleCommand) -> Result<String, String> {
        match command {
            ObstacleCommand::List => {
                let there = self.simulation.dispatch().obstacles();
                let mut lines = vec![format!("{} obstacle(s)", there.len())];
                lines.extend(there.iter().map(|one| {
                    let DVec3 { x, y, z } = one.position;
                    let hit = if one.hit { " (hit)" } else { "" };
                    format!("  #{} {} at {x:.1} {y:.1} {z:.1}{hit}", one.number, one.name)
                }));
                let kinds = self.simulation.obstacle_kinds();
                if !kinds.is_empty() {
                    let names: Vec<&str> = kinds.iter().map(|(name, _)| name.as_str()).collect();
                    lines.push(format!("to choose from: {}", names.join(", ")));
                }
                Ok(lines.join("\n"))
            }
            ObstacleCommand::Put { place, model } => {
                let kinds = self.simulation.obstacle_kinds();
                let kind = kinds
                    .into_iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&model));
                let (name, model) = kind.unwrap_or_else(|| ("obstacle".to_owned(), model));
                self.act(&Action::Instruct(Instruction::Obstacle {
                    name,
                    model,
                    position: place,
                }))?;
                let number = self
                    .simulation
                    .dispatch()
                    .obstacles()
                    .last()
                    .map_or(0, |one| one.number);
                tracing::info!(number, "obstacle put down by a command");
                Ok(format!("put down #{number}"))
            }
            ObstacleCommand::Remove(number) => {
                self.act(&Action::Instruct(Instruction::Clear(number)))?;
                Ok("the obstacle is taken away".into())
            }
        }
    }

    /// The radio-stop as `globalradiostop` gives it, at each of the places (`simulation.cpp`).
    pub(super) fn radio_stop(&mut self, target: &RadioStopTarget) -> Result<String, String> {
        let mut places: Vec<DVec3> = Vec::new();
        match target {
            RadioStopTarget::All => {
                for vehicle in self.simulation.vehicles().vehicles() {
                    let place = vehicle.state.frame.position;
                    if places.iter().all(|other| other.distance(place) >= ONE_STOP) {
                        places.push(place);
                    }
                }
            }
            RadioStopTarget::Vehicle(name) => {
                let id = self.find_vehicle(name)?;
                let vehicle = self.simulation.vehicles().vehicle(id);
                places.extend(vehicle.map(|vehicle| vehicle.state.frame.position));
            }
            RadioStopTarget::Position(place) => places.push(*place),
        }
        for place in &places {
            self.act(&Action::RadioStop(*place))?;
            // the bridge tells it on the channel 0 only, which no set of a player is on
            if let Some(live) = &self.live {
                let mut session = live.host.lock();
                for channel in CHANNELS {
                    session.send_radio_signal(channel, RadioKind::Cab, *place, RadioSignal::Stop);
                }
            }
        }
        tracing::warn!(places = places.len(), "radio-stop by a command");
        Ok(format!("radio-stop sent from {} place(s)", places.len()))
    }
}
