// SPDX-License-Identifier: MPL-2.0
//! Dust lies on the poles of an overhead line as high as the file of the installation says, if the player wants it.

use rsz_core::glam::DVec3;
use rsz_launcher_core::settings::LineDust;
use rsz_texture::Image;

use crate::levers::overhead_line;
use crate::seat::{of_colour, scenery, sit, sit_in, write};

/// Red dust up to 2.5 m over the rails, and none above.
const DUST: &str = "color 1 0 0\nstrength 1\nside 1\ncontrast 0\nprofile 0 1 2.5 1 2.6 0 20 0\n";

/// No dust, and green snow on every side.
const SNOW: &str =
    "strength 0\nsnow_color 0 1 0\nsnow_strength 1\nsnow_top 1\nsnow_side 1\nsnow_lee 1\nsnow_contrast 0\n";

/// The upper part of a picture, down to a row.
fn above(image: &Image, row: u32) -> Image {
    Image {
        width: image.width,
        height: row,
        rgba: image.rgba[..(image.width * row * 4) as usize].to_vec(),
    }
}

#[test]
fn the_foot_of_a_pole_is_dusty() {
    let folder = tempfile::tempdir().expect("a folder");
    scenery(folder.path(), "catenary line.txt endcatenary\n");
    write(folder.path(), "scenery/line.txt", &overhead_line());
    write(folder.path(), "data/traction_dust.txt", DUST);
    let picture = |name: &str, dust: LineDust| {
        let mut seat = sit(folder.path(), |settings| settings.graphics.line_dust = dust)?;
        // level, so that what is higher than the camera is in the upper half
        seat.look(DVec3::new(-2.75, 2.8, -6.0), 0.0);
        Some(seat.picture(&format!("dust-{name}")))
    };
    let Some(off) = picture("off", LineDust::Off) else {
        return;
    };
    assert_eq!(of_colour(&off, 0), 0, "none as the game comes");
    let on = picture("on", LineDust::Dust).expect("a card");
    let (all, high) = (of_colour(&on, 0), of_colour(&above(&on, on.height / 2), 0));
    assert!(
        all > 300 && high == 0,
        "{all} dusty pixels, {high} of them high up"
    );
}

#[test]
fn snow_lies_on_the_line_in_winter_if_the_player_wants_it() {
    let folder = tempfile::tempdir().expect("a folder");
    scenery(folder.path(), "catenary line.txt endcatenary\n");
    write(folder.path(), "scenery/line.txt", &overhead_line());
    write(folder.path(), "data/traction_dust.txt", SNOW);
    let green = |name: &str, month: u8, dust: LineDust| {
        let mut seat = sit_in(folder.path(), month, 12, |settings| {
            settings.graphics.line_dust = dust;
        })?;
        seat.look(DVec3::new(-2.75, 2.8, -6.0), 0.0);
        Some(of_colour(&seat.picture(&format!("dust-snow-{name}")), 1))
    };
    let Some(winter) = green("winter", 1, LineDust::DustAndSnow) else {
        return;
    };
    assert!(winter > 300, "{winter} pixels with snow");
    assert_eq!(
        green("without", 1, LineDust::Dust),
        Some(0),
        "only the dust is wanted"
    );
    assert_eq!(
        green("summer", 6, LineDust::DustAndSnow),
        Some(0),
        "no snow in summer"
    );
}
