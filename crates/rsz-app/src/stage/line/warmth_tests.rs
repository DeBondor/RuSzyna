// SPDX-License-Identifier: MPL-2.0
use rsz_track::look::Level;

use super::*;
use crate::content::files::mount;
use crate::content::{Watch, Wish};

/// A scenery with a straight track of 100 m, its rails of this length.
fn content(rails: &str) -> Content {
    let folder = tempfile::tempdir().expect("a folder");
    std::fs::create_dir_all(folder.path().join("scenery")).expect("a folder");
    let track = format!(
        "node -1 0 one track normal 100 1.435 0.2 {rails} 20 0 flat vis\nrail 4 ballast 0.2 0.5 1.1\n\
         0 0 0 0\n0 0 0\n0 0 0\n0 0 100 0\n0\nendtrack\n"
    );
    let text = format!("FirstInit\n{track}");
    std::fs::write(folder.path().join("scenery/tor.scn"), text).expect("a file");
    let files = mount(folder.path(), None, None, false).expect("its files");
    let wish = Wish {
        scenery: "tor.scn".into(),
        ..Wish::default()
    };
    Content::load(files, &wish, &Watch::default()).expect("it can be read")
}

fn weather(temperature: f32) -> WeatherScene {
    let mut weather = WeatherScene {
        temperature,
        overcast: 1.0,
        ..WeatherScene::default()
    };
    weather.air.sun = -10.0;
    weather
}

/// The places of all corners of the rails of a chunk.
fn corners(look: &Look, chunk: ChunkId) -> Vec<[u32; 3]> {
    let made = look.build(chunk, Level::Near);
    let all = made.batches.iter().flat_map(|(_, mesh)| &mesh.vertices);
    all.map(|corner| corner.position.to_array().map(f32::to_bits))
        .collect()
}

#[test]
fn the_joints_are_laid_again_when_the_rails_get_colder() {
    let content = content("25");
    let before = Arc::clone(&content.look);
    let mut warmth = Warmth::of(&before);
    assert!(!warmth.calls(&weather(20.0), &before), "it was laid for that");
    assert!(!warmth.calls(&weather(20.3), &before));
    assert!(warmth.calls(&weather(0.0), &before));
    assert!(!warmth.calls(&weather(-10.0), &before), "one at a time");

    let laid = lay(
        &content,
        &before,
        None,
        &Shown::default(),
        &[],
        warmth.asked_for(&before),
    );
    assert!(laid.moved.is_empty() && !laid.opened.is_empty());
    assert!((laid.look.rail_temperature() - 0.0).abs() < 1e-9);
    for chunk in &laid.opened {
        assert_ne!(
            corners(&before, *chunk),
            corners(&laid.look, *chunk),
            "its gaps are wider"
        );
    }
    warmth.is_laid();
    assert!(!warmth.calls(&weather(0.0), &laid.look), "and once is enough");
    assert!(warmth.calls(&weather(-10.0), &laid.look));
}

#[test]
fn rails_without_joints_are_left_alone() {
    let content = content("0");
    let mut warmth = Warmth::of(&content.look);
    for temperature in [-30.0, 0.0, 40.0] {
        assert!(!warmth.calls(&weather(temperature), &content.look));
    }
}
