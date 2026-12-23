// SPDX-License-Identifier: MPL-2.0
//! What is worked out from the picture itself: src/picture.

mod common;

use common::*;
use glam::Vec2;
use rsz_render::*;

/// Whatever is left out because something hides it, the picture must not show it.
#[test]
fn what_is_behind_a_wall_changes_nothing() {
    let Some(mut stage) = Stage::new((128, 72), plain_settings()) else {
        return;
    };
    let wall = stage.plate(Vec2::splat(4.0), [150, 150, 150, 255]);
    let thing_behind = stage.plate(Vec2::splat(0.5), [230, 20, 20, 255]);
    let mut instances = vec![thing(1, wall, at(0.0, 0.0, 10.0))];
    let frame = Frame {
        camera: north(),
        sky: noon(),
        ..Frame::default()
    };
    let alone = stage.shoot(&Frame {
        instances: &instances,
        ..frame
    });
    // ten rows in the shade of the wall, and one thing beside it
    for number in 0..100_u32 {
        let (x, y) = (f64::from(number % 10) - 4.5, f64::from(number / 10) - 4.5);
        instances.push(thing(10 + u64::from(number), thing_behind, at(x, y, 20.0)));
    }
    let hidden = stage.shoot(&Frame {
        instances: &instances,
        ..frame
    });
    assert!(alone.changed(&hidden, 1) == 0, "{}", alone.changed(&hidden, 1));
    instances.push(thing(500, thing_behind, at(-10.0, 0.0, 20.0)));
    let beside = stage.shoot(&Frame {
        instances: &instances,
        ..frame
    });
    assert!(alone.changed(&beside, 20) > 10, "what is not behind it is seen");
}
