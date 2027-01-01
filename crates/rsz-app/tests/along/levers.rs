// SPDX-License-Identifier: MPL-2.0
//! A disconnector of the overhead line is clicked from afar: its blade goes over, and the label says how it stands.

use std::fmt::Write as _;

use rsz_core::glam::DVec3;
use rsz_texture::Image;
use rsz_track::catenary::Switch;

use crate::seat::{Seat, scenery, sit, write};

/// A line of one chain over the track, of six spans, with a disconnector on the pole at 0 m.
pub fn overhead_line() -> String {
    let mut text = String::from("skin test\n");
    let mut names = String::new();
    for number in 0..=6 {
        let z = 60 * number - 180;
        let zigzag = if number % 2 == 0 { 0.2 } else { -0.2 };
        let height = if number % 6 == 0 { 6.1 } else { 5.6 };
        let _ = write!(names, "p{number} ");
        let _ = writeln!(
            text,
            "node 1500 0 p{number} suspension scheme 1124 1 at {zigzag} {height} {z} pole 1201 -2.75 0 {z} endsuspension"
        );
    }
    for (name, z, toward, guy) in [("a", -240, -180, 270), ("b", 240, 180, 90)] {
        let _ = writeln!(
            text,
            "node 1500 0 {name} anchor device 0461 network YC120-2C pole 1201 -2.75 0 {z} toward 0 5.6 {toward} \
             color zolty guy {guy} 6.5 0 35 0 0 endanchor"
        );
    }
    let _ = writeln!(
        text,
        "node -1 0 t chain power pt voltage 3300 current 2500 state 0 type YC120-2C anchor_start a anchor_end b middle p3 \
         suspensions {names} endchain"
    );
    text.push_str(
        "node -1 0 pt substation at 12 0 0 outlet a disconnector od1 trip 4000 endsubstation\n\
         node -1 0 od1 disconnector state closed from t p3 to cable - card 0655 enddisconnector\n",
    );
    text
}

/// How many pixels differ over the height of the camera, where there is nothing but the blade: the wires under it sway.
fn differing(one: &Image, other: &Image) -> usize {
    let pixels = (one.rgba.as_chunks::<4>().0.iter()).zip(other.rgba.as_chunks::<4>().0);
    pixels
        .take((one.width * (one.height * 12 / 25)) as usize)
        .filter(|(a, b)| (0..3).any(|part| a[part].abs_diff(b[part]) > 8))
        .count()
}

fn state(seat: &mut Seat) -> Option<Switch> {
    let scene = std::sync::Arc::clone(seat.play().scene());
    scene.disconnectors.as_ref()?.first().copied()
}

#[test]
fn a_click_from_afar_works_a_disconnector() {
    let folder = tempfile::tempdir().expect("a folder");
    scenery(folder.path(), "catenary line.txt endcatenary\n");
    write(folder.path(), "scenery/line.txt", &overhead_line());
    let Some(mut seat) = sit(folder.path(), |_| {}) else {
        return;
    };
    let content = std::sync::Arc::clone(seat.play().stage.content());
    let line = content.structures.line.as_ref().expect("the line");
    assert_eq!(line.catenary.disconnectors.len(), 1);
    assert_eq!(state(&mut seat), Some(Switch::Closed));
    // straight at it, as from a ladder beside the line
    let top = line.catenary.supports.pole("1201").top;
    let at = DVec3::new(-2.75, top + 0.45, 0.0);
    seat.look(at - DVec3::Z * 5.0, 0.0);
    let closed = seat.picture("disconnector-closed");
    seat.play().click();
    seat.until("it is open", |play| {
        play.scene()
            .disconnectors
            .as_ref()
            .is_some_and(|all| all[0] == Switch::Open)
    });
    for _ in 0..120 {
        seat.frame();
    }
    let open = seat.picture("disconnector-open");
    let moved = differing(&closed, &open);
    assert!(moved > 100, "{moved} pixels of the blade");
    seat.play().click();
    seat.until("it is closed", |play| {
        play.scene()
            .disconnectors
            .as_ref()
            .is_some_and(|all| all[0] == Switch::Closed)
    });
    for _ in 0..120 {
        seat.frame();
    }
    let again = seat.picture("disconnector-again");
    let left = differing(&closed, &again);
    assert!(left < moved / 4, "{left} pixels aren't as before");
}
