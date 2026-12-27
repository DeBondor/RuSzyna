// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): audio/railsingingmodel.h, audio/railsinging.h
//! The singing of the rails: the hiss a listener by the track hears from the rail next to them well before a train
//! comes. The wheels rolling over the roughness of the rail set it vibrating, the bending waves run along the steel for
//! hundreds of metres, and the rail by the listener gives them off as sound. A welded rail carries it far; every joint
//! and every switch on the way takes a part of it. Near the train the singing is lost in the noise of its wheels.
//!
//! [`RailSinging`] is the effect as a whole, fed with the tracks and trains through [`Rails`].

mod effect;
mod model;
mod synth;

pub use effect::{
    Joint, NextTrack, RailLine, RailPoint, RailSinging, RailVehicle, Rails, Surroundings, TrainVehicle,
    listen,
};
pub use model::Tuning;
