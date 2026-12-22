// SPDX-License-Identifier: MPL-2.0
//! Couplers, collisions, derailment, buffer stops, adhesion, weather: the mechanics of vehicles which don't need to know a
//! whole vehicle.
//!
//! Pure functions and small state structs: what they go by comes in as arguments, what they keep between the steps is a
//! plain struct which can be cloned, compared and serialised. The units are SI unless a comment says otherwise. The
//! calculations are those of MaSzyna, in its order, so that a run can be compared with it step by step.

pub mod adhesion;
pub mod bufferstop;
pub mod collision;
pub mod coupler;
pub mod derailment;
pub mod diesel_cooling;
pub mod induction_motor;
pub mod joint_jolt;
mod num;
pub mod road_motion;
pub mod series_motor;
pub mod weather;

#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct Readme;
