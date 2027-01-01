// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp, world/whoismode.h, utilities/parser.cpp
//! What the events do when they run.

use std::sync::Arc;

use rsz_core::{EventId, MemCellId, VehicleId};
use rsz_scenery::{Animation, Name, Parts};

use crate::cell::Contents;
use crate::crew;
use crate::events::Events;
use crate::program::{Act, Program, Test};
use crate::world::{Effect, Note, Play, World};

/// A `multiple` event may set itself off only with a delay of so many seconds.
const LEAST_REPEAT: f64 = 5.0;

/// The question a `whois` event asks of the vehicle which set it off, by its mask: the mask divided by 8.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Question {
    /// The name of the train, the stations left, whether it stops at the next one.
    Train,
    /// +8: the destination, the direction, the power.
    Destination,
    /// +16: the name of the load, how much there is and can be.
    Load,
    /// +24: the type of the vehicle, how far the brakes are released, the distance to an obstacle.
    VehicleType,
    /// +32: the name of the vehicle.
    VehicleName,
    /// +40: the next station, whether the train stops there.
    NextStation,
    /// +48: the station after the next one, whether the train stops there.
    StationAfterNext,
}

impl Question {
    /// By the mask of the event. The three lowest bits and those above the sixth don't count.
    pub fn from_mask(mask: i64) -> Self {
        match (mask >> 3) & 7 {
            0 => Self::Train,
            1 => Self::Destination,
            2 => Self::Load,
            3 => Self::VehicleType,
            4 => Self::VehicleName,
            6 => Self::StationAfterNext,
            // +56 has no meaning of its own and asks what +40 asks: there are sceneries which use it
            _ => Self::NextStation,
        }
    }
}

fn number(flag: bool) -> f64 {
    f64::from(u8::from(flag))
}

/// What to write into the cell. Nothing when there is nobody to answer.
fn answer(world: &dyn World, question: Question, vehicle: VehicleId) -> Option<Contents> {
    let facts = || world.vehicle(vehicle);
    let train = || world.train(world.driver_in_charge(vehicle)?);
    Some(match question {
        Question::Train => {
            let train = train()?;
            Contents::new(
                train.name,
                [f64::from(train.stations_left), number(train.stops_next)],
            )
        }
        Question::Destination => {
            let facts = facts();
            Contents::new(facts.destination, [f64::from(facts.direction), facts.power])
        }
        Question::Load => {
            let facts = facts();
            Contents::new(facts.load, [facts.load_amount, facts.load_limit])
        }
        Question::VehicleType => {
            let train = train();
            let of_train = |value: Option<f64>| value.unwrap_or(-1.0);
            Contents::new(
                facts().kind,
                [
                    of_train(train.as_ref().map(|train| train.brake_release)),
                    of_train(train.as_ref().map(|train| train.obstacle)),
                ],
            )
        }
        Question::VehicleName => Contents::new(facts().name, [0.0; 2]),
        Question::NextStation => match train() {
            Some(train) => Contents::new(train.next_station, [0.0, number(train.stops_next)]),
            None => Contents::new("none", [0.0; 2]),
        },
        Question::StationAfterNext => match train() {
            Some(train) => Contents::new(train.station_after_next, [0.0, number(train.stops_after_next)]),
            None => Contents::new("none", [0.0; 2]),
        },
    })
}

/// Puts the parameters in the place of `(p1)`, `(p2)` and so on, as the reader of the sceneries does it.
fn substitute(text: &str, parameters: &[&str]) -> String {
    let mut result = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once("(p") {
        let Some((index, after)) = after.split_once(')') else {
            break;
        };
        result.push_str(before);
        let digits = index.trim_start().split(|c: char| !c.is_ascii_digit()).next();
        let index = digits
            .and_then(|digits| digits.parse::<usize>().ok())
            .unwrap_or(0);
        let parameter = index.checked_sub(1).and_then(|index| parameters.get(index));
        result.push_str(parameter.copied().unwrap_or("none"));
        rest = after;
    }
    result.push_str(rest);
    result
}

impl Events {
    /// Whether the condition of an event holds. The order of the tests decides which draws are made.
    fn test(&mut self, world: &dyn World, test: &Test) -> bool {
        if let Some(probability) = test.probability
            && self.state.rng.unit() as f32 > probability
        {
            return false;
        }
        let is_free = |track| world.vehicles_on(track).is_empty();
        if test.occupied && test.tracks.iter().any(|track| is_free(*track)) {
            return false;
        }
        if test.free && !test.tracks.iter().all(|track| is_free(*track)) {
            return false;
        }
        test.comparison.is_empty()
            || (test.cells.iter()).all(|cell| {
                let contents = self.cell(*cell);
                contents.is_none_or(|cell| test.comparison.holds(&cell.text, cell.values))
            })
    }

    fn tested(&mut self, world: &mut dyn World, event: EventId, test: &Test) -> bool {
        let holds = self.test(world, test);
        world.note(Note::Tested { event, holds });
        holds
    }

    /// Runs an event for the vehicle which set it off.
    pub(crate) fn run(&mut self, world: &mut dyn World, id: EventId, by: Option<VehicleId>) {
        let program = Arc::clone(&self.program);
        world.note(Note::Launched { event: id, by });
        self.tell_ran(id, by);
        match &program.events[id.index()].act {
            Act::Nothing => {}
            Act::Write {
                cells,
                values,
                add,
                test,
            } => {
                if self.tested(world, id, test) {
                    self.write_and_tell(world, &program, cells, values.text.as_ref(), values.values, *add);
                }
            }
            Act::Copy { source, parts, cells } => {
                if let Some(contents) = self.cell(*source).cloned() {
                    let (text, values) = pick(&contents, *parts);
                    self.write_and_tell(world, &program, cells, text, values, false);
                }
            }
            Act::Get(cell) => {
                if let (Some(vehicle), Some(command)) = (by, self.cell(*cell))
                    && world.has_driver(vehicle)
                {
                    world.apply(Effect::DriverCommand {
                        vehicle,
                        command: command.clone(),
                        position: program.cells[cell.index()].position,
                    });
                }
            }
            Act::Put {
                position,
                text,
                values,
                ..
            } => put(world, Contents::new(text.clone(), *values), *position, by),
            Act::WhoIs {
                question,
                parts,
                cells,
            } => {
                // set off by nobody there is nobody to ask
                if let Some(contents) = by.and_then(|vehicle| answer(world, *question, vehicle)) {
                    let (text, values) = pick(&contents, *parts);
                    for cell in cells {
                        self.write_cell(*cell, text, values);
                        self.tell_cell(world, *cell);
                    }
                }
            }
            Act::Log(cells) if cells.is_empty() => {
                for (cell, _) in (0..).zip(&program.cells).filter(|(_, cell)| !cell.hidden) {
                    self.tell_cell(world, MemCellId(cell));
                }
            }
            Act::Log(cells) => {
                for cell in cells {
                    self.tell_cell(world, *cell);
                }
            }
            Act::Multiple {
                children,
                test,
                has_else,
            } => {
                let holds = self.tested(world, id, test);
                // with two "else" words nothing runs at all when the test fails
                let any = holds || *has_else;
                for (child, otherwise) in children {
                    if *otherwise == holds || !any {
                        continue;
                    }
                    // one which sets itself off has to leave some time in between
                    if *child != id || program.events[id.index()].delay >= LEAST_REPEAT {
                        self.launch(world, *child, by);
                    }
                }
            }
            Act::Texture {
                models,
                slot,
                skin,
                cell,
            } => {
                let skin = match cell.and_then(|cell| self.cell(cell)) {
                    Some(Contents { text, values }) => {
                        let [first, second] = values.map(|value| format!("{value:.0}"));
                        substitute(skin, &[text, &first, &second]).into()
                    }
                    None => skin.clone(),
                };
                for model in models {
                    world.apply(Effect::Skin {
                        model: *model,
                        slot: *slot,
                        skin: Name::clone(&skin),
                    });
                }
            }
            Act::Animation {
                models,
                parts,
                animation,
            } => {
                for part in parts {
                    match animation {
                        Animation::Rotate { values, .. } => self.turn_part(*part, *values),
                        Animation::Translate { values, .. } => self.shift_part(*part, *values),
                        _ => {}
                    }
                }
                for model in models {
                    world.apply(Effect::Animate {
                        model: *model,
                        animation: animation.clone(),
                    });
                }
            }
            Act::Signal(signal, alias) => self.ask_signal(world, id, *signal, alias),
            act => change_world(world, act),
        }
    }

    /// Writes into the cells one by one, and gives what each has then to the drivers of the vehicles on its track.
    pub(crate) fn write_and_tell(
        &mut self,
        world: &mut dyn World,
        program: &Program,
        cells: &[MemCellId],
        text: Option<&Name>,
        values: [Option<f64>; 2],
        add: bool,
    ) {
        for id in cells {
            self.change_cell(*id, |cell| cell.update(text, values, add));
            self.tell_cell(world, *id);
            let place = &program.cells[id.index()];
            let Some(track) = place.track else { continue };
            for vehicle in world.vehicles_on(track) {
                if world.has_driver(vehicle)
                    && let Some(command) = self.cell(*id)
                {
                    world.apply(Effect::DriverCommand {
                        vehicle,
                        command: command.clone(),
                        position: place.position,
                    });
                }
            }
        }
    }
}

fn pick(contents: &Contents, parts: Parts) -> (Option<&Name>, [Option<f64>; 2]) {
    let [first, second] = parts.values;
    let [value1, value2] = contents.values;
    (
        parts.text.then_some(&contents.text),
        [first.then_some(value1), second.then_some(value2)],
    )
}

/// `putvalues`: the command goes to the driver in the vehicle, or to the one in charge of its train, or to the vehicle.
pub(crate) fn put(
    world: &mut dyn World,
    command: Contents,
    position: rsz_core::glam::DVec3,
    activator: Option<VehicleId>,
) {
    world.note(Note::Put(&command));
    if let Some(request) = crew::Request::parse(&command.text, command.values) {
        // it names its vehicle, so it works with nobody to set the event off too: by a key or a launcher
        world.apply(Effect::Crew { request, activator });
        return;
    }
    let Some(vehicle) = activator else { return };
    // the load is the matter of the wagon
    let for_driver = !["Load=", "UnLoad="]
        .iter()
        .any(|start| command.text.starts_with(start));
    let driver = match world.has_driver(vehicle) {
        true => Some(vehicle),
        // the driver may have changed the cab since the event went into the queue
        false if for_driver => world.driver_in_charge(vehicle),
        false => None,
    };
    world.apply(match driver {
        Some(vehicle) => Effect::DriverCommand {
            vehicle,
            command,
            position,
        },
        None => Effect::VehicleCommand {
            vehicle,
            command,
            position,
        },
    });
}

/// The events which only tell the world what to change.
fn change_world(world: &mut dyn World, act: &Act) {
    match act {
        Act::Switch {
            tracks,
            state,
            speed,
            lag,
        } => {
            for track in tracks {
                world.apply(Effect::Switch {
                    track: *track,
                    state: *state,
                    speed: *speed,
                    lag: *lag,
                });
            }
        }
        Act::TrackVelocity(tracks, velocity) => {
            for track in tracks {
                world.apply(Effect::TrackVelocity {
                    track: *track,
                    velocity: *velocity,
                });
            }
        }
        Act::TrackBuckle(tracks, buckle) => {
            for track in tracks {
                world.apply(Effect::TrackBuckle {
                    track: *track,
                    buckle: *buckle,
                });
            }
        }
        Act::Disconnector(names, state) => {
            for name in names {
                world.apply(Effect::Disconnector {
                    name: name.clone(),
                    state: *state,
                });
            }
        }
        Act::Sound {
            sounds,
            mode,
            channel,
        } => {
            let play = match mode {
                0 => Play::Stop,
                1 if *channel > 0 => Play::Radio(*channel),
                1 => Play::Once,
                -1 => Play::Loop,
                _ => return,
            };
            for sound in sounds {
                world.apply(Effect::Sound { sound: *sound, play });
            }
        }
        Act::Lights(models, lights) => {
            for model in models {
                world.apply(Effect::Lights {
                    model: *model,
                    lights: *lights,
                });
            }
        }
        Act::Voltage(sources, voltage) => {
            for source in sources {
                world.apply(Effect::Voltage {
                    source: *source,
                    voltage: *voltage,
                });
            }
        }
        Act::Visible(nodes, visible) => {
            for node in nodes {
                world.apply(Effect::Visible {
                    node: *node,
                    visible: *visible,
                });
            }
        }
        Act::Friction(friction) => world.apply(Effect::Friction(*friction)),
        Act::Message(text) => world.apply(Effect::Message(text.clone())),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
