// SPDX-License-Identifier: MPL-2.0
//! What a driver looks through: the panes before him and the place on them behind which the track is.

use rsz_core::End;
use rsz_core::glam::{Vec2, Vec3};
use rsz_render::windscreen::Pane;

use crate::stage::effects::glass::GlassOfCab;

/// A pane the driver looks through is at least so wide and high, half of it, metres.
const LEAST: f32 = 0.17;
/// What the driver has to see is around the middle of his view within this distance, metres.
const VIEW: f32 = 0.42;
/// The driver looks at the track this much below the horizon.
const DOWN: f32 = 0.06;

/// The middle of what a driver sees of the track through the glass, in the frame of the model. Nothing where no glass is before him.
pub fn view(glass: &GlassOfCab, eyes: Vec3, end: End) -> Option<Vec3> {
    let ahead = if end == End::Front { 1.0 } else { -1.0 };
    let way = Vec3::new(0.0, -DOWN, ahead);
    let panes = glass.panes.list().iter();
    let found = panes.filter(|pane| is_ahead(pane, eyes, ahead)).map(|pane| {
        let far = (pane.centre - eyes).dot(pane.out) / way.dot(pane.out);
        let from = eyes + way * far - pane.centre;
        let flat = Vec2::new(from.dot(pane.right), from.dot(pane.up));
        let within = flat.clamp(-pane.half * 0.8, pane.half * 0.8);
        let place = pane.centre + pane.right * within.x + pane.up * within.y;
        (place, flat.distance(within), far)
    });
    let found = found.filter(|(_, beside, far)| *far > 0.0 && *beside < 0.6);
    // of two one behind the other the outer one
    found
        .min_by(|a, b| (a.1 - a.2 * 0.05).total_cmp(&(b.1 - b.2 * 0.05)))
        .map(|(place, ..)| place)
}

/// Whether a driver has a pane before him. `ahead`: 1 in the front cab, -1 in the rear one.
pub(super) fn is_ahead(pane: &Pane, eyes: Vec3, ahead: f32) -> bool {
    pane.out.z * ahead > 0.35 && (pane.centre.z - eyes.z) * ahead > 0.0 && pane.half.min_element() > LEAST
}

/// How much a place counts for a driver who looks through another.
pub(super) fn worth(place: Vec2, view: Vec2) -> f32 {
    (-(place - view).length_squared() / (VIEW * VIEW)).exp()
}
