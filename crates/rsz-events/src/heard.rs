// SPDX-License-Identifier: MPL-2.0
//! What the scripts of a scenery hear of its events.
//!
//! In the original an event a script makes is one among the others: a `multiple`, a launcher, a track or a section calls it by its name. Here
//! the scripts have theirs beside the program, which never changes. So where a scenery with scripts names an event it doesn't have, the
//! program keeps the name ([`Program::name_of_absent`]), and a call of it is told to the scripts.

use std::collections::BTreeSet;

use rsz_core::glam::DVec3;
use rsz_core::{EventId, InstanceId, VehicleId};
use rsz_scenery::Name;
use serde::{Deserialize, Serialize};

use crate::events::Events;
use crate::program::{Fault, Program};

/// So many wait for the scripts at most; they are taken in every step.
const MOST_HEARD: usize = 1 << 16;

/// Something the scripts are told.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Heard {
    /// An event was called which the scenery doesn't have: one of a script may have the name.
    Called {
        /// Its name.
        name: Name,
        /// The vehicle which called it.
        by: Option<VehicleId>,
        /// Seconds more than the event itself says.
        more_delay: f64,
        /// It is only meant if its own delay isn't longer.
        most_delay: Option<f64>,
    },
    /// An event of the scenery ran which somebody asked for ([`Events::hear_of`]).
    Ran {
        /// Which one.
        event: EventId,
        /// The vehicle which called it.
        by: Option<VehicleId>,
    },
    /// A player clicked a model.
    Clicked {
        /// Which one.
        model: InstanceId,
        /// With shift held.
        shift: bool,
    },
    /// A radio message: `radio_call1` is -1, `radio_call3` is -3.
    Radio {
        /// Which one.
        message: i32,
        /// Where it was sent from.
        from: DVec3,
    },
}

/// What was heard, and what to listen for.
#[derive(Clone, Debug, Default)]
pub(crate) struct Ear {
    watched: BTreeSet<EventId>,
    heard: Vec<Heard>,
}

impl Events {
    fn tell(&mut self, heard: Heard) {
        if self.program.scripted && self.ear.heard.len() < MOST_HEARD {
            self.ear.heard.push(heard);
        }
    }

    pub(crate) fn tell_called(
        &mut self,
        name: &str,
        by: Option<VehicleId>,
        more_delay: f64,
        most_delay: Option<f64>,
    ) {
        if self.program.scripted {
            self.tell(Heard::Called {
                name: name.into(),
                by,
                more_delay,
                most_delay,
            });
        }
    }

    pub(crate) fn tell_ran(&mut self, event: EventId, by: Option<VehicleId>) {
        if self.ear.watched.contains(&event) {
            self.tell(Heard::Ran { event, by });
        }
    }

    pub(crate) fn tell_clicked(&mut self, model: InstanceId, shift: bool) {
        self.tell(Heard::Clicked { model, shift });
    }

    pub(crate) fn tell_radio(&mut self, message: i32, from: DVec3) {
        self.tell(Heard::Radio { message, from });
    }

    /// From now on it is told whenever one of these events runs, and no others.
    pub fn hear_of(&mut self, events: impl IntoIterator<Item = EventId>) {
        self.ear.watched = events.into_iter().collect();
    }

    /// What was heard since this was asked last. Nothing in a scenery without scripts.
    pub fn take_heard(&mut self) -> Vec<Heard> {
        std::mem::take(&mut self.ear.heard)
    }

    /// The same, left where it is: for a state to be saved.
    pub fn heard(&self) -> &[Heard] {
        &self.ear.heard
    }
}

impl Program {
    /// Whether the scenery has scripts, which may make the events it names and doesn't have.
    pub fn is_scripted(&self) -> bool {
        self.scripted
    }

    /// The event of a name, or the number kept for one which only a script can have. For who sets events off by their numbers: the tracks
    /// and the sections.
    pub fn event_to_call(&self, name: &str) -> Option<EventId> {
        self.event(name).or_else(|| self.absent_names.get(name).copied())
    }

    /// The name of an event the scenery calls and doesn't have.
    pub fn name_of_absent(&self, event: EventId) -> Option<&Name> {
        self.absent.get(event.index().checked_sub(self.events.len())?)
    }

    /// The first number no event has, nor a name of one which isn't there.
    pub fn first_free_event(&self) -> u32 {
        (self.events.len() + self.absent.len()) as u32
    }

    /// The events which the scenery names outright and which aren't there, with the fault each is unless a script makes it.
    pub fn wanted_of_scripts(&self) -> impl Iterator<Item = (&Name, &Fault)> {
        self.wanted.iter().map(|(name, fault)| (name, fault))
    }

    pub(crate) fn add_absent(&mut self, name: &str, events: usize) -> EventId {
        if let Some(there) = self.absent_names.get(name) {
            return *there;
        }
        let id = EventId((events + self.absent.len()) as u32);
        let name = Name::from(name);
        self.absent.push(name.clone());
        self.absent_names.insert(name, id);
        id
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rsz_core::TrackId;

    use super::*;
    use crate::program::Passage;
    use crate::testing::{Yard, start, step_to};

    const TRACK: &str = "node -1 0 tor1 track normal 100 1.435 0.25 25 20 0 flat vis none 4 none 0.2 0.5 1.1 \
         0 0 0 0 0 0 0 0 0 0 0 0 100 0 0 event1 own endtrack ";

    fn called(events: &mut Events) -> Vec<(String, Option<VehicleId>, f64)> {
        let heard = events.take_heard().into_iter();
        heard
            .filter_map(|heard| match heard {
                Heard::Called {
                    name, by, more_delay, ..
                } => Some((name.to_string(), by, more_delay)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn a_call_of_an_event_which_only_a_script_can_have_is_told() {
        let scenery = format!(
            "{TRACK} isolated it1 tor1 endisolated
             node -1 0 here eventlauncher 0 0 0 50 none -10000 by_launcher end
             event both multiple 0 none by_multiple endevent
             lua any.lua"
        );
        let (mut events, mut world) = (start(&scenery), Yard::default());
        let program = Arc::clone(events.program());
        // nothing of it is a fault: the scripts have to say
        assert!(program.faults().is_empty(), "{:?}", program.faults());
        let wanted: Vec<_> = program.wanted_of_scripts().map(|(name, _)| &**name).collect();
        assert_eq!(wanted, ["own", "by_multiple", "by_launcher"]);
        assert_eq!(program.event("own"), None);
        let own = program.event_to_call("own").expect("its name is kept");
        assert_eq!(program.event_name(own).map(|name| &**name), Some("own"));

        let car = Some(VehicleId(3));
        events.launch_later(&mut world, own, car, 2.0);
        events.launch_named(&mut world, "both", car);
        events.launch_named(&mut world, "tor1:bufferstop", car);
        step_to(&mut events, &mut world, 0.2);
        let expected = [("own", 2.0), ("tor1:bufferstop", 0.0), ("by_multiple", 0.0)];
        assert_eq!(
            called(&mut events),
            expected.map(|(name, delay)| (name.to_owned(), car, delay))
        );
        assert!(called(&mut events).is_empty());

        // by the names the original looks for
        let track = TrackId(0);
        events.launch_of_track(&mut world, track, Passage::ByStart, true, VehicleId(1), None);
        let by = Some(VehicleId(1));
        let expected = ["own", "tor1:event1"].map(|name| (name.to_owned(), by, 0.0));
        assert_eq!(called(&mut events), expected);
        for name in ["it1:busy", "it1:free", "it1:inc", "it1:dec", "tor1:eventall0"] {
            assert!(program.event_to_call(name).is_some(), "{name}");
        }
        assert_eq!(program.event_to_call("tor1:forced+"), None, "it is no switch");
    }

    #[test]
    fn a_scenery_without_scripts_is_as_before() {
        let (mut events, mut world) = (start(TRACK), Yard::default());
        assert_eq!(events.program().faults().len(), 1);
        assert_eq!(events.program().event_to_call("own"), None);
        assert_eq!(
            events.program().first_free_event() as usize,
            events.program().event_count()
        );
        events.launch_named(&mut world, "own", None);
        assert!(events.heard().is_empty());
    }

    #[test]
    fn who_asks_for_an_event_hears_when_it_runs() {
        let scenery = "node -1 0 log memcell 0 0 0 - 0 0 none endmemcell lua any.lua
            event a updatevalues 0.5 log a * * endevent event b updatevalues 0 log b * * endevent";
        let (mut events, mut world) = (start(scenery), Yard::default());
        let a = events.program().event("a").expect("it is there");
        events.hear_of([a]);
        for name in ["a", "b"] {
            events.launch_named(&mut world, name, Some(VehicleId(2)));
        }
        step_to(&mut events, &mut world, 0.3);
        assert!(events.take_heard().is_empty());
        step_to(&mut events, &mut world, 1.0);
        let by = Some(VehicleId(2));
        assert_eq!(events.take_heard(), [Heard::Ran { event: a, by }]);
    }
}
