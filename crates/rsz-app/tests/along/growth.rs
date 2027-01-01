// SPDX-License-Identifier: MPL-2.0
//! What grows along the line: blades of grass in the place of crossed pictures of it, and the other looks materials have in the seasons.

use std::path::Path;

use rsz_app::world::Act;
use rsz_core::glam::DVec3;
use rsz_launcher_core::settings::Quality;
use rsz_weather::{Command, Date};

use crate::seat::{of_colour, scenery, sit, write};

/// A picture of one colour.
fn paint(folder: &Path, name: &str, [r, g, b]: [u8; 3]) {
    let mut file = vec![0, 0, 2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 0, 4, 0, 24, 0];
    file.extend([b, g, r].repeat(16));
    let path = folder.join("textures").join(name);
    std::fs::create_dir_all(path.parent().expect("a folder")).expect("a folder");
    std::fs::write(path, file).expect("a picture");
}

/// A row of upright pictures 1 m high and 2 m wide across the view, at a distance along +z.
fn clumps(z: f64) -> String {
    let mut text = format!("node -1 0 clumps{z} triangles grass_red\n");
    let mut corners = Vec::new();
    for place in -4..4 {
        let (low, high) = (f64::from(place) * 2.0, f64::from(place) * 2.0 + 1.8);
        let corner = |x: f64, y: f64| format!("{x} {} {z} 0 0 -1 {} {}", y - 0.5, x - low, 1.0 - y);
        let [a, b, c, d] = [
            corner(low, 0.0),
            corner(low, 1.0),
            corner(high, 1.0),
            corner(high, 0.0),
        ];
        corners.extend([[&a, &b, &c], [&a, &c, &d]].map(|it| it.map(|it| &**it).join(" end\n")));
    }
    text.push_str(&corners.join(" end\n"));
    text.push_str(" endtri\n");
    text
}

#[test]
fn blades_grow_in_the_place_of_pictures_of_grass() {
    let folder = tempfile::tempdir().expect("a folder");
    let picture = |name: &str, more: &str, grows: bool, from: f64| {
        scenery(folder.path(), more);
        paint(folder.path(), "grass_red.tga", [220, 10, 10]);
        let mut seat = sit(folder.path(), |settings| {
            settings.graphics.quality = Quality::Medium;
            settings.graphics.grass_everywhere = grows;
        })?;
        seat.look(DVec3::new(0.0, 0.6, from), 0.0);
        Some(seat.picture(&format!("clumps-{name}")))
    };
    let row = clumps(6.0);
    let Some(off) = picture("off", &row, false, 0.0) else {
        return;
    };
    let on = picture("on", &row, true, 0.0).expect("a card");
    let none = picture("none", "", true, 0.0).expect("a card");
    let (red_off, red_on) = (of_colour(&off, 0), of_colour(&on, 0));
    assert!(red_off > 3000, "{red_off}: the pictures, as they always were");
    assert!(red_on < red_off / 20, "{red_on}: the pictures are gone");
    let pixels = |image: &rsz_texture::Image| image.rgba.as_chunks::<4>().0.to_vec();
    let differ = |(a, b): &([u8; 4], [u8; 4])| (0..3).any(|part| a[part].abs_diff(b[part]) > 24);
    let blades = pixels(&on).into_iter().zip(pixels(&none)).filter(differ).count();
    assert!(blades > 1500, "{blades} pixels of blades in their place");
    // far away the pictures stay
    let red_far = |name, grows| picture(name, &row, grows, -250.0).map(|image| of_colour(&image, 0));
    let (far_off, far_on) = (red_far("far-off", false), red_far("far-on", true));
    assert!(far_off > Some(20), "{far_off:?}");
    assert_eq!(far_off, far_on);
}

#[test]
fn a_wall_of_leaves_turns_in_autumn_while_the_game_goes_on() {
    let folder = tempfile::tempdir().expect("a folder");
    let wall = "node -1 0 wall triangles leaves\n\
        -5 -0.5 6 0 0 -1 0 1 end -5 5 6 0 0 -1 0 0 end 5 5 6 0 0 -1 1 0 end\n\
        -5 -0.5 6 0 0 -1 0 1 end 5 5 6 0 0 -1 1 0 end 5 -0.5 6 0 0 -1 1 1 endtri\n";
    scenery(folder.path(), wall);
    paint(folder.path(), "summer.tga", [10, 200, 10]);
    paint(folder.path(), "autumn.tga", [220, 10, 10]);
    write(
        folder.path(),
        "textures/leaves.mat",
        "texture1: summer autumn: { texture1: autumn }",
    );
    let Some(mut seat) = sit(folder.path(), |_| {}) else {
        return;
    };
    seat.look(DVec3::new(0.0, 1.5, 0.0), 0.0);
    let green = seat.picture("leaves-summer");
    assert!(of_colour(&green, 1) > 10_000 && of_colour(&green, 0) == 0);
    for (month, colour) in [(10, 0), (6, 1)] {
        seat.play().act(Act::Weather(Command::Clock {
            date: Date {
                year: 2026,
                month,
                day: 21,
            },
            seconds: 12.0 * 3600.0,
        }));
        for _ in 0..30 {
            seat.frame();
        }
        seat.until("the textures of the season", |_| true);
        let turned = seat.picture(&format!("leaves-{month}"));
        assert!(of_colour(&turned, colour) > 10_000, "month {month}");
        assert_eq!(of_colour(&turned, 1 - colour), 0, "month {month}");
    }
}
