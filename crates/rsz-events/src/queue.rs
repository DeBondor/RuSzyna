// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp (event_manager::AddToQuery, CheckQuery, InitEvents)
//! The queue of the events.

use std::sync::Arc;

use rsz_core::{EventId, VehicleId};

use crate::events::Events;
use crate::program::Program;
use crate::state::{Queued, Waiting};
use crate::world::{Note, World};

/// How many events run in one step at most. With a departure long past an event can set itself off for a time which is
/// past too, and the original never comes back from that.
const MOST_IN_STEP: u32 = 100_000;

impl Events {
    /// The events which run by themselves: those with `onstart` in their names and those with a negative delay.
    pub(crate) fn queue_first(&mut self) {
        let program = Arc::clone(&self.program);
        let ids = || (0..).map(EventId).zip(&program.events);
        // the first ones go into the queue as they are read, before the scenery is whole
        for (id, _) in ids().filter(|(_, event)| event.at_start) {
            self.enqueue(&program, id, None, 0.0, 0.0);
        }
        for (id, event) in ids().filter(|(_, event)| event.delay < 0.0) {
            if !event.passive && !event.ignored && !self.state.waiting.contains_key(&id) {
                self.enqueue(&program, id, None, 0.0, 0.0);
            }
        }
    }

    /// Sets an event off, for a vehicle or for nobody. Returns false for one drivers read ahead, and for one which waits
    /// in the queue already: it runs once, for whoever came first.
    pub fn launch(&mut self, world: &mut dyn World, event: EventId, by: Option<VehicleId>) -> bool {
        self.launch_later(world, event, by, 0.0)
    }

    /// The same with some more seconds of delay.
    pub fn launch_later(
        &mut self,
        world: &mut dyn World,
        id: EventId,
        by: Option<VehicleId>,
        more_delay: f64,
    ) -> bool {
        let program = Arc::clone(&self.program);
        let Some(event) = program.events.get(id.index()) else {
            if let Some(name) = program.name_of_absent(id) {
                self.tell_called(name, by, more_delay, None);
            }
            return false;
        };
        if event.passive {
            return false;
        }
        if let Some(waiting) = self.state.waiting.get_mut(&id) {
            let same_train = || matches!((by, waiting.by), (Some(a), Some(b)) if world.same_train(a, b));
            if waiting.by != by && !waiting.told && !same_train() {
                waiting.told = true;
                let first = waiting.by;
                world.note(Note::AlreadyQueued { event: id, by, first });
            }
            return false;
        }
        let mut chosen = Some(id);
        if event.is_instant() {
            if !event.ignored {
                self.run(world, id, by);
            }
            // the next one of the name goes into the queue
            chosen = event.next;
            while let Some(next) = chosen
                && (program.events[next.index()].passive || self.state.waiting.contains_key(&next))
            {
                chosen = program.events[next.index()].next;
            }
        }
        if let Some(id) = chosen
            && !program.events[id.index()].ignored
        {
            let departure = self.wait_for_departure(world, &program, id, by);
            let time = self.enqueue(&program, id, by, more_delay, departure);
            world.note(Note::Queued { event: id, by, time });
        }
        true
    }

    /// The seconds to add for an event which goes by the departure of the train.
    fn wait_for_departure(
        &self,
        world: &dyn World,
        program: &Program,
        id: EventId,
        by: Option<VehicleId>,
    ) -> f64 {
        let delay = program.events[id.index()].departure_delay;
        let driver = by.and_then(|vehicle| world.driver_in_charge(vehicle));
        let (Some(delay), Some(driver)) = (delay, driver) else {
            return 0.0;
        };
        let moment = &self.state.moment;
        // the seconds are taken for hundredths of a minute, more or less, as the original has them
        let minute = f64::from(moment.minute) + moment.second * 0.0167;
        world.seconds_until_departure(driver, moment.hour, minute) + delay
    }

    /// Puts an event into the queue behind those of the same time, and returns its time.
    fn enqueue(
        &mut self,
        program: &Program,
        id: EventId,
        by: Option<VehicleId>,
        more_delay: f64,
        departure: f64,
    ) -> f64 {
        let event = &program.events[id.index()];
        let mut time = more_delay + event.delay.abs() + self.state.moment.now;
        if event.random_delay > 0.0 {
            time += event.random_delay * self.state.rng.unit();
        }
        time += departure;
        // a time in the past is possible with a departure, one before the start of the simulation isn't
        time = if time.is_finite() { time.max(0.0) } else { f64::MAX };
        let place = self.state.queue.partition_point(|queued| queued.time <= time);
        self.state.queue.insert(
            place,
            Queued {
                event: id,
                time,
                activator: by,
            },
        );
        self.wait(id, by);
        time
    }

    fn wait(&mut self, id: EventId, by: Option<VehicleId>) {
        self.state.waiting.insert(id, Waiting { by, told: false });
    }

    /// Runs the events whose time has come.
    pub(crate) fn run_queue(&mut self, world: &mut dyn World) {
        let program = Arc::clone(&self.program);
        let mut ran = 0;
        while let Some(queued) = self.state.queue.front().copied()
            && queued.time < self.state.moment.now
        {
            if ran == MOST_IN_STEP {
                world.note(Note::TooManyEvents);
                return;
            }
            ran += 1;
            self.state.queue.pop_front();
            let event = &program.events[queued.event.index()];
            if let Some(next) = event.next {
                // the next one of the name has the turn now, at the same time and for the same vehicle. If it was in the
                // queue on its own the original ties the queue into a knot, and may go round it for ever; here it
                // leaves its other place
                if self.state.waiting.contains_key(&next) {
                    self.state.queue.retain(|other| other.event != next);
                }
                self.state.queue.push_front(Queued {
                    event: next,
                    ..queued
                });
                self.wait(next, queued.activator);
            }
            if event.ignored || event.passive {
                // it stays among those which wait, as in the original
                continue;
            }
            // from now on it can be set off again, by itself too
            self.state.waiting.remove(&queued.event);
            self.run(world, queued.event, queued.activator);
        }
    }

    /// The time an event in the queue runs at.
    pub fn queued_time(&self, event: EventId) -> Option<f64> {
        if !self.state.waiting.contains_key(&event) {
            return None;
        }
        let queued = self.state.queue.iter().find(|queued| queued.event == event);
        queued.map(|queued| queued.time)
    }
}
