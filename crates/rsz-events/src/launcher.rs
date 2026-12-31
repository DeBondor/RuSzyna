// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/EvLaunch.cpp, world/Event.cpp, scene/scene.cpp
//! The launchers: what sets events off by a distance, a time, a key or the radio.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId};
use rsz_scenery::{Timing, Trigger};

use crate::events::{Events, Moment};
use crate::ids::LauncherId;
use crate::program::{LinkedLauncher, Program};
use crate::world::{Note, World};

pub(crate) mod loose;

/// The world is cut into sections of so many metres, and these into cells.
const SECTION: f64 = 1000.0;
const CELL: f64 = 250.0;
const CELLS_IN_ROW: i32 = 4;
/// The sections in a row of the world.
const SECTIONS_IN_ROW: i32 = 500;
/// The launchers in this many metres around the observer are looked at, and those of a cell which reaches there.
const RANGE: f64 = 1000.0;

/// The train of a player.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrainPlace {
    /// Where the front of the vehicle he drives is.
    pub head: DVec3,
    /// Its speed, km/h.
    pub velocity: f64,
}

/// Who sets the launchers off: a player with his camera, his train and his keyboard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Observer {
    /// Where the camera is.
    pub position: DVec3,
    /// The train he drives.
    pub train: Option<TrainPlace>,
    /// The codes of the keys held, those of the capital letters, the digits and the characters on them.
    pub keys: Vec<u8>,
    /// Shift is held.
    pub shift: bool,
}

/// The launchers by their place, to be found near a point in the order the original finds them in.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Grid {
    sections: BTreeMap<(i32, i32), Section>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Section {
    radius: f64,
    cells: BTreeMap<(i32, i32), Cell>,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct Cell {
    radius: f64,
    launchers: Vec<LauncherId>,
}

/// The row and the column of the section, by z and by x.
fn section_at(point: DVec3) -> (i32, i32) {
    let index = |place: f64| (place / SECTION + f64::from(SECTIONS_IN_ROW / 2)).floor() as i32;
    (index(point.z), index(point.x))
}

fn section_centre((row, column): (i32, i32)) -> DVec3 {
    let place = |index: i32| (f64::from(index) - f64::from(SECTIONS_IN_ROW / 2) + 0.5) * SECTION;
    DVec3::new(place(column), 0.0, place(row))
}

fn cell_at(section: DVec3, point: DVec3) -> (i32, i32) {
    let index = |offset: f64| (((offset + SECTION / 2.0) / CELL).floor() as i32).clamp(0, CELLS_IN_ROW - 1);
    (index(point.z - section.z), index(point.x - section.x))
}

fn cell_centre(section: DVec3, (row, column): (i32, i32)) -> DVec3 {
    let offset = |index: i32| (f64::from(index) + 0.5) * CELL - SECTION / 2.0;
    section + DVec3::new(offset(column), 0.0, offset(row))
}

/// The radius of the circle around a square.
fn around(side: f64) -> f64 {
    0.5 * std::f64::consts::SQRT_2 * side
}

fn squared(value: f64) -> f64 {
    value * value
}

impl Grid {
    /// Of the launchers with their places and radii, those which come first in the scenery first.
    pub fn new(launchers: impl IntoIterator<Item = (LauncherId, DVec3, f64)>) -> Self {
        let mut grid = Self::default();
        for (id, position, radius) in launchers {
            let index = section_at(position);
            let centre = section_centre(index);
            let section = grid.sections.entry(index).or_insert_with(|| Section {
                radius: around(SECTION),
                cells: BTreeMap::new(),
            });
            // a launcher without a limit doesn't make its cell any larger, and is only found near it
            let reach = |from: DVec3| from.distance(position) + radius.max(0.0);
            section.radius = section.radius.max(reach(centre));
            let index = cell_at(centre, position);
            let cell = section.cells.entry(index).or_insert_with(|| Cell {
                radius: around(CELL),
                launchers: Vec::new(),
            });
            cell.radius = cell.radius.max(reach(cell_centre(centre, index)));
            cell.launchers.push(id);
        }
        grid
    }

    /// The launchers of the cells which reach to where the point is looked around from.
    fn near(&self, point: DVec3, mut found: impl FnMut(LauncherId)) {
        let (row, column) = section_at(point);
        for row in row.saturating_sub(1)..=row.saturating_add(1) {
            let columns = column.saturating_sub(1)..=column.saturating_add(1);
            for (index, section) in self
                .sections
                .range((row, *columns.start())..=(row, *columns.end()))
            {
                let centre = section_centre(*index);
                if centre.distance_squared(point) > squared(section.radius + RANGE) {
                    continue;
                }
                for (index, cell) in &section.cells {
                    let distance = cell_centre(centre, *index).distance_squared(point);
                    if distance < squared(cell.radius + RANGE) {
                        cell.launchers.iter().copied().for_each(&mut found);
                    }
                }
            }
        }
    }

    /// Those in the very cell of the point.
    fn at(&self, point: DVec3) -> &[LauncherId] {
        let index = section_at(point);
        let cell = cell_at(section_centre(index), point);
        let cell = self
            .sections
            .get(&index)
            .and_then(|section| section.cells.get(&cell));
        cell.map_or(&[], |cell| &cell.launchers)
    }
}

/// Whether an observer is near enough to a launcher. The radius is squared, but for a negative one.
fn reaches(launcher: DVec3, radius: f64, by_train: bool, observer: &Observer, dt: f64) -> bool {
    let (place, limit) = match observer.train {
        // the original multiplies the radius by the way made in the step, and then only looks at its sign: with an
        // unlimited one the launcher goes off only for a train on the move
        Some(train) if by_train => (train.head, radius * dt * train.velocity * 0.277),
        _ => (observer.position, radius),
    };
    limit < 0.0 || launcher.distance_squared(place) < radius
}

/// Counts the seconds of a launcher on: what they are then, and whether its time has come.
fn count(timer: f64, timing: Timing, moment: &Moment) -> (f64, bool) {
    /// The count of one which went off in the hour it is for.
    const WENT_OFF: f64 = 20.0;
    /// The count of one whose hour it isn't.
    const READY: f64 = 1.0;
    match timing {
        Timing::Never => (timer, false),
        Timing::Once => (READY, timer == 0.0),
        Timing::Every(seconds) if timer > seconds => (0.0, true),
        Timing::Every(_) => (timer + moment.dt, false),
        Timing::At { hour, .. } if hour != moment.hour => (READY, false),
        Timing::At { minute, .. } if minute == moment.minute && timer < WENT_OFF / 2.0 => (WENT_OFF, true),
        Timing::At { .. } => (timer, false),
    }
}

impl Observer {
    /// Whether they hold the key of a launcher.
    fn presses(&self, trigger: Option<Trigger>) -> bool {
        match trigger {
            Some(Trigger::Key { code, shift }) => self.keys.contains(&code) && (self.shift || !shift),
            _ => false,
        }
    }
}

impl LinkedLauncher {
    /// Whether the observer is near enough.
    fn reaches(&self, observer: &Observer, dt: f64) -> bool {
        reaches(self.position, self.radius, self.by_train, observer, dt)
    }

    fn is_pressed(&self, observer: &Observer) -> bool {
        observer.presses(self.trigger)
    }

    /// The event to set off, with or without shift held.
    fn chosen(&self, shift: bool) -> Option<EventId> {
        self.shift_event.filter(|_| shift).or(self.event)
    }
}

impl Events {
    fn launcher_allows(&self, launcher: &LinkedLauncher) -> bool {
        let Some((cell, comparison)) = &launcher.condition else {
            return true;
        };
        let contents = self.cell(*cell);
        contents.is_none_or(|cell| comparison.holds(&cell.text, cell.values))
    }

    /// Whether the time of the launcher has come. Counts it on as well.
    fn is_time(&mut self, id: LauncherId, timing: Timing) -> bool {
        let timer = self.state.timers.get(&id).copied().unwrap_or_default();
        let (timer, goes_off) = count(timer, timing, &self.state.moment);
        if timer == 0.0 {
            self.state.timers.remove(&id);
        } else {
            self.state.timers.insert(id, timer);
        }
        goes_off
    }

    /// Those which go off at a time of the day wherever the player is.
    pub(crate) fn poll_global_launchers(&mut self, world: &mut dyn World, observers: &[Observer]) {
        let program = Arc::clone(&self.program);
        for id in &program.everywhere {
            let launcher = &program.launchers[id.index()];
            let Some(event) = launcher.event else { continue };
            if !self.launcher_allows(launcher) {
                continue;
            }
            if self.is_time(*id, launcher.timing) {
                world.note(Note::Launcher(*id));
                self.launch(world, event, None);
            }
            if observers.iter().any(|observer| launcher.is_pressed(observer)) {
                world.note(Note::Launcher(*id));
                self.state.posted.push(event);
            }
        }
    }

    /// Those near the observers. What they set off goes into the queue in the next step.
    pub(crate) fn poll_near_launchers(&mut self, world: &mut dyn World, observers: &[Observer]) {
        let program = Arc::clone(&self.program);
        let mut looked_at = BTreeSet::new();
        let mut found = Vec::new();
        for observer in observers {
            program.grid.near(observer.position, |id| {
                if looked_at.insert(id) {
                    found.push(id);
                }
            });
        }
        let dt = self.state.moment.dt;
        for id in found {
            let launcher = &program.launchers[id.index()];
            if !self.launcher_allows(launcher) {
                continue;
            }
            let reaching = || observers.iter().filter(|observer| launcher.reaches(observer, dt));
            let Some(first) = reaching().next() else { continue };
            if self.is_time(id, launcher.timing) {
                self.post(world, id, launcher.chosen(first.shift));
            }
            if let Some(observer) = reaching().find(|observer| launcher.is_pressed(observer)) {
                self.post(world, id, launcher.chosen(observer.shift));
            }
        }
    }

    fn post(&mut self, world: &mut dyn World, id: LauncherId, event: Option<EventId>) {
        world.note(Note::Launcher(id));
        self.state.posted.extend(event);
    }

    /// A player clicked a model: the launchers of its name near it go off.
    pub fn click(&mut self, world: &mut dyn World, model: InstanceId, shift: bool) {
        self.tell_clicked(model, shift);
        let program = Arc::clone(&self.program);
        let Some((Some(name), position)) = program.models.get(model.index()) else {
            return;
        };
        for id in program.grid.at(*position) {
            let launcher = &program.launchers[id.index()];
            if launcher.name.as_ref() == Some(name)
                && launcher.position.distance_squared(*position) < launcher.radius
                && self.launcher_allows(launcher)
            {
                self.post(world, *id, launcher.chosen(shift));
            }
        }
    }

    /// A radio message sent from the place: the launchers which wait for it and hear it go off. `radio_call1` is -1,
    /// `radio_call3` is -3.
    pub fn radio(&mut self, world: &mut dyn World, message: i32, from: DVec3) {
        self.tell_radio(message, from);
        let program = Arc::clone(&self.program);
        for id in &program.radio {
            let launcher = &program.launchers[id.index()];
            if launcher.trigger == Some(Trigger::Radio(message))
                && (launcher.radius < 0.0 || launcher.position.distance_squared(from) < launcher.radius)
                && self.launcher_allows(launcher)
                && let Some(event) = launcher.event
            {
                world.note(Note::Launcher(*id));
                self.launch(world, event, None);
            }
        }
    }
}

impl Program {
    /// How many launchers there are.
    pub fn launcher_count(&self) -> usize {
        self.launchers.len()
    }

    /// The name of a launcher and its place.
    pub fn launcher(&self, launcher: LauncherId) -> Option<(Option<&rsz_scenery::Name>, DVec3)> {
        let launcher = self.launchers.get(launcher.index())?;
        Some((launcher.name.as_ref(), launcher.position))
    }
}

#[cfg(test)]
mod tests;
