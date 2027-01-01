// SPDX-License-Identifier: MPL-2.0
//! An obstacle an instructor puts onto the track is seen, and is gone when it is taken away.

use rsz_app::world::Act;
use rsz_core::glam::DVec3;
use rsz_sim::Action;
use rsz_sim::signals::Instruction;

use crate::seat::{block, of_colour, scenery, sit, write};

#[test]
fn an_obstacle_is_drawn_while_it_is_there() {
    let folder = tempfile::tempdir().expect("a folder");
    scenery(folder.path(), "");
    let red = block("box", [220, 10, 10], [-1.0, -1.0, 0.0], [1.0, 1.0, 2.0]);
    write(folder.path(), "models/bits/box.t3d", &red);
    let Some(mut seat) = sit(folder.path(), |_| {}) else {
        return;
    };
    let order = |what: Instruction| Act::Do {
        action: Box::new(Action::Instruct(what)),
        afar: true,
    };
    seat.look(DVec3::new(0.0, 2.0, -12.0), 0.0);
    assert_eq!(of_colour(&seat.picture("obstacle-none"), 0), 0);

    let put = |at: DVec3| Instruction::Obstacle {
        name: "Box".into(),
        model: "node 200 0 none model 0 0 0 0 bits/box none endmodel".into(),
        position: at,
    };
    seat.play().act(order(put(DVec3::new(0.0, 0.2, 0.0))));
    seat.until("the obstacle", |play| play.scene().obstacles.len() == 1);
    let there = of_colour(&seat.picture("obstacle-there"), 0);
    assert!(there > 2000, "{there} red pixels");

    // one beside it, and the first taken away
    seat.play().act(order(put(DVec3::new(4.0, 0.2, 10.0))));
    seat.until("two of them", |play| play.scene().obstacles.len() == 2);
    let number = seat.play().scene().obstacles[0].number;
    seat.play().act(order(Instruction::Clear(number)));
    seat.until("the other one", |play| play.scene().obstacles.len() == 1);
    let other = of_colour(&seat.picture("obstacle-other"), 0);
    assert!((200..there / 2).contains(&other), "{other} red pixels");

    // no farther than it is to be seen
    seat.look(DVec3::new(4.0, 2.0, -205.0), 0.0);
    assert_eq!(of_colour(&seat.picture("obstacle-far"), 0), 0);
}
