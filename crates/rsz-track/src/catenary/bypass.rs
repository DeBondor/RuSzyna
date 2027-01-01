// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp, world/catenary_power_scene.cpp
//! Which disconnectors a cable joins (`to cable <disconnector>`, MaSzyna since #1464): a line without a feeder of its own takes its
//! current from the line beside it. And under which name a line finds what feeds it.

use std::collections::{HashMap, HashSet};

use rsz_text::{Diagnostics, Location, Severity};

use super::entry::Disconnector;
use super::scene::Catenary;

/// What a disconnector with a cable leads to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Cable {
    /// A feeder.
    Feeder,
    /// The disconnector with that number, which is told of it at the first of the two alone.
    Other(usize),
    /// Nothing: there is no such end, or the cable belongs to the other one.
    Nothing,
}

/// Disconnectors by their names: by the file and the name, and the first two of a name in all files.
#[derive(Default)]
struct Named<'a> {
    of_file: HashMap<(usize, &'a str), usize>,
    first: HashMap<&'a str, [Option<usize>; 2]>,
}

impl<'a> Named<'a> {
    fn new(all: impl Iterator<Item = (usize, &'a (usize, Disconnector))>) -> Self {
        let mut named = Self::default();
        for (index, (file, item)) in all {
            let name = &*item.head.name;
            named.of_file.entry((*file, name)).or_insert(index);
            let [first, second] = named.first.entry(name).or_default();
            match first {
                None => *first = Some(index),
                Some(_) => *second = second.or(Some(index)),
            }
        }
        named
    }

    /// That of the same file, or else the first one; not the one with the number `but`.
    fn find(&self, file: usize, name: &str, but: Option<usize>) -> Option<usize> {
        let other = |index: &usize| Some(*index) != but;
        let of_file = self.of_file.get(&(file, name)).copied().filter(other);
        of_file.or_else(|| self.first.get(name)?.iter().flatten().copied().find(other))
    }
}

impl Catenary {
    /// The disconnector at the other end of the cable of each. None: it has none, it is that of a feeder, there is no such
    /// disconnector, or its end has a cable already: a cable has two ends, written in either of them.
    pub(super) fn cable_ends(&self) -> Vec<Option<usize>> {
        let all = &self.disconnectors;
        let named = Named::new(all.iter().enumerate().filter(|(_, (_, item))| item.is_feeder()));
        let written: Vec<Option<usize>> = (all.iter().enumerate())
            .map(|(index, (file, item))| named.find(*file, item.cable_to()?, Some(index)))
            .collect();
        // the first one whose cable is written to go to each
        let mut claimants = vec![None; all.len()];
        for (index, to) in written.iter().enumerate() {
            if let Some(to) = to {
                claimants[*to] = claimants[*to].or(Some(index));
            }
        }
        let end = |index: usize| match all[index].1.cable_to() {
            Some(_) => written[index],
            None => claimants[index],
        };
        let mutual = |index: usize| {
            let other = end(index)?;
            (written[index].is_none() || end(other) == Some(index)).then_some(other)
        };
        (0..all.len()).map(mutual).collect()
    }

    /// The disconnectors the feeders go through. One of a feeder which isn't there is told: such a feeder gives no current.
    fn disconnectors_of_feeders(&self, diagnostics: &Diagnostics) -> HashSet<usize> {
        let named = Named::new(self.disconnectors.iter().enumerate());
        let mut taken = HashSet::new();
        for (file, station) in &self.substations {
            for outlet in station
                .outlets
                .iter()
                .filter(|outlet| !outlet.disconnector.is_empty())
            {
                if let Some(found) = named.find(*file, &outlet.disconnector, None) {
                    taken.insert(found);
                    continue;
                }
                let message = format!(
                    "feeder \"{}.{}\" goes through disconnector \"{}\", which isn't there",
                    station.head.name, outlet.name, outlet.disconnector
                );
                self.tell(*file, message, diagnostics);
            }
        }
        taken
    }

    fn tell(&self, file: usize, message: String, diagnostics: &Diagnostics) {
        let at = Location::new(self.files[file].as_str(), 0);
        diagnostics.report(Severity::Error, at, message);
    }

    /// Where the cable of each disconnector goes. None: it has no cable, it joins two places of chains.
    pub(super) fn bypass_cables(&self, diagnostics: &Diagnostics) -> Vec<Option<Cable>> {
        let taken = self.disconnectors_of_feeders(diagnostics);
        let ends = self.cable_ends();
        let cable = |(index, (file, item)): (usize, &(usize, Disconnector))| {
            if !item.is_feeder() {
                return None;
            }
            let other = ends[index];
            if item.cable_to().is_none() && other.is_none() {
                return Some(Cable::Feeder);
            }
            let name = &item.head.name;
            if taken.contains(&index) {
                let message = format!(
                    "a feeder goes through disconnector \"{name}\", its cable can't go to another disconnector as well"
                );
                self.tell(*file, message, diagnostics);
                return Some(Cable::Feeder);
            }
            let Some(other) = other else {
                let message = format!(
                    "the cable of disconnector \"{name}\" goes to \"{}\", which isn't a disconnector with a free end of a cable",
                    item.to[1]
                );
                self.tell(*file, message, diagnostics);
                return Some(Cable::Nothing);
            };
            Some(match index < other && !taken.contains(&other) {
                true => Cable::Other(other),
                false => Cable::Nothing,
            })
        };
        self.disconnectors.iter().enumerate().map(cable).collect()
    }

    /// The name of the source of a chain as its substation is written. The original reads its spans in lower case and the substations
    /// as they are (#1463), so the case doesn't count, and a source of the scenery has its name in lower case.
    pub(super) fn source_name(&self, name: &str) -> String {
        let station = |same: &dyn Fn(&str) -> bool| {
            let mut names = self.substations.iter().map(|(_, station)| &*station.head.name);
            names.find(|name| same(name)).map(str::to_owned)
        };
        (station(&|other| other == name))
            .or_else(|| station(&|other| other.eq_ignore_ascii_case(name)))
            .unwrap_or_else(|| name.to_lowercase())
    }
}
