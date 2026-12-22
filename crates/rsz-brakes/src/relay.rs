// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/oerlikonest.cpp, physics/oerlikonest.h
//! The relays of the Oerlikon ESt distributors: three of them in a row between the main valve and the brake cylinders,
//! each driving the next one.

use crate::flow::{d2a, max, pf, pfva, pfvd};
use crate::reservoir::{BrakeCylinder, Reservoir};
use serde::{Deserialize, Serialize};

/// What a relay does. The original also has `TPrzekZalamany`, which no distributor is made with.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum RelayKind {
    /// No relay but a pipe (`TRura`).
    Pipe,
    /// A pipe which lets the air of the next relay out while the wheels slip (`TPrzeciwposlizg`).
    AntiSlip {
        /// The wheels slip.
        slipping: bool,
    },
    /// The two steps of the rapid brake (`TRapid`).
    Rapid(RapidRelay),
    /// A steady ratio, of the load weighing AL2 (`TPrzekCiagly`).
    Continuous {
        /// The share of its own pressure it gives.
        ratio: f64,
    },
    /// A double check valve: its own pressure or the independent brake's, the higher one (`TPrzek_PZZ`).
    DoubleCheck {
        /// The pressure of the independent brake, bar.
        local_pressure: f64,
    },
    /// A pipe which holds the brake back while the electrodynamic one works (`TPrzekED`).
    ElectroDynamic {
        /// The most pressure let through, bar.
        max_pressure: f64,
    },
}

/// The two-step relay of the rapid brake.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RapidRelay {
    /// The high step is on.
    pub rapid: bool,
    /// How many times lower the low step is.
    pub ratio: f64,
    filling: f64,
    emptying: f64,
}

impl RapidRelay {
    /// A relay at the low step, `ratio` times under the high one, for cylinders of `size` inches; 0 for the usual one.
    pub fn new(ratio: f64, size: f64) -> Self {
        let nozzle = if size > 0.1 { d2a(size * 0.4) } else { d2a(5.0) };
        Self {
            rapid: false,
            ratio,
            filling: nozzle,
            emptying: nozzle,
        }
    }
}

/// A relay and the air of its chamber.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Relay {
    /// What it does.
    pub kind: RelayKind,
    /// Its chamber. A pipe passes what flows in on, and shows the pressure behind it instead of this one.
    pub air: Reservoir,
}

impl Relay {
    /// A relay with a chamber of `capacity` litres filled to `pressure`.
    pub fn new(kind: RelayKind, capacity: f64, pressure: f64) -> Self {
        let mut air = Reservoir::new(capacity);
        air.fill(pressure);
        Self { kind, air }
    }

    fn is_pipe(&self) -> bool {
        matches!(
            self.kind,
            RelayKind::Pipe | RelayKind::AntiSlip { .. } | RelayKind::ElectroDynamic { .. }
        )
    }
}

/// The three relays in a row (`Przekladniki[1..3]`), the first by the main valve, the last by the cylinders.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct RelayChain(pub [Relay; 3]);

impl RelayChain {
    /// The pressure the main valve goes by (`Przekladniki[1]->P()`).
    pub fn pressure(&self, cylinder: &BrakeCylinder) -> f64 {
        Self::pressure_of(&self.0, cylinder)
    }

    /// The pressure at the first of the relays, or in the cylinders when there is none left.
    fn pressure_of(relays: &[Relay], cylinder: &BrakeCylinder) -> f64 {
        match relays.iter().find(|relay| !relay.is_pipe()) {
            Some(relay) => relay.air.pressure(),
            None => cylinder.pressure(),
        }
    }

    /// Lets air of the main valve into the first relay.
    pub fn flow(&mut self, volume: f64) {
        self.0[0].air.flow(volume);
    }

    /// The flows of a step of `dt` seconds through all three, from the first (`Update`). They wait in the reservoirs for
    /// their `act`, but a pipe passes on in the same step what it was given.
    pub fn update(&mut self, dt: f64, auxiliary: &mut Reservoir, cylinder: &mut BrakeCylinder) {
        let mut rest = &mut self.0[..];
        while let Some((relay, behind)) = rest.split_first_mut() {
            let next = Self::pressure_of(behind, cylinder);
            let own = if relay.is_pipe() {
                next
            } else {
                relay.air.pressure()
            };
            let supply = auxiliary.pressure();
            // the valve of a relay: the next one filled from the auxiliary reservoir, or let out, to a pressure
            let follow = |target: f64, filling: f64, emptying: f64| {
                if next > target {
                    -pfvd(next, 0.0, emptying, target) * dt
                } else if next < target {
                    pfva(supply, next, filling, target) * dt
                } else {
                    0.0
                }
            };
            let flow = match relay.kind {
                RelayKind::Pipe | RelayKind::AntiSlip { slipping: false } => relay.air.take_pending(),
                RelayKind::AntiSlip { slipping: true } => {
                    auxiliary.flow(relay.air.take_pending());
                    pf(next, 0.0, d2a(10.0)) * dt
                }
                RelayKind::ElectroDynamic { max_pressure } => {
                    let pending = relay.air.take_pending();
                    if next > max_pressure {
                        auxiliary.flow(pending);
                        // the original lets this in where it means to let it out. It does it only at a speed under
                        // -15 km/h, and the speed it is given has no sign
                        pfvd(next, 0.0, d2a(10.0) * dt, max_pressure)
                    } else {
                        pending
                    }
                }
                RelayKind::Rapid(RapidRelay {
                    rapid,
                    ratio,
                    filling,
                    emptying,
                }) => {
                    let actual = if rapid { ratio } else { 1.0 };
                    let target = own * actual / ratio;
                    // compared before the division, as in the original
                    let flow = if next * ratio > own * actual {
                        -pfvd(next, 0.0, emptying, target) * dt
                    } else if next * ratio < own * actual {
                        pfva(supply, next, filling, target) * dt
                    } else {
                        0.0
                    };
                    draw(auxiliary, flow)
                }
                RelayKind::Continuous { ratio } => draw(auxiliary, follow(own * ratio, d2a(8.0), d2a(8.0))),
                RelayKind::DoubleCheck { local_pressure } => {
                    draw(auxiliary, follow(max(local_pressure, own), d2a(8.0), d2a(8.0)))
                }
            };
            match behind.first_mut() {
                Some(relay) => relay.air.flow(flow),
                None => cylinder.flow(flow),
            }
            rest = behind;
        }
    }

    /// Takes over the flows of the step in the chambers of the relays.
    pub fn act(&mut self) {
        for relay in &mut self.0 {
            relay.air.act();
        }
    }
}

/// Takes what fills the next relay from the auxiliary reservoir, and gives the flow back.
fn draw(auxiliary: &mut Reservoir, flow: f64) -> f64 {
    if flow > 0.0 {
        auxiliary.flow(-flow);
    }
    flow
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(kinds: [RelayKind; 3]) -> RelayChain {
        let mut capacity = 0.0;
        RelayChain(kinds.map(|kind| {
            capacity += 1.0;
            Relay::new(kind, capacity, 0.0)
        }))
    }

    /// The same course the C++ was run through: air let in for 1 s, held, and let out from 2.5 s on. Gives the pressures
    /// of the relays, the cylinders and the auxiliary reservoir after the steps asked for.
    fn run(mut relays: RelayChain, during: impl Fn(&mut RelayChain, usize)) -> Vec<[f64; 5]> {
        let mut auxiliary = Reservoir::new(100.0);
        auxiliary.fill(5.0);
        let mut cylinder = BrakeCylinder::new(4.54);
        let mut course = Vec::new();
        for step in 0..400 {
            during(&mut relays, step);
            if step < 100 {
                relays.flow(0.02);
            } else if step >= 250 {
                relays.flow(-0.01);
            }
            relays.update(0.01, &mut auxiliary, &mut cylinder);
            cylinder.act();
            auxiliary.act();
            relays.act();
            if [50, 120, 200, 399].contains(&step) {
                let at = |from: usize| RelayChain::pressure_of(&relays.0[from..], &cylinder);
                course.push([at(0), at(1), at(2), cylinder.pressure(), auxiliary.pressure()]);
            }
        }
        course
    }

    #[test]
    #[allow(clippy::excessive_precision)]
    fn rapid_load_and_anti_slip_as_the_original() {
        let relays = chain([
            RelayKind::Rapid(RapidRelay::new(2.0, 16.0)),
            RelayKind::Continuous { ratio: 0.6 },
            RelayKind::AntiSlip { slipping: false },
        ]);
        let course = run(relays, |relays, step| {
            if let RelayKind::Rapid(relay) = &mut relays.0[0].kind {
                relay.rapid = step >= 60;
            }
            relays.0[2].kind = RelayKind::AntiSlip {
                slipping: (150..180).contains(&step),
            };
        });
        let original = [
            [
                1.0200000000000005,
                0.50466532034096701,
                0.29818809673602731,
                0.29818809673602731,
                4.9308447438956602,
            ],
            [
                2.0000000000000013,
                2.0000000000000013,
                1.2000000338747401,
                1.2000000338747401,
                4.8569958836493132,
            ],
            [
                2.0000000000000013,
                2.0000000000000013,
                1.2000067949732189,
                1.2000067949732189,
                4.8030426050173611,
            ],
            [
                0.5,
                0.52142979706637593,
                0.3354773970769962,
                0.3354773970769962,
                4.8030426050173611,
            ],
        ];
        assert_eq!(course, original);
    }

    #[test]
    #[allow(clippy::excessive_precision)]
    fn double_check_and_electrodynamic_as_the_original() {
        let relays = chain([
            RelayKind::Pipe,
            RelayKind::DoubleCheck { local_pressure: 0.0 },
            RelayKind::ElectroDynamic { max_pressure: 0.0 },
        ]);
        let course = run(relays, |relays, step| {
            relays.0[1].kind = RelayKind::DoubleCheck {
                local_pressure: if step < 50 { 0.4 } else { 1.7 },
            };
            relays.0[2].kind = RelayKind::ElectroDynamic {
                max_pressure: if step < 300 { 11.4 } else { 0.0 },
            };
        });
        let original = [
            [
                0.51000000000000023,
                0.51000000000000023,
                0.62163146651919887,
                0.62163146651919887,
                4.925073576585592,
            ],
            [
                1.0000000000000007,
                1.0000000000000007,
                1.7000000000000002,
                1.7000000000000002,
                4.8754998128914373,
            ],
            [
                1.0000000000000007,
                1.0000000000000007,
                1.7000000000000002,
                1.7000000000000002,
                4.8754998128914373,
            ],
            [
                0.25,
                0.25,
                76.051274266707296,
                76.051274266707296,
                2.7180435415879241,
            ],
        ];
        assert_eq!(course, original);
    }

    #[test]
    fn pipes_alone_show_the_cylinders() {
        let mut relays = chain([RelayKind::Pipe; 3]);
        let mut auxiliary = Reservoir::new(100.0);
        let mut cylinder = BrakeCylinder::new(2.0);
        relays.flow(6.0);
        relays.update(0.01, &mut auxiliary, &mut cylinder);
        cylinder.act();
        relays.act();
        assert_eq!((relays.pressure(&cylinder), auxiliary.pending()), (2.0, 0.0)); // 6 l in 2 l, less the stroke
        assert_eq!(relays.0.map(|relay| relay.air.volume()), [0.0; 3]);
    }

    #[test]
    fn nozzles_of_the_rapid_relay() {
        assert_eq!(RapidRelay::new(2.0, 0.0).filling, d2a(5.0));
        assert_eq!(RapidRelay::new(2.0, 18.0).emptying, d2a(18.0 * 0.4));
    }
}
