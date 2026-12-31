// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): widgets/map.cpp (semaphore_window, obstacle_insert_window, obstacle_remove_window, vehicle_click_window), simulation/simulation.cpp (process_commands: setlight, insertmodel, deletemodel, sendaicommand)
//! The tools of an instructor: obstacles on the track, the signals of a train, commands to its driver, and lamps one by one.

use rsz_core::glam::DVec3;
use rsz_core::{End, InstanceId, VehicleId};
use rsz_events::{Contents, Effect};
use rsz_scenery::{Entry, Item, Options, Scenery};
use rsz_text::{Diagnostics, MemoryFiles};
use rsz_vfs::Vfs;
use serde::{Deserialize, Serialize};

use super::{Instruction, TrainSignal};
use crate::action::Refusal;
use crate::happening::Happening;
use crate::load::places::{ModelPlace, Places};
use crate::sim::{MOST_ORDER_TEXT, Simulation};

/// The file with the obstacles to choose from, a line for each: the name, a colon, and the model as in a scenery. Neither the original nor
/// its installation has one; whoever wants obstacles writes it.
pub const OBSTACLE_BANK: &str = "obstaclebank.txt";
/// The event of a scenery which is set off as a train runs into an obstacle.
const COLLISION: &str = "obstacle_collision";
/// A train whose head is so near an obstacle has run into it \[m\].
const TOUCHES: f64 = 0.8;
/// The most obstacles at one time.
const MOST_OBSTACLES: usize = 256;
/// The text of a model and the name of an obstacle are at most so long.
const MOST_MODEL_TEXT: usize = 1000;
/// The most lines read of the file of the obstacles.
const MOST_KINDS: usize = 1000;
/// The numbers by which a driver knows the signals of a train.
const SIGNAL_PC6: f64 = 30.0;
const SIGNAL_A1: f64 = 31.0;

/// The commands the original offers for a driver, by their names in the sceneries.
pub const COMMANDS: [&str; 20] = [
    "CabSignal",
    "Overhead",
    "Emergency_brake",
    "Timetable:",
    "SetVelocity",
    "SetProximityVelocity",
    "ShuntVelocity",
    "Wait_for_orders",
    "Prepare_engine",
    "Change_direction",
    "Obey_train",
    "Bank",
    "Shunt",
    "Loose_shunt",
    "Jump_to_first_order",
    "Jump_to_order",
    "Warning_signal",
    "Radio_channel",
    "SetLights",
    "SetSignal",
];

/// Something an instructor has put into the world.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Obstacle {
    /// Its number.
    pub number: u32,
    /// What it is called.
    pub name: String,
    /// The model as in a scenery.
    pub model: String,
    /// Where it is.
    pub position: DVec3,
    /// A train ran into it.
    pub hit: bool,
}

impl Obstacle {
    /// Whether it can be: it may come from a file or from the line.
    pub(super) fn is_sound(&self) -> bool {
        self.position.is_finite() && self.name.len() <= MOST_MODEL_TEXT && self.model.len() <= MOST_MODEL_TEXT
    }

    /// Its model and how it stands, for who draws it. Nothing if the text has none.
    pub fn place(&self, files: &Vfs) -> Option<ModelPlace> {
        let mut entry = read_model(&self.model)?;
        if let Item::Model(model) = &mut entry.item {
            model.position = self.position;
        }
        Places::find(files, &[entry]).models.pop()
    }
}

/// The one model of a text written as in a scenery.
fn read_model(text: &str) -> Option<Entry> {
    if text.len() > MOST_MODEL_TEXT {
        return None;
    }
    let mut files = MemoryFiles::default();
    files.insert("scenery/obstacle.scn", text);
    let options = Options {
        geometry: false,
        overhead_line: false,
        parallel: false,
        ..Options::default()
    };
    let read = Scenery::read(&files, "obstacle.scn", &options, &Diagnostics::default()).ok()?;
    // the reader puts this between what comes before the start and after it, in every text
    let mut entries = read
        .entries
        .into_iter()
        .filter(|entry| !matches!(entry.item, Item::FirstInit));
    let entry = entries
        .next()
        .filter(|entry| matches!(entry.item, Item::Model(_)))?;
    entries.next().is_none().then_some(entry)
}

/// The obstacles of [`OBSTACLE_BANK`]: their names and their models. A line without a colon is left out.
pub fn obstacle_bank(text: &str) -> Vec<(String, String)> {
    let read = |line: &str| {
        let mut parts = line.trim_end_matches('\r').split(':');
        let (name, model) = (parts.next()?, parts.next()?);
        Some((name.to_owned(), model.to_owned()))
    };
    text.lines().filter_map(read).take(MOST_KINDS).collect()
}

/// The state a lamp goes to as it is clicked: off, on, blinking, and off again. Nothing for one which can't be set.
pub fn next_lamp_state(now: f32) -> Option<u8> {
    if now < 0.0 || now.is_nan() {
        return None;
    }
    let next = now + 1.0;
    Some(if next >= 3.0 { 0 } else { next as u8 })
}

impl Simulation {
    /// The obstacles there are to choose from, by [`OBSTACLE_BANK`]. None without the file.
    pub fn obstacle_kinds(&self) -> Vec<(String, String)> {
        let file = self.content.files.find(OBSTACLE_BANK);
        let bytes = file.and_then(|file| file.read_limited(1 << 20).ok());
        obstacle_bank(&rsz_text::decode(&bytes.unwrap_or_default()))
    }

    /// Does what an instructor asks for.
    pub(crate) fn instruct(&mut self, what: &Instruction) -> Result<(), Refusal> {
        match what {
            Instruction::Obstacle {
                name,
                model,
                position,
            } => self.put_obstacle(name, model, *position),
            Instruction::Clear(number) => {
                let obstacles = &mut self.dispatch.obstacles;
                let place = obstacles.iter().position(|obstacle| obstacle.number == *number);
                obstacles.remove(place.ok_or(Refusal::NoSuchThing)?);
                Ok(())
            }
            Instruction::TrainSignal { vehicle, signal } => {
                let values = match signal {
                    TrainSignal::Usual => [0.0, 0.0],
                    TrainSignal::Pc6 => [SIGNAL_PC6, 1.0],
                    TrainSignal::A1 => [SIGNAL_A1, 1.0],
                };
                self.tell_driver(*vehicle, "SetSignal", values)
            }
            Instruction::Command {
                vehicle,
                text,
                values,
            } => self.tell_driver(*vehicle, text, *values),
            Instruction::Lamp { model, lamp, state } => self.set_lamp(*model, *lamp, *state),
        }
    }

    fn put_obstacle(&mut self, name: &str, model: &str, position: DVec3) -> Result<(), Refusal> {
        if !self.rail.leads {
            return Err(Refusal::Elsewhere);
        }
        let is_sound = position.is_finite() && name.len() <= MOST_MODEL_TEXT && read_model(model).is_some();
        if !is_sound || self.dispatch.obstacles.len() >= MOST_OBSTACLES {
            return Err(Refusal::Impossible);
        }
        self.dispatch.given = self.dispatch.given.wrapping_add(1);
        self.dispatch.obstacles.push(Obstacle {
            number: self.dispatch.given,
            name: name.to_owned(),
            model: model.to_owned(),
            position,
            hit: false,
        });
        Ok(())
    }

    /// A command for the driver in a vehicle, and for nobody else: without one nothing happens in the original.
    fn tell_driver(&mut self, vehicle: VehicleId, text: &str, values: [f64; 2]) -> Result<(), Refusal> {
        if text.len() > MOST_ORDER_TEXT || values.iter().any(|value| !value.is_finite()) {
            return Err(Refusal::Impossible);
        }
        let known = self.rail.vehicles.vehicle(vehicle).ok_or(Refusal::NoSuchThing)?;
        if known.is_replica() {
            return Err(Refusal::Elsewhere);
        }
        // the map of the original sends no place with the command
        if self.rail.drivers.get(vehicle).is_none() {
            return Err(Refusal::NothingToDo);
        }
        let command = Contents::new(text, values);
        self.rail
            .command_driver(&mut self.events, vehicle, &command, DVec3::ZERO);
        self.settle_events();
        Ok(())
    }

    fn set_lamp(&mut self, model: InstanceId, lamp: u8, state: u8) -> Result<(), Refusal> {
        if !self.rail.leads {
            return Err(Refusal::Elsewhere);
        }
        self.content
            .places
            .models
            .get(model.index())
            .ok_or(Refusal::NoSuchThing)?;
        let mut lights = [None; 8];
        let own = lights.get_mut(usize::from(lamp)).filter(|_| state < 3);
        *own.ok_or(Refusal::Impossible)? = Some(f32::from(state));
        rsz_events::World::apply(&mut self.rail, Effect::Lights { model, lights });
        Ok(())
    }

    /// Whether a train a person drives has run into an obstacle, on whichever machine they are: that is told once, and the scenery's event for
    /// it is set off. In the original somebody on foot sets it off as well, by coming as near; that is left out.
    pub(crate) fn step_obstacles(&mut self) {
        if self.dispatch.obstacles.iter().all(|obstacle| obstacle.hit) {
            return;
        }
        let driven = self.rail.drivers.iter().filter(|driver| driver.person);
        let heads: Vec<(VehicleId, DVec3)> = driven
            .filter_map(|driver| {
                let vehicle = self.rail.vehicles.vehicle(driver.vehicle)?;
                Some((driver.vehicle, vehicle.end(End::Front)))
            })
            .collect();
        for obstacle in &mut self.dispatch.obstacles {
            let touches =
                |head: &&(VehicleId, DVec3)| obstacle.position.distance_squared(head.1) < TOUCHES * TOUCHES;
            let Some((vehicle, _)) = heads.iter().find(touches).filter(|_| !obstacle.hit) else {
                continue;
            };
            obstacle.hit = true;
            self.rail.out.push(Happening::ObstacleHit {
                obstacle: obstacle.number,
                vehicle: *vehicle,
            });
            self.events.launch_named(&mut self.rail, COLLISION, None);
        }
        self.settle_events();
    }
}
