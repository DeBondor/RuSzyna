// SPDX-License-Identifier: MPL-2.0
//! The computer driver: what lies ahead of a train, its orders, its timetable, and driving it.
//!
//! [`Drivers`] has all drivers of a simulation, each in his vehicle. In every frame each has his turn right after
//! [`rsz_vehicle::world::VehicleWorld::prepare`] of his vehicle: [`Drivers::update`]. What he sees and acts on is in
//! [`Around`]; the controls he moves are commands of `rsz-physics`, and what he has to say goes out as [`Telling`]s.
//!
//! A person has a [`Driver`] too. He looks ahead like the others, knows the timetable and says what is to be done
//! ([`Driver::hints`]), and what the computer would do ([`Driver::reference`]).
//!
//! Where the original has one class with 200 variables, a [`Driver`] is made of the groups of [`state`], and its methods are in
//! the modules by what they are for:
//!
//! - [`reactions`], [`coupling`]: the commands of the scenery and the orders, one after another;
//! - [`table`]: the speed table, from the tracks and the signs to the speed to go at;
//! - [`obstacles`], [`situation`]: what is in the way, and all he sees to besides;
//! - [`service`]: the timetable;
//! - [`hints`]: the steps, done by the computer and told to a person;
//! - [`handover`], [`crews`]: a person or the computer, and who sits where;
//! - [`consist`], [`turning`], [`inspection`], [`condition`]: the train, its cabs, its brakes, how it stands;
//! - [`speed`], [`approach`], [`brake_test`]: how fast to go and how hard to brake;
//! - [`force`], [`braking`], [`brake_pipe`], [`controls`], [`throttle`], [`timed_levers`]: the levers for it;
//! - [`powerless_section`], [`genset_takeover`]: the wire, and where it gives nothing;
//! - `banking`: pushing a train another driver leads;
//! - [`engine`], [`doors`], [`physics_log`]: starting and stopping the engine, the passengers, the log;
//! - [`shunting`]: the words and the rules of shunting, for who sets the routes.

pub mod approach;
pub mod banking;
mod banking_rules;
pub mod brake_charge;
pub mod brake_pipe;
pub mod brake_releaser;
pub mod brake_setting;
pub mod brake_test;
pub mod braking;
pub mod braking_curve;
pub mod cell_command;
pub mod command;
pub mod condition;
pub mod consist;
pub mod controls;
pub mod coupling;
pub mod crews;
pub mod doors;
pub mod driver;
pub mod engine;
pub mod engineless_braking;
pub mod force;
pub mod genset_takeover;
mod given;
pub mod handover;
pub mod hints;
pub mod inspection;
pub mod light_engine_brake;
mod math;
pub mod notching;
pub mod obstacles;
pub mod orders;
pub mod physics_log;
pub mod power_stall;
pub mod powerless_section;
pub mod reactions;
pub mod road_turn;
pub mod scene;
pub mod service;
pub mod shunting;
pub mod signal_passing;
pub mod signal_scope;
pub mod situation;
pub mod speed;
pub mod state;
pub mod steam;
pub mod table;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
pub mod texts;
pub mod throttle;
pub mod timed_levers;
pub mod told;
pub mod track_end;
pub mod turning;
mod universal_positions;
pub mod uphill_start;

pub use crews::Drivers;
pub use driver::Driver;
pub use hints::Hint;
pub use orders::{OrderList, Orders};
pub use physics_log::PhysicsLog;
pub use scene::{Around, Clock, DepartureCall, EventSigns, Scene, Settings, Signs, Timetables};
pub use told::{Telling, Told};
