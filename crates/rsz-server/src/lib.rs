// SPDX-License-Identifier: MPL-2.0
//! The headless dedicated server for RuSzyna (`rsz-sim` + `rsz-net` without a window, sound, or
//! input devices).

pub mod command;
pub mod config;
pub mod control;
pub mod log;
pub mod metrics;
pub mod persistence;
pub mod schedule;
pub mod server;

pub use command::{AdminCommand, CommandReply};
pub use config::{Cli, DriverLeavePolicy, RestartMode, ServerConfig};
pub use control::{ControlClient, ControlServer};
pub use metrics::StepStats;
pub use server::{RunningServer, ServerError, ServerSummary, StartOptions, StopReason};
