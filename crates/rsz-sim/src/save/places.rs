// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationsnapshotplace.cpp, simulation/simulationsnapshotworld.cpp (place_of)
//! What tells a thing of a scenery from the others when its number means nothing any more: its name, and where it stands.
//!
//! A saved state names everything by its number, which moves when another thing is added to the scenery before it. Its name and the place
//! where it stands stay. The reference (`maszyna-staging`) has none of this: eu07/maszyna added it later.

use std::cell::OnceCell;
use std::collections::HashMap;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, MemCellId, TrackId, WireId};
use rsz_events::LauncherId;
use rsz_scenery::{TrackKind, Way};
use rsz_track::Track;
use serde::{Deserialize, Serialize};

use super::renumber::Kind;
use crate::load::Content;

/// How far apart the numbers of two places of the same thing may be.
const TOLERANCE: f64 = 0.01;

/// What a thing is known by.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Thing {
    /// Its name; of a moved part of a model that of the submodel.
    pub name: Option<String>,
    /// What else it is known by: the kind of a track, the file of a model.
    pub kind: String,
    /// The coordinates of its points, three for each: both ends of each way of a track, or where it stands \[m\].
    pub points: Vec<f64>,
    /// What doesn't depend on where it is: the lengths of the ways \[m\], the angles of a model \[deg\].
    pub sizes: Vec<f64>,
    /// Of an event: which one of its name it is, and how many there are. Of a part: the number of its model.
    pub among: (u32, u32),
    /// The state can't do without it.
    pub needed: bool,
}

fn close(one: &[f64], other: &[f64]) -> bool {
    one.len() == other.len()
        && one
            .iter()
            .zip(other)
            .all(|(one, other)| (one - other).abs() <= TOLERANCE)
}

impl Thing {
    fn at(name: Option<&str>, kind: impl Into<String>, points: &[DVec3], sizes: Vec<f64>) -> Self {
        Self {
            name: name.filter(|name| !name.is_empty()).map(ToOwned::to_owned),
            kind: kind.into(),
            points: points.iter().flat_map(DVec3::to_array).collect(),
            sizes,
            ..Self::default()
        }
    }

    /// Whether both are places of the same thing: the same kind, and all numbers within a centimetre.
    pub fn is_same_place(&self, other: &Self) -> bool {
        self.kind == other.kind && close(&self.points, &other.points) && close(&self.sizes, &other.sizes)
    }

    /// Whether it is a place at all: three numbers for every point, and all of them finite.
    pub fn is_sound(&self) -> bool {
        self.points.len().is_multiple_of(3)
            && self
                .points
                .iter()
                .chain(&self.sizes)
                .all(|number| number.is_finite())
    }

    /// Both ways of a switch and all of a crossing of roads, whichever is taken now; a turntable by its middle, however it is turned.
    pub fn of_track(track: &Track) -> Self {
        let way = match track.way {
            Way::Rail => "rail",
            Way::Road => "road",
            Way::Water => "water",
        };
        let kind = match track.kind {
            TrackKind::Plain => "normal",
            TrackKind::Switch => "switch",
            TrackKind::Table => "table",
            TrackKind::Cross => "cross",
        };
        let ends = |segment: &rsz_track::Segment| [segment.end(0), segment.end(1)];
        let points: Vec<DVec3> = match track.kind {
            TrackKind::Table => (track.paths.iter().take(1))
                .map(|path| 0.5 * (path.end(0) + path.end(1)))
                .collect(),
            _ => track.paths.iter().flat_map(ends).collect(),
        };
        let sizes = track.paths.iter().map(rsz_track::Segment::length).collect();
        Self::at(track.name.as_deref(), format!("{kind} {way}"), &points, sizes)
    }

    /// For a message: its name or its number.
    pub fn called(&self, number: u32) -> String {
        match &self.name {
            Some(name) => name.clone(),
            None => format!("#{number}"),
        }
    }
}

/// How many things of a kind a scenery has.
fn count(content: &Content, kind: Kind) -> usize {
    match kind {
        Kind::Track => content.network.tracks().len(),
        Kind::Event => content.program.event_count(),
        Kind::Cell => content.program.cell_count(),
        Kind::Model => content.places.models.len() + content.program.poles().count(),
        Kind::Sound => content.places.sounds.len(),
        Kind::Launcher => content.program.launcher_count(),
        Kind::Source => content.wires.sources().len(),
        Kind::Wire => content.wires.wires().len(),
        Kind::Part => content.program.moved_submodels().count(),
    }
}

/// The events of a name, in their order.
fn events_of(content: &Content, name: &str) -> impl Iterator<Item = EventId> {
    let program = &content.program;
    std::iter::successors(program.event(name), |event| program.next_of_name(*event))
        .take(program.event_count())
}

/// A thing of a scenery by its number. None: there is none.
pub(super) fn thing_of(content: &Content, kind: Kind, number: u32) -> Option<Thing> {
    let (program, index) = (&content.program, number as usize);
    Some(match kind {
        Kind::Track => content.with_network(|network| network.track(TrackId(number)).map(Thing::of_track))?,
        Kind::Event => {
            let name = program.event_name(EventId(number))?;
            let of_name: Vec<EventId> = events_of(content, name).collect();
            let own = of_name.iter().position(|event| event.0 == number).unwrap_or(0);
            Thing {
                among: (own as u32, of_name.len() as u32),
                ..Thing::at(Some(name), "", &[], Vec::new())
            }
        }
        Kind::Cell => {
            let cell = MemCellId(number);
            let name = program.cell_name(cell).map(AsRef::as_ref);
            Thing::at(name, "", &[program.cell_position(cell)?], Vec::new())
        }
        Kind::Model => {
            let Some(model) = content.model(InstanceId(number)) else {
                let (_, pole) = program.pole(InstanceId(number))?;
                let name = pole.name.as_ref().map(AsRef::as_ref);
                return Some(Thing::at(name, "powerpole", &[pole.position], Vec::new()));
            };
            let angles = model.angles.as_dvec3().to_array().to_vec();
            let position = model.position();
            Thing::at(
                model.name.as_deref(),
                model.path.as_deref().unwrap_or_default(),
                &[position],
                angles,
            )
        }
        Kind::Sound => {
            let sound = content.places.sounds.get(index)?;
            Thing::at(
                sound.name.as_deref(),
                sound.files.join(" "),
                &[sound.position],
                vec![sound.range],
            )
        }
        Kind::Launcher => {
            let (name, position) = program.launcher(LauncherId(number))?;
            Thing::at(name.map(AsRef::as_ref), "", &[position], Vec::new())
        }
        // the wires don't keep where a source stands, so one without a name is nowhere
        Kind::Source => Thing::at(
            content.wires.sources().get(index)?.name.as_deref(),
            "",
            &[],
            Vec::new(),
        ),
        Kind::Wire => {
            let thing = |wire: &rsz_track::Wire| Thing::at(wire.name.as_deref(), "", &wire.ends, Vec::new());
            content.with_wires(|wires| wires.wire(WireId(number)).map(thing))?
        }
        Kind::Part => {
            let (model, submodel) = program.moved_submodels().nth(index)?;
            Thing {
                among: (model.0, 0),
                ..Thing::at(Some(submodel), "", &[], Vec::new())
            }
        }
    })
}

/// How many things stand at a place, and which one it is if it is the only one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Match {
    /// Nothing.
    None,
    /// The only one.
    One(u32),
    /// So many.
    Several(usize),
}

impl Match {
    fn of(mut found: impl Iterator<Item = u32>) -> Self {
        match (found.next(), found.count()) {
            (None, _) => Self::None,
            (Some(only), 0) => Self::One(only),
            (_, more) => Self::Several(more + 1),
        }
    }
}

/// The places of the things of a scenery, to find one of them by where it stands.
#[derive(Debug, Default)]
pub(crate) struct Index {
    /// By the first number of the place.
    places: Vec<(f64, u32)>,
    things: HashMap<u32, Thing>,
    names: HashMap<String, Vec<u32>>,
}

impl Index {
    /// A thing without any point is nowhere, and isn't found by its place.
    pub fn new(things: impl IntoIterator<Item = (u32, Thing)>) -> Self {
        let mut index = Self::default();
        for (number, thing) in things {
            if let Some(first) = thing.points.first() {
                index.places.push((*first, number));
            }
            if let Some(name) = &thing.name {
                index.names.entry(name.clone()).or_default().push(number);
            }
            index.things.insert(number, thing);
        }
        index.places.sort_by(|one, other| one.0.total_cmp(&other.0));
        index
    }

    /// The things which stand where this one stood.
    pub fn at(&self, place: &Thing) -> Match {
        let Some(first) = place.points.first() else {
            return Match::None;
        };
        let begin = self.places.partition_point(|(own, _)| *own < first - TOLERANCE);
        let near = self
            .places
            .iter()
            .skip(begin)
            .take_while(|(own, _)| *own <= first + TOLERANCE);
        let is_it = |number: &u32| {
            self.things
                .get(number)
                .is_some_and(|thing| thing.is_same_place(place))
        };
        Match::of(near.map(|(_, number)| *number).filter(is_it))
    }

    /// The thing of a name; of several with the name the one which stands where it stood.
    fn called(&self, name: &str, place: &Thing) -> Match {
        match self.names.get(name).map(Vec::as_slice) {
            None | Some([]) => Match::None,
            Some([only]) => Match::One(*only),
            Some(several) => {
                let is_it = |number: &u32| {
                    self.things
                        .get(number)
                        .is_some_and(|thing| thing.is_same_place(place))
                };
                Match::of(several.iter().copied().filter(is_it))
            }
        }
    }
}

/// Finds the things of a saved state in a scenery which may have changed.
pub(super) struct Finder<'c> {
    content: &'c Content,
    /// It is made of as many things of the same names as then, so that a number may lead to the same thing.
    is_same: bool,
    indices: HashMap<Kind, OnceCell<Index>>,
}

impl<'c> Finder<'c> {
    pub fn new(content: &'c Content, is_same: bool) -> Self {
        let kinds = [
            Kind::Track,
            Kind::Cell,
            Kind::Model,
            Kind::Sound,
            Kind::Launcher,
            Kind::Source,
            Kind::Wire,
        ];
        Self {
            content,
            is_same,
            indices: kinds.map(|kind| (kind, OnceCell::new())).into(),
        }
    }

    /// Made as the first thing isn't where its number leads to.
    fn index(&self, kind: Kind) -> Option<&Index> {
        let index = self.indices.get(&kind)?;
        Some(index.get_or_init(|| {
            let numbers = 0..count(self.content, kind) as u32;
            Index::new(numbers.filter_map(|number| Some((number, thing_of(self.content, kind, number)?))))
        }))
    }

    /// The thing, whose number was this one. Parts of models are found by [`Finder::part`].
    pub fn find(&self, kind: Kind, number: u32, thing: &Thing) -> Match {
        if self.is_same && self.is_there(kind, number, thing) {
            return Match::One(number);
        }
        match (kind, &thing.name) {
            (Kind::Event, name) => {
                let of_name: Vec<EventId> =
                    events_of(self.content, name.as_deref().unwrap_or_default()).collect();
                match of_name.get(thing.among.0 as usize) {
                    Some(event) if of_name.len() == thing.among.1 as usize => Match::One(event.0),
                    _ if of_name.is_empty() => Match::None,
                    _ => Match::Several(of_name.len()),
                }
            }
            (Kind::Track, name) => {
                // one with a name is where it was, or it is looked for by its place as the others are
                let named = name.as_deref().and_then(|name| self.content.network.find(name));
                match named {
                    Some(track) if self.is_there(kind, track.0, thing) => Match::One(track.0),
                    _ => self.index(kind).map_or(Match::None, |index| index.at(thing)),
                }
            }
            (_, Some(name)) => self
                .index(kind)
                .map_or(Match::None, |index| index.called(name, thing)),
            (_, None) => self.index(kind).map_or(Match::None, |index| index.at(thing)),
        }
    }

    /// The submodel of a model events move.
    pub fn part(&self, model: u32, thing: &Thing) -> Match {
        let is_it = |(own, name): &(InstanceId, &rsz_scenery::Name)| {
            own.0 == model && Some(name.as_ref()) == thing.name.as_deref()
        };
        let parts = self.content.program.moved_submodels().enumerate();
        Match::of(
            parts
                .filter(|(_, part)| is_it(part))
                .map(|(number, _)| number as u32),
        )
    }

    /// Whether the thing of the number is this one.
    fn is_there(&self, kind: Kind, number: u32, thing: &Thing) -> bool {
        thing_of(self.content, kind, number).is_some_and(|there| {
            there.name == thing.name && there.among == thing.among && there.is_same_place(thing)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // the numbers of `tests/unit/test_snapshot_place.cpp`
    fn track() -> Thing {
        Thing {
            kind: "switch 1".into(),
            points: vec![
                -1250.125, 0.2, 3000.1, -1250.0, 0.2, 3033.2, -1250.125, 0.2, 3000.1, -1248.2, 0.2, 3033.1,
            ],
            sizes: vec![33.1002, 33.0951],
            ..Thing::default()
        }
    }

    #[test]
    fn the_same_place_is_told_with_a_tolerance() {
        let mut other = track();
        assert!(track().is_same_place(&other));
        other.points[4] += 0.005;
        other.sizes[1] -= 0.005;
        assert!(track().is_same_place(&other));
        other.points[4] += 0.02;
        assert!(!track().is_same_place(&other));
    }

    #[test]
    fn another_kind_another_length_or_another_number_of_ways_is_another_thing() {
        let mut other = track();
        other.kind = "normal 1".into();
        assert!(!track().is_same_place(&other));
        other = track();
        other.sizes[0] += 0.5;
        assert!(!track().is_same_place(&other));
        other = track();
        other.points.truncate(6);
        other.sizes.truncate(1);
        assert!(!track().is_same_place(&other));
    }

    #[test]
    fn a_place_which_isnt_one_is_refused() {
        let place = |points: &[f64], sizes: &[f64]| Thing {
            points: points.to_vec(),
            sizes: sizes.to_vec(),
            ..Thing::default()
        };
        assert!(!place(&[1.0, 2.0], &[]).is_sound());
        assert!(!place(&[1.0, 2.0, f64::NAN], &[]).is_sound());
        assert!(!place(&[1.0, 2.0, 3.0], &[f64::INFINITY]).is_sound());
        assert!(place(&[1.0, 2.0, 3.0], &[0.0]).is_sound());
    }

    #[test]
    fn a_thing_is_found_by_where_it_stands_only_if_it_is_the_only_one_there() {
        let mut moved = track();
        moved.points.iter_mut().for_each(|number| *number += 5.0);
        let mut things = vec![(3, moved), (7, track())];
        let index = Index::new(things.clone());
        let mut close_by = track();
        close_by.points[0] += 0.009;
        assert_eq!(index.at(&close_by), Match::One(7));
        close_by.points[0] += 0.005;
        assert_eq!(index.at(&close_by), Match::None);
        // another one put in the same place, wherever in the scenery it comes
        things.push((1, track()));
        assert_eq!(Index::new(things.clone()).at(&track()), Match::Several(2));
        // one of another length begins where the others do
        let mut longer = track();
        longer.sizes[0] += 1.0;
        assert_eq!(Index::new(things.clone()).at(&longer), Match::None);
        things.push((9, longer.clone()));
        let index = Index::new(things);
        assert_eq!(
            (index.at(&longer), index.at(&track())),
            (Match::One(9), Match::Several(2))
        );
    }

    #[test]
    fn a_thing_without_a_point_is_nowhere() {
        let nowhere = Thing {
            kind: "switch 1".into(),
            ..Thing::default()
        };
        let index = Index::new([(0, nowhere.clone())]);
        assert_eq!(
            (index.at(&nowhere), index.at(&track())),
            (Match::None, Match::None)
        );
    }
}
