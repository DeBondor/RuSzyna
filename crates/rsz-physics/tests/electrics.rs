// SPDX-License-Identifier: MPL-2.0
//! The controllers and the electrics on the vehicles of an installation: the driving tests of the original, and its runs done
//! again.

mod support;

#[path = "electrics/auto_sand.rs"]
mod auto_sand;
#[path = "electrics/auxiliaries.rs"]
mod auxiliaries;
#[path = "electrics/blending.rs"]
mod blending;
#[path = "electrics/br189.rs"]
mod br189;
#[path = "electrics/brake_options.rs"]
mod brake_options;
#[path = "electrics/common.rs"]
mod common;
// the trains and the driver of the original's tests, which the tests of the air have too
#[allow(dead_code)]
#[path = "air/driven.rs"]
mod driven;
#[path = "electrics/ed74.rs"]
mod ed74;
#[path = "electrics/elf.rs"]
mod elf;
#[path = "electrics/energy.rs"]
mod energy;
#[path = "electrics/genset.rs"]
mod genset;
#[path = "electrics/genset_heating.rs"]
mod genset_heating;
#[path = "electrics/interlock.rs"]
mod interlock;
#[path = "electrics/mains.rs"]
mod mains;
#[path = "electrics/speed.rs"]
mod speed;
#[path = "electrics/supply.rs"]
mod supply;
#[path = "electrics/traction_cut.rs"]
mod traction_cut;
#[allow(dead_code)]
#[path = "air/train.rs"]
mod train;
#[path = "electrics/unit36.rs"]
mod unit36;
