// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/deer.cpp
//! The host: puts animals on the line, watches the trains and frightens them.

use rsz_core::Rng;
use rsz_core::glam::DVec3;
use serde::{Deserialize, Serialize};

use super::spawn::{self, RUN_ALONG, Refusal};
use super::state::{Alarm, Animals, BOARS, Change, Moment, Snapshot};
use super::{Herds, MOST_HERDS, Place, boar, deer};
use crate::input::{Land, Sky, Train};
use crate::motion::angle_to;
use crate::stance::{Clip, LOOKS};

/// Where there's no fit place, the next animal is looked for so much farther, metres.
const RETRY_DISTANCE: f64 = 200.0;
/// The trains are past an animal: one came this close, and is this much farther away now, metres.
const PASSED_CLOSE: f64 = 300.0;
const PASSED_MARGIN: f64 = 200.0;
/// Or went elsewhere: this much farther than animals are put ahead.
const LOST: f64 = 1500.0;
/// Each boar of a herd takes fright so many seconds after the first of them could, at random.
const BOAR_DELAY: [f64; 2] = [0.05, 0.35];
/// A boar turns off the track when the front of the train is so many seconds of its speed over the boar's behind it, or so many
/// metres at least.
const VEER_TIME: f64 = 1.8;
const VEER_LEAST: f64 = 14.0;
/// With no way off the track it looks again so much later, seconds, and is gone when the train is this near, metres.
const VEER_RETRY: f64 = 0.3;
const BOAR_HIT: f64 = 6.0;
/// No animal is put where another train or a player on foot is this near, nor near other animals, metres.
const UNSEEN: f64 = 500.0;
/// The lights of a train dazzle who is this near the middle of their beam: the cosine of 10 degrees.
const BEAM: f64 = 0.985;

/// How many animals there are and how shy. The defaults are those of the original.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Whether there are any.
    pub on: bool,
    /// Metres a train covers between two of them, 0 for none.
    pub interval: f64,
    /// Metres ahead of the train they are put at.
    pub distance: f64,
    /// The chance of one at each interval, 0 .. 1.
    pub chance: f64,
    /// The share of herds of boars among them, 0 .. 1.
    pub boars: f64,
    /// They flee from a horn within so many metres.
    pub horn_range: f64,
    /// From a train so many seconds of its speed away.
    pub reaction_time: f64,
    /// And from a slow or a standing one within so many metres.
    pub reaction_distance: f64,
    /// Whether they flee from the lights of a train in the dark, too. The original has no such thing.
    pub lights: bool,
    /// Whatever an animal begins, it begins so many seconds after it was decided, so that it reaches the other players in time.
    /// 0 for a game alone.
    pub lead: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            on: true,
            interval: 5000.0,
            distance: 2000.0,
            chance: 0.3,
            boars: 0.5,
            horn_range: 600.0,
            reaction_time: 3.5,
            reaction_distance: 20.0,
            lights: true,
            lead: 0.2,
        }
    }
}

impl Settings {
    /// With every number in its bounds.
    pub fn checked(self) -> Self {
        let within = |value: f64, low: f64, high: f64, default: f64| {
            if value.is_finite() {
                value.clamp(low, high)
            } else {
                default
            }
        };
        let usual = Self::default();
        Self {
            on: self.on,
            interval: within(self.interval, 0.0, 100_000.0, usual.interval),
            distance: within(self.distance, 100.0, 10_000.0, usual.distance),
            chance: within(self.chance, 0.0, 1.0, usual.chance),
            boars: within(self.boars, 0.0, 1.0, usual.boars),
            horn_range: within(self.horn_range, 0.0, 5000.0, usual.horn_range),
            reaction_time: within(self.reaction_time, 0.0, 60.0, usual.reaction_time),
            reaction_distance: within(self.reaction_distance, 0.0, 1000.0, usual.reaction_distance),
            lights: self.lights,
            lead: within(self.lead, 0.0, 1.0, usual.lead),
        }
    }
}

/// The world around the animals at a step.
#[derive(Clone, Copy)]
pub struct Around<'a> {
    /// All the trains, those nobody drives too.
    pub trains: &'a [Train<'a>],
    /// Players on foot, who shouldn't see an animal appear.
    pub walkers: &'a [DVec3],
    pub land: &'a dyn Land,
    pub sky: &'a Sky,
}

impl std::fmt::Debug for Around<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Around")
            .field("trains", &self.trains)
            .field("walkers", &self.walkers)
            .field("sky", &self.sky)
            .finish_non_exhaustive()
    }
}

/// How far a train has gone since the last animal.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Journey {
    train: u32,
    travelled: f64,
    seen: bool,
}

/// What the host remembers of a place with animals beside what everybody knows.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Watch {
    id: u32,
    /// A train came this close to each of them, metres.
    closest: [f64; BOARS],
    /// Which side of the track has ground to run over.
    left: bool,
    /// No boar looks for a way off before these moments.
    retry: [f64; BOARS],
}

impl Watch {
    fn new(id: u32, left: bool) -> Self {
        Self {
            id,
            closest: [f64::INFINITY; BOARS],
            left,
            retry: [f64::NEG_INFINITY; BOARS],
        }
    }

    /// Notes how far the nearest train is from an animal, and whether they are all past it.
    fn is_over(&mut self, animal: usize, distance: f64, settings: &Settings) -> bool {
        let closest = &mut self.closest[animal];
        *closest = closest.min(distance);
        (*closest < PASSED_CLOSE && distance > *closest + PASSED_MARGIN)
            || distance > settings.distance + LOST
    }
}

/// The whole of a [`Keeper`], for a saved game: one made from it goes on as the one it was taken from, to the bit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KeeperState {
    settings: Settings,
    animals: Snapshot,
    rng: Rng,
    next: u32,
    journeys: Vec<Journey>,
    watches: Vec<Watch>,
    changes: Vec<Change>,
    refused: Option<Refusal>,
}

impl KeeperState {
    /// The animals alone, as everybody knows them.
    pub fn animals(&self) -> &Snapshot {
        &self.animals
    }
}

/// The host's side of the animals at the line.
#[derive(Clone, Debug)]
pub struct Keeper {
    settings: Settings,
    herds: Herds,
    rng: Rng,
    next: u32,
    journeys: Vec<Journey>,
    watches: Vec<Watch>,
    changes: Vec<Change>,
    refused: Option<Refusal>,
}

impl Keeper {
    /// The same seed and the same trains give the same animals.
    pub fn new(seed: u64, settings: Settings) -> Self {
        Self {
            settings: settings.checked(),
            herds: Herds::new(),
            rng: Rng::named(seed, "wildlife"),
            next: 0,
            journeys: Vec::with_capacity(16),
            watches: Vec::with_capacity(MOST_HERDS),
            changes: Vec::new(),
            refused: None,
        }
    }

    /// Goes on from a saved game, or from what a player knew when they become the host. The numbers of new animals follow those
    /// saved.
    pub fn restored(seed: u64, settings: Settings, snapshot: &Snapshot) -> Self {
        let mut keeper = Self::new(seed, settings);
        keeper.herds.restore(snapshot);
        keeper.next = snapshot
            .0
            .iter()
            .map(|(id, _)| id.wrapping_add(1))
            .max()
            .unwrap_or(0);
        // not the same draws again
        keeper.rng = Rng::named(seed ^ u64::from(keeper.next), "wildlife");
        let ids = keeper.herds.places.iter().map(|(id, _)| Watch::new(*id, true));
        keeper.watches.extend(ids);
        keeper
    }

    /// All of it, with the draws still to come.
    pub fn save(&self) -> KeeperState {
        KeeperState {
            settings: self.settings,
            animals: self.herds.save(),
            rng: self.rng.clone(),
            next: self.next,
            journeys: self.journeys.clone(),
            watches: self.watches.clone(),
            changes: self.changes.clone(),
            refused: self.refused,
        }
    }

    /// The one a state was taken from. What makes no sense in it is left out.
    pub fn from_state(state: &KeeperState) -> Self {
        let mut herds = Herds::new();
        herds.restore(&state.animals);
        let known = |id: u32| herds.places.iter().any(|(other, _)| *other == id);
        let mut watches: Vec<Watch> = Vec::with_capacity(MOST_HERDS);
        for watch in &state.watches {
            if known(watch.id) && watches.iter().all(|other| other.id != watch.id) {
                watches.push(*watch);
            }
        }
        // no animal without somebody who frightens it
        let unwatched = herds.places.iter().map(|(id, _)| *id);
        let unwatched: Vec<u32> = unwatched
            .filter(|id| watches.iter().all(|watch| watch.id != *id))
            .collect();
        watches.extend(unwatched.into_iter().map(|id| Watch::new(id, true)));
        let sound = |journey: &&Journey| journey.travelled.is_finite();
        Self {
            settings: state.settings.checked(),
            herds,
            rng: state.rng.clone(),
            next: state.next,
            journeys: state.journeys.iter().filter(sound).copied().collect(),
            watches,
            changes: state.changes.clone(),
            refused: state.refused,
        }
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn set_settings(&mut self, settings: Settings) {
        self.settings = settings.checked();
    }

    /// The animals as everybody knows them.
    pub fn herds(&self) -> &Herds {
        &self.herds
    }

    /// Why the last animal which was to be put wasn't, for the log.
    pub fn refused(&self) -> Option<Refusal> {
        self.refused
    }

    /// Puts an animal `distance` metres before a train now, whatever the chance: a deer, or a herd of `boars`. The change
    /// waits with the others.
    pub fn put(
        &mut self,
        now: f64,
        train: &Train<'_>,
        boars: bool,
        distance: f64,
        land: &dyn Land,
    ) -> Result<u32, Refusal> {
        let (animals, left) = if boars {
            spawn::boars(train.way, distance, land, &mut self.rng, now)?
        } else {
            let deer = spawn::deer(train.way, distance, land, &mut self.rng, now)?;
            (deer, true)
        };
        let id = self.next;
        if !self.decide(Change::Put { id, animals }) {
            return Err(Refusal::Seen);
        }
        self.next = self.next.wrapping_add(1);
        self.watches.push(Watch::new(id, left));
        Ok(id)
    }

    /// A step of `dt` seconds up to the moment `now` of the clock of the session. What was decided waits in
    /// [`Keeper::take_changes`].
    pub fn update(&mut self, now: f64, dt: f64, around: &Around<'_>) {
        if !self.settings.on {
            self.clear();
        } else if now.is_finite() && dt.is_finite() {
            self.put_ahead(now, dt.max(0.0), around);
            self.tend(now, around);
        }
    }

    /// What was decided since the last call, to be sent to the others in this order. Whoever plays alone has to call it too, or
    /// it piles up.
    pub fn take_changes(&mut self) -> impl Iterator<Item = Change> + '_ {
        self.changes.drain(..)
    }

    /// Takes all the animals away.
    pub fn clear(&mut self) {
        while let Some((id, _)) = self.herds.places.first() {
            let id = *id;
            self.decide(Change::Gone { id });
        }
        self.watches.clear();
        self.journeys.clear();
    }

    fn decide(&mut self, change: Change) -> bool {
        let taken = self.herds.apply(&change);
        if taken {
            self.changes.push(change);
        }
        taken
    }

    /// Counts the metres of the trains and puts an animal before one now and then.
    fn put_ahead(&mut self, now: f64, dt: f64, around: &Around<'_>) {
        for journey in &mut self.journeys {
            journey.seen = false;
        }
        for train in around
            .trains
            .iter()
            .filter(|train| train.leads && train.is_sound())
        {
            let index = self
                .journeys
                .iter()
                .position(|journey| journey.train == train.id)
                .unwrap_or_else(|| {
                    self.journeys.push(Journey {
                        train: train.id,
                        travelled: 0.0,
                        seen: true,
                    });
                    self.journeys.len() - 1
                });
            let journey = &mut self.journeys[index];
            journey.seen = true;
            journey.travelled += train.speed * dt;
            if self.settings.interval <= 0.0 || journey.travelled < self.settings.interval {
                continue;
            }
            journey.travelled = 0.0;
            if self.rng.unit() >= self.settings.chance {
                continue;
            }
            let boars = self.rng.unit() < self.settings.boars;
            let distance = self.settings.distance;
            let put = if self.would_be_seen(now, train, distance, around) {
                Err(Refusal::Seen)
            } else {
                self.put(now, train, boars, distance, around.land).map(|_| ())
            };
            self.refused = put.err();
            if put.is_err() {
                // soon again
                self.journeys[index].travelled = (self.settings.interval - RETRY_DISTANCE).max(0.0);
            }
        }
        self.journeys.retain(|journey| journey.seen);
    }

    /// Whether somebody else is near the place ahead of the train, or other animals are.
    fn would_be_seen(&self, now: f64, train: &Train<'_>, distance: f64, around: &Around<'_>) -> bool {
        let Some(place) = train.way.place(distance, crate::input::Switches::Stop) else {
            return false;
        };
        let near = |point: DVec3| point.distance(place.position) < UNSEEN;
        let others = around.trains.iter().filter(|other| other.id != train.id);
        others.map(|other| other.front(place.position)).any(near)
            || around.walkers.iter().copied().any(near)
            || self.herds.places.iter().any(|(_, animals)| {
                near(match animals {
                    Place::Deer(deer) => deer.position(now),
                    Place::Boars(herd) => herd.position(0, now),
                })
            })
    }

    /// Frightens the animals, turns the boars off the track and takes away those the trains are past.
    fn tend(&mut self, now: f64, around: &Around<'_>) {
        let mut index = 0;
        while index < self.watches.len() {
            let mut watch = self.watches[index];
            let stays = match self.herds.find(watch.id) {
                Some(Place::Deer(_)) => self.tend_deer(now, &mut watch, around),
                Some(Place::Boars(_)) => self.tend_boars(now, &mut watch, around),
                None => false,
            };
            if stays {
                self.watches[index] = watch;
                index += 1;
            } else {
                self.decide(Change::Gone { id: watch.id });
                self.watches.remove(index);
            }
        }
    }

    fn tend_deer(&mut self, now: f64, watch: &mut Watch, around: &Around<'_>) -> bool {
        let Some(Place::Deer(deer)) = self.herds.find(watch.id) else {
            return false;
        };
        let deer = *deer;
        let at = deer.position(now);
        let trains = || around.trains.iter().filter(|train| train.is_sound());
        let nearest = trains()
            .map(|train| train.position.distance(at))
            .fold(f64::INFINITY, f64::min);
        if watch.is_over(0, nearest, &self.settings) {
            return false;
        }
        if deer.alarm.is_some() {
            return true;
        }
        let frightens = |train: &&Train<'_>| frightens(train, at, train.position, around.sky, &self.settings);
        if let Some(train) = trains().find(frightens) {
            let (time, startle) = raise(
                now + self.settings.lead,
                Clip::DeerGrazing,
                deer::WINDOW,
                |time| deer.grazing(time),
            );
            let look = look(deer.heading.vector(), train.position - at);
            let alarm = Alarm { time, startle, look };
            self.decide(Change::DeerAlarm { id: watch.id, alarm });
        }
        true
    }

    fn tend_boars(&mut self, now: f64, watch: &mut Watch, around: &Around<'_>) -> bool {
        let id = watch.id;
        let Some(Place::Boars(herd)) = self.herds.find(id) else {
            return false;
        };
        let there: [Option<DVec3>; BOARS] =
            std::array::from_fn(|boar| (!herd.state.boars[boar].gone).then(|| herd.position(boar, now)));
        let count = there.iter().flatten().count();
        if count == 0 {
            return false;
        }
        // the front of each train: its coupler nearest to the herd
        let middle = there.iter().flatten().sum::<DVec3>() / count as f64;
        let trains = || around.trains.iter().filter(|train| train.is_sound());
        let alarmed = herd.state.boars.iter().any(|boar| boar.alarm.is_some());
        if !alarmed {
            let settings = self.settings;
            let scares = |train: &&Train<'_>| {
                let front = train.front(middle);
                // the nearest of them hears the horn or sees the train close, and all of them take fright
                there
                    .iter()
                    .flatten()
                    .any(|at| frightens(train, *at, front, around.sky, &settings))
            };
            if let Some(train) = trains().find(scares) {
                self.alarm_herd(now, id, train, middle);
            }
        }
        let mut planned = false;
        for (boar, at) in there.iter().enumerate() {
            let Some(at) = *at else { continue };
            let near = trains()
                .map(|train| (train.front(middle).distance(at), train.speed))
                .min_by(|a, b| a.0.total_cmp(&b.0));
            let (distance, speed) = near.unwrap_or((f64::INFINITY, 0.0));
            if watch.is_over(boar, distance, &self.settings)
                || !self.lead_off(now, watch, boar, distance, speed, &mut planned, around.land)
            {
                self.decide(Change::BoarGone { id, boar: boar as u8 });
            }
        }
        let Some(Place::Boars(herd)) = self.herds.find(id) else {
            return false;
        };
        herd.state.boars.iter().any(|boar| !boar.gone)
    }

    fn alarm_herd(&mut self, now: f64, id: u32, train: &Train<'_>, middle: DVec3) {
        let react = |rng: &mut Rng| now + rng.range(BOAR_DELAY[0], BOAR_DELAY[1]);
        let reacts: [f64; BOARS] = std::array::from_fn(|_| react(&mut self.rng));
        let lead = self.settings.lead;
        let Some(Place::Boars(herd)) = self.herds.find(id) else {
            return;
        };
        let alarms = std::array::from_fn(|boar| {
            let (time, startle) = raise(
                reacts[boar].max(now + lead),
                Clip::BoarRooting,
                boar::WINDOW,
                |time| herd.rooting(boar, time),
            );
            // it looks at where the train will be by the time it has raised its head
            let later = time.seconds() + boar::STARTLE_TIME - now;
            let front = train.front(middle) + train.forward * (train.speed * later);
            let heading = herd.state.boars[boar].heading.vector();
            let look = look(heading, front - herd.position(boar, now));
            Alarm { time, startle, look }
        });
        self.decide(Change::HerdAlarm { id, alarms });
    }

    /// Turns a running boar off the track when the train is near. `false`: there is nowhere to go, and it is gone before the train
    /// runs it over.
    #[expect(clippy::too_many_arguments, reason = "all of it is of this one step")]
    fn lead_off(
        &mut self,
        now: f64,
        watch: &mut Watch,
        boar: usize,
        distance: f64,
        speed: f64,
        planned: &mut bool,
        land: &dyn Land,
    ) -> bool {
        let lead = self.settings.lead;
        let Some(Place::Boars(herd)) = self.herds.find(watch.id) else {
            return false;
        };
        if herd.state.boars[boar].veer.is_some() || herd.gallops(boar).is_none_or(|gallops| now < gallops) {
            return true;
        }
        let past_the_end = herd.is_past_the_end(boar, now + lead);
        // by the time it turns off the train is nearer
        let closing = speed - boar::SPEED;
        let gap = VEER_LEAST.max(closing * VEER_TIME) + closing.max(0.0) * lead;
        let must = distance < gap || herd.run_by(boar, now) > RUN_ALONG || past_the_end;
        // one of the herd at a step looks for its way, the others at the next ones
        if !must || now < watch.retry[boar] || *planned {
            return true;
        }
        *planned = true;
        let time = Moment::at(now + lead);
        let way = [watch.left, !watch.left]
            .into_iter()
            .find_map(|left| spawn::veer(herd, boar, time, left, land));
        if let Some(veer) = way {
            let (id, boar) = (watch.id, boar as u8);
            self.decide(Change::Veer { id, boar, veer });
            return true;
        }
        watch.retry[boar] = now + VEER_RETRY;
        distance >= BOAR_HIT && !past_the_end
    }
}

/// Whether a train whose front is at `front` frightens an animal at `at`: by its horn, by its nearness (the faster it is, the
/// sooner) or, in the dark, by its lights.
fn frightens(train: &Train<'_>, at: DVec3, front: DVec3, sky: &Sky, settings: &Settings) -> bool {
    let distance = front.distance(at);
    let dazzled = || {
        settings.lights
            && sky.is_night()
            && distance < train.lights
            && (at - front).dot(train.forward) > BEAM * distance
    };
    (train.horn && distance < settings.horn_range)
        || distance
            < settings
                .reaction_distance
                .max(train.speed * settings.reaction_time)
        || dazzled()
}

/// The first moment from `earliest` on at which a clip is at one of the moments, `window` seconds apart, from which there is a
/// startle, and the number of that startle. `at` tells how far into the clip the animal is.
fn raise(earliest: f64, clip: Clip, window: f64, at: impl Fn(f64) -> f64) -> (Moment, u8) {
    let into = at(earliest);
    let number = (into / window - 1e-6).ceil();
    let wait = (number * window - into).max(0.0);
    let windows = (clip.length() / window).round();
    (Moment::at(earliest + wait), (number % windows) as u8)
}

/// Which of [`LOOKS`] turns the head of an animal looking along `heading` the nearest to `towards`.
fn look(heading: DVec3, towards: DVec3) -> u8 {
    let angle = angle_to(heading, towards);
    let off = |look: &f64| (look - angle).abs();
    let nearest = (0_u8..).zip(LOOKS).min_by(|a, b| off(&a.1).total_cmp(&off(&b.1)));
    nearest.map_or(0, |(index, _)| index)
}

impl Change {
    /// The place with animals it is about.
    pub fn id(&self) -> u32 {
        match self {
            Self::Put { id, .. }
            | Self::DeerAlarm { id, .. }
            | Self::HerdAlarm { id, .. }
            | Self::Veer { id, .. }
            | Self::BoarGone { id, .. }
            | Self::Gone { id } => *id,
        }
    }

    /// Whether it says that boars were put, or a deer; `None` for any other change.
    pub fn puts_boars(&self) -> Option<bool> {
        match self {
            Self::Put { animals, .. } => Some(matches!(animals, Animals::Boars(_))),
            _ => None,
        }
    }
}
