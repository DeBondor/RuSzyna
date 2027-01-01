// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp
//! Resolves the names in the events.

use std::collections::HashMap;

use rsz_core::{EventId, InstanceId, MemCellId};
use rsz_scenery::{Action, Animation, Child, Command, Comparison, Condition, Event, Name};
use rsz_text::Location;

use super::{HasSubmodel, Linker, missing};
use crate::cell::SignCommand;
use crate::ids::PartId;
use crate::program::{Act, Linked, Part, Problem, Program, Subject, Test, Wanted};
use crate::run::Question;
use crate::world::{Effect, SceneNode};

/// The event being linked, and what was found out about it so far.
struct Draft<'e> {
    at: &'e Location,
    event: &'e Event,
    ignored: bool,
    passive: bool,
}

impl Draft<'_> {
    fn fault(&self, program: &mut Program, problem: Problem) {
        program.faults.push(crate::program::Fault {
            at: self.at.clone(),
            subject: Subject::Event(self.event.name.clone()),
            problem,
        });
    }

    /// The targets which are there. One which isn't turns the event off.
    fn targets<Id: Copy>(
        &mut self,
        program: &mut Program,
        wanted: Wanted,
        find: impl Fn(&Program, &Name) -> Option<Id>,
    ) -> Vec<Id> {
        let mut found = Vec::with_capacity(self.event.targets.len());
        for name in &self.event.targets {
            match find(program, name) {
                Some(id) => found.push(id),
                None => {
                    self.ignored = true;
                    self.fault(program, missing(wanted, name));
                }
            }
        }
        found
    }
}

fn by_name<Id: Copy>(names: &HashMap<Name, Id>) -> impl Fn(&Program, &Name) -> Option<Id> {
    |_, name| names.get(name).copied()
}

fn cell(program: &Program, name: &Name) -> Option<MemCellId> {
    program.cell(name)
}

impl Linker {
    pub(super) fn link_events(&mut self, has_submodel: &HasSubmodel<'_>) {
        let events = std::mem::take(&mut self.events);
        let mut marked = vec![false; self.program.tracks.len()];
        self.program.events.reserve(events.len());
        for (index, (at, event)) in events.iter().enumerate() {
            let (next, follows) = self.chain[index];
            let leads = self.leads.contains(&EventId(index as u32));
            let mut draft = Draft {
                at,
                event,
                ignored: event.ignored,
                // one which follows another of its name is only for the queue
                passive: !follows
                    && matches!(&event.action, Action::PutValues { command, .. } if *command != Command::Other),
            };
            let act = match self.signals.asked_by(EventId(index as u32)) {
                Some((signal, alias)) => Act::Signal(signal, alias),
                None => self.link_action(&mut draft, leads, has_submodel),
            };
            self.note_changes(&act, &mut marked);
            // the first of a repeated name leaves the running to the others, but for a "multiple", which runs with its
            // comparison off
            let multiple = matches!(act, Act::Multiple { .. });
            self.program.events.push(Linked {
                name: event.name.clone(),
                delay: event.delay,
                random_delay: event.random_delay,
                departure_delay: event.departure_delay,
                ignored: draft.ignored || (leads && !multiple),
                passive: draft.passive,
                next,
                // queued as it is read, before it is known whether its name repeats or its targets are there
                at_start: !follows
                    && !event.ignored
                    && event.name.contains("onstart")
                    && !matches!(event.action, Action::AddValues { .. } if event.delay == 0.0)
                    && !matches!(&event.action, Action::PutValues { command, .. } if *command != Command::Other),
                act,
            });
        }
    }

    fn link_action(&mut self, draft: &mut Draft<'_>, leads: bool, has_submodel: &HasSubmodel<'_>) -> Act {
        let program = &mut self.program;
        match &draft.event.action {
            Action::UpdateValues { values, condition } | Action::AddValues { values, condition } => {
                let cells = draft.targets(program, Wanted::MemoryCell, cell);
                let test = self.link_condition(draft, condition, cells.clone(), &condition.cells);
                Act::Write {
                    cells,
                    values: values.clone(),
                    add: matches!(draft.event.action, Action::AddValues { .. }),
                    test,
                }
            }
            Action::CopyValues { source, parts } => {
                let cells = draft.targets(program, Wanted::MemoryCell, cell);
                let none: Name = "none".into();
                let name = source.as_ref().unwrap_or(&none);
                let Some(source) = program.cell(name) else {
                    draft.ignored = true;
                    draft.fault(program, missing(Wanted::MemoryCell, name));
                    return Act::Nothing;
                };
                Act::Copy {
                    source,
                    parts: *parts,
                    cells,
                }
            }
            Action::GetValues => {
                let cells = draft.targets(program, Wanted::MemoryCell, cell);
                // a signal is read ahead by the drivers. The original asks only once, for what the cell has at the start
                draft.passive |= cells.iter().any(|cell| {
                    let text = &program.cells[cell.index()].initial.contents.text;
                    SignCommand::from_text(text).is_velocity()
                });
                match (cells.first(), draft.event.targets.first()) {
                    // the first target counts, whether it is there or not
                    (Some(first), Some(name)) if program.cell(name) == Some(*first) => Act::Get(*first),
                    _ => {
                        draft.ignored = true;
                        Act::Nothing
                    }
                }
            }
            Action::PutValues {
                position,
                command,
                text,
                values,
            } => Act::Put {
                position: *position,
                command: *command,
                text: text.clone(),
                values: *values,
            },
            Action::WhoIs { mask } => Act::WhoIs {
                question: Question::from_mask(*mask),
                parts: rsz_scenery::Parts::from_bits(*mask),
                cells: draft.targets(program, Wanted::MemoryCell, cell),
            },
            Action::LogValues => Act::Log(draft.targets(program, Wanted::MemoryCell, cell)),
            Action::Multiple {
                children,
                condition,
                has_else,
            } => {
                let (children, test) = self.link_multiple(draft, children, condition, leads);
                Act::Multiple {
                    children,
                    test,
                    has_else: *has_else,
                }
            }
            Action::Switch { state, speed, lag } => Act::Switch {
                tracks: draft.targets(program, Wanted::Track, by_name(&self.track_names)),
                state: *state,
                speed: *speed,
                lag: *lag,
            },
            Action::TrackVelocity(velocity) => Act::TrackVelocity(
                draft.targets(program, Wanted::Track, by_name(&self.track_names)),
                *velocity,
            ),
            Action::TrackBuckle(buckle) => Act::TrackBuckle(
                draft.targets(program, Wanted::Track, by_name(&self.track_names)),
                *buckle,
            ),
            // they have no nodes of their own, so nobody knows here whether they are there
            Action::Disconnector(state) => Act::Disconnector(draft.event.targets.clone(), *state),
            Action::Sound { mode, radio_channel } => Act::Sound {
                sounds: draft.targets(program, Wanted::Sound, by_name(&self.sound_names)),
                mode: *mode,
                channel: *radio_channel,
            },
            Action::Texture {
                slot,
                skin,
                cell: parameters,
            } => {
                let models = draft.targets(program, Wanted::Model, by_name(&self.model_names));
                let cell = parameters.as_ref().and_then(|name| {
                    let found = program.cell(name);
                    if found.is_none() {
                        // the skin is taken as it is written then
                        draft.fault(program, missing(Wanted::MemoryCell, name));
                    }
                    found
                });
                Act::Texture {
                    models,
                    slot: *slot,
                    skin: skin.clone(),
                    cell,
                }
            }
            Action::Animation(animation) => {
                let models = draft.targets(program, Wanted::Model, by_name(&self.model_names));
                let parts = self.link_parts(draft, animation, &models, has_submodel);
                Act::Animation {
                    models,
                    parts,
                    animation: animation.clone(),
                }
            }
            Action::Lights(lights) => Act::Lights(
                draft.targets(program, Wanted::Model, by_name(&self.model_names)),
                lights_to_set(lights),
            ),
            Action::Voltage(voltage) => Act::Voltage(
                draft.targets(program, Wanted::PowerSource, by_name(&self.source_names)),
                *voltage,
            ),
            Action::Visible(visible) => {
                let node = |_: &Program, name: &Name| {
                    let model = self.model_names.get(name).map(|id| SceneNode::Model(*id));
                    let track = || self.track_names.get(name).map(|id| SceneNode::Track(*id));
                    let wire = || self.wire_names.get(name).map(|id| SceneNode::Wire(*id));
                    model.or_else(track).or_else(wire)
                };
                Act::Visible(draft.targets(program, Wanted::Node, node), *visible)
            }
            Action::Friction(friction) => Act::Friction(*friction),
            Action::Message(text) => Act::Message(text.clone()),
        }
    }

    fn link_condition(
        &mut self,
        draft: &Draft<'_>,
        condition: &Condition,
        cells: Vec<MemCellId>,
        comparison: &Comparison,
    ) -> Test {
        let mut test = Test {
            probability: condition.probability,
            occupied: condition.tracks_occupied,
            free: condition.tracks_free,
            tracks: Vec::new(),
            cells,
            comparison: comparison.clone(),
        };
        if !(test.occupied || test.free) {
            return test;
        }
        if draft.event.targets.is_empty() {
            draft.fault(&mut self.program, Problem::NoTrackToTest);
        }
        for name in &draft.event.targets {
            match self.track_names.get(name) {
                Some(track) => test.tracks.push(*track),
                None => {
                    // the event isn't turned off, only the test, for the sake of the old sceneries
                    (test.occupied, test.free) = (false, false);
                    draft.fault(&mut self.program, Problem::NotATrack(name.clone()));
                }
            }
        }
        test
    }

    fn link_multiple(
        &mut self,
        draft: &mut Draft<'_>,
        children: &[Child],
        condition: &Condition,
        leads: bool,
    ) -> (Vec<(EventId, bool)>, Test) {
        let mut cells = Vec::new();
        let compares = !condition.cells.is_empty();
        let mut absent = false;
        for name in &draft.event.targets {
            match self.program.cell(name) {
                Some(cell) => cells.push(cell),
                None => {
                    absent = true;
                    // the targets of the many events without a comparison are tracks
                    if compares {
                        draft.fault(&mut self.program, missing(Wanted::MemoryCell, name));
                    }
                }
            }
        }
        if absent && compares {
            draft.fault(&mut self.program, Problem::ComparisonOff);
        }
        // the original turns the comparison off instead of the event, and forgets on the way that a name which begins
        // with "none_" turns an event off: such an event runs too, with nothing compared
        let comparison = match absent || draft.ignored || leads {
            true => Comparison::default(),
            false => condition.cells.clone(),
        };
        draft.ignored = false;
        let test = self.link_condition(draft, condition, cells, &comparison);
        let mut linked = Vec::with_capacity(children.len());
        for child in children {
            let subject = Subject::Event(draft.event.name.clone());
            if let Some(event) = self.event_wanted(draft.at, subject, &child.event) {
                linked.push((event, child.otherwise));
            }
        }
        (linked, test)
    }

    /// The submodels which a turn or a shift moves.
    fn link_parts(
        &mut self,
        draft: &mut Draft<'_>,
        animation: &Animation,
        models: &[InstanceId],
        has_submodel: &HasSubmodel<'_>,
    ) -> Vec<PartId> {
        let (Animation::Rotate { submodel, .. }
        | Animation::Translate { submodel, .. }
        | Animation::Digital { submodel, .. }) = animation
        else {
            // a clip, a channel and a file are for the model as a whole
            return Vec::new();
        };
        let mut parts = Vec::with_capacity(models.len());
        for model in models {
            if !has_submodel(*model, submodel) {
                draft.ignored = true;
                draft.fault(&mut self.program, missing(Wanted::Submodel, submodel));
                break;
            }
            let id = PartId(self.program.parts.len() as u32);
            let known = *self.part_ids.entry((*model, submodel.clone())).or_insert(id);
            parts.push(known);
            if known == id {
                let named = self.program.models.get(model.index());
                let name = match named {
                    Some((name, _)) => name.clone(),
                    None => self.program.pole(*model).and_then(|(_, pole)| pole.name.clone()),
                };
                let done = name.and_then(|name| self.event_named(&format!("{name}.{submodel}:done")));
                self.program.parts.push(Part {
                    model: *model,
                    submodel: submodel.clone(),
                    done,
                });
            }
        }
        parts
    }

    /// What the events change of the tracks, for those who have to know it before.
    fn note_changes(&mut self, act: &Act, marked: &mut [bool]) {
        let mut once = |tracks: &[rsz_core::TrackId], list: &mut Vec<rsz_core::TrackId>| {
            for track in tracks {
                if !std::mem::replace(&mut marked[track.index()], true) {
                    list.push(*track);
                }
            }
        };
        match act {
            Act::TrackVelocity(tracks, _) => once(tracks, &mut self.program.changing_velocity),
            Act::Switch {
                tracks,
                state: 0,
                speed,
                lag,
            } if lag.is_some_and(|lag| lag >= 0.0) => {
                // the blades with a lag have to stand right from the start
                let set = |track: &rsz_core::TrackId| Effect::Switch {
                    track: *track,
                    state: 0,
                    speed: *speed,
                    lag: *lag,
                };
                self.program.setup.extend(tracks.iter().map(set));
            }
            _ => {}
        }
    }
}

/// The lights up to the first one left out. -1 stands for one which stays as well.
fn lights_to_set(lights: &[Option<f32>; 8]) -> [Option<f32>; 8] {
    let mut set = [None; 8];
    let given = lights.iter().map_while(|light| *light);
    for (light, given) in set.iter_mut().zip(given) {
        *light = (given != -1.0).then_some(given);
    }
    set
}
