// SPDX-License-Identifier: MPL-2.0
//! Train protection, independent of the vehicle that carries it: the vigilance device and the cab signal of SHP
//! ([`SecuritySystem`]), the radio-stop ([`RadioStop`]), the units which read the points along the track ([`Atp`]: SHP and
//! the ETCS), all of them together as a vehicle carries them ([`TrainProtection`]), and the speed in force for a train
//! ([`speed_in_force`]).
//!
//! Each system has its configuration, takes plain values each step and answers with what it asks of the vehicle and what its
//! lamps, buzzers and display show. Their state is serialisable. What the track tells (the content of a balise group, the
//! messages of the radio block centre) is worked out elsewhere and comes in as an [`etcs::EtcsMessage`].

mod atp;
mod config;
pub mod etcs;
mod radio_stop;
mod screen;
mod security;
mod speed_in_force;
mod train;

pub use atp::{Atp, AtpConfig, AtpDemand, AtpInputs, AtpSystem, CellContent, Telegram, TelegramContent};
pub use config::ConfigFault;
pub use radio_stop::RadioStop;
pub use screen::{ScreenValue, etcs_screen_values};
pub use security::{SecurityConfig, SecurityInputs, SecuritySystem, VigilanceLamp};
pub use speed_in_force::{Release, RestrictionKind, SpeedLimit, TrackRestriction, speed_in_force};
pub use train::{ProtectionConfig, ProtectionInputs, ProtectionOutputs, TrainProtection};
