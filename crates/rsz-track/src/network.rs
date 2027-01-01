// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Track.cpp, scene/scene.cpp
//! The tracks of a scenery joined to one another.

use std::collections::{BTreeSet, HashMap};

use rsz_core::glam::DVec3;
use rsz_core::{MemCellId, TrackId};
use rsz_scenery::{Buckle, Entry, Item, Name, TrackKind};
use rsz_text::{Diagnostics, Location, Severity};

use crate::cells::Cells;
use crate::ground::Ground;
use crate::heat::Heat;
use crate::parted::Parted;
use crate::section::{Section, SectionId};
use crate::segment::Fault;
use crate::settings::{Buckling, Names, Settings};
use crate::state::{Blades, RunOff, TrackState};
use crate::track::Track;

/// A point of a track.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// The track.
    pub track: TrackId,
    /// Its path.
    pub path: u8,
    /// The distance from the start of the path, metres.
    pub distance: f64,
    /// How far the point asked for is from there, metres.
    pub away: f64,
}

/// The tracks, what changes on them, and what is needed to move along them.
///
/// The geometry is made once, from the scenery. What changes is kept apart, in a [`TrackState`] for each track; see
/// [`Network::save`].
#[derive(Clone, Debug)]
pub struct Network {
    pub(crate) settings: Settings,
    pub(crate) tracks: Parted<Track>,
    pub(crate) live: Vec<TrackState>,
    /// The states of the tracks of the scenery as it was loaded.
    pub(crate) base: Vec<TrackState>,
    pub(crate) nothing: TrackState,
    pub(crate) sections: Vec<Section>,
    pub(crate) axles: Vec<i32>,
    names: HashMap<Name, TrackId>,
    /// The tracks by their ends, for joining.
    pub(crate) ends: Cells,
    /// The tracks by the cells they run through.
    pub(crate) near: Cells,
    /// The switches whose blades move.
    pub(crate) moving: BTreeSet<u32>,
    /// The tracks which may look otherwise than the scenery has them, and how often that changed.
    pub(crate) altered: BTreeSet<u32>,
    pub(crate) outlook: u64,
    /// The tracks trains have cleared of snow, and how often they did.
    pub(crate) swept: BTreeSet<u32>,
    pub(crate) sweeps: u64,
    pub(crate) added: Vec<RunOff>,
    pub(crate) time: f64,
    pub(crate) ground: Ground,
    pub(crate) heat: Heat,
    /// The neutral temperature of the tracks the heat can buckle, and when they do. They never change.
    pub(crate) weak_limits: HashMap<TrackId, (f64, crate::buckle::Limits)>,
}

impl Network {
    /// Joins the tracks of a scenery. A [`TrackId`] is the number of a track among the tracks of the entries.
    ///
    /// The original makes a memory cell for each insulated section without one of its name; so has the caller to do, before,
    /// if the cells are to be found by [`Names::cell`].
    ///
    /// The roads, the junctions and the level crossings of newer sceneries come with [`Network::with_roads`].
    pub fn new<'a>(
        entries: impl IntoIterator<Item = &'a Entry>,
        names: &dyn Names,
        settings: Settings,
        diagnostics: &Diagnostics,
    ) -> Self {
        let mut network = Self::empty(settings);
        network.build(entries, &[], names, diagnostics);
        network.base = network.live.clone();
        network
    }

    pub(crate) fn empty(settings: Settings) -> Self {
        Self {
            settings,
            tracks: Parted::default(),
            live: Vec::new(),
            base: Vec::new(),
            nothing: TrackState::default(),
            sections: Vec::new(),
            axles: Vec::new(),
            names: HashMap::new(),
            ends: Cells::default(),
            near: Cells::default(),
            moving: BTreeSet::new(),
            altered: BTreeSet::new(),
            outlook: 0,
            swept: BTreeSet::new(),
            sweeps: 0,
            added: Vec::new(),
            time: 0.0,
            ground: Ground::default(),
            heat: Heat::default(),
            weak_limits: HashMap::new(),
        }
    }

    /// Takes the tracks of the entries, and after them others, and joins them all. Returns how many are of the entries.
    pub(crate) fn build<'b, 'a: 'b>(
        &mut self,
        entries: impl IntoIterator<Item = &'a Entry>,
        others: &[(&'b rsz_scenery::Track, Option<Location>)],
        names: &dyn Names,
        diagnostics: &Diagnostics,
    ) -> usize {
        let network = self;
        let mut sources: Vec<&'b rsz_scenery::Track> = Vec::new();
        let mut known = HashMap::new();
        for entry in entries {
            match &entry.item {
                Item::Track(source) => {
                    network.add_track(source, entry.at.clone(), &mut known, diagnostics);
                    sources.push(&**source);
                }
                Item::Isolated(isolated) => {
                    let section = network.section(&isolated.name, &mut known);
                    for name in &isolated.members {
                        match network.names.get(name) {
                            Some(track) => network.tracks[track.index()].sections.push(section),
                            None => diagnostics.report(
                                Severity::Error,
                                entry.at.clone(),
                                format!(
                                    "isolated \"{}\": there is no track \"{name}\" before this place",
                                    isolated.name
                                ),
                            ),
                        }
                    }
                }
                Item::Area(area) => {
                    let parent = network.section(&area.name, &mut known);
                    for name in &area.members {
                        let child = network.section(name, &mut known);
                        if network.holds(child, parent) {
                            diagnostics.report(
                                Severity::Error,
                                entry.at.clone(),
                                format!("area \"{}\": \"{name}\" can't be a part of itself", area.name),
                            );
                        } else {
                            network.sections[child.index()].parent = Some(parent);
                        }
                    }
                }
                _ => {}
            }
        }
        let count = network.tracks.len();
        for (source, at) in others {
            let at = at.clone().unwrap_or_else(|| Location::new("", 0));
            network.add_track(source, at, &mut known, diagnostics);
            sources.push(source);
        }
        network.join(&sources, names, diagnostics);
        for section in &mut network.sections {
            section.bind(names);
        }
        network.relink();
        count
    }

    pub(crate) fn add_track(
        &mut self,
        source: &rsz_scenery::Track,
        at: Location,
        known: &mut HashMap<Name, SectionId>,
        diagnostics: &Diagnostics,
    ) {
        let id = TrackId::from(self.tracks.len());
        let mut fault = |fault: Fault| {
            let what = match fault {
                Fault::NotFinite => "its points aren't numbers; expected x, y and z in metres",
                Fault::NoLength => "it has no length; expected two different ends",
                Fault::Shape => "its shape can't be measured; expected control points along the track",
            };
            let name = source.node.name.as_deref().unwrap_or("none");
            diagnostics.report(Severity::Error, at.clone(), format!("track \"{name}\": {what}"));
        };
        let mut track = Track::new(source, Some(at.clone()), &self.settings, &mut fault);
        track.sections = source
            .sections
            .iter()
            .map(|name| self.section(name, known))
            .collect();
        if let Some(path) = track.unjoined_pieces() {
            diagnostics.report(
                Severity::Error,
                at.clone(),
                format!(
                    "track \"{}\": the pieces of path {} don't join its ends and one another; the path itself is used",
                    track.name.as_deref().unwrap_or("none"),
                    path + 1
                ),
            );
        }
        // of two tracks with one name, the later one is found by it
        if let Some(name) = named(&track.name) {
            self.names.insert(name.clone(), id);
        }
        if track.kind != TrackKind::Table {
            for end in track.ends() {
                self.ends.insert(id.0, end);
            }
        }
        self.live.push(TrackState {
            velocity: track.velocity,
            damage: track.damage,
            ..TrackState::default()
        });
        self.enter(id.0, &track);
        self.tracks.push(track);
        let Some(buckle) = &source.buckle else { return };
        if self.settings.buckling != Buckling::Off {
            let index = id.index();
            self.live[index].buckle = self.tracks[index].resolve_buckle(buckle, 0);
            if self.live[index].buckle.is_some() {
                self.relay(index);
            } else if buckle.amplitude > 0.0 {
                diagnostics.report(
                    Severity::Error,
                    at,
                    "buckle: the track is too short for it, or isn't a plain rail one",
                );
            }
        }
    }

    fn section(&mut self, name: &Name, known: &mut HashMap<Name, SectionId>) -> SectionId {
        *known.entry(name.clone()).or_insert_with(|| {
            self.sections.push(Section::new(name.clone()));
            self.axles.push(0);
            SectionId(self.sections.len() as u32 - 1)
        })
    }

    /// Whether a section is a part of another one, or the same one.
    fn holds(&self, whole: SectionId, part: SectionId) -> bool {
        let mut next = Some(part);
        while let Some(section) = next {
            if section == whole {
                return true;
            }
            next = self.sections[section.index()].parent;
        }
        false
    }

    /// Puts a track into the cells it runs through.
    pub(crate) fn enter(&mut self, id: u32, track: &Track) {
        let (low, high) = bounds(track);
        self.near.insert_box(id, low, high);
    }

    /// Makes the paths of a track again, as its state has it turned or buckled.
    pub(crate) fn relay(&mut self, index: usize) {
        let id = index as u32;
        self.alter(index);
        let (low, high) = bounds(&self.tracks[index]);
        self.near.remove_box(id, low, high);
        let state = &self.live[index];
        let track = &mut self.tracks[index];
        track.lay(&self.settings, state.buckle.is_some(), &mut |_| ());
        if let Some(turn) = state.turn {
            track.turn(&turn);
        }
        let (low, high) = bounds(&self.tracks[index]);
        self.near.insert_box(id, low, high);
    }

    /// All the tracks; a [`TrackId`] is a place in the list. After those of the scenery come the ones made for vehicles which
    /// ran off the end of a track.
    pub fn tracks(&self) -> &Parted<Track> {
        &self.tracks
    }

    /// A track.
    pub fn track(&self, track: TrackId) -> Option<&Track> {
        self.tracks.get(track.index())
    }

    /// Divides the tracks into parts which can be let go of: `part_of` gives the part of each. What changes on them, how they are
    /// joined and where they lie stays here whole.
    pub fn divide(&mut self, count: usize, part_of: impl Fn(&Track) -> usize) {
        self.tracks.divide(count, |_, track| part_of(track));
    }

    /// Lets go of a part of the tracks. It comes back by itself when somebody looks at one of them.
    pub fn release_part(&mut self, part: usize) -> bool {
        self.tracks.release(part)
    }

    /// Whether anybody looked at a track of the part since this was asked last.
    pub fn take_asked(&mut self, part: usize) -> bool {
        self.tracks.take_asked(part)
    }

    /// The track with a name, the last one if there are several.
    pub fn find(&self, name: &str) -> Option<TrackId> {
        self.names.get(name).copied()
    }

    /// The settings it was made with.
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Moves the time on: the blades of the switches move, and the heat buckles tracks.
    pub fn update(&mut self, dt: f64, effects: &mut Vec<crate::Effect>) {
        self.time += dt;
        self.outlook += u64::from(!self.moving.is_empty());
        let live = &mut self.live;
        self.moving
            .retain(|track| live[*track as usize].blades.update(dt));
        self.update_heat(dt, effects);
    }

    /// The speed limit of a track, km/h: 0 where it is damaged, -1 for none.
    pub fn velocity(&self, track: TrackId) -> f64 {
        let state = self.state(track);
        if state.damage & 128 != 0 {
            0.0
        } else {
            state.velocity
        }
    }

    /// Sets the speed limit of a track, km/h. A switch keeps the limit of the scenery if that is lower.
    pub fn set_velocity(&mut self, track: TrackId, velocity: f32) {
        let Some(owner) = self.tracks.get(track.index()) else {
            return;
        };
        let state = &mut self.live[track.index()];
        state.velocity = if owner.kind != TrackKind::Plain && owner.speeds.any() {
            let cap = owner.speeds.event_cap(state.set);
            // -1 is no limit
            f64::from(match (velocity == -1.0, cap == -1.0) {
                (true, _) => cap,
                (_, true) => velocity,
                _ => velocity.min(cap),
            })
        } else {
            f64::from(velocity)
        };
    }

    /// Sets the damage of a track: 128 derails, less is the state of the track.
    pub fn set_damage(&mut self, track: TrackId, damage: i32) {
        if let Some(state) = self.live.get_mut(track.index()) {
            state.damage = damage;
        }
    }

    /// The friction of a track. `cell` gives the two values of a memory cell.
    pub fn friction(&self, track: TrackId, cell: impl FnOnce(MemCellId) -> Option<[f64; 2]>) -> f32 {
        let Some(track) = self.tracks.get(track.index()) else {
            return 0.15;
        };
        match track.friction_cell.and_then(cell) {
            Some([factor, more]) => {
                crate::num::clamp(f64::from(track.friction) * factor + more, 0.0, 1.0) as f32
            }
            None => track.friction,
        }
    }

    /// Whether there is no vehicle on a track.
    pub fn is_empty(&self, track: TrackId) -> bool {
        self.state(track).vehicles.is_empty()
    }

    /// The tracks which run through the cells (250 m wide) within a distance of a point.
    pub fn near(&self, point: DVec3, reach: f64) -> Vec<TrackId> {
        self.near.near(point, reach).into_iter().map(TrackId).collect()
    }

    /// The nearest point of the tracks within a distance of a point, among those `wanted`.
    pub fn nearest(&self, point: DVec3, reach: f64, wanted: impl Fn(&Track) -> bool) -> Option<Spot> {
        let mut best: Option<Spot> = None;
        for id in self.near(point, reach) {
            let track = &self.tracks[id.index()];
            if !wanted(track) {
                continue;
            }
            for (path, segment) in (0..).zip(&track.paths) {
                let (low, high) = segment.bounds();
                let limit = best.map_or(reach, |best| best.away);
                if point.distance(point.clamp(low.min(high), high)) > limit {
                    continue;
                }
                let away = segment.point(segment.nearest(point)).distance(point);
                if away <= reach && best.is_none_or(|best| away < best.away) {
                    best = Some(Spot {
                        track: id,
                        path,
                        distance: segment.nearest_distance(point),
                        away,
                    });
                }
            }
        }
        best
    }

    /// Buckles a track with these values, or straightens it with an amplitude of 0, as an event does. False: it can't.
    pub fn buckle(&mut self, track: TrackId, values: &Buckle, effects: &mut Vec<crate::Effect>) -> bool {
        let index = track.index();
        let fits = self.tracks.get(index).is_some_and(|track| {
            track.kind == TrackKind::Plain
                && track.way == rsz_scenery::Way::Rail
                && !track.portal
                && !track.made
        });
        if self.settings.buckling == Buckling::Off || !fits {
            return false;
        }
        let buckle = self.tracks[index].resolve_buckle(values, 0);
        if values.amplitude > 0.0 && buckle.is_none() {
            return false;
        }
        let state = &mut self.live[index];
        state.buckle = buckle;
        state.armed = false;
        self.relay(index);
        self.share_joints(index);
        effects.push(crate::Effect::Moved { track });
        true
    }

    /// Remembers that a track looks otherwise now.
    pub(crate) fn alter(&mut self, index: usize) {
        self.altered.insert(index as u32);
        self.outlook += 1;
    }

    /// Another number whenever the tracks look otherwise: blades moved, a turntable turned, a track buckled or was made straight.
    pub fn outlook(&self) -> u64 {
        self.outlook
    }

    /// The tracks which look otherwise than the scenery has them, for whoever draws them: a [`State`] with nothing in it but these. Much
    /// quicker than [`Network::save`], for only the tracks something was done to are looked at.
    ///
    /// [`State`]: crate::State
    pub fn seen(&self) -> crate::State {
        let differs = |index: &u32| {
            let place = *index as usize;
            let (now, before) = (self.live.get(place)?, self.base.get(place)?);
            let same = now.blades == before.blades && now.turn == before.turn && now.buckle == before.buckle;
            (!same).then(|| (TrackId::from(place), now.clone()))
        };
        crate::State {
            time: self.time,
            tracks: self.altered.iter().filter_map(differs).collect(),
            ..crate::State::default()
        }
    }

    /// The blades of a switch.
    pub fn blades(&self, track: TrackId) -> Blades {
        self.state(track).blades
    }
}

/// The name a track is found by.
pub(crate) fn named(name: &Option<Name>) -> Option<&Name> {
    name.as_ref()
        .filter(|name| !name.is_empty() && &***name != "none")
}

fn bounds(track: &Track) -> (DVec3, DVec3) {
    let mut boxes = track.paths.iter().map(|path| path.bounds());
    let first = boxes.next().unwrap_or_default();
    boxes.fold(first, |(low, high), (start, end)| (low.min(start), high.max(end)))
}
