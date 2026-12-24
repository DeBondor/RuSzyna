// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): physics/vehicle.h (TCoupling, power_coupling)
//! The couplers and the buffers of the ends: what they keep from step to step.

use rsz_core::{End, VehicleId};
use rsz_dynamics::collision::ContactEnergy;
use rsz_dynamics::coupler::{CouplerType, EndParameters, PairState};
use rsz_vehicle_def::fiz::Couplings;
use serde::{Deserialize, Serialize};

use crate::types::state_macro::state;

/// Who a coupler is joined with (`Connected`, `ConnectedNr`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Coupled {
    /// The vehicle.
    pub vehicle: VehicleId,
    /// The end of it.
    pub end: End,
}

/// Which of the power lines of the train.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PowerLine {
    /// The high voltage (`power_high`).
    High,
    /// 110 V (`power_110v`).
    V110,
    /// 24 V (`power_24v`).
    V24,
}

impl PowerLine {
    /// All of them, in their order.
    pub const ALL: [Self; 3] = [Self::High, Self::V110, Self::V24];

    /// The line a coupling carries, if it carries one.
    pub fn of(coupling: Couplings) -> Option<Self> {
        match coupling {
            Couplings::HIGH_VOLTAGE => Some(Self::High),
            Couplings::POWER_110V => Some(Self::V110),
            Couplings::POWER_24V => Some(Self::V24),
            _ => None,
        }
    }

    /// The coupling which carries the line.
    pub fn coupling(self) -> Couplings {
        match self {
            Self::High => Couplings::HIGH_VOLTAGE,
            Self::V110 => Couplings::POWER_110V,
            Self::V24 => Couplings::POWER_24V,
        }
    }
}

/// A power line at an end of the vehicle (`power_coupling`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerCoupling {
    /// The current through it \[A\].
    pub current: f64,
    /// The voltage on it \[V\].
    pub voltage: f64,
    /// The power comes from a source of this vehicle.
    pub local: bool,
    /// The coupling with the next vehicle carries it.
    pub live: bool,
}

/// The three power lines at an end.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PowerCouplings {
    /// The high voltage.
    pub high: PowerCoupling,
    /// 110 V.
    pub v110: PowerCoupling,
    /// 24 V.
    pub v24: PowerCoupling,
}

impl PowerCouplings {
    /// One of the lines.
    pub fn line(&self, line: PowerLine) -> &PowerCoupling {
        match line {
            PowerLine::High => &self.high,
            PowerLine::V110 => &self.v110,
            PowerLine::V24 => &self.v24,
        }
    }

    /// One of the lines, to change it.
    pub fn line_mut(&mut self, line: PowerLine) -> &mut PowerCoupling {
        match line {
            PowerLine::High => &mut self.high,
            PowerLine::V110 => &mut self.v110,
            PowerLine::V24 => &mut self.v24,
        }
    }
}

/// An adapter put on a coupler (`adapter_*`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Adapter {
    /// The kind of coupler it makes of it (`adapter_type`).
    pub kind: CouplerType,
    /// How much longer it makes the vehicle at that end \[m\] (`adapter_length`).
    pub length: f64,
    /// Its height over the rail \[m\] (`adapter_height`).
    pub height: f64,
}

state! {
    /// The coupler and the buffers of an end, and what they do with those of the vehicle they meet (`TCoupling`).
    pub struct CouplerState {
        /// Who it is joined with, or only stands against: with [`Self::couplings`] of none the vehicles just see each other.
        pub coupled: Option<Coupled>,
        /// What joins them (`CouplingFlag`).
        pub couplings: Couplings = Couplings(0),
        /// It may couple by itself on touching (`AutomaticCouplingAllowed`).
        pub automatic_allowed: bool = true,
        /// The force of the coupling \[N\], pulling the vehicle towards its front if above 0 (`CForce`). Of a coupling two
        /// vehicles share, both have the force the one stepped last reckoned.
        pub force: f64,
        /// How far the draw gear is pulled out, or the buffers pressed in if under 0 \[m\] (`Dist`).
        pub deflection: f64,
        /// The vehicles collide in this step (`CheckCollision`).
        pub collides: bool,
        /// How long the coupler has been pulled over its strength \[s\] (`stretch_duration`).
        pub stretch_duration: f32,
        /// It broke, until repaired (`broken`).
        pub broken: bool,
        /// The adapter on it.
        pub adapter: Option<Adapter>,
        /// The power lines (`power_high`, `power_110v`, `power_24v`).
        pub power: PowerCouplings,
        /// The end for the physical model, made from the definition and the name of the vehicle (`physics`).
        pub parameters: EndParameters,
        /// The state of the physical model of the pair, which the other vehicle keeps alike (`physics_state`).
        pub pair: PairState,
        /// How deep the end is crushed for good \[m\] (`crush`).
        pub crush: f64,
        /// How fast the buffers closed in at the start of the step \[m/s\] (`closing`).
        pub closing: f64,
        /// One of the two vehicles has seen to the hit of this step already (`hit_handled`).
        pub hit_handled: bool,
        /// The peak force of the hit \[N\] (`hit_force`).
        pub hit_force: f64,
        /// How long it acted \[s\] (`hit_duration`).
        pub hit_duration: f64,
        /// How long since a hit crushed the pair \[s\], infinite without one (`since_crush`).
        pub since_crush: f64 = f64::INFINITY,
        /// The crush of this hit was told of already with `physics.collisions monitor` (`crush_monitored`).
        pub crush_monitored: bool,
        /// The energy the contact brought to the buffers (`contact`).
        pub contact: ContactEnergy,
        /// It was told already that the vehicle there is inside this one (`inside_reported`).
        pub inside_reported: bool,
        /// The vehicle there, once seen no deeper in than a hit can bring it: the two ran into each other. None for one put
        /// down inside (`met`).
        pub met: Option<VehicleId>,
    }
}
