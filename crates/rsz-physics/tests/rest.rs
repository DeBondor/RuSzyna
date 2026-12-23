// SPDX-License-Identifier: MPL-2.0
//! What a vehicle has beside its power, its air and its couplers: the doors, the cabs, the commands of the cable, the hits and
//! the derailments, the devices which watch the driver, the load, the road.

mod support;

// the trains of the original's tests, which the tests of the air have too
#[allow(dead_code)]
#[path = "air/train.rs"]
mod train;

// and the driver who makes them ready
#[allow(dead_code)]
#[path = "air/driven.rs"]
mod driven;

#[path = "rest/bufferstops.rs"]
mod bufferstops;
#[path = "rest/cabs.rs"]
mod cabs;
#[path = "rest/collisions.rs"]
mod collisions;
#[path = "rest/common.rs"]
mod common;
#[path = "rest/commands.rs"]
mod commands;
#[path = "rest/derailments.rs"]
mod derailments;
#[path = "rest/doors.rs"]
mod doors;
#[path = "rest/loads.rs"]
mod loads;
#[path = "rest/pushing.rs"]
mod pushing;
#[path = "rest/reference.rs"]
mod reference;
#[path = "rest/road.rs"]
mod road;
#[path = "rest/wrecks.rs"]
mod wrecks;
