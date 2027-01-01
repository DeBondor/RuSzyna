// SPDX-License-Identifier: MPL-2.0
//! Events hide tracks and wires, and show them again.

use rsz_app::world::Act;
use rsz_core::glam::DVec3;
use rsz_launcher_core::settings::Quality;
use rsz_texture::Image;

use crate::seat::{scenery, sit};

/// Two wires beside the track, of which the second isn't seen at first, and what hides and shows all.
const MORE: &str = "node -1 0 w1 traction none 3000 100 0.01 cu 60 0 -3 2 -20 -3 2 20 -3 2 -20 -3 2 20 0 0 1 0 vis endtraction\n\
    node -1 0 w2 traction none 3000 100 0.01 cu 60 0 3 2 -20 3 2 20 3 2 -20 3 2 20 0 0 1 0 unvis endtraction\n\
    event keyctrl01 visible 0 t1 0 endevent\n\
    event keyctrl02 visible 0 t1 1 endevent\n\
    event keyctrl03 visible 0 w1|w2 0 endevent\n\
    event keyctrl04 visible 0 w1|w2 1 endevent\n";

/// How many pixels of a part of the picture differ: that left of the middle, the middle, and that right of it.
fn differing(one: &Image, other: &Image) -> [usize; 3] {
    let width = one.width as usize;
    let mut count = [0; 3];
    let pixels = (one.rgba.as_chunks::<4>().0.iter()).zip(other.rgba.as_chunks::<4>().0);
    for (number, (a, b)) in pixels.enumerate() {
        if (0..3).any(|part| a[part].abs_diff(b[part]) > 8) {
            count[number % width * 3 / width] += 1;
        }
    }
    count
}

fn hides_and_shows(name: &str, track: Quality) {
    let folder = tempfile::tempdir().expect("a folder");
    scenery(folder.path(), MORE);
    let Some(mut seat) = sit(folder.path(), |settings| settings.graphics.track = Some(track)) else {
        return;
    };
    seat.look(DVec3::new(0.0, 5.0, -8.0), -35.0);
    let first = seat.picture(&format!("hidden-{name}-first"));
    let mut after = |event: u8, track: Option<bool>, wires: [Option<bool>; 2]| {
        seat.play().act(Act::SceneryEvent(event));
        seat.until("the event", |play| {
            let shown = &play.scene().shown;
            let wire = |n| shown.wires.get(&rsz_core::WireId(n)).copied();
            (shown.tracks.values().next().copied(), [wire(0), wire(1)]) == (track, wires)
        });
        seat.picture(&format!("hidden-{name}-{event}"))
    };
    let no_track = after(1, Some(false), [None; 2]);
    let [left, middle, right] = differing(&first, &no_track);
    assert!(
        middle > 30_000 && left + right < middle / 2,
        "without the track {left}, {middle}, {right} pixels"
    );
    let again = after(2, Some(true), [None; 2]);
    let [_, middle, _] = differing(&first, &again);
    assert!(middle < 100, "with it again {middle} pixels");
    let no_wire = after(3, Some(true), [Some(false); 2]);
    let wires = |one: &Image, other: &Image| {
        let [left, _, right] = differing(one, other);
        [left > 150, right > 150]
    };
    // facing +z, what is at -x is on the right
    assert_eq!(wires(&again, &no_wire), [false, true], "the seen one is gone");
    let both = after(4, Some(true), [Some(true); 2]);
    assert_eq!(wires(&no_wire, &both), [true, true], "both are there");
}

#[test]
fn what_an_event_hides_is_gone_from_the_plain_track() {
    hides_and_shows("plain", Quality::Low);
}

#[test]
fn what_an_event_hides_is_gone_from_the_track_in_3d() {
    hides_and_shows("full", Quality::High);
}
