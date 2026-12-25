// SPDX-License-Identifier: MPL-2.0
//! Trains of two machines which run into each other. The vehicles tell of a [`Strike`] and do nothing of it by themselves; the session
//! decides it once for both ([`rsz_net::contact`]), and what it decides is done to the train here.

use rsz_net::contact::{Contact, Ends, Struck, Verdict};

use crate::sim::Simulation;

/// Tells of the hits of a frame. One the session takes for a hit is felt here at once, as this machine sees it.
pub(super) fn tell_strikes(simulation: &mut Simulation, time: f64, mut report: impl FnMut(Contact) -> bool) {
    for strike in std::mem::take(&mut simulation.rail.strikes) {
        let contact = Contact {
            ends: Ends {
                vehicle: strike.vehicle,
                end: strike.end,
                other: strike.other,
                other_end: strike.other_end,
            },
            time,
            closing: strike.closing,
            mass: strike.mass,
            other_mass: strike.other_mass,
            felt: strike.impulse,
        };
        if report(contact) {
            simulation.rail.vehicles.take_strike(&strike, strike.impulse);
        }
    }
}

/// How hard a hit was, for everybody \[N s\]: by the masses, the speed and the buffers of both, whoever moves them.
pub(super) fn verdict(simulation: &Simulation, contact: &Contact) -> f64 {
    let ends = contact.ends;
    let strike = simulation.vehicles().strike_between(
        (ends.vehicle, ends.end),
        (ends.other, ends.other_end),
        contact.closing,
    );
    strike.map_or_else(|| contact.plain_impulse(), |strike| strike.impulse)
}

/// Does to the train here what is left of the verdict.
pub(super) fn carry_out(simulation: &mut Simulation, verdict: &Verdict, struck: Struck) {
    let ends = if verdict.ends.vehicle == struck.vehicle {
        verdict.ends
    } else {
        verdict.ends.turned()
    };
    let vehicles = &mut simulation.rail.vehicles;
    let strike = vehicles.strike_between(
        (ends.vehicle, ends.end),
        (ends.other, ends.other_end),
        verdict.closing,
    );
    if let Some(strike) = strike {
        vehicles.take_strike(&strike, struck.left);
    }
}
