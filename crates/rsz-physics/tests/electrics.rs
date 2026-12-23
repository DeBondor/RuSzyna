// SPDX-License-Identifier: MPL-2.0
//! The controllers and the electrics on the vehicles of an installation: the driving tests of the original, and its runs done
//! again.

mod support;

// the trains and the driver of the original's tests, which the tests of the air have too
#[allow(dead_code)]
#[path = "air/driven.rs"]
mod driven;
#[path = "electrics/genset.rs"]
mod genset;
#[path = "electrics/reference.rs"]
mod reference;
#[allow(dead_code)]
#[path = "air/train.rs"]
mod train;
