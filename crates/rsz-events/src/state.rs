// SPDX-License-Identifier: MPL-2.0
//! All that changes as the events run.

use std::collections::{BTreeMap, VecDeque};

use rsz_core::{EventId, MemCellId, Rng, VehicleId};
use serde::{Deserialize, Serialize};

use crate::cell::Cell;
use crate::environment::Written;
use crate::events::Moment;
use crate::ids::{LauncherId, PartId, SectionId};
use crate::motion::Motion;
use crate::program::Program;

/// An event which waits for its time.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Queued {
    pub event: EventId,
    pub time: f64,
    pub activator: Option<VehicleId>,
}

/// An event in the queue, for whoever looks at it: [`State::queue`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QueuedRun {
    /// The event.
    pub event: EventId,
    /// The time of the simulation at which it runs \[s\].
    pub time: f64,
    /// The vehicle which set it off (`m_activator`). None: nobody did, or a launcher, a key or another event without one.
    pub activator: Option<VehicleId>,
}

/// An event which can't be put into the queue again. One which came to its turn and couldn't run stays so for good, as in
/// the original.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Waiting {
    pub by: Option<VehicleId>,
    /// A call lost because of the wait was told of.
    pub told: bool,
}

/// All that changes as the events run. It has only what differs from what the scenery gives, so it is small: a player
/// who joins late reads the same scenery and gets this.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub(crate) fingerprint: u64,
    pub(crate) moment: Moment,
    pub(crate) rng: Rng,
    /// By the time, and those of the same time in the order they came.
    pub(crate) queue: VecDeque<Queued>,
    pub(crate) waiting: BTreeMap<EventId, Waiting>,
    pub(crate) cells: BTreeMap<MemCellId, Cell>,
    /// The seconds a launcher counts.
    pub(crate) timers: BTreeMap<LauncherId, f64>,
    /// The axles on the insulated sections.
    pub(crate) axles: BTreeMap<SectionId, i32>,
    /// What the launchers set off in the last step, to go into the queue in the next one.
    pub(crate) posted: Vec<EventId>,
    /// In the order in which the parts first moved.
    pub(crate) motions: Vec<(PartId, Motion)>,
    pub(crate) written: Option<Written>,
}

/// Why a state can't be taken over.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Mismatch {
    /// It is the state of another scenery, or of another version of this one.
    #[error("the state of the events belongs to another scenery")]
    OtherScenery,
    /// It names something the scenery doesn't have, or has numbers which can't be.
    #[error("the state of the events is damaged")]
    Damaged,
}

impl State {
    pub(crate) fn new(program: &Program, seed: u64) -> Self {
        Self {
            fingerprint: program.fingerprint,
            moment: Moment::default(),
            rng: Rng::named(seed, "events"),
            queue: VecDeque::new(),
            waiting: BTreeMap::new(),
            cells: BTreeMap::new(),
            timers: BTreeMap::new(),
            axles: BTreeMap::new(),
            posted: Vec::new(),
            motions: Vec::new(),
            written: None,
        }
    }

    /// Whether it is a state of this scenery and makes sense.
    pub(crate) fn check(&self, program: &Program) -> Result<(), Mismatch> {
        if self.fingerprint != program.fingerprint {
            return Err(Mismatch::OtherScenery);
        }
        let event = |id: &EventId| id.index() < program.events.len();
        let known = self.queue.iter().all(|queued| event(&queued.event))
            && self.waiting.keys().all(event)
            && self.posted.iter().all(|id| id.0 < program.first_free_event())
            && self.cells.keys().all(|id| id.index() < program.cells.len())
            && self.timers.keys().all(|id| id.index() < program.launchers.len())
            && self.axles.keys().all(|id| id.index() < program.sections.len())
            && self
                .motions
                .iter()
                .all(|(id, _)| id.index() < program.parts.len());
        let times: Vec<f64> = self.queue.iter().map(|queued| queued.time).collect();
        let sound = times.is_sorted()
            && times.iter().all(|time| time.is_finite())
            && self.moment.now.is_finite()
            && self.moment.dt.is_finite()
            && self.motions.iter().all(|(_, motion)| motion.is_finite());
        if known && sound {
            Ok(())
        } else {
            Err(Mismatch::Damaged)
        }
    }

    /// The step it is the state of.
    pub fn moment(&self) -> Moment {
        self.moment
    }

    /// How many events wait for their time.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }

    /// The events which wait in the queue, in the order they will run.
    pub fn queue(&self) -> impl Iterator<Item = QueuedRun> + '_ {
        self.queue.iter().map(|queued| QueuedRun {
            event: queued.event,
            time: queued.time,
            activator: queued.activator,
        })
    }

    /// How many memory cells have something else than the scenery gave them.
    pub fn changed_cells(&self) -> usize {
        self.cells.len()
    }
}
