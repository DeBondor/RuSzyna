// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): simulation/regionrelease.cpp in what the tracks keep while they are gone
//! Tracks which are let go of over and over, gone along as those which always stay.

use rsz_scenery::{Uneven, WeldedRail};

use super::*;
use crate::buckle::natural;

/// Uneven tracks with a cant, a switch in the middle and its branch beside.
fn layout() -> Layout {
    let mut layout = Layout::default();
    for number in 0..6_u32 {
        let from = f64::from(number) * 200.0;
        let from = if number < 3 { from } else { from + 30.0 };
        let track = layout.plain(
            ["a", "b", "c", "d", "e", "f"][number as usize],
            at(0.0, from),
            at(0.0, from + 200.0),
        );
        track.paths[0].whole.roll = [number as f32, number as f32 + 2.0];
        track.joint_distance = 25.0;
        track.uneven = Some(Uneven {
            up: Some(3.0),
            side: Some(2.0),
            ..Uneven::default()
        });
        track.welded = Some(WeldedRail::default());
    }
    layout.switch("points", at(0.0, 600.0));
    layout.plain("side", at(3.0, 630.0), at(3.0, 900.0));
    layout
}

fn settings() -> Settings {
    Settings {
        buckling: Buckling::Automatic,
        ..Settings::default()
    }
}

/// Lets go of all of the tracks.
fn release(network: &mut Network) {
    for part in 0..3 {
        network.release_part(part);
    }
    assert_eq!(network.tracks().presence().released, 3);
}

#[test]
fn tracks_let_go_of_are_gone_along_as_those_which_stay() {
    let (mut whole, _) = layout().build_with(settings());
    let (mut parted, _) = layout().build_with(settings());
    parted.divide(3, |track| (track.middle.z / 400.0) as usize);
    release(&mut parted);
    let (mut one, mut other) = (Car::new(), Car::new());
    one.put(&mut whole, "a", true, 20.0);
    other.put(&mut parted, "a", true, 20.0);
    for (network, effects) in [(&mut whole, &mut one.effects), (&mut parted, &mut other.effects)] {
        network.set_rail_temperature(60.0);
        let (points, bent) = (network.find("points").unwrap(), network.find("e").unwrap());
        network.throw(points, 1, 0.2, 0.0, effects);
        assert!(network.buckle(bent, &natural(false), effects));
    }
    // there on the branch, back past the start, and there again along the main way
    for step in 0..260 {
        if step == 190 {
            for (network, effects) in [(&mut whole, &mut one.effects), (&mut parted, &mut other.effects)] {
                let points = network.find("points").unwrap();
                network.throw(points, 0, 0.2, 0.0, effects);
            }
        }
        let distance = if (40..100).contains(&step) { -15.5 } else { 15.5 };
        release(&mut parted);
        assert_eq!(one.go(&mut whole, distance), other.go(&mut parted, distance));
        whole.update(1.0, &mut one.effects);
        parted.update(1.0, &mut other.effects);
        assert_eq!(one.effects, other.effects, "step {step}");
        assert_eq!(one.axle, other.axle, "step {step}");
        assert_eq!(whole.save(), parted.save(), "step {step}");
    }
    assert!(
        whole.tracks().iter().any(|track| track.made),
        "it ran off the end"
    );
    assert_eq!(whole.tracks().len(), parted.tracks().len());
    for (index, (one, other)) in whole.tracks().iter().zip(parted.tracks()).enumerate() {
        assert_eq!(format!("{one:?}"), format!("{other:?}"), "track {index}");
    }
    // put back where nothing had happened, and where all of it had
    let saved = whole.save();
    for state in [State::default(), saved] {
        whole.restore(&state);
        parted.restore(&state);
        release(&mut parted);
        assert_eq!(whole.save(), parted.save());
        for (one, other) in whole.tracks().iter().zip(parted.tracks()) {
            assert_eq!(format!("{one:?}"), format!("{other:?}"));
        }
    }
}
