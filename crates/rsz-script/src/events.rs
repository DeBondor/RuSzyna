// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/Event.cpp (lua_event, event_manager::insert, AddToQuery, CheckQuery), world/eventnames.h
//! The events the scripts of a scenery make, and their queue: the half of [`World`](crate::World) which has to do with them, for
//! whoever implements it over the events of the scenery.
//!
//! ```
//! use rsz_script::{Cause, HandlerId, NewEvent, ScriptEvents};
//!
//! // the scenery has 100 events of its own, numbered from 0
//! let mut events = ScriptEvents::new(100, 7);
//! let mut now = Vec::new();
//! let event = NewEvent { name: "dusk".into(), delay: 2.0, random_delay: 0.0, handler: HandlerId(1) };
//! let id = events.create(event, 0.0, &mut now).unwrap();
//! events.dispatch(id, None, 0.5, 10.0, &mut now);
//! assert!(now.is_empty() && events.due(12.5).is_none());
//! // in every step, and each goes to `SceneryScripts::call_handler`; where the step ends before there is none, `put_off`
//! assert_eq!(events.due(12.6).unwrap().by, Cause::Event(id));
//! ```

use std::collections::{HashMap, VecDeque};

use rsz_core::{EventId, Rng, VehicleId};
use serde::{Deserialize, Serialize};

use crate::world::{Cause, HandlerCall, NewEvent};

/// How many events run in one step at most: one can set itself off for a time which is past. The simulation stops them earlier when
/// they take long, see [`Limits::step`](crate::Limits).
const MOST_IN_STEP: u32 = 100_000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Made {
    event: NewEvent,
    /// The next one of the same name.
    next: Option<u32>,
    /// It leads others of its name, which run in its place.
    leads: bool,
    /// It waits in the queue.
    waits: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Queued {
    index: u32,
    time: f64,
    activator: Option<VehicleId>,
}

/// The state of the events of scripts, as it is written into a saved game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Saved {
    first: u32,
    made: Vec<Made>,
    queue: VecDeque<Queued>,
    ran: u32,
    rng: Rng,
}

/// The events made by scripts. They have the numbers after those of the scenery.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Saved", into = "Saved")]
pub struct ScriptEvents {
    first: u32,
    made: Vec<Made>,
    names: HashMap<String, u32>,
    /// Sorted by the time.
    queue: VecDeque<Queued>,
    /// How many ran since [`Self::due`] last had none.
    ran: u32,
    rng: Rng,
}

impl From<ScriptEvents> for Saved {
    fn from(events: ScriptEvents) -> Self {
        Self {
            first: events.first,
            made: events.made,
            queue: events.queue,
            ran: events.ran,
            rng: events.rng,
        }
    }
}

impl TryFrom<Saved> for ScriptEvents {
    type Error = &'static str;

    fn try_from(saved: Saved) -> Result<Self, Self::Error> {
        let is_there = |index: u32| (index as usize) < saved.made.len();
        // the next one of a name comes after it, so that no chain goes round
        let chained = (0..).zip(&saved.made);
        let sound = chained
            .into_iter()
            .all(|(index, made)| made.next.is_none_or(|next| next > index && is_there(next)))
            && saved
                .queue
                .iter()
                .all(|queued| is_there(queued.index) && !queued.time.is_nan())
            && saved
                .queue
                .iter()
                .zip(saved.queue.iter().skip(1))
                .all(|(one, other)| one.time <= other.time);
        if !sound {
            return Err("the events of the scripts don't fit together");
        }
        let mut names = HashMap::new();
        for (index, made) in (0..).zip(&saved.made) {
            names.entry(made.event.name.clone()).or_insert(index);
        }
        Ok(Self {
            first: saved.first,
            made: saved.made,
            names,
            queue: saved.queue,
            ran: saved.ran,
            rng: saved.rng,
        })
    }
}

/// Whether of events of this name only the first is kept, and the later ones are refused.
fn keeps_first_only(name: &str) -> bool {
    name.starts_with('#')
        || ["lineinfo:", "_warning", "_shp"]
            .iter()
            .any(|end| name.ends_with(end))
}

fn is_instant(event: &NewEvent) -> bool {
    event.delay == 0.0 && event.random_delay == 0.0
}

impl ScriptEvents {
    /// None yet. `first` is the number of the first one: that of the events the scenery has by itself. The random delays go by
    /// the seed.
    pub fn new(first: u32, seed: u64) -> Self {
        Self {
            first,
            made: Vec::new(),
            names: HashMap::new(),
            queue: VecDeque::new(),
            ran: 0,
            rng: Rng::named(seed, "events of scripts"),
        }
    }

    fn index(&self, event: EventId) -> Option<u32> {
        event
            .0
            .checked_sub(self.first)
            .filter(|index| (*index as usize) < self.made.len())
    }

    fn id(&self, index: u32) -> EventId {
        EventId(self.first + index)
    }

    /// Whether the event is one of a script.
    pub fn has(&self, event: EventId) -> bool {
        self.index(event).is_some()
    }

    /// The event of the name.
    pub fn find(&self, name: &str) -> Option<EventId> {
        self.names.get(name).map(|index| self.id(*index))
    }

    /// The name of an event.
    pub fn name(&self, event: EventId) -> Option<&str> {
        let made = self.made.get(self.index(event)? as usize)?;
        Some(made.event.name.as_str())
    }

    /// Seconds an event says itself, from its call to its run.
    pub fn delay(&self, event: EventId) -> Option<f64> {
        let made = self.made.get(self.index(event)? as usize)?;
        Some(made.event.delay)
    }

    /// Adds an event, for [`World::create_event`](crate::World::create_event). One whose name has `onstart` in it is called right
    /// away. Of a repeated name the first event is the one the name calls, and it doesn't run: the next one does. Of some names
    /// only the first is kept.
    pub fn create(&mut self, event: NewEvent, time: f64, now: &mut Vec<HandlerCall>) -> Option<EventId> {
        let index = u32::try_from(self.made.len()).ok()?;
        self.first.checked_add(index)?;
        let there = self.names.get(&event.name).copied();
        if there.is_some() && keeps_first_only(&event.name) {
            return None;
        }
        let starts = event.name.contains("onstart");
        self.names.entry(event.name.clone()).or_insert(index);
        self.made.push(Made {
            event,
            next: None,
            leads: false,
            waits: false,
        });
        if let Some(there) = there {
            let mut last = there as usize;
            while let Some(next) = self.made[last].next {
                last = next as usize;
            }
            self.made[last].next = Some(index);
            self.made[there as usize].leads = true;
        } else if starts {
            self.dispatch(self.id(index), None, 0.0, time, now);
        }
        Some(self.id(index))
    }

    /// The scenery is loaded: the events with a negative delay go into the queue.
    pub fn start(&mut self, time: f64, now: &mut Vec<HandlerCall>) {
        for index in 0..self.made.len() as u32 {
            if self.made[index as usize].event.delay < 0.0 {
                self.dispatch(self.id(index), None, 0.0, time, now);
            }
        }
    }

    /// Sets an event off, for [`World::dispatch_event`](crate::World::dispatch_event): `delay` seconds later than it says itself,
    /// or at once when it has no delay of its own. One which waits in the queue already stays as it is.
    pub fn dispatch(
        &mut self,
        event: EventId,
        activator: Option<VehicleId>,
        delay: f64,
        time: f64,
        now: &mut Vec<HandlerCall>,
    ) {
        let Some(mut index) = self.index(event) else {
            return;
        };
        if self.made[index as usize].waits {
            return;
        }
        if is_instant(&self.made[index as usize].event) {
            if !self.made[index as usize].leads {
                now.push(self.call(index, activator));
            }
            // the next one of the name goes into the queue
            loop {
                match self.made[index as usize].next {
                    None => return,
                    Some(next) => index = next,
                }
                if !self.made[index as usize].waits {
                    break;
                }
            }
        }
        let made = &mut self.made[index as usize];
        if made.leads {
            return;
        }
        made.waits = true;
        let mut at = delay + made.event.delay.abs() + time;
        if made.event.random_delay > 0.0 {
            at += made.event.random_delay * self.rng.unit();
        }
        let at = if at.is_nan() { time } else { at.max(0.0) };
        let place = self.queue.partition_point(|queued| queued.time <= at);
        self.queue.insert(
            place,
            Queued {
                index,
                time: at,
                activator,
            },
        );
    }

    fn call(&self, index: u32, activator: Option<VehicleId>) -> HandlerCall {
        HandlerCall {
            handler: self.made[index as usize].event.handler,
            by: Cause::Event(self.id(index)),
            activator,
        }
    }

    /// The next event whose time has come, out of the queue. To be asked in every step until there is none; what the functions set
    /// off meanwhile may come as well.
    pub fn due(&mut self, time: f64) -> Option<HandlerCall> {
        let Some(queued) = self.queue.front().copied().filter(|queued| queued.time < time) else {
            self.ran = 0;
            return None;
        };
        if self.ran >= MOST_IN_STEP {
            self.put_off(time);
            return None;
        }
        self.ran += 1;
        self.queue.pop_front();
        let made = &mut self.made[queued.index as usize];
        made.waits = false;
        // the next one of the name comes in its place
        if let Some(next) = made.next
            && !std::mem::replace(&mut self.made[next as usize].waits, true)
        {
            self.queue.push_front(Queued {
                index: next,
                ..queued
            });
        }
        Some(self.call(queued.index, queued.activator))
    }

    /// Ends the step though the time of more events has come, and tells how many those are. They come first in the next one, in
    /// their order and before whatever is set off from now on: an event which sets itself off for a time which is past would
    /// otherwise stand before them for ever.
    pub fn put_off(&mut self, time: f64) -> usize {
        self.ran = 0;
        let due = self.queue.partition_point(|queued| queued.time < time);
        // no event has an earlier time than 0, and one goes behind those of the same time
        for queued in self.queue.iter_mut().take(due) {
            queued.time = 0.0;
        }
        due
    }

    /// How many events wait in the queue.
    pub fn waiting(&self) -> usize {
        self.queue.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::HandlerId;

    fn event(name: &str, delay: f64, random_delay: f64, handler: u32) -> NewEvent {
        NewEvent {
            name: name.into(),
            delay,
            random_delay,
            handler: HandlerId(handler),
        }
    }

    fn handlers(calls: &[HandlerCall]) -> Vec<u32> {
        calls.iter().map(|call| call.handler.0).collect()
    }

    fn due(events: &mut ScriptEvents, time: f64) -> Vec<u32> {
        std::iter::from_fn(|| events.due(time))
            .map(|call| call.handler.0)
            .collect()
    }

    #[test]
    fn events_run_in_the_order_of_their_times() {
        let mut events = ScriptEvents::new(10, 1);
        let mut now = Vec::new();
        let late = events.create(event("late", 3.0, 0.0, 1), 0.0, &mut now).unwrap();
        let soon = events.create(event("soon", -1.0, 0.0, 2), 0.0, &mut now).unwrap();
        let other = events.create(event("other", 1.0, 0.0, 3), 0.0, &mut now).unwrap();
        assert_eq!((late, soon), (EventId(10), EventId(11)));
        assert_eq!(
            (events.find("soon"), events.name(soon)),
            (Some(soon), Some("soon"))
        );
        assert_eq!((events.find("x"), events.name(EventId(9))), (None, None));
        for id in [late, soon, other, late] {
            events.dispatch(id, Some(VehicleId(4)), 0.0, 5.0, &mut now);
        }
        assert!(now.is_empty());
        assert_eq!(events.waiting(), 3);
        // at its time an event doesn't run yet
        assert!(due(&mut events, 6.0).is_empty());
        assert_eq!(due(&mut events, 9.0), [2, 3, 1]);
        events.dispatch(late, None, -100.0, 5.0, &mut now);
        assert_eq!(due(&mut events, 0.1), [1]);
    }

    #[test]
    fn one_without_a_delay_runs_at_once_and_those_of_the_start_by_themselves() {
        let mut events = ScriptEvents::new(0, 1);
        let mut now = Vec::new();
        events.create(event("a_onstart_b", 0.0, 0.0, 1), 0.0, &mut now);
        assert_eq!(handlers(&now), [1]);
        events.create(event("onstart_late", 2.0, 0.0, 2), 0.0, &mut now);
        events.create(event("negative", -2.0, 0.0, 3), 0.0, &mut now);
        events.start(1.0, &mut now);
        assert_eq!((now.len(), events.waiting()), (1, 2));
        assert_eq!(due(&mut events, 10.0), [2, 3]);
    }

    #[test]
    fn a_random_delay_is_drawn_by_the_seed() {
        let draw = |seed| {
            let mut events = ScriptEvents::new(0, seed);
            let mut now = Vec::new();
            let id = events.create(event("x", 1.0, 10.0, 1), 0.0, &mut now).unwrap();
            events.dispatch(id, None, 0.0, 0.0, &mut now);
            events.queue[0].time
        };
        assert_eq!(draw(3), draw(3));
        assert_ne!(draw(3), draw(4));
        assert!((1.0..11.0).contains(&draw(3)));
    }

    #[test]
    fn of_a_repeated_name_the_first_leaves_the_running_to_the_others() {
        let mut events = ScriptEvents::new(0, 1);
        let mut now = Vec::new();
        for handler in 1..=3 {
            events
                .create(event("same", 0.0, 0.0, handler), 0.0, &mut now)
                .unwrap();
        }
        let first = events.find("same").unwrap();
        assert_eq!(first, EventId(0));
        events.dispatch(first, None, 0.0, 0.0, &mut now);
        assert!(now.is_empty());
        assert_eq!(due(&mut events, 1.0), [2, 3]);
        assert!(
            events
                .create(event("a_shp", 0.0, 0.0, 4), 0.0, &mut now)
                .is_some()
        );
        assert!(
            events
                .create(event("a_shp", 0.0, 0.0, 5), 0.0, &mut now)
                .is_none()
        );
    }

    #[test]
    fn an_event_which_sets_itself_off_does_not_hold_the_step() {
        let mut events = ScriptEvents::new(0, 1);
        let mut now = Vec::new();
        let id = events.create(event("x", 0.0, 1e-9, 1), 0.0, &mut now).unwrap();
        let mut ran = 0;
        events.dispatch(id, None, 0.0, 0.0, &mut now);
        while events.due(5.0).is_some() {
            ran += 1;
            events.dispatch(id, None, 0.0, 0.0, &mut now);
        }
        assert_eq!(ran, MOST_IN_STEP);
        assert!(events.due(5.0).is_some());
    }

    #[test]
    fn an_event_set_off_in_the_past_lets_the_others_come() {
        let mut now = Vec::new();
        // the step ends after so many events, or when there were too many
        for most in [3, usize::MAX] {
            let mut events = ScriptEvents::new(0, 1);
            let greedy = events
                .create(event("greedy", 1.0, 0.0, 1), 0.0, &mut now)
                .unwrap();
            for handler in 2..=4 {
                let name = handler.to_string();
                let other = events
                    .create(event(&name, 1.0, 0.0, handler), 0.0, &mut now)
                    .unwrap();
                events.dispatch(other, None, 0.0, 4.0, &mut now);
            }
            events.dispatch(greedy, None, -9.0, 5.0, &mut now);
            let mut ran = Vec::new();
            for step in 0..4 {
                let time = 10.0 + f64::from(step);
                let mut in_step = 0;
                while let Some(call) = events.due(time) {
                    in_step += 1;
                    ran.push(call.handler.0);
                    if call.by == Cause::Event(greedy) {
                        events.dispatch(greedy, None, -9.0, time, &mut now);
                    }
                    if in_step == most {
                        assert!(events.put_off(time) > 0);
                        break;
                    }
                }
            }
            let mut others = ran.clone();
            others.retain(|handler| *handler != 1);
            // each once, in the order of their times
            assert_eq!(others, [2, 3, 4], "{most}");
            assert!(ran.ends_with(&[1]) && now.is_empty());
            // still a queue which can be saved
            let saved = postcard::to_stdvec(&events).unwrap();
            assert_eq!(postcard::from_bytes::<ScriptEvents>(&saved).unwrap(), events);
        }
    }

    #[test]
    fn a_saved_state_goes_on_and_a_broken_one_is_refused() {
        let mut events = ScriptEvents::new(5, 1);
        let mut now = Vec::new();
        for handler in 1..=3 {
            let id = events
                .create(event("same", 1.0, 3.0, handler), 0.0, &mut now)
                .unwrap();
            events.dispatch(id, Some(VehicleId(1)), 0.0, 0.0, &mut now);
        }
        let saved = postcard::to_stdvec(&events).unwrap();
        let mut back: ScriptEvents = postcard::from_bytes(&saved).unwrap();
        assert_eq!(back, events);
        assert_eq!(due(&mut back, 9.0), due(&mut events, 9.0));
        let mut broken = Saved::from(events.clone());
        broken.made[0].next = Some(0);
        assert!(ScriptEvents::try_from(broken.clone()).is_err());
        broken.made[0].next = Some(77);
        assert!(ScriptEvents::try_from(broken).is_err());
    }
}
