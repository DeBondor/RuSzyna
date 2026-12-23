// SPDX-License-Identifier: MPL-2.0
//! Road vehicles: where the roads cross the rails and one another, the hits there, and what the driver of a car minds.

pub mod contact;
pub mod crossing_yield;
pub mod following;
pub mod way_crossing;
pub mod zones;

use rsz_scenery::Way;
use rsz_track::Track;

/// The width of a track, of a road with its shoulders unless they go up as a pavement does \[m\] (`WidthTotal`).
/// `rsz_track::Track::total_width` takes half of the width of the lanes, the original all of it.
pub(crate) fn full_width(track: &Track) -> f64 {
    let width = f64::from(track.width).abs();
    if track.way != Way::Road || track.bed_height() < 0.0 {
        return width;
    }
    2.0 * f64::from(track.look.as_ref().map_or(0.9, |look| look.width)).abs() + width
}
