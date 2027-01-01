// SPDX-License-Identifier: MPL-2.0
//! What of a vehicle is only heard and lies deep in its devices, as plain numbers: on the machine which moves it they are read from
//! the devices, on the others, where the devices stand still, they are what was told.

use rsz_brakes::{BrakeStatus, HandleSound};
use rsz_core::{ByEnd, End, VehicleId};
use rsz_physics::event::{CouplerSound, VehicleSound};
use rsz_physics::types::{BySide, Side};
use rsz_physics::{Event, VehicleEvent, VehicleState};
use rsz_protection::etcs::EtcsCalls;

use crate::world::VehicleWorld;

/// The sounds of the driver's valves which tell them one by one, in the order of [`Heard::valve`].
pub const VALVE_SOUNDS: [HandleSound; 5] = [
    HandleSound::Braking,
    HandleSound::Releasing,
    HandleSound::Emergency,
    HandleSound::Wave,
    HandleSound::Timed,
];

/// The sounds of a vehicle which are counted, in the order of their places in the number.
const RELAYS: [VehicleSound; 5] = [
    VehicleSound::Relay,
    VehicleSound::Parallel,
    VehicleSound::ShuntField,
    VehicleSound::Pneumatic,
    VehicleSound::BrakeAccelerator,
];
/// The same of an end. What is coupled and parted sounds with the change of the couplings, which every machine does by itself.
const COUPLERS: [CouplerSound; 4] = [
    CouplerSound::Stretch,
    CouplerSound::BufferClash,
    CouplerSound::AdapterAttached,
    CouplerSound::AdapterRemoved,
];
/// The place behind those in the number of an end, for the permit of the doors: the number of the vehicle has no room for one of each
/// side. That of the left ones is counted with the front end, that of the right ones with the rear end.
const PERMIT: usize = COUPLERS.len();
/// Bits a sound has in the number: four for how often it was begun, and one for how loud it was the last time.
const BITS: usize = 5;
/// The bits of the count.
const COUNT: i32 = 0b1111;
/// The bit of a loud one.
const LOUD: i32 = 0b1_0000;

/// Sounds which begin and end by themselves, each counted. A machine which sees a count go up plays the sound: a report which is
/// lost is made up for by the next one, and what came to nobody for a while isn't played later all at once.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(in crate::world) struct Tally {
    /// Of the vehicle.
    pub relays: i32,
    /// Of its ends, and of the permits of its doors ([`PERMIT`]).
    pub ends: ByEnd<i32>,
}

/// The side whose permit is counted with an end.
fn side_of(end: End) -> Side {
    match end {
        End::Front => Side::Left,
        End::Rear => Side::Right,
    }
}

/// Counts a sound at a place of a number.
fn count(number: &mut i32, at: usize, loud: bool) {
    let shift = at * BITS;
    let before = *number >> shift;
    let after = (before + 1) & COUNT | if loud { LOUD } else { 0 };
    *number = *number & !((COUNT | LOUD) << shift) | after << shift;
}

/// The places of a number whose count is another one, each with whether it was loud.
fn begun(before: i32, now: i32, places: usize) -> impl Iterator<Item = (usize, bool)> {
    (0..places).filter_map(move |at| {
        let [before, now] = [before, now].map(|number| number >> (at * BITS));
        (before & COUNT != now & COUNT).then_some((at, now & LOUD != 0))
    })
}

impl Tally {
    /// Counts what happened, if it is one of these sounds.
    pub fn count(&mut self, event: &Event) {
        match event {
            Event::Sound {
                sound: VehicleSound::DoorPermit(side),
                loud,
            } => {
                for end in End::BOTH.into_iter().filter(|end| side_of(*end) == *side) {
                    count(&mut self.ends[end], PERMIT, *loud);
                }
            }
            Event::Sound { sound, loud } => {
                if let Some(at) = RELAYS.iter().position(|own| own == sound) {
                    count(&mut self.relays, at, *loud);
                }
            }
            Event::CouplerSound { end, sound, loud } => {
                if let Some(at) = COUPLERS.iter().position(|own| own == sound) {
                    count(&mut self.ends[*end], at, *loud);
                }
            }
            _ => {}
        }
    }

    /// What was begun since another count.
    pub fn since(&self, before: &Self) -> Vec<Event> {
        let relays = begun(before.relays, self.relays, RELAYS.len()).map(|(at, loud)| Event::Sound {
            sound: RELAYS[at],
            loud,
        });
        let mut events: Vec<Event> = relays.collect();
        for end in End::BOTH {
            let of_end = begun(before.ends[end], self.ends[end], COUPLERS.len() + 1);
            events.extend(of_end.map(|(at, loud)| match COUPLERS.get(at) {
                Some(&sound) => Event::CouplerSound { end, sound, loud },
                None => Event::Sound {
                    sound: VehicleSound::DoorPermit(side_of(end)),
                    loud,
                },
            }));
        }
        events
    }
}

/// How the doors of a side move. They are said to close as soon as they are told to, and wait with their warning before they do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DoorMoves {
    /// They open.
    pub opening: bool,
    /// They close.
    pub closing: bool,
    /// Their step goes out.
    pub unfolding: bool,
    /// Their step goes in.
    pub folding: bool,
}

impl DoorMoves {
    pub(super) fn bits(self) -> i32 {
        [self.opening, self.closing, self.unfolding, self.folding]
            .into_iter()
            .rev()
            .fold(0, |bits, on| bits << 1 | i32::from(on))
    }

    pub(super) fn of_bits(bits: i32) -> Self {
        let has = |at: i32| bits >> at & 1 != 0;
        Self {
            opening: has(0),
            closing: has(1),
            unfolding: has(2),
            folding: has(3),
        }
    }
}

/// What calls the driver.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Calls {
    /// The buzzer of the vigilance device.
    pub vigilance: bool,
    /// That of the cab signal.
    pub cab_signal: bool,
    /// The radio-stop brakes the train.
    pub radio_stop: bool,
}

impl Calls {
    pub(super) fn bits(self) -> i32 {
        i32::from(self.vigilance) | i32::from(self.cab_signal) << 1 | i32::from(self.radio_stop) << 2
    }

    pub(super) fn of_bits(bits: i32) -> Self {
        Self {
            vigilance: bits & 1 != 0,
            cab_signal: bits & 2 != 0,
            radio_stop: bits & 4 != 0,
        }
    }
}

/// What is only heard of a vehicle.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Heard {
    /// Of induction motors: the share of the force, and the frequency of the inverters \[Hz\].
    pub induction: [f64; 2],
    /// The releaser is pulled.
    pub releaser: bool,
    /// The distributor holds the pressure in the cylinders.
    pub holds: bool,
    /// The pressure the independent valve gives \[bar\].
    pub independent: f64,
    /// The pressure the train brake asks the motors for \[bar\].
    pub electrodynamic: f64,
    /// The flows of the driver's valve, by [`VALVE_SOUNDS`].
    pub valve: [f64; 5],
    /// How the doors move.
    pub doors: BySide<DoorMoves>,
    /// What calls the driver.
    pub calls: Calls,
    /// What the ETCS sounds for.
    pub etcs: EtcsCalls,
}

impl Heard {
    /// From the devices of a vehicle which moves here.
    pub(in crate::world) fn of(state: &VehicleState) -> Self {
        let brakes = &state.air.brakes;
        let protection = &state.security.protection;
        let induction = state.traction.induction.as_ref();
        Self {
            induction: induction.map_or([0.0; 2], |motor| [motor.force_share, motor.switching_frequency]),
            releaser: brakes.distributor.base().releaser(),
            holds: brakes.distributor.base().status.contains(BrakeStatus::HOLD),
            independent: brakes.independent_handle.control_pressure(),
            electrodynamic: brakes.distributor.electrodynamic_pressure(),
            valve: VALVE_SOUNDS.map(|sound| brakes.handle.sound(sound)),
            doors: BySide(state.doors.sides.0.each_ref().map(|door| DoorMoves {
                opening: door.opening,
                closing: door.closing,
                unfolding: door.step_unfolding,
                folding: door.step_folding,
            })),
            calls: Calls {
                vigilance: protection.security.is_beeping(),
                cab_signal: protection.security.is_cab_signal_beeping(),
                radio_stop: protection.radio_stop_state().is_braking(),
            },
            etcs: protection.atp.etcs().map(EtcsCalls::of).unwrap_or_default(),
        }
    }
}

impl VehicleWorld {
    /// What is only heard of a vehicle, wherever it moves. None: there is no such vehicle.
    pub fn heard(&self, id: VehicleId) -> Option<Heard> {
        let (vehicle, body) = (self.vehicle(id)?, self.fleet().vehicle(id)?);
        let told = vehicle.state.replica.as_ref().map(|replica| replica.heard);
        Some(told.unwrap_or_else(|| Heard::of(&body.state)))
    }

    /// Counts the sounds which vehicles of this machine began, for the others.
    pub(in crate::world) fn count_sounds(&mut self, events: &[VehicleEvent]) {
        for event in events {
            if let Event::Sound { .. } | Event::CouplerSound { .. } = event.event
                && let Some(vehicle) = self.vehicle_mut(event.vehicle)
                && !vehicle.is_replica()
            {
                vehicle.tally.count(&event.event);
            }
        }
    }

    /// Takes over the counts of a vehicle another machine moves: what went up since is heard here too. The first ones say nothing,
    /// for they are older than what this machine knows of the vehicle.
    pub(super) fn hear_counts(&mut self, id: VehicleId, told: Tally) {
        let Some(vehicle) = self.vehicle_mut(id) else {
            return;
        };
        let Some(replica) = &mut vehicle.state.replica else {
            return;
        };
        let is_first = !std::mem::replace(&mut replica.is_counted, true);
        let before = std::mem::replace(&mut vehicle.tally, told);
        if !is_first && told != before {
            let events = told.since(&before).into_iter();
            self.report
                .events
                .extend(events.map(|event| VehicleEvent { vehicle: id, event }));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sound_is_told_by_its_count() {
        let mut told = Tally::default();
        let mut here = told;
        let relay = |loud| Event::Sound {
            sound: VehicleSound::Relay,
            loud,
        };
        let clash = Event::CouplerSound {
            end: End::Rear,
            sound: CouplerSound::BufferClash,
            loud: true,
        };
        told.count(&relay(false));
        told.count(&clash);
        assert_eq!(told.since(&here), [relay(false), clash.clone()]);
        assert_eq!(told.since(&told), []);
        here = told;
        // a report was lost between two of them: it is heard once
        told.count(&relay(false));
        told.count(&relay(true));
        assert_eq!(told.since(&here), [relay(true)]);
        // the count goes round without touching those beside it
        for _ in 0..13 {
            told.count(&relay(false));
        }
        assert_eq!(told.relays & COUNT, 0);
        here = told;
        let permit = |side| Event::Sound {
            sound: VehicleSound::DoorPermit(side),
            loud: false,
        };
        for side in Side::BOTH {
            told.count(&permit(side));
            assert_eq!(told.since(&here), [permit(side)], "of its own side only");
            here = told;
        }
        // the last one has room beside them, in the number as it is sent as well
        here = told;
        let gulp = Event::Sound {
            sound: VehicleSound::BrakeAccelerator,
            loud: true,
        };
        for _ in 0..15 {
            told.count(&gulp);
            assert_eq!(told.since(&here), std::slice::from_ref(&gulp));
        }
        assert!(told.relays > 1_048_575 && told.relays <= 1_073_741_823);
        // what is coupled sounds here by itself
        here = told;
        told.count(&Event::CouplerSound {
            end: End::Front,
            sound: CouplerSound::Attached(rsz_vehicle_def::fiz::Couplings::COUPLER),
            loud: false,
        });
        assert_eq!(told, here);
    }

    #[test]
    fn bits_come_back() {
        for bits in 0..16 {
            assert_eq!(DoorMoves::of_bits(bits).bits(), bits);
            assert_eq!(Calls::of_bits(bits & 7).bits(), bits & 7);
        }
    }
}
