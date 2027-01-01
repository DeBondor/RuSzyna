// SPDX-License-Identifier: MPL-2.0
//! The lamps on the poles of power lines are drawn with the models a catalogue names, lit in the dark and dark by day.

use rsz_core::glam::DVec3;

use crate::seat::{block, of_colour, scenery, sit_at, write};

/// A pole with one lamp, which is lit at dusk.
const POLE: &str =
    "node -1 0 p1 powerpole 7 -0.5 0 90 family spun code E10/2 lamp W150 MODULE 0 lights 3 endpowerpole\n";

const CATALOG: &str = "source s url=u title=t\n\
    pole_spun E10/2 length=10 force=2.5 break=4.5 top=173 base=323 mass=900 src=s\n\
    arm W150 reach=150 tilt=5 height=60 mass=4 tube=48.3 vertical=300 bend=170 src=s\n\
    embedment spun depth=2.0 src=s\n\
    clearance ground_lv height=5.0 src=s\n\
    clearance arm_conductors height=0.6 src=s\n\
    clearance fittings_ground height=4.0 src=s\n\
    photometry light reference=3183 src=s\n";

/// It lies beside its model, where an addition has it.
const BESIDE: &str = "source b url=u title=t\n\
    luminaire MODULE maker=m name=n power=125 flux=6200 cct=4000 colour=FFFFFF tilt=0 spigot=42-60 length=840 width=220 \
    height=161 model=lamps/module src=b\n";

/// A part of a module, which hangs on what it is given.
fn part(name: &str, colour: [u8; 3], low: [f64; 3], high: [f64; 3]) -> String {
    block(name, colour, low, high).replace("parent: none", "parent: (p1)")
}

#[test]
fn a_lamp_is_the_model_its_catalogue_names() {
    let folder = tempfile::tempdir().expect("a folder");
    scenery(folder.path(), POLE);
    write(folder.path(), "data/powerline_catalog.txt", CATALOG);
    write(folder.path(), "models/lamps/powerline_catalog.txt", BESIDE);
    // a red body far larger than any lamp, under it a blue glass, and a green one which shines
    let glass = ([0.0, -0.6, -1.0], [2.0, 0.6, -0.1]);
    let lit =
        part("light_on(p3)", [10, 220, 10], glass.0, glass.1).replace("selfillum: false", "selfillum: true");
    let module = [
        part("body(p3)", [220, 10, 10], [0.0, -0.6, 0.0], [2.0, 0.6, 1.0]),
        lit,
        part("light_off(p3)", [10, 10, 220], glass.0, glass.1),
    ];
    write(folder.path(), "models/lamps/module.t3d", &module.concat());
    let colours = |name: &str, hour: u8| {
        let mut seat = sit_at(folder.path(), hour, |_| {})?;
        seat.look(DVec3::new(7.0, 6.0, -12.0), 3.0);
        let image = seat.picture(&format!("lamp-{name}"));
        Some([0, 1, 2].map(|part| of_colour(&image, part)))
    };
    let Some([red, green, blue]) = colours("day", 12) else {
        return;
    };
    assert!(
        red > 300 && blue > 300 && green == 0,
        "by day {red}, {green}, {blue}"
    );
    let [_, green, blue] = colours("night", 23).expect("a card");
    assert!(
        green > 300 && blue == 0,
        "in the night {green} green, {blue} blue"
    );
}
