// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/simulationsnapshotworld.cpp (set_name_hashes, capture_places, scenery_matcher, match_scenery, same_vehicle_types, apply_isolated)
//! Puts a saved state over a scenery which has changed since: everything the state needs is found by its name or by where it stood, and
//! gets the number it has now. The reference (`maszyna-staging`) refuses such a state.

use std::collections::{BTreeMap, BTreeSet};

use rsz_core::{TrackId, VehicleId};
use rsz_scenery::{Item, Vehicle};
use rsz_track::catenary::SupplyState;
use rsz_track::{Link, Network, TrackState};
use rsz_vehicle::world::VehicleWorld;
use serde::{Deserialize, Serialize};

use super::Saved;
use super::places::{Finder, Match, Thing, thing_of};
use super::renumber::{Field, Kind, Numbers, rewrite, write};
use crate::load::Content;
use crate::load::kind::KindKey;

/// So many reasons are told, enough to see what has changed.
const TOLD: usize = 5;

/// What the things a state names are known by, beside their numbers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Kept {
    things: BTreeMap<(Kind, u32), Thing>,
    /// How many tracks the scenery had. Those made while the simulation ran come after them.
    tracks: u32,
    /// The names of the vehicles of the scenery, in the order of the text.
    vehicles: Vec<String>,
    /// How many vehicles of the roads the scenery was read without.
    left_out: u32,
    /// The tracks which are joined to others than the scenery joins them to.
    joined: BTreeSet<TrackId>,
    /// The axles counted on the insulated sections beyond those of the vehicles on their tracks.
    strays: BTreeMap<String, i32>,
    /// The disconnectors whose places the state of the supply has.
    switches: BTreeMap<u32, String>,
    /// Tells other roads with lanes from these. 0: none.
    roads: u64,
}

/// Every number there is, with whether the state can't do without the thing.
#[derive(Default)]
struct Seen {
    found: BTreeMap<(Kind, u32), bool>,
    is_needed: bool,
}

impl Numbers for Seen {
    fn take(&mut self, kind: Kind, number: u32) -> Option<u32> {
        let is_needed = match kind {
            Kind::Track | Kind::Event => true,
            // a pantograph finds its wire again
            Kind::Wire => false,
            _ => self.is_needed,
        };
        *self.found.entry((kind, number)).or_default() |= is_needed;
        Some(number)
    }
}

/// The numbers things have now.
#[derive(Debug, Default)]
struct Renumbered {
    numbers: BTreeMap<(Kind, u32), u32>,
    /// How many tracks there were, and how many there are.
    tracks: (u32, u32),
}

impl Numbers for Renumbered {
    fn take(&mut self, kind: Kind, number: u32) -> Option<u32> {
        if kind == Kind::Track && number >= self.tracks.0 {
            return (number - self.tracks.0).checked_add(self.tracks.1);
        }
        self.numbers.get(&(kind, number)).copied()
    }
}

/// A state over a scenery which has changed.
pub(super) struct Moved {
    /// The state with the numbers of now.
    pub state: Saved,
    /// Vehicles which are new in the scenery.
    pub new: Vec<Item>,
    /// What is to be told of it.
    pub remarks: Vec<String>,
    strays: BTreeMap<String, i32>,
}

/// The name of a vehicle of a scenery.
fn name_of(vehicle: &Vehicle) -> String {
    vehicle.node.name.as_deref().unwrap_or_default().to_owned()
}

/// The vehicles of an entry of a scenery.
fn vehicles_of(item: &Item) -> &[Vehicle] {
    match item {
        Item::Trainset(trainset) => &trainset.vehicles,
        Item::Vehicle(vehicle) => std::slice::from_ref(vehicle),
        _ => &[],
    }
}

/// A number for the roads with lanes, their junctions and points: what the traffic on them is saved by is their order.
fn roads_of(content: &Content) -> u64 {
    let roads = &content.roads;
    if roads.is_empty() {
        return 0;
    }
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    let mut add = |bytes: &[u8]| {
        for byte in (bytes.len() as u64).to_le_bytes().iter().chain(bytes) {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    };
    for road in roads.roads() {
        add(road.name.as_bytes());
        for track in road.tracks.iter().chain(&road.links).chain(&road.turns) {
            let length =
                content.with_network(|network| network.track(*track).map_or(0.0, |track| track.length));
            add(&((length * 100.0).round() as i64).to_le_bytes());
        }
    }
    for junction in roads.junctions() {
        add(junction.name.as_bytes());
        add(&(junction.gates.len() as u64).to_le_bytes());
    }
    for point in roads.points() {
        add(point.name.as_bytes());
        for number in point.position.to_array() {
            add(&((number * 100.0).round() as i64).to_le_bytes());
        }
    }
    hash.max(1)
}

/// The axles of the vehicles on the tracks of each insulated section and of those it is a part of, by their names.
fn standing(network: &Network, vehicles: &VehicleWorld) -> BTreeMap<String, i32> {
    let mut counts = BTreeMap::new();
    let axles = vehicles.vehicles().flat_map(|vehicle| vehicle.axles());
    for track in axles.filter_map(|axle| network.track(axle.track()?)) {
        for section in &track.sections {
            let parents =
                std::iter::successors(Some(*section), |own| network.sections().get(own.index())?.parent);
            for section in parents.take(network.sections().len()) {
                if let Some(section) = network.sections().get(section.index()) {
                    *counts.entry(section.name.to_string()).or_insert(0) += 1;
                }
            }
        }
    }
    counts
}

/// The state of the tracks without the neighbours the scenery itself gives them.
fn without_usual_links(
    state: &rsz_track::State,
    joined: &BTreeSet<TrackId>,
    tracks: u32,
) -> rsz_track::State {
    let mut state = state.clone();
    for (track, own) in &mut state.tracks {
        if track.0 < tracks && !joined.contains(track) {
            own.links = TrackState::default().links;
        }
    }
    state
}

/// The tracks the heat can buckle are looked for anew, so they needn't be found again.
fn anew() -> [Field; 1] {
    [("Heat", "sites", vec![0])]
}

/// Looks for every number of a state.
fn look_through(saved: &Saved, kept: &Kept) -> Result<Seen, postcard::Error> {
    let mut seen = Seen::default();
    write(&saved.events, &mut seen, &[])?;
    write(&saved.standing, &mut seen, &[])?;
    write(&saved.power, &mut seen, &[])?;
    write(&saved.movements, &mut seen, &[])?;
    // a driver or a train can't go without what it knows of
    seen.is_needed = true;
    let tracks = without_usual_links(&saved.tracks, &kept.joined, kept.tracks);
    write(&tracks, &mut seen, &anew())?;
    write(&saved.vehicles, &mut seen, &[])?;
    write(&saved.drivers, &mut seen, &[])?;
    write(&saved.traffic, &mut seen, &[])?;
    write(&saved.people, &mut seen, &[])?;
    write(&saved.desks, &mut seen, &[])?;
    write(&saved.duties, &mut seen, &[])?;
    write(&saved.conductors, &mut seen, &[])?;
    write(&saved.dispatch, &mut seen, &[])?;
    Ok(seen)
}

impl Kept {
    /// Of a state which was just taken.
    pub fn of(
        content: &Content,
        network: &Network,
        vehicles: &VehicleWorld,
        saved: &Saved,
    ) -> Result<Self, postcard::Error> {
        let tracks = content.network.tracks().len() as u32;
        let is_joined = |(track, state): &(&TrackId, &TrackState)| {
            track.0 < tracks && content.network.state(**track).links != state.links
        };
        let on_tracks = standing(network, vehicles);
        let stray = |(index, section): (usize, &rsz_track::Section)| {
            let counted = saved.tracks.axles.get(&(index as u32)).copied().unwrap_or(0);
            let stray = counted - on_tracks.get(&*section.name).copied().unwrap_or(0);
            (stray != 0).then(|| (section.name.to_string(), stray))
        };
        let disconnectors = content.line.iter().flat_map(|line| &line.disconnectors);
        let mut kept = Self {
            things: BTreeMap::new(),
            tracks,
            vehicles: content.trains.iter().flat_map(vehicles_of).map(name_of).collect(),
            left_out: content.road_vehicles_left_out as u32,
            joined: saved
                .tracks
                .tracks
                .iter()
                .filter(is_joined)
                .map(|(track, _)| *track)
                .collect(),
            strays: network.sections().iter().enumerate().filter_map(stray).collect(),
            switches: (saved.supply.iter().flat_map(|supply| supply.switches.keys()))
                .filter_map(|number| {
                    let (_, item) = disconnectors.clone().nth(*number as usize)?;
                    Some((*number, item.head.name.clone()))
                })
                .collect(),
            roads: roads_of(content),
        };
        let seen = look_through(saved, &kept)?;
        let mut things = BTreeMap::new();
        for ((kind, number), needed) in seen.found {
            // those made while the simulation ran are made again
            if let Some(thing) = thing_of(content, kind, number) {
                if kind == Kind::Part {
                    let model = (Kind::Model, thing.among.0);
                    if let Some(model) = thing_of(content, model.0, model.1) {
                        things.entry((Kind::Model, thing.among.0)).or_insert(model);
                    }
                }
                things.insert((kind, number), Thing { needed, ..thing });
            }
        }
        kept.things = things;
        Ok(kept)
    }

    /// Whether its places are some.
    pub fn is_sound(&self) -> bool {
        self.things.values().all(Thing::is_sound)
    }

    /// The things where they are now, what is to be told of those which are gone, and what keeps the state from being put over the scenery.
    fn find_all(&self, content: &Content, is_same: bool) -> (Renumbered, Vec<String>, Vec<String>) {
        let finder = Finder::new(content, is_same);
        let mut found = Renumbered {
            numbers: BTreeMap::new(),
            tracks: (self.tracks, content.network.tracks().len() as u32),
        };
        let (mut gone, mut reasons) = (BTreeMap::<Kind, (usize, String)>::new(), Vec::new());
        // the kinds are in their order, so the models are known before their parts
        for ((kind, number), thing) in &self.things {
            let place = match kind {
                Kind::Part => match found.numbers.get(&(Kind::Model, thing.among.0)) {
                    Some(model) => finder.part(*model, thing),
                    None => Match::None,
                },
                _ => finder.find(*kind, *number, thing),
            };
            let called = thing.called(*number);
            match (place, kind) {
                (Match::One(now), _) => {
                    found.numbers.insert((*kind, *number), now);
                }
                (Match::None, Kind::Track) => {
                    reasons.push(format!(
                        "the track {called} isn't where it was, or it is another one now"
                    ));
                }
                (Match::Several(count), Kind::Track) => {
                    reasons.push(format!("{count} tracks stand where the track {called} stood"));
                }
                (Match::None, Kind::Event) => {
                    reasons.push(format!("the event {called} isn't in the scenery"))
                }
                (Match::Several(count), Kind::Event) => {
                    reasons.push(format!("there are {count} events {called} in the scenery now"));
                }
                (_, kind) if thing.needed => {
                    reasons.push(format!("the {} {called} isn't in the scenery", word(*kind)));
                }
                (_, kind) => gone.entry(*kind).or_insert((0, called)).0 += 1,
            }
        }
        let tell = |(kind, (count, first)): (Kind, (usize, String))| {
            format!(
                "{count} of the saved drive have nothing in the scenery to go to ({}), the first one is {first}",
                word(kind)
            )
        };
        (found, gone.into_iter().map(tell).collect(), reasons)
    }

    /// The vehicles which are new in the scenery, and what keeps the state from being put over it.
    fn look_at_vehicles(&self, content: &Content, saved: &Saved) -> (Vec<Item>, Vec<String>) {
        if self.left_out != content.road_vehicles_left_out as u32 {
            // it was read with the vehicles of the roads once and without them once, which says nothing of the scenery
            return (Vec::new(), Vec::new());
        }
        let mut before = BTreeMap::<&str, usize>::new();
        for name in &self.vehicles {
            *before.entry(name).or_default() += 1;
        }
        let (mut now, mut new) = (BTreeMap::<String, Vec<&Vehicle>>::new(), Vec::new());
        let mut reasons = Vec::new();
        for item in &content.trains {
            let mut is_new = Vec::new();
            for vehicle in vehicles_of(item) {
                let name = name_of(vehicle);
                let same = now.entry(name.clone()).or_default();
                same.push(vehicle);
                is_new.push((same.len() > before.get(&*name).copied().unwrap_or(0)).then_some(name));
            }
            match is_new.iter().flatten().next() {
                None => {}
                Some(_) if is_new.iter().all(Option::is_some) => new.push(item.clone()),
                Some(name) => {
                    reasons.push(format!("the new vehicle {name} is in a train of the saved drive"))
                }
            }
        }
        for (identity, _) in saved.vehicles.vehicles.iter().flatten() {
            let (was, there) = (before.get(&*identity.name), now.get(&identity.name));
            match (was, there.map(Vec::as_slice)) {
                // one put on the tracks while the simulation ran
                (None, _) => {}
                (Some(_), None) => {
                    reasons.push(format!("the vehicle {} isn't in the scenery", identity.name))
                }
                (Some(1), Some([vehicle])) => {
                    let (own, other) = (KindKey::of_identity(identity), KindKey::of(vehicle));
                    if (&own.folder, &own.type_name) != (&other.folder, &other.type_name) {
                        reasons.push(format!(
                            "the vehicle {} was a {}{}, it is a {}{} now",
                            identity.name, own.folder, own.type_name, other.folder, other.type_name
                        ));
                    }
                }
                (Some(_), Some(_)) => {}
            }
        }
        (new, reasons)
    }

    /// Whether a track made while the simulation ran has nowhere to be made any more.
    fn look_at_run_offs(&self, content: &Content, saved: &Saved, found: &Renumbered) -> Vec<String> {
        let goes_on = |off: &&rsz_track::RunOff| {
            let track = found
                .numbers
                .get(&(Kind::Track, off.from.0))
                .copied()
                .map(TrackId);
            let links = track
                .map(|track| content.network.state(track).links)
                .unwrap_or_default();
            let way = links.get(usize::from(off.path));
            way.and_then(|way| way.get(usize::from(off.end))?.as_ref())
                .is_some()
        };
        let called = |off: &rsz_track::RunOff| {
            let track = self.things.get(&(Kind::Track, off.from.0));
            track.map_or_else(|| format!("#{}", off.from.0), |track| track.called(off.from.0))
        };
        let tell = |off: &rsz_track::RunOff| format!("the track {} goes on where it ended", called(off));
        saved.tracks.added.iter().filter(goes_on).map(tell).collect()
    }

    /// The state for a scenery as it is now. None: nothing the state has a number of has another one, and the scenery has no new vehicle.
    /// An error: what keeps it from being put over the scenery.
    pub(super) fn put_over(&self, content: &Content, saved: &Saved) -> Result<Option<Moved>, Vec<String>> {
        let is_same = saved.fingerprint == content.program.fingerprint();
        let (mut found, mut remarks, mut reasons) = self.find_all(content, is_same);
        let (new, of_vehicles) = self.look_at_vehicles(content, saved);
        reasons.extend(of_vehicles);
        reasons.extend(self.look_at_run_offs(content, saved, &found));
        let has_same_numbers = is_same
            && found.tracks.0 == found.tracks.1
            && self
                .things
                .keys()
                .all(|thing| found.numbers.get(thing) == Some(&thing.1));
        if self.roads != roads_of(content) {
            reasons.push("the roads with lanes aren't what they were".into());
        }
        if !has_same_numbers && saved.scripts.is_some() {
            reasons.push("its scripts remember things of the scenery by their numbers".into());
        }
        if !reasons.is_empty() {
            return Err(told(reasons));
        }
        if has_same_numbers && new.is_empty() {
            return Ok(None);
        }
        let state = self
            .renumber(content, saved, &mut found)
            .map_err(|error| vec![error.to_string()])?;
        remarks.insert(
            0,
            "the scenery isn't what it was when the drive was saved; everything the drive needs is where it was".into(),
        );
        Ok(Some(Moved {
            state,
            new,
            remarks,
            strays: self.strays.clone(),
        }))
    }

    fn renumber(
        &self,
        content: &Content,
        saved: &Saved,
        found: &mut Renumbered,
    ) -> Result<Saved, postcard::Error> {
        let fingerprint = content.program.fingerprint();
        let of_events = [("State", "fingerprint", postcard::to_allocvec(&fingerprint)?)];
        let tracks = without_usual_links(&saved.tracks, &self.joined, self.tracks);
        let mut tracks = rewrite(&tracks, found, &anew())?;
        let joined: BTreeSet<TrackId> = (self.joined.iter())
            .filter_map(|track| found.take(Kind::Track, track.0).map(TrackId))
            .collect();
        for (track, own) in &mut tracks.tracks {
            if track.0 < found.tracks.1 && !joined.contains(track) {
                own.links = content.network.state(*track).links;
            }
        }
        // the disconnectors by their names. What flowed is worked out in the first step
        let supply = saved.supply.as_ref().map(|supply| {
            let names = content.line.iter().flat_map(|line| &line.disconnectors);
            let numbers: BTreeMap<&str, u32> = (names.enumerate())
                .map(|(number, (_, item))| (&*item.head.name, number as u32))
                .collect();
            let mut state = SupplyState::default();
            state.switches = (supply.switches.iter())
                .filter_map(|(number, switch)| Some((*numbers.get(&**self.switches.get(number)?)?, *switch)))
                .collect();
            state.feeds.clone_from(&supply.feeds);
            state.breakers.clone_from(&supply.breakers);
            state
        });
        Ok(Saved {
            fingerprint,
            events: rewrite(&saved.events, found, &of_events)?,
            standing: rewrite(&saved.standing, found, &[])?,
            tracks,
            power: rewrite(&saved.power, found, &[])?,
            supply,
            vehicles: rewrite(&saved.vehicles, found, &[])?,
            drivers: rewrite(&saved.drivers, found, &[])?,
            traffic: rewrite(&saved.traffic, found, &[])?,
            people: rewrite(&saved.people, found, &[])?,
            desks: rewrite(&saved.desks, found, &[])?,
            movements: rewrite(&saved.movements, found, &[])?,
            duties: rewrite(&saved.duties, found, &[])?,
            conductors: rewrite(&saved.conductors, found, &[])?,
            dispatch: rewrite(&saved.dispatch, found, &[])?,
            places: None,
            ..saved.clone()
        })
    }
}

/// A few of the reasons, and how many more there are.
fn told(mut reasons: Vec<String>) -> Vec<String> {
    let more = reasons.len().saturating_sub(TOLD);
    if more > 0 {
        reasons.truncate(TOLD);
        reasons.push(format!("and {more} other things like that"));
    }
    reasons
}

/// What a kind is called in a message.
fn word(kind: Kind) -> &'static str {
    match kind {
        Kind::Track => "track",
        Kind::Event => "event",
        Kind::Cell => "memory cell",
        Kind::Model => "model",
        Kind::Sound => "sound",
        Kind::Launcher => "launcher",
        Kind::Source => "power source",
        Kind::Wire => "wire",
        Kind::Part => "moved part of a model",
    }
}

impl Moved {
    /// The axles on the insulated sections as they are now: the tracks of a section may be other ones, so what stands on them counts, and
    /// what the state has beyond that.
    pub fn axles(&self, network: &Network, vehicles: &VehicleWorld) -> BTreeMap<u32, i32> {
        let on_tracks = standing(network, vehicles);
        let count = |(index, section): (usize, &rsz_track::Section)| {
            let of = |counts: &BTreeMap<String, i32>| counts.get(&*section.name).copied().unwrap_or(0);
            let axles = of(&on_tracks).saturating_add(of(&self.strays)).max(0);
            (axles != 0).then_some((index as u32, axles))
        };
        network.sections().iter().enumerate().filter_map(count).collect()
    }
}

/// The tracks the vehicles stand on, and those next to them. Of a switch the way it is set to counts.
pub(super) fn taken(network: &Network, vehicles: &VehicleWorld) -> BTreeSet<TrackId> {
    let axles = vehicles.vehicles().flat_map(|vehicle| vehicle.axles());
    let mut taken = BTreeSet::new();
    for track in axles.filter_map(|axle| axle.track()) {
        let state = network.state(track);
        let links: &[Option<Link>] = state.links.get(usize::from(state.set)).map_or(&[], |links| links);
        // a plain track has only the first path
        let plain: &[Option<Link>] = state.links.first().map_or(&[], |links| links);
        let links = if links.iter().any(Option::is_some) {
            links
        } else {
            plain
        };
        taken.insert(track);
        taken.extend(links.iter().flatten().map(|link| link.track));
    }
    taken
}

/// What keeps new vehicles from standing where the scenery puts them.
pub(super) fn in_the_way(
    vehicles: &VehicleWorld,
    new: &[VehicleId],
    taken: &BTreeSet<TrackId>,
) -> Vec<String> {
    let stands = |vehicle: &&rsz_vehicle::world::WorldVehicle| {
        let mut tracks = vehicle.axles().iter().filter_map(|axle| axle.track());
        tracks.any(|track| taken.contains(&track))
    };
    let tell = |vehicle: &rsz_vehicle::world::WorldVehicle| {
        format!(
            "the new vehicle {} stands where a vehicle of the saved drive does",
            vehicle.name()
        )
    };
    let new = new.iter().filter_map(|id| vehicles.vehicle(*id));
    told(new.filter(stands).map(tell).collect())
}
