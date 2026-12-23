// SPDX-License-Identifier: MPL-2.0
//! The scenarios of tools/cpp-reference (its README.md has the format), as far as they are read before the run: the operations
//! come from the `.ops.csv` the run wrote.

use std::path::Path;

use rsz_brakes::{BrakeDelays, LOCAL_BRAKE_POSITIONS};
use rsz_core::VehicleId;
use rsz_dynamics::derailment::TrackDamage;
use rsz_dynamics::weather::{Railhead, adhesion_factor, air_density, plain_friction};
use rsz_physics::rig::Rig;
use rsz_physics::settings::{CollisionModel, CouplerModel, DerailmentModel, Settings};
use rsz_physics::{Driver, FrameTime, Placement, VehicleCommand};
use rsz_vehicle_def::fiz::{Couplings, LocalBrakeKind};

use super::operations::operate;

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

/// A scenario.
pub struct Scenario {
    pub frame: FrameTime,
    pub duration: f64,
    pub every: u64,
    pub settings: Settings,
    pub orders: Vec<Order>,
    around: Vec<(String, Vec<String>)>,
    friction: Friction,
}

/// Of the rails.
#[derive(Clone, Copy)]
struct Friction {
    /// Of the track.
    track: f32,
    /// By the weather, without `physics.weather`.
    weather: f32,
    /// What lies on the rails, with it.
    rails: Railhead,
    /// How long ago the last wheels went over them \[s\].
    since_wheels: Option<f64>,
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
    pub fn read(path: &Path) -> Self {
        let text =
            std::fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let mut scenario = Self {
            frame: FrameTime { dt: 0.01, steps: 2 },
            duration: 60.0,
            every: 5,
            settings: Settings::default(),
            orders: Vec::new(),
            around: Vec::new(),
            friction: Friction {
                track: 0.25,
                weather: 1.0,
                rails: Railhead::default(),
                since_wheels: None,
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
                "setting" => scenario.setting(&pair(rest[0])),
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
                // the dice of the original aren't ours, and the operations come from the run, those of its driver too
                _ => {}
            }
        }
        scenario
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

    fn setting(&mut self, (key, value): &(String, String)) {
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
            key => panic!("no setting {key} here"),
        }
    }

    /// The vehicles of the scenario on a line, with the names of theirs.
    pub fn rig(&mut self, installation: &Path) -> (Rig, Vec<(String, VehicleId)>) {
        let mut rig = Rig::with(self.settings.clone(), 1);
        for (what, words) in std::mem::take(&mut self.around) {
            self.change(&mut rig, &what, &words);
        }
        self.friction_of(&mut rig);
        let mut names = Vec::new();
        for order in &self.orders {
            let definition =
                super::definition(installation, &order.path).unwrap_or_else(|error| panic!("{error}"));
            let turned = order.key("reversed").is_some_and(|word| number(word) != 0.0);
            let speed = order.number("speed") / 3.6;
            let (load, amount) = order
                .key("load")
                .map_or(("", "0"), |load| load.split_once(':').unwrap_or((load, "1")));
            let ready = order
                .key("ready")
                .map_or(speed != 0.0, |word| number(word) != 0.0);
            let cab = order.number("cab") as i32;
            let placement = Placement {
                velocity: if turned { -speed } else { speed },
                cab,
                ready,
                load: load.to_owned(),
                amount: number(amount) as f32,
                ..Placement::default()
            };
            let id = rig.add(&order.name, definition, &placement, order.number("gap"), turned);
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
        (rig, names)
    }

    /// How many operations the run wrote down before its first row: `rig` did them already.
    pub fn done_before(&self) -> usize {
        self.orders.iter().map(|order| order.pressures().count()).sum()
    }

    /// What whoever puts a vehicle down does with its brakes: the independent one of a vehicle on standby, and the setting.
    /// What of it isn't written yet is among the unported parts of the outcome.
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
            weather,
            rails,
            since_wheels,
        } = &self.friction;
        let model = &rig.fleet.settings().weather;
        rig.track.friction_dry = f64::from(*track);
        rig.track.friction = if model.enabled && model.adhesion {
            rig.track.friction_dry * adhesion_factor(model, rails, rig.track.snow, *since_wheels).min(1.0)
        } else {
            plain_friction(*track, 1.0, *weather)
        };
    }

    /// A line `track`, `voltage` or `weather`, before the run or in it.
    pub fn change(&mut self, rig: &mut Rig, what: &str, words: &[String]) {
        if what == "voltage" {
            rig.voltage = number(&words[0]);
            return;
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
                key => panic!("{key} isn't here yet"),
            }
        }
        self.friction_of(rig);
    }
}
