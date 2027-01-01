// SPDX-License-Identifier: MPL-2.0
//! The scenarios of tools/cpp-reference (its README.md has the format), as far as they are read before the run: the operations
//! come from the `.ops.csv` the run wrote.

use std::collections::{BTreeMap, HashMap};
use std::path::Path;
use std::sync::Arc;

use glam::DVec3;
use rsz_brakes::{BrakeDelays, LOCAL_BRAKE_POSITIONS};
use rsz_core::VehicleId;
use rsz_dynamics::derailment::TrackDamage;
use rsz_dynamics::weather::{Railhead, adhesion_factor, air_density, plain_friction};
use rsz_physics::load::assign_load;
use rsz_physics::rig::Rig;
use rsz_physics::settings::{CollisionModel, CouplerModel, DerailmentModel, Settings};
use rsz_physics::{Driver, FrameTime, Placement, VehicleCommand};
use rsz_vehicle_def::fiz::{Couplings, LocalBrakeKind};

use super::drawn::individual;
use super::operations::operate;

/// What a vehicle of the original has at the start, by its place in the scenario and the name of the value.
pub type First<'a> = &'a dyn Fn(usize, &str) -> Option<f64>;

/// A vehicle of a scenario.
pub struct Order {
    pub path: String,
    pub name: String,
    keys: Vec<(String, String)>,
}

impl Order {
    fn key(&self, wanted: &str) -> Option<&str> {
        self.keys
            .iter()
            .find(|(key, _)| key == wanted)
            .map(|(_, value)| value.as_str())
    }

    fn number(&self, wanted: &str) -> f64 {
        self.key(wanted).map_or(0.0, number)
    }

    /// The pressures it starts with, as operations: what the run writes down first, before the first row.
    fn pressures(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.keys.iter().filter_map(|(key, value)| {
            let operation = match key.as_str() {
                "pipe" => "FillPipe",
                "mainpipe" => "FillMainPipe",
                "reservoir" => "FillMainReservoir",
                _ => return None,
            };
            Some((operation, value.as_str()))
        })
    }
}

/// An operation of the text at its times, or a change of what is around: the target `track`, `voltage` or `weather`.
struct Event {
    from: f64,
    until: f64,
    every: f64,
    target: String,
    words: Vec<String>,
}

impl Event {
    /// `10 loco IncMainCtrl 1` or `10..40/2 loco IncMainCtrl 1`, from 10 s to 40 s every 2 s.
    fn of(time: &str, rest: &[&str]) -> Result<Self, String> {
        let seconds = |word: &str| word.parse::<f64>().map_err(|_| format!("no time: {time}"));
        let (from, rest_of) = time.split_once("..").unwrap_or((time, ""));
        let (until, every) = rest_of.split_once('/').unwrap_or((from, "0"));
        let (target, words) = rest.split_first().ok_or("no target")?;
        Ok(Self {
            from: seconds(from)?,
            until: seconds(until)?,
            every: seconds(every)?,
            target: (*target).to_owned(),
            words: words.iter().map(|word| (*word).to_owned()).collect(),
        })
    }

    fn is_due(&self, frame: u64, length: f64) -> bool {
        let frames = |seconds: f64| (seconds / length).round() as u64;
        let (first, last) = (frames(self.from), frames(self.until));
        let every = if self.every > 0.0 {
            frames(self.every).max(1)
        } else {
            1
        };
        (first..=last).contains(&frame) && (frame - first).is_multiple_of(every)
    }
}

/// A scenario.
pub struct Scenario {
    pub frame: FrameTime,
    pub duration: f64,
    pub every: u64,
    pub settings: Settings,
    pub orders: Vec<Order>,
    around: Vec<(String, Vec<String>)>,
    events: Vec<Event>,
    friction: Friction,
}

/// Of the rails.
#[derive(Clone, Copy)]
struct Friction {
    /// Of the track.
    track: f32,
    /// Of all tracks (`friction`).
    all: f32,
    /// By the weather, without `physics.weather`.
    weather: f32,
    /// What lies on the rails, with it.
    rails: Railhead,
    /// How long ago the last wheels went over them \[s\].
    since_wheels: Option<f64>,
    /// It is a road, whose friction the state of the rails has no part in.
    road: bool,
}

/// A number, or a word for one.
pub fn number(word: &str) -> f64 {
    match word {
        "on" | "yes" => 1.0,
        "off" | "no" => 0.0,
        word => word.parse().unwrap_or_else(|_| panic!("not a number: {word}")),
    }
}

fn pair(word: &str) -> (String, String) {
    // a key alone is one which is on
    let (key, value) = word.split_once('=').unwrap_or((word, "1"));
    (key.to_owned(), value.to_owned())
}

impl Scenario {
    pub fn read(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::parse(&text)
    }

    /// Of its text.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut scenario = Self {
            frame: FrameTime { dt: 0.01, steps: 2 },
            duration: 60.0,
            every: 5,
            // those of the original since a53a875, which the references are of. The light model of road vehicles is no part of the
            // program they come from
            settings: Settings {
                simple_road_vehicles: false,
                ..Settings::default()
            },
            orders: Vec::new(),
            around: Vec::new(),
            events: Vec::new(),
            friction: Friction {
                track: 0.25,
                all: 1.0,
                weather: 1.0,
                rails: Railhead::default(),
                since_wheels: None,
                road: false,
            },
        };
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or_default();
            let words: Vec<&str> = line.split_whitespace().collect();
            let Some((first, rest)) = words.split_first() else {
                continue;
            };
            match *first {
                "step" => scenario.frame.dt = number(rest[0]),
                "iterations" => scenario.frame.steps = number(rest[0]) as u32,
                "duration" => scenario.duration = number(rest[0]),
                "every" => scenario.every = number(rest[0]) as u64,
                "setting" => {
                    for word in rest {
                        scenario.setting(&pair(word))?;
                    }
                }
                "steam" => return Err("a steam locomotive alone, which rsz-steam compares itself".to_owned()),
                "track" | "voltage" | "weather" => {
                    scenario.around.push((
                        (*first).to_owned(),
                        rest.iter().map(|word| (*word).to_owned()).collect(),
                    ));
                }
                "vehicle" => scenario.order(rest, None),
                "vehicles" => {
                    for count in 1..=number(rest[0]) as usize {
                        scenario.order(&rest[1..], Some(count));
                    }
                }
                time if time.starts_with(|sign: char| sign.is_ascii_digit()) => {
                    scenario.events.push(Event::of(time, rest)?);
                }
                // the dice of the original aren't ours
                _ => {}
            }
        }
        Ok(scenario)
    }

    fn order(&mut self, words: &[&str], count: Option<usize>) {
        let keys: Vec<(String, String)> = words[1..].iter().map(|word| pair(word)).collect();
        const KNOWN: &[&str] = &[
            "name",
            "cab",
            "reversed",
            "ready",
            "speed",
            "load",
            "brake",
            "coupling",
            "gap",
            "pipe",
            "mainpipe",
            "reservoir",
            "permissive",
        ];
        for (key, _) in &keys {
            assert!(KNOWN.contains(&key.as_str()), "no key {key} of a vehicle here");
        }
        let place = self.orders.len() + 1;
        let mut order = Order {
            path: words[0].to_owned(),
            name: String::new(),
            keys,
        };
        let name = order
            .key("name")
            .map_or_else(|| format!("v{place}"), str::to_owned);
        order.name = count.map_or(name.clone(), |count| format!("{name}{count}"));
        self.orders.push(order);
    }

    fn setting(&mut self, (key, value): &(String, String)) -> Result<(), String> {
        let on = matches!(value.as_str(), "yes" | "1" | "on");
        let settings = &mut self.settings;
        match key.as_str() {
            "physics.collisions" => {
                settings.collisions = match value.as_str() {
                    "old" => CollisionModel::Old,
                    "monitor" => CollisionModel::Monitor,
                    _ => CollisionModel::Physical,
                }
            }
            "physics.derailment" => {
                settings.derailment = match value.as_str() {
                    "off" => DerailmentModel::Off,
                    "old" => DerailmentModel::Old,
                    "monitor" => DerailmentModel::Monitor,
                    _ => DerailmentModel::Physical,
                }
            }
            "couplerphysics" => {
                settings.couplers = if on {
                    CouplerModel::All
                } else {
                    CouplerModel::Linear
                }
            }
            "physics.weather" => settings.weather.enabled = on,
            "physics.sleepheld" => settings.rest_when_held = on,
            "physics.pipewake" => settings.pipe_wake = number(value),
            "crashdamage" => settings.crash_damage = on,
            "friction" => self.friction.all = number(value) as f32,
            // whether the caller tells of the snow on the track, which a scenario does by itself
            "physics.snow" => {}
            key => return Err(format!("no setting {key} here")),
        }
        Ok(())
    }

    /// The vehicles of the scenario on a line, with the names of theirs. `first` tells what a vehicle of the original has at
    /// the start, by its place in the scenario and the name of the value: each is put down as the individual the original drew.
    pub fn rig(
        &mut self,
        installation: &Path,
        first: Option<First<'_>>,
    ) -> Result<(Rig, Vec<(String, VehicleId)>), String> {
        self.settings.load_weights = load_weights(installation)?;
        let mut rig = Rig::with(self.settings.clone(), 1);
        // the track of the program, not that a vehicle of the game stands on before its first step
        (rig.track.quality, rig.track.max_speed) = (0, -1.0);
        for (what, words) in std::mem::take(&mut self.around) {
            let words: Vec<&str> = words.iter().map(String::as_str).collect();
            self.change(&mut rig, &what, &words)?;
        }
        self.friction_of(&mut rig);
        let mut names = Vec::new();
        let mut definitions = HashMap::new();
        for (place, order) in self.orders.iter().enumerate() {
            let definition = match definitions.get(&order.path) {
                Some(definition) => Arc::clone(definition),
                None => {
                    let definition = super::definition(installation, &order.path)?;
                    definitions.insert(order.path.clone(), Arc::clone(&definition));
                    definition
                }
            };
            let turned = order.key("reversed").is_some_and(|word| number(word) != 0.0);
            let speed = order.number("speed"); // [km/h]
            let (load, amount) = order
                .key("load")
                .map_or(("", "0"), |load| load.split_once(':').unwrap_or((load, "1")));
            let ready = order.key("ready").is_none_or(|word| number(word) != 0.0);
            let cab = order.number("cab") as i32;
            let mut placement = Placement {
                velocity: (if turned { -speed } else { speed }) / 3.6,
                cab,
                ready,
                load: load.to_owned(),
                amount: number(amount) as f32,
                ..Placement::default()
            };
            let id = rig.add(
                &order.name,
                Arc::clone(&definition),
                &placement,
                order.number("gap"),
                turned,
            );
            if let Some(first) = first {
                let individual = individual(&definition, &|name| first(place, name))
                    .map_err(|error| format!("{}: {error}", order.name))?;
                placement.position = DVec3::new(0.0, 0.0, rig.position(id));
                rig.vehicle_mut(id).renew(individual, &placement, &self.settings);
                // that one is no part of the state of a vehicle alone
                if load == "pantstate" {
                    rig.fleet
                        .with_turn(id, |turn| assign_load(turn, load, placement.amount));
                }
            }
            let driver = (cab != 0).then_some(Driver {
                person: true,
                primary: true,
            });
            rig.fleet.set_driver(id, driver);
            self.brakes_of(&mut rig, id, order, ready && cab != 0 && speed < 1.0);
            let couplings = Couplings(order.number("coupling") as u32);
            if couplings != Couplings(0) {
                rig.join_last(couplings);
            }
            names.push((order.name.clone(), id));
        }
        for (order, (_, id)) in self.orders.iter().zip(&names) {
            for (operation, pressure) in order.pressures() {
                operate(&mut rig, *id, operation, &[pressure]);
            }
        }
        self.friction.road = rig
            .fleet
            .vehicles()
            .all(|vehicle| !vehicle.definition().is_rail());
        self.friction_of(&mut rig);
        // the original looks around as it puts them down
        rig.look_around();
        Ok((rig, names))
    }

    /// Does the scenario by its own text, without a run of the original; `look` sees the vehicles after every frame. The
    /// operations of its driver, `Prepare` and `ReleaseBrakes`, are only in a run.
    pub fn run(
        &mut self,
        installation: &Path,
        mut look: impl FnMut(u64, &mut Rig) -> Result<(), String>,
    ) -> Result<Rig, String> {
        let (mut rig, names) = self.rig(installation, None)?;
        let events = std::mem::take(&mut self.events);
        let frames = (self.duration / self.frame.total()).round() as u64;
        for frame in 0..frames {
            for event in &events {
                if !event.is_due(frame, self.frame.total()) {
                    continue;
                }
                let words: Vec<&str> = event.words.iter().map(String::as_str).collect();
                if matches!(event.target.as_str(), "track" | "voltage" | "weather") {
                    self.change(&mut rig, &event.target, &words)?;
                    continue;
                }
                let (operation, words) = words.split_first().ok_or("no operation")?;
                for (name, id) in &names {
                    if event.target == "*" || event.target == *name {
                        // whether it did anything is no matter here
                        let _ = operate(&mut rig, *id, operation, words);
                    }
                }
            }
            rig.step(self.frame);
            look(frame + 1, &mut rig)?;
        }
        Ok(rig)
    }

    /// How many operations the run wrote down before its first row: `rig` did them already.
    pub fn done_before(&self) -> usize {
        self.orders.iter().map(|order| order.pressures().count()).sum()
    }

    /// What whoever puts a vehicle down does with its brakes: the independent one of a vehicle on standby, and the setting.
    fn brakes_of(&self, rig: &mut Rig, id: VehicleId, order: &Order, standby: bool) {
        let definition = rig.vehicle_mut(id).definition().clone();
        let mut commands = Vec::new();
        if standby && definition.fiz.brakes.local != LocalBrakeKind::Manual {
            commands.push(VehicleCommand::IncLocalBrakeLevel {
                speed: LOCAL_BRAKE_POSITIONS as f32,
            });
            if definition.fiz.control.eim_emergency {
                commands.push(VehicleCommand::DecLocalBrakeLevel { speed: 1.0 });
            }
        }
        for setting in order.key("brake").unwrap_or_default().chars() {
            let settings: &[BrakeDelays] = match setting {
                'G' => &[BrakeDelays::G],
                'P' => &[BrakeDelays::P],
                'R' => &[BrakeDelays::R],
                'M' => &[BrakeDelays::R, BrakeDelays::R | BrakeDelays::M],
                _ => panic!("no setting {setting} of a brake"),
            };
            commands.extend(
                settings
                    .iter()
                    .map(|setting| VehicleCommand::BrakeDelaySwitch { setting: *setting }),
            );
        }
        for command in commands {
            // the original looks at no result either
            let _ = rig.fleet.command(id, command);
        }
    }

    fn friction_of(&self, rig: &mut Rig) {
        let Friction {
            track,
            all,
            weather,
            rails,
            since_wheels,
            road,
        } = &self.friction;
        let model = &rig.fleet.settings().weather;
        rig.track.friction_dry = f64::from(*track * *all);
        rig.track.friction = if model.enabled && model.adhesion && !road {
            rig.track.friction_dry * adhesion_factor(model, rails, rig.track.snow, *since_wheels).min(1.0)
        } else {
            plain_friction(*track, *all, *weather)
        };
    }

    /// A line `track`, `voltage` or `weather`, before the run or in it.
    pub fn change(&mut self, rig: &mut Rig, what: &str, words: &[&str]) -> Result<(), String> {
        if what == "voltage" {
            rig.voltage = number(words.first().ok_or("no voltage")?);
            return Ok(());
        }
        for word in words {
            let (key, value) = pair(word);
            let value = number(&value);
            match format!("{what}.{key}").as_str() {
                "track.friction" => self.friction.track = value as f32,
                "track.dHtrack" => rig.shape.slope = value,
                "track.R" => rig.shape.radius = value,
                "track.dHrail" => rig.shape.superelevation = value,
                "track.Width" => rig.track.width = value,
                "track.Velmax" => rig.track.max_speed = value,
                "track.QualityFlag" => rig.track.quality = value as i32,
                "track.DamageFlag" => rig.track.damage = TrackDamage(value as i32),
                "track.snow" => rig.track.snow = value,
                "track.snow_density" => rig.track.snow_density = value,
                "weather.temperature" => {
                    // the original keeps it in single precision
                    rig.weather.temperature = f64::from(value as f32);
                    rig.weather.air_density = air_density(rig.weather.temperature);
                    rig.fleet.settings_mut().air_temperature = value as f32;
                }
                "weather.factor" => self.friction.weather = value as f32,
                "weather.rain" => rig.weather.rain = value,
                "weather.snow" => rig.weather.snow = value,
                "weather.wind_along" => rig.weather.wind_along = value,
                "weather.wind_across" => rig.weather.wind_across = value,
                "weather.water" => self.friction.rails.water = value as f32,
                "weather.dirt" => self.friction.rails.dirt = value as f32,
                "weather.ice" => self.friction.rails.ice = value as f32,
                "weather.leaves" => self.friction.rails.leaves = value as f32,
                "weather.since_wheels" => self.friction.since_wheels = (value >= 0.0).then_some(value),
                key => return Err(format!("{key} isn't here")),
            }
        }
        self.friction_of(rig);
        Ok(())
    }
}

/// The mass of a piece of each load \[kg\], from `data/load_weights.txt` of an installation: `{ passengers: 80 ... }`.
fn load_weights(installation: &Path) -> Result<BTreeMap<String, f32>, String> {
    let path = installation.join("data/load_weights.txt");
    let text = std::fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
    let text = String::from_utf8_lossy(&text);
    let mut words = text
        .split(|c: char| c.is_whitespace() || "{},;".contains(c))
        .filter(|word| !word.is_empty());
    let mut weights = BTreeMap::new();
    while let (Some(name), Some(mass)) = (words.next(), words.next()) {
        let mass = mass
            .parse()
            .map_err(|_| format!("{}: {name} {mass}", path.display()))?;
        weights.insert(name.trim_end_matches(':').to_lowercase(), mass);
    }
    Ok(weights)
}
