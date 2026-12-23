// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicletypes.h (sound::)
//! What a step tells the rest of the program.
//!
//! The original sets bits of `SoundFlag()`, `Couplers[].sounds`, `AIFlag()` and `EventFlag()`, which the sounds, the
//! driver and the scenery poll once a frame and clear. Here each becomes one [`Event`] in the frame it happened in. As a
//! bit can be set only once, an event which is already waiting isn't added again.

use std::borrow::Cow;
use std::collections::BTreeSet;

use rsz_core::{End, VehicleId};
use rsz_dynamics::bufferstop::StopNotice;
use rsz_dynamics::derailment::{Outcome, Reason};
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};

use crate::types::WakeCause;

/// A sound of the vehicle itself (`sound::`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum VehicleSound {
    /// A relay or a contactor (`relay`).
    Relay,
    /// The motors switched to a parallel connection (`parallel`).
    Parallel,
    /// The field of the motors shunted (`shuntfield`).
    ShuntField,
    /// Air let out (`pneumatic`).
    Pneumatic,
    /// The doors permitted to open (`doorpermit`).
    DoorPermit,
}

/// A sound of an end of the vehicle (`Couplers[].sounds`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CouplerSound {
    /// The coupler stretches (`couplerstretch`).
    Stretch,
    /// The buffers hit each other (`bufferclash`).
    BufferClash,
    /// These couplings are joined (`attachcoupler`, `attachbrakehose` and the others).
    Attached(Couplings),
    /// These couplings are taken apart (`detach`, together with the kinds).
    Detached(Couplings),
    /// An adapter is put on the coupler (`attachadapter`).
    AdapterAttached,
    /// The adapter is taken off (`removeadapter`).
    AdapterRemoved,
}

/// How serious a message is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MessageKind {
    /// Something worth telling (`WriteLog`).
    Information,
    /// The driver did something wrong (`ErrorLog("Bad driving: ...")`).
    BadDriving,
    /// Something is wrong with the vehicle or the scenery (`ErrorLog`).
    Fault,
}

/// A text for the player or the log, as a key for the translation and what goes into it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    /// How serious it is.
    pub kind: MessageKind,
    /// The key of the text, such as `physics.collision.crushed`.
    pub key: Cow<'static, str>,
    /// The numbers which go into the text, in its order, each with the unit the text says.
    pub numbers: Vec<f64>,
    /// The vehicle the text also speaks of.
    pub other: Option<VehicleId>,
    /// What whoever gave the command said of it, as it came: why a vehicle derailed. No key, and mostly empty.
    pub why: String,
}

/// Something that happened to a vehicle in a step.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Event {
    /// A sound is to be started.
    Sound {
        /// Which one.
        sound: VehicleSound,
        /// Louder than usual (`sound::loud`).
        loud: bool,
    },
    /// A sound of an end is to be started.
    CouplerSound {
        /// Which end.
        end: End,
        /// Which one.
        sound: CouplerSound,
        /// Louder than usual.
        loud: bool,
    },
    /// The buffers of the end caught the ones of a neighbour, or the couplings changed: the driver counts the train again
    /// (`AIFlag() & sound::attachcoupler`).
    ConsistChanged {
        /// The end it happened at.
        end: End,
    },
    /// The coupler broke (`damage_coupler`).
    CouplerBroke {
        /// Which end.
        end: End,
    },
    /// An end crushed deeper (`physics.collisions new`).
    Crushed {
        /// Which end.
        end: End,
        /// How deep it is now \[m\].
        depth: f64,
        /// Who it hit, none for a buffer stop.
        other: Option<VehicleId>,
    },
    /// The vehicle left the rails.
    Derailed {
        /// Why.
        reason: Reason,
        /// Upright, on its side, or none for the model of the original.
        outcome: Outcome,
        /// How fast it went \[km/h\].
        speed: f64,
    },
    /// An end met a buffer stop: what the scenery is told.
    BufferStop {
        /// Which end.
        end: End,
        /// What happened.
        notice: StopNotice,
    },
    /// Something out of the ordinary: the line breaker opened by itself, a derailment (`RaiseEventFlag`).
    OutOfTheOrdinary,
    /// The load is of another kind now (`TakeLoadTypeChange`).
    LoadTypeChanged,
    /// The exchange of the load is over (`FinishLoadExchange`).
    LoadExchanged,
    /// The physics of the vehicle woke up.
    Woke(WakeCause),
    /// A text for the player or the log.
    Message(Message),
}

/// An event with the vehicle it happened to.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VehicleEvent {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// What happened.
    pub event: Event,
}

/// The events of a vehicle no one took yet. Not a part of its state: two vehicles are alike whatever waits here, and a
/// snapshot is taken between frames, after the events were given out.
///
/// At most [`Outbox::MOST_EVENTS`] of them wait. Who takes the events after every frame never comes near it; who doesn't take
/// them at all doesn't run out of memory.
#[derive(Clone, Debug, Default)]
pub struct Outbox {
    events: Vec<Event>,
    unported: BTreeSet<&'static str>,
}

impl PartialEq for Outbox {
    fn eq(&self, _: &Self) -> bool {
        true
    }
}

impl Outbox {
    /// How many events may wait. Those after them are lost.
    pub const MOST_EVENTS: usize = 256;

    /// Adds an event, unless the same one waits already.
    pub fn emit(&mut self, event: Event) {
        if self.events.len() < Self::MOST_EVENTS && !self.events.contains(&event) {
            self.events.push(event);
        }
    }

    /// Notes that a part of the original which isn't written yet was asked for.
    pub fn unported(&mut self, part: &'static str) {
        self.unported.insert(part);
    }

    /// What waits.
    pub fn events(&self) -> &[Event] {
        &self.events
    }

    /// Takes the events out.
    pub fn take_events(&mut self) -> Vec<Event> {
        std::mem::take(&mut self.events)
    }

    /// Takes the names of the parts out which were asked for and aren't written.
    pub fn take_unported(&mut self) -> BTreeSet<&'static str> {
        std::mem::take(&mut self.unported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_waits_once() {
        let mut outbox = Outbox::default();
        outbox.emit(Event::OutOfTheOrdinary);
        outbox.emit(Event::Sound {
            sound: VehicleSound::Relay,
            loud: false,
        });
        outbox.emit(Event::OutOfTheOrdinary);
        assert_eq!(outbox.events().len(), 2);
        assert_eq!(outbox.take_events()[0], Event::OutOfTheOrdinary);
        assert!(outbox.events().is_empty());
    }

    #[test]
    fn events_nobody_takes_dont_pile_up() {
        let mut outbox = Outbox::default();
        for depth in 0..2 * Outbox::MOST_EVENTS {
            outbox.emit(Event::Crushed {
                end: End::Front,
                depth: depth as f64,
                other: None,
            });
        }
        assert_eq!(outbox.events().len(), Outbox::MOST_EVENTS);
    }

    #[test]
    fn what_waits_is_no_part_of_the_state() {
        let mut outbox = Outbox::default();
        outbox.unported("body.cpp: something");
        assert_eq!(outbox, Outbox::default());
        assert_eq!(
            outbox.take_unported().into_iter().collect::<Vec<_>>(),
            ["body.cpp: something"]
        );
    }
}
