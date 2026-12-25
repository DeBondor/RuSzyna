// SPDX-License-Identifier: MPL-2.0
//! Writes Testowo, the small world of RuSzyna's own: a single-track line between two stations with everything on it, and
//! the vehicles which run there, in the text formats of MaSzyna.
//!
//! [`generate`] makes all files in memory, and always the same ones. Where things are is decided in [`line`] and
//! [`places`], what they look like in the modules of the models, and what they do in [`signals`].

pub mod around;
pub mod buildings;
pub mod crane;
pub mod font;
pub mod image;
pub mod line;
pub mod math;
pub mod mesh;
pub mod models;
pub mod palette;
pub mod places;
pub mod scenarios;
pub mod scene;
pub mod signals;
pub mod signs;
pub mod terrain;
pub mod textures;
pub mod tracks;
pub mod trackside;
pub mod vehicles;
pub mod wires;

use std::collections::BTreeMap;
use std::io;
use std::path::Path;

/// Files by their path from the root of a game folder, with `/` between the folders.
pub type Files = BTreeMap<String, Vec<u8>>;

/// Everything Testowo is made of.
pub fn generate() -> Result<Files, png::EncodingError> {
    let mut out = Files::new();
    for t in textures::all() {
        let path = format!("testowo/{}", t.name);
        out.insert(format!("textures/{path}.png"), t.summer.png()?);
        out.insert(
            format!("textures/{path}.mat"),
            textures::material(&path, t.winter.is_some()).into_bytes(),
        );
        if let Some(w) = &t.winter {
            out.insert(format!("textures/{path}_zima.png"), w.png()?);
        }
    }
    for (name, model) in models::all() {
        out.insert(format!("models/testowo/{name}.t3d"), model.text().into_bytes());
    }
    out.insert("models/testowo/zuraw.ng3d".into(), crane::model());
    for (name, scene) in scenery() {
        out.insert(format!("scenery/testowo/{name}.inc"), scene.text.into_bytes());
    }
    vehicles::write(&mut out)?;
    scenarios::write(&line::Line::new(), &mut out)?;
    Ok(out)
}

/// The files of the line, which all scenarios include, by their names in `scenery/testowo`.
pub fn scenery() -> Vec<(&'static str, scene::Scene)> {
    use scene::Scene;
    let line = line::Line::new();
    let land = terrain::Land::new(&line);

    let mut tracks = Scene::new("the tracks and the roads");
    for t in tracks::railway(&line, &signals::marks(), &signals::SECTIONS, &[]) {
        tracks.say(&t.text());
    }
    tracks.say(&signals::areas());
    for t in places::roads(&line, &land) {
        tracks.say(&t.text());
    }
    let mut ground = Scene::new("the ground and the tunnel");
    ground.say(&land.text());
    let mut wires = Scene::new("the wires and what holds them");
    wires::write(&line, &mut wires);
    let mut signals = Scene::new("the signals, the routes and the stops");
    signals::write(&line, &mut signals);
    let mut crossing = Scene::new("the level crossing");
    signals::crossing(&line, &land, &mut crossing);
    let mut a = Scene::new("station A, Testowo");
    places::station_a(&line, &land, &mut a);
    let mut b = Scene::new("station B, Próbowice");
    places::station_b(&line, &land, &mut b);
    let mut open = Scene::new("the open line");
    places::open_line(&line, &land, &mut open);
    let mut nature = Scene::new("trees and sounds");
    places::nature(&land, &mut nature);
    vec![
        ("semafor", signals::template(signals::Kind::Main)),
        ("tarcza", signals::template(signals::Kind::Distant)),
        ("manewrowa", signals::template(signals::Kind::Shunting)),
        ("tory", tracks),
        ("teren", ground),
        ("siec", wires),
        ("sygnaly", signals),
        ("przejazd", crossing),
        ("stacja_a", a),
        ("stacja_b", b),
        ("szlak", open),
        ("przyroda", nature),
    ]
}

/// Writes all files into a folder. Files which are there already are replaced, others stay. Gives the number of files and
/// their size.
pub fn write_to(folder: &Path) -> io::Result<(usize, usize)> {
    let files = generate().map_err(io::Error::other)?;
    for (path, bytes) in &files {
        let to = folder.join(path);
        if let Some(parent) = to.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(to, bytes)?;
    }
    Ok((files.len(), files.values().map(Vec::len).sum()))
}
