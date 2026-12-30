// SPDX-License-Identifier: MPL-2.0
//! The European train control system on board (the EVC): what the track tells it ([`types`]), the track conditions
//! ([`conditions`]), the braking curves and the speed and distance monitoring ([`curves`]), and the unit itself
//! ([`EtcsOnboard`]), with what its driver machine interface shows ([`EtcsDisplay`]) and asks ([`DriverRequest`]).
//!
//! It follows UNISIG SUBSET-026 where the game needs it, simplified: a single train, the movement authority as one end
//! with its release speed, the gradients and the speeds of the track, the place of the train known exactly: no linking,
//! no confidence interval of the odometer.

pub mod conditions;
pub mod curves;
mod display;
mod onboard;
mod sounds;
pub mod types;

pub use conditions::{ConditionOrders, ConditionPhase, ConditionState, TrackConditions, TrainPlace};
pub use curves::{
    BrakeModel, BrakingCurve, Monitoring, Supervision, SupervisionInput, SupervisionStatus, Supervisor,
    Target, TargetKind, basic_deceleration, ebi_margin, gradient_at, gradient_deceleration, lowest_gradient,
    next_status, sbi_margin, values, warning_margin,
};
pub use display::{
    Acknowledgement, BrakeShown, BrakeTest, DriverRequest, EtcsDisplay, RadioState, StartStep, TextMessage,
};
pub use onboard::{EtcsConfig, EtcsOnboard};
pub use sounds::{EtcsCalls, EtcsSoundEvents, EtcsSounds};
pub use types::*;
