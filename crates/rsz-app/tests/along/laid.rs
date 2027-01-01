// SPDX-License-Identifier: MPL-2.0
//! Models laid along curves, models of sleepers and profiles of rails which a scenery names.

use rsz_core::glam::DVec3;
use rsz_launcher_core::settings::{LaidModels, Quality};
use rsz_vfs::{Layer, LayerSource, Vfs};

use crate::seat::{block, load, of_colour, scenery, sit, write};

/// A wall 4 m long and 2 m high, laid beside the track.
const WALL: &str =
    "node -1 0 wall sweep bits/wall none offset 5 0 piece 0 0 -100 0 0 0 0 0 0 0 0 0 100 0 0 endsweep\n";

#[test]
fn a_wall_along_a_curve_is_drawn_as_the_player_wants_it() {
    let folder = tempfile::tempdir().expect("a folder");
    scenery(folder.path(), WALL);
    let wall = block("wall", [220, 10, 10], [-0.1, -2.0, 0.0], [0.1, 2.0, 2.0]);
    write(folder.path(), "models/bits/wall.t3d", &wall);
    let red = |name: &str, chosen: Option<LaidModels>| {
        let mut seat = sit(folder.path(), |settings| settings.graphics.laid_models = chosen)?;
        seat.look(DVec3::new(0.0, 2.0, -12.0), 0.0);
        let near = of_colour(&seat.picture(&format!("wall-{name}")), 0);
        // far enough for what is left of it from afar
        seat.look(DVec3::new(-120.0, 12.0, -380.0), 0.0);
        Some((near, of_colour(&seat.picture(&format!("wall-{name}-far")), 0)))
    };
    let Some(finest) = red("ultra", Some(LaidModels::Ultra)) else {
        return;
    };
    assert!(finest.0 > 5000, "{} red pixels", finest.0);
    assert!(finest.1 > 20, "{} red pixels from afar", finest.1);
    let usual = red("usual", None).expect("a card");
    let share = usual.0 as f64 / finest.0 as f64;
    assert!(
        (0.97..1.03).contains(&share),
        "the cheap one is {share} of the finest"
    );
    assert!(usual.1 > 20, "{} red pixels from afar", usual.1);
    assert_eq!(red("off", Some(LaidModels::Off)), Some((0, 0)));
}

#[test]
fn sleepers_are_the_models_a_track_names() {
    let track = |more: &str| {
        format!(
            "node -1 0 t2 track normal 60 1.435 0.15 25 20 0 flat vis\nrail 2.4 stones 0.35 0.75 0.6\n\
             8 0.2 -30 0\n0 0 0\n0 0 0\n8 0.2 30 0\n0\n{more}endtrack\n"
        )
    };
    let red = |name: &str, more: &str| {
        let folder = tempfile::tempdir().expect("a folder");
        scenery(folder.path(), &track(more));
        let beam = block("beam", [220, 10, 10], [-1.3, -0.13, -0.2], [1.3, 0.13, 0.0]);
        write(folder.path(), "models/bits/beam.t3d", &beam);
        let mut seat = sit(folder.path(), |settings| {
            settings.graphics.track = Some(Quality::High)
        })?;
        seat.look(DVec3::new(8.0, 3.0, -8.0), -25.0);
        Some(of_colour(&seat.picture(&format!("sleepers-{name}")), 0))
    };
    let Some(plain) = red("plain", "") else {
        return;
    };
    assert_eq!(plain, 0);
    let named = red("named", "sleepermodel 0.6 bits/beam none 0 0 0 0\n").expect("a card");
    assert!(named > 2000, "{named} red pixels");
}

#[test]
fn rails_have_the_profile_of_their_file() {
    let folder = tempfile::tempdir().expect("a folder");
    let more = "node -1 0 t2 track normal 60 1.435 0.15 25 20 0 flat vis\nrail 2.4 stones 0.35 0.75 0.6\n\
         8 0.2 -30 0\n0 0 0\n0 0 0\n8 0.2 30 0\n0\nrailprofile high\nendtrack\n";
    scenery(folder.path(), more);
    let rail = |height: f64| {
        let half = format!("0.1 -{height} 1 0 0\n0.05 0 0 1 0\n0 0 0 1 0\n0 -{height} -1 0 0\n");
        format!("{half}{half}")
    };
    write(folder.path(), "models/tory/railprofile_high.txt", &rail(0.3));
    let heights = |names: &[&str]| {
        let content = load(folder.path());
        let height = |name: &&str| {
            content
                .profiles
                .get(*name)
                .map(|profile| (profile.height() * 1000.0).round())
        };
        names.iter().map(height).collect::<Vec<_>>()
    };
    // an installation without the usual file has our own shape for all others
    assert_eq!(heights(&["high", "default"]), [Some(300.0), None]);
    write(folder.path(), "models/tory/railprofile_default.txt", &rail(0.17));
    assert_eq!(heights(&["high", "default"]), [Some(300.0), Some(170.0)]);
}

/// The sweeps of an installation at each detail: `RSZ_GAME` is its folder, `RSZ_SCENERY` the file of a scenery in it.
#[test]
#[ignore = "needs an installation"]
fn the_triangles_of_an_installation() {
    use rsz_app::stage::line::swept::swept;
    let game = std::env::var_os("RSZ_GAME").expect("RSZ_GAME");
    let name = std::env::var("RSZ_SCENERY").expect("RSZ_SCENERY");
    let layer = Layer::scan(LayerSource::installation(std::path::Path::new(&game))).expect("its files");
    let files = Vfs::new(vec![layer.into()]).expect("its files");
    let diagnostics = rsz_text::Diagnostics::default();
    let options = rsz_scenery::Options {
        geometry: false,
        ..rsz_scenery::Options::default()
    };
    let scenery = rsz_scenery::Scenery::read(&files, &name, &options, &diagnostics).expect("a scenery");
    let squares = swept(&files, &scenery.entries, true, &diagnostics);
    let counts = [
        rsz_track::catenary::Detail::Near,
        rsz_track::catenary::Detail::Middle,
        rsz_track::catenary::Detail::Far,
    ]
    .map(|detail| {
        squares
            .values()
            .map(|square| square.triangles(detail))
            .sum::<usize>()
    });
    println!("{name}: {} squares, {counts:?} triangles", squares.len());
    assert!(counts[0] >= counts[1] && counts[1] >= counts[2]);
}
