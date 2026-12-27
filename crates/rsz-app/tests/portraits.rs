// SPDX-License-Identifier: MPL-2.0
//! Side views of vehicles, judged by their pixels. Without a graphics card the tests pass with a word.
//!
//! For the vehicles of an installation: `cargo test -p rsz-app --test portraits -- --ignored --nocapture`, with `RSZ_MASZYNA_DIR`.
//! `RSZ_APP_PICTURES` names a folder which gets the pictures.

use std::path::PathBuf;
use std::time::Instant;

use rsz_app::content::files::{mount, own_world};
use rsz_app::portrait::{Artist, Drawn};
use rsz_launcher_core::folders::Folders;
use rsz_launcher_core::library::{Library, VehicleKind};
use rsz_launcher_core::portraits::Wish;
use rsz_render::{Gpu, GpuOptions};

fn has_card() -> bool {
    let found = Gpu::headless(&GpuOptions::default());
    if let Err(error) = &found {
        eprintln!("nothing is drawn: {error}");
    }
    found.is_ok()
}

fn tek4() -> Wish {
    Wish {
        folder: "testowo".into(),
        model: "tek4".into(),
        skin: Some("tek4_mieta".into()),
        ..Wish::default()
    }
}

fn save(name: &str, drawn: &Drawn) {
    if let Some(folder) = std::env::var_os("RSZ_APP_PICTURES") {
        let png = drawn.image.to_png().expect("a png");
        std::fs::write(PathBuf::from(folder).join(format!("{name}.png")), png).expect("a file");
    }
}

/// The opacity of a pixel, by its column and its height over the rail, metres.
fn opacity(drawn: &Drawn, column: usize, up: f64) -> u8 {
    let portrait = &drawn.portrait;
    let from_foot = f64::from(portrait.rail) + up * f64::from(portrait.scale);
    let row = f64::from(portrait.height) - from_foot;
    let row = row.floor().max(0.0) as usize;
    drawn.image.rgba[(row * drawn.image.width as usize + column) * 4 + 3]
}

#[test]
fn our_locomotive_stands_on_the_rail_before_nothing() {
    if !has_card() {
        return;
    }
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let mut artist = Artist::new(files).expect("a studio");
    let wish = tek4().checked().expect("a good wish");
    let drawn = artist.draw(&wish).expect("a picture");
    save("tek4", &drawn);
    let (portrait, image) = (&drawn.portrait, &drawn.image);
    assert_eq!((portrait.width, portrait.height), (image.width, image.height));
    // the length over the buffers, in the picture as in the definition
    assert!((portrait.length - 16.0).abs() < 0.05, "{portrait:?}");
    let shown = (portrait.to - portrait.from) / f64::from(portrait.scale);
    assert!((shown - portrait.length).abs() < 1e-3, "{portrait:?}");

    let (width, height) = (image.width as usize, image.height as usize);
    let alpha = |column: usize, row: usize| image.rgba[(row * width + column) * 4 + 3];
    for (column, row) in [(0, 0), (width - 1, 0), (0, height - 1), (width - 1, height - 1)] {
        assert_eq!(alpha(column, row), 0, "the corner at {column}, {row}");
    }
    // the middle of the wall under the windows, from end to end
    let body = width / 5..width * 4 / 5;
    let holes = body.clone().filter(|column| opacity(&drawn, *column, 1.6) < 255);
    assert_eq!(holes.count(), 0, "holes in the body");

    // wheels touch the rail, and only their flanges and nothing wide are below it
    let solid = |up: f64| {
        (0..width)
            .filter(|column| opacity(&drawn, *column, up) > 128)
            .count()
    };
    assert!(solid(0.03) >= 4, "nothing stands on the rail: {}", solid(0.03));
    assert!(solid(0.3) > solid(0.03), "wheels are round");
    assert_eq!(solid(-0.1), 0, "something is under the rail");

    // painted, neither white nor black where it is solid
    let row = height - portrait.rail as usize - (1.6 * portrait.scale) as usize;
    let mut colours = body.map(|column| &image.rgba[(row * width + column) * 4..][..3]);
    assert!(colours.any(|colour| colour.iter().any(|part| (40..=235).contains(part))));
}

#[test]
fn a_vehicle_which_left_the_card_comes_back() {
    if !has_card() {
        return;
    }
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let mut artist = Artist::new(files).expect("a studio");
    let wish = tek4().checked().expect("a good wish");
    let first = artist.draw(&wish).expect("a picture");
    let held = artist.on_card();
    artist.make_room(u64::MAX);
    assert_eq!(artist.on_card(), held);
    artist.make_room(0);
    let left = artist.on_card();
    assert!(
        left[0] * 4 < held[0] && left[1] * 4 < held[1],
        "{left:?} of {held:?}"
    );
    let again = artist.draw(&wish).expect("the same picture");
    assert_eq!(again.portrait, first.portrait);
    assert!(again.image == first.image, "it looks different");
}

#[test]
fn a_kept_picture_is_not_drawn_again() {
    if !has_card() {
        return;
    }
    let home = tempfile::tempdir().expect("a folder");
    let folders = Folders::at(home.path()).expect("the folders of a player");
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    let mut artist = Artist::new(files).expect("a studio");
    let wish = tek4().checked().expect("a good wish");
    let first = artist.portrait(&folders.cache, &wish).expect("a picture");
    let written = std::fs::metadata(&first.file)
        .and_then(|file| file.modified())
        .expect("the file");
    let again = artist.portrait(&folders.cache, &wish).expect("a picture");
    assert_eq!(again, first);
    let then = std::fs::metadata(&first.file)
        .and_then(|file| file.modified())
        .expect("the file");
    assert_eq!(written, then);

    // the other side is another picture and not this one mirrored
    let turned = Wish {
        turned: true,
        ..wish.clone()
    };
    let other = artist.portrait(&folders.cache, &turned).expect("a picture");
    assert_ne!(other.file, first.file);
    // in another scale all is larger by as much
    let large = Wish {
        scale: 80.0,
        ..wish.clone()
    };
    let large = artist.portrait(&folders.cache, &large).expect("a picture");
    assert_eq!((large.rail, large.length), (first.rail * 2, first.length));
    assert!(large.width.abs_diff(first.width * 2) <= 4 && large.height.abs_diff(first.height * 2) <= 8);

    let none = Wish {
        model: "none".into(),
        ..wish
    };
    let failure = artist
        .portrait(&folders.cache, &none)
        .expect_err("there is no such vehicle");
    assert_eq!(failure.key, "portrait.no_vehicle");
}

/// How many vehicles of an installation are tried.
const SAMPLE: usize = 60;

#[test]
#[ignore = "needs a MaSzyna installation"]
fn vehicles_of_an_installation() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR") else {
        return;
    };
    if !has_card() {
        return;
    }
    let home = tempfile::tempdir().expect("a folder");
    let folders = Folders::at(home.path()).expect("the folders of a player");
    let files = mount(&PathBuf::from(game), None, Some(&folders), false).expect("its files");
    let library = Library::load(&files, &folders.cache);
    let on_rails = |kind| {
        use VehicleKind as K;
        !matches!(
            kind,
            K::Truck | K::Bus | K::Car | K::Human | K::Animal | K::Unknown
        )
    };
    let all: Vec<Wish> = (library.vehicles().values())
        .filter(|vehicle| on_rails(vehicle.kind))
        .filter_map(|vehicle| {
            Some(Wish {
                folder: vehicle.folder.clone(),
                model: vehicle.model.clone(),
                skin: Some(vehicle.skins.first()?.name.clone()),
                ..Wish::default()
            })
        })
        .collect();
    let mut artist = Artist::new(files).expect("a studio");
    let (mut times, mut faults) = (Vec::new(), Vec::new());
    let step = (all.len() / SAMPLE).max(1);
    for (number, wish) in all.iter().step_by(step).take(SAMPLE).enumerate() {
        let name = format!("{}/{}", wish.folder, wish.model);
        let begun = Instant::now();
        let done = wish
            .clone()
            .checked()
            .map_err(|failure| failure.message)
            .and_then(|wish| artist.draw(&wish));
        times.push((begun.elapsed().as_millis(), name.clone()));
        match done {
            Ok(drawn) => {
                save(&format!("{number:02}"), &drawn);
                let portrait = &drawn.portrait;
                let own = portrait.to - portrait.from;
                assert!((own - portrait.length * 40.0).abs() < 0.1, "{name}: {portrait:?}");
                let corners = [0, drawn.image.width as usize - 1];
                if corners.iter().any(|x| drawn.image.rgba[x * 4 + 3] != 0) {
                    println!("{number:02} {name}: something is in a corner");
                }
            }
            Err(message) => faults.push(format!("{number:02} {name}: {message}")),
        }
    }
    let first = times.remove(0);
    let on_card = artist.on_card();
    times.sort();
    println!(
        "{} vehicles of {}, {} not drawn",
        times.len() + 1,
        all.len(),
        faults.len()
    );
    faults.iter().for_each(|fault| println!("  {fault}"));
    println!(
        "the first in {} ms, half in {} ms",
        first.0,
        times[times.len() / 2].0
    );
    println!("the slowest: {:?}", &times[times.len().saturating_sub(5)..]);
    println!(
        "on the card: {} MB of textures, {} MB of models",
        on_card[0] >> 20,
        on_card[1] >> 20
    );
    assert!(faults.len() * 20 <= SAMPLE, "more than one of twenty isn't drawn");
}
