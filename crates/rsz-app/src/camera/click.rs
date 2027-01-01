// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): input/drivermouseinput.cpp (button), rendering/opengl46/opengl46renderer.cpp (setup_pass, pickscenery)
//! Clicks on the models of a scenery: their events go off, with Shift the second ones. A camera outside reaches far with them.

use rsz_core::InstanceId;
use rsz_core::glam::DVec3;
use rsz_sim::Action;

use crate::camera::View;
use crate::stage::pick::Picked;
use crate::world::Act;

/// A camera outside clicks as far as this, metres: half of `BaseDrawRange`.
pub const FARTHEST: f64 = 1250.0;
/// The stage finds things up to 120 m away, so a long ray is looked along in pieces of a little less.
const PIECE: f64 = 119.0;

/// What a click is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Aim {
    /// What the hands of the player reach.
    Near,
    /// The models of the scenery, as far as [`FARTHEST`].
    Far,
    /// Nothing of the scenery: the controls of the cab have the clicks.
    Cab,
}

/// What a click is for in a view, for somebody at the controls or on foot. Every view from outside is far for a driver; who walks and sees
/// themselves from behind goes on using what is near.
pub fn aim(view: View, drives: bool) -> Aim {
    match (view, drives) {
        (View::Eyes, true) => Aim::Cab,
        (View::Eyes | View::Behind, _) if !drives => Aim::Near,
        _ => Aim::Far,
    }
}

/// The first thing on a ray as long as [`FARTHEST`]. `pick` finds the first one within [`PIECE`] of a place on it.
pub fn along(eye: DVec3, way: DVec3, mut pick: impl FnMut(DVec3) -> Option<Picked>) -> Option<Picked> {
    let way = way.try_normalize()?;
    let mut gone = 0.0;
    while gone < FARTHEST {
        if let Some(found) = pick(eye + way * gone) {
            let distance = gone + found.distance;
            return (distance < FARTHEST).then_some(Picked { distance, ..found });
        }
        gone += PIECE;
    }
    None
}

/// The click on a model. With `afar` the person of the player needn't be there.
pub fn on_model(model: InstanceId, shift: bool, afar: bool) -> Act {
    Act::Do {
        action: Box::new(Action::Click { model, shift }),
        afar,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::Thing;

    /// Finds a model of the made-up scenery within the 120 m the stage looks.
    fn line_of(places: &[f64]) -> impl FnMut(DVec3) -> Option<Picked> {
        move |from: DVec3| {
            let ahead = places
                .iter()
                .enumerate()
                .filter(|(_, at)| (from.z..from.z + 120.0).contains(*at));
            let (number, at) = ahead.min_by(|one, other| one.1.total_cmp(other.1))?;
            Some(Picked {
                thing: Thing::Model(InstanceId(number as u32)),
                distance: at - from.z,
                point: DVec3::Z * *at,
            })
        }
    }

    #[test]
    fn a_click_goes_to_the_first_thing_however_far() {
        for at in [2.0, 40.0, 119.5, 700.0, 1249.0] {
            let found = along(DVec3::ZERO, DVec3::Z * 3.0, line_of(&[1249.5, at])).expect("it is in reach");
            assert!((found.distance - at).abs() < 1e-9, "{found:?}");
            assert_eq!(found.thing, Thing::Model(InstanceId(1)));
        }
        assert_eq!(along(DVec3::ZERO, DVec3::Z, line_of(&[1251.0])), None);
        assert_eq!(along(DVec3::ZERO, DVec3::ZERO, line_of(&[1.0])), None, "no way");
    }

    #[test]
    fn cameras_outside_click_far_and_eyes_near() {
        let outside = [View::Free, View::Orbit, View::Trackside, View::Coupling];
        for view in outside {
            assert_eq!([aim(view, false), aim(view, true)], [Aim::Far; 2], "{view:?}");
        }
        assert_eq!(
            [aim(View::Behind, false), aim(View::Behind, true)],
            [Aim::Near, Aim::Far]
        );
        assert_eq!(
            [aim(View::Eyes, false), aim(View::Eyes, true)],
            [Aim::Near, Aim::Cab]
        );
    }
}
