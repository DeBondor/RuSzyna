// SPDX-License-Identifier: MPL-2.0
//! The distributors: the valves which fill the brake cylinders as the pressure in the brake pipe falls.
//!
//! A vehicle holds an [`AnyDistributor`]. The models are a closed set, made once from the definition and then used only
//! through what `TBrake` declares, so they are structs of their own with the common [`Distributor`] trait, and an enum
//! over them which can be cloned, compared and serialised where a `Box<dyn Distributor>` can't.
//!
//! To add a model: its struct holds a [`DistributorBase`] and implements [`Distributor`], in a file below; then a line in
//! [`AnyDistributor`]. A class derived from another in the C++ holds that one as a field, and passes on to it what it
//! inherits.

/// The methods of [`Distributor`] a valve leaves to the one with a control reservoir it is made of.
macro_rules! inherits_est {
    ($inner:ident) => {
        fn base(&self) -> &DistributorBase {
            self.$inner.base()
        }

        fn base_mut(&mut self) -> &mut DistributorBase {
            self.$inner.base_mut()
        }

        fn control_pressure(&self) -> f64 {
            self.$inner.control_pressure()
        }

        fn has_control_reservoir(&self) -> bool {
            self.$inner.has_control_reservoir()
        }

        fn empty(&mut self) {
            self.$inner.empty();
        }
    };
}

/// The same for a valve made of the LSt, with what that one is told and takes from the main pipe.
macro_rules! inherits_lst {
    ($inner:ident) => {
        inherits_est!($inner);

        fn main_pipe_flow(&mut self, pressure: f64, dt: f64) -> f64 {
            self.$inner.main_pipe_flow(pressure, dt)
        }

        fn set_rapid_ratio(&mut self, ratio: f64) {
            self.$inner.set_rapid_ratio(ratio);
        }

        fn set_local_pressure(&mut self, pressure: f64) {
            self.$inner.set_local_pressure(pressure);
        }

        fn set_electrodynamic(&mut self, state: f64) {
            self.$inner.set_electrodynamic(state);
        }
    };
}

mod base;
mod charger;
pub mod cv1;
pub mod ep;
pub mod est;
pub mod ested;
pub mod ke;
pub mod lst;
pub mod nest3;
mod setup;
#[cfg(test)]
mod tests;
pub mod west;

pub use base::{
    Distributor, DistributorBase, DistributorConfig, DistributorInput, InitialState, PlainDistributor,
};
pub use setup::DistributorSetup;

use crate::kinds::DistributorKind;

valves! {
    /// The distributor of a vehicle, of any model. The methods of [`Distributor`] are called on it directly.
    AnyDistributor as Distributor {
        /// One which does nothing.
        Plain(PlainDistributor),
        /// The Westinghouse triple valve.
        West(west::West),
        /// The Oerlikon ESt3 and ESt4 with their relays.
        Nest3(nest3::Nest3),
        /// The Knorr KE.
        Ke(ke::Ke),
        /// The Oerlikon LSt of the locomotives.
        Lst(lst::Lst),
        /// The Oerlikon valve of the EP09.
        Ested(ested::Ested),
        /// The Oerlikon valve with the EP brake applied and released.
        Ep2(ep::Ep2),
        /// The Oerlikon valve with the proportional EP brake.
        Ep1(ep::Ep1),
        /// The DAKO CV1.
        Cv1(cv1::Cv1),
        /// The DAKO CV1-L-TR of the locomotives.
        Cv1LTr(cv1::Cv1LTr),
        /// The plain ESt, which no model of a .fiz makes, like the three after it.
        Est(est::Est),
        /// The older ESt3.
        Est3(est::Est3),
        /// The older ESt3 with the load relay.
        Est3Al2(est::Est3Al2),
        /// The older ESt4 with the rapid step.
        Est4R(est::Est4R),
    }
}

impl AnyDistributor {
    /// The distributor of a model, told all the definition says; it still needs its [`Distributor::init`]. A model the
    /// original has no valve for gets the one which does nothing.
    pub fn new(kind: DistributorKind, setup: &DistributorSetup) -> Self {
        use DistributorKind as Kind;
        let config = &setup.config;
        let mut valve = match kind {
            Kind::W | Kind::K => Self::West(west::West::new(config)),
            Kind::KE => Self::Ke(ke::Ke::new(config)),
            Kind::NESt3 | Kind::ESt3 | Kind::ESt3AL2 | Kind::ESt4 => {
                Self::Nest3(nest3::Nest3::new(config, setup.size, &setup.parameters))
            }
            Kind::LSt => Self::Lst(lst::Lst::new(config)),
            Kind::EStED => Self::Ested(ested::Ested::new(config)),
            Kind::EP2 => Self::Ep2(ep::Ep2::new(config)),
            Kind::EP1 => Self::Ep1(ep::Ep1::new(config)),
            Kind::CV1 => Self::Cv1(cv1::Cv1::new(config)),
            Kind::CV1_L_TR => Self::Cv1LTr(cv1::Cv1LTr::new(config)),
            _ => Self::Plain(PlainDistributor::new(config)),
        };
        setup.configure(kind, &mut *valve);
        valve
    }
}
