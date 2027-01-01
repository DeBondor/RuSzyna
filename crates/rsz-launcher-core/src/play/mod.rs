// SPDX-License-Identifier: MPL-2.0
//! Starting a game: RuSzyna, or the original MaSzyna for those who still want it.

mod args;
mod child;
mod prepare;

pub use args::{ClockTime, GameArgs, PASSWORD_VARIABLE, Reach, Role, Weather, seed_of};
pub use child::{Ended, Running, start_classic, start_ruszyna};
pub use prepare::{
    Choice, ClassicStart, Host, Join, Password, Prepared, Session, Start, prepare, prepare_classic,
};

#[cfg(test)]
mod tests;
