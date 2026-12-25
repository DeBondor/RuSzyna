// SPDX-License-Identifier: MPL-2.0
//! Whole vehicles on small layouts.

mod contacts;
mod forks;
mod kinematic;
mod network;
mod placing;
mod queries;
mod repair;
mod road_traffic;
mod shake;
mod snapshot;
mod step;
mod strikes;
mod trains;
mod wayside;
mod wires;
mod wrecks;

use super::testing::*;
use super::*;
use crate::layout::{Layout, at};
use rsz_core::End;
use rsz_core::glam::DVec3;

/// The two are the same. A whole snapshot is too much to read, so only what differs first is told.
#[track_caller]
fn assert_same(one: &WorldSnapshot, other: &WorldSnapshot) {
    if one != other {
        let (one, other) = (format!("{one:?}"), format!("{other:?}"));
        let same = one
            .bytes()
            .zip(other.bytes())
            .take_while(|(one, other)| one == other)
            .count();
        let part = |text: &str| {
            text.char_indices()
                .filter(|(at, _)| (same.saturating_sub(400)..same + 60).contains(at))
                .map(|(_, c)| c)
                .collect::<String>()
        };
        panic!("one:   {}\nother: {}", part(&one), part(&other));
    }
}

/// The length of [`rsz_physics::rig::wagon`] over its buffers \[m\].
fn length() -> f64 {
    stock().definition.length()
}
