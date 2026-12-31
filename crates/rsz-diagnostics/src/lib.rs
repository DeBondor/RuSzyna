// SPDX-License-Identifier: MPL-2.0
//! Local diagnostic channel and scripted input for driving and inspecting a running simulator.
//!
//! The channel listens on `127.0.0.1` only, stays off unless opened explicitly, authenticates
//! connections with an optional token, enforces line-size and rate limits, and never blocks a
//! frame of the game. The game itself sits behind [`Subject`], so this crate has no dependency on
//! `rsz-app`.
#![warn(missing_docs)]

pub mod channel;
pub mod keys;
pub mod protocol;
pub mod script;
pub mod server;
pub mod subject;

pub use channel::{ChannelConfig, DiagnosticChannel};
pub use keys::parse_key;
pub use protocol::{
    CommandAction, CompareOp, Hold, Request, WaitCondition, WaitTarget, hold_of, parse_request,
};
pub use script::{InputScript, ScriptError, ScriptedInput};
pub use server::{
    DiagnosticRequest, DiagnosticServer, Limits, Responder, ServerConfig, ServerError, generate_token,
};
pub use subject::{
    FrameTimes, MouseButton, PassTime, ScreenshotOutcome, SimulationState, Subject, SubjectState,
    VehicleState, default_read_value,
};
