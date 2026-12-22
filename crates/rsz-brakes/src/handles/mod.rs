// SPDX-License-Identifier: MPL-2.0
//! The driver's valves of the train brake and of the independent brake.
//!
//! A vehicle holds two [`AnyHandle`]s, built the same way as [`crate::AnyDistributor`]: a struct for each model with the
//! common [`DriverHandle`] trait, and a line in the enum. The tables of the positions are in [`crate::positions`].
//!
//! Each step the vehicle tells the valve the cap of its reductor, the buttons and the pressures, and lets the flow it
//! gives out of the pipe:
//!
//! ```
//! use rsz_brakes::{AnyHandle, HandleInput, HandleKind, HandleParams, HandlePosition, Reservoir};
//!
//! let mut handle = AnyHandle::new(HandleKind::FV4a, &HandleParams::default());
//! let mut pipe = Reservoir::new(10.0);
//! handle.init(pipe.pressure());
//! let running = handle.position(HandlePosition::Running);
//! for _ in 0..3000 {
//!     let flow = handle.step(&HandleInput {
//!         position: running,
//!         pipe: pipe.pressure(),
//!         supply: 8.0,
//!         dt: 0.01,
//!         train_pipe: pipe.pressure(),
//!     });
//!     pipe.flow(-flow);
//!     pipe.act();
//! }
//! assert!((pipe.pressure() - 5.0).abs() < 0.01);
//! ```

mod base;
#[cfg(test)]
mod behaviour;
pub mod fd1;
pub mod fv4a;
pub mod fvel;
#[cfg(test)]
mod golden;
pub mod knorr;
pub mod m394;
pub mod mhz;
pub mod test_handle;

pub use base::{DriverHandle, HandleBase, HandleInput, HandleParams, HandleSound, PlainHandle};
pub use fd1::Fd1;
pub use fv4a::{Fv4a, Fv4aM};
pub use fvel::{FVE408, FVel6};
pub use knorr::{H14K1, H1405, KnorrD2, St113};
pub use m394::M394;
pub use mhz::{MhzEn57, MhzLayout, MhzTimed};
pub use test_handle::TestHandle;

use crate::kinds::HandleKind;

valves! {
    /// A driver's valve of any model. The methods of [`DriverHandle`] are called on it directly.
    AnyHandle as DriverHandle {
        /// One which does nothing.
        Plain(PlainHandle),
        /// The older FV4a, which no definition gives.
        Fv4a(Fv4a),
        /// The FV4a/M.
        Fv4aM(Fv4aM),
        /// The combined brake of the EN57.
        MhzEn57(MhzEn57),
        /// The combined brakes which work by the time.
        MhzTimed(MhzTimed),
        /// The Matrosov 394.
        M394(M394),
        /// The Knorr H14K1.
        H14K1(H14K1),
        /// The Knorr St113.
        St113(St113),
        /// The Knorr D2.
        KnorrD2(KnorrD2),
        /// The Oerlikon FVel6.
        FVel6(FVel6),
        /// The Oerlikon FVE408.
        FVE408(FVE408),
        /// The one for trying things out.
        Test(TestHandle),
        /// The FD1 of the independent brake.
        Fd1(Fd1),
        /// The Knorr H1405 of the independent brake.
        H1405(H1405),
    }
}

impl AnyHandle {
    /// The valve of the train brake a definition names, told its settings (`CreateBrakeHandles`). It still has to be told
    /// the pressure in the pipe, with [`DriverHandle::init`]. A model there is nothing of is a [`PlainHandle`].
    pub fn new(kind: HandleKind, params: &HandleParams) -> Self {
        let mut handle = match kind {
            HandleKind::FV4a => Fv4aM::default().into(),
            HandleKind::MHZ_EN57 | HandleKind::MHZ_K8P => MhzEn57::default().into(),
            HandleKind::MHZ_K5P => MhzTimed::new(MhzLayout::K5P).into(),
            HandleKind::MHZ_6P => MhzTimed::new(MhzLayout::SixPositions).into(),
            HandleKind::FVel6 => FVel6::default().into(),
            HandleKind::FVE408 => FVE408::default().into(),
            HandleKind::Test => TestHandle::default().into(),
            HandleKind::M394 => M394::default().into(),
            HandleKind::Knorr => H14K1::default().into(),
            HandleKind::St113 => St113::default().into(),
            HandleKind::D2 => KnorrD2::default().into(),
            _ => Self::Plain(PlainHandle::default()),
        };
        handle.set_params(params);
        handle
    }

    /// The valve of the independent brake a definition names, ready to work up to `max_pressure` bar in the cylinders.
    /// That of an electric multiple unit is faster. A model there is nothing of is a [`PlainHandle`].
    pub fn independent(kind: HandleKind, max_pressure: f64, multiple_unit: bool) -> Self {
        match kind {
            HandleKind::FD1 => {
                let mut handle = Fd1::default();
                handle.init(max_pressure);
                if multiple_unit {
                    handle.set_speed(Fd1::MULTIPLE_UNIT_SPEED);
                }
                handle.into()
            }
            HandleKind::Knorr => {
                let mut handle = H1405::default();
                handle.init(max_pressure);
                handle.into()
            }
            _ => Self::Plain(PlainHandle::default()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::HandlePosition;

    #[test]
    fn a_snapshot_is_the_value_itself() {
        let mut handle = AnyHandle::from(PlainHandle::default());
        handle.base_mut().timed = true;
        let before = handle.clone();
        let text = serde_json::to_string(&handle).expect("serialises");
        handle.init(5.0);
        assert_ne!(handle, before);
        assert_eq!(
            serde_json::from_str::<AnyHandle>(&text).expect("reads back"),
            before
        );
        assert_eq!(handle.position(HandlePosition::Emergency), 0.0);
    }
}
