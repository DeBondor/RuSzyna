// SPDX-License-Identifier: MPL-2.0
//! Which controls of the cabs of real vehicles the mouse finds, from the seat and after leaning about the cab:
//!
//! `cargo test --release -p rsz-app --test reach -- --ignored --nocapture`, with `RSZ_MASZYNA_DIR`.

use std::path::PathBuf;
use std::sync::Arc;

use rsz_app::content::files::mount;
use rsz_app::content::materials::Materials;
use rsz_app::content::models::ModelShelf;
use rsz_app::content::vehicle::VehicleKind;
use rsz_app::stage::controls::{Controls, names_of};
use rsz_app::world::scene::VehicleModel;
use rsz_core::glam::Vec3;
use rsz_model::Model;
use rsz_scenery::{Node, Vehicle};
use rsz_text::Diagnostics;
use rsz_vehicle_def::cab::{CabDef, Control, Shows};
use rsz_vfs::Vfs;

/// The folder and the definition of each: an EP07, an EN57, both kinds of the SM42 and some of the Impuls.
const VEHICLES: [(&str, &str); 7] = [
    ("pkp/ep07_v1", "4e-ep-zez"),
    ("pkp/en57_v1", "6baiii_led"),
    ("pkp/sm42_v1", "6da"),
    ("pkp/6dg_v1", "6dg"),
    ("pkp/impuls_v1", "36wea-a_kd"),
    ("pkp/impuls_v1", "45we-a_kd"),
    ("pkp/impuls_v1", "31we-a_pr"),
];
/// Whoever stands up keeps the train this far from the seat, metres by the floor: `CAB` of `rsz-sim/src/people/reach.rs`.
const CAB: f32 = 3.2;
/// The mouse names controls within this distance, metres: `ARM` of `stage/pick.rs`.
const ARM: f32 = 3.0;

fn vehicle(folder: &str, definition: &str) -> Vehicle {
    Vehicle {
        node: Node {
            name: Some("test".into()),
            ..Node::default()
        },
        folder: folder.into(),
        skin: None,
        definition: definition.into(),
        own_track: None,
        offset: 0.0,
        turned: false,
        driver: "nobody".into(),
        coupling: 0,
        parameters: None,
        load: None,
        destination: None,
        at: ("".into(), 0),
    }
}

/// The points of a control the mouse is tried on: the middles of its triangles, no more than a few hundred.
fn points_of(model: &Model, name: &str) -> Vec<Vec3> {
    let rest = model.rest_transforms();
    let mut points = Vec::new();
    for (id, submodel) in model.iter() {
        // what hangs on it is a part of it
        let mut above = Some(id);
        let is_own = loop {
            let Some(here) = above.and_then(|id| model.get(id)) else {
                break false;
            };
            if here.name.eq_ignore_ascii_case(name) {
                break true;
            }
            above = here.parent();
        };
        let (Some(geometry), true, Some(place)) = (submodel.geometry(), is_own, rest.get(id.index())) else {
            continue;
        };
        let vertices = geometry.vertices();
        let corners = geometry.indices().as_chunks::<3>().0.iter();
        points.extend(corners.map(|corners| {
            let sum: Vec3 = corners.iter().map(|at| vertices[*at as usize].position).sum();
            place.transform_point3(sum / 3.0)
        }));
    }
    let step = points.len().div_ceil(300).max(1);
    points.into_iter().step_by(step).collect()
}

/// Where the eyes of somebody in the cab may be: on the seat, standing, and leaning about in the room.
fn eyes_of(cab: &CabDef) -> Vec<(&'static str, Vec3)> {
    let mut eyes: Vec<(&str, Vec3)> = Vec::new();
    eyes.extend(cab.sitting.map(|at| ("seat", Vec3::from(at))));
    eyes.extend(cab.standing.map(|at| ("standing", Vec3::from(at))));
    let [a, b] = cab.room.map(Vec3::from);
    let (low, high) = (a.min(b), a.max(b));
    let height = eyes.first().map_or(low.y + 1.5, |(_, at)| at.y);
    for x in 0..5 {
        for z in 0..5 {
            for lean in [0.0, -0.4, 0.4] {
                let share = Vec3::new(x as f32 * 0.25, 0.0, z as f32 * 0.25);
                let place = low + (high - low) * share;
                eyes.push(("leaning", Vec3::new(place.x, height + lean, place.z)));
            }
        }
    }
    eyes
}

struct Counts {
    seen: usize,
    seat: usize,
    /// Those one has to get up for.
    away: Vec<String>,
    /// Those farther than one gets with the train still theirs.
    far: Vec<String>,
    /// Those which can't be reached, with why.
    missed: Vec<String>,
}

fn look(files: &Vfs, folder: &str, definition: &str) -> Counts {
    let diagnostics = Arc::new(Diagnostics::default());
    let materials = Materials::new(
        files.clone(),
        rsz_model::Conditions::default(),
        Arc::clone(&diagnostics),
    );
    let shelf = ModelShelf::default();
    let kind = VehicleKind::read(files, &vehicle(folder, definition), &diagnostics).expect("the vehicle");
    let names = names_of(&kind);
    let cabs = &kind.def.mmd.cabs;
    let mut counts = Counts {
        seen: 0,
        seat: 0,
        away: Vec::new(),
        far: Vec::new(),
        missed: Vec::new(),
    };
    for (number, cab) in [(1, &cabs.front), (2, &cabs.rear)] {
        let Some(cab) = cab else { continue };
        // one model may hold the cabs of both ends, and is listed once then
        let own = kind
            .models
            .iter()
            .filter(|(which, _)| *which == VehicleModel::Cab(number));
        let any = kind
            .models
            .iter()
            .filter(|(which, _)| matches!(which, VehicleModel::Cab(_)));
        let Some((_, path)) = own.chain(any).next() else {
            println!("{definition}: no model of cab {number}");
            continue;
        };
        let loaded = kind
            .load_model(files, &materials, &shelf, path, &diagnostics)
            .expect("the model of the cab");
        let model = &loaded.model;
        let controls = Controls::of(model, &names);
        let eyes = eyes_of(cab);
        for def in &cab.controls {
            let Shows::Control(control) = def.shows else {
                continue;
            };
            let commands = rsz_input::cab_control(&control.key()).unwrap_or_default();
            if commands == [None; 2] {
                continue;
            }
            let name = def.gauge.submodel.to_lowercase();
            let mut points = points_of(model, &name);
            points.extend(points_of(model, &format!("{name}_on")));
            points.extend(points_of(model, &format!("{name}_off")));
            if points.is_empty() {
                // the original has no use for one without a submodel either
                continue;
            }
            counts.seen += 1;
            let ending = |found: &str| {
                let bare = found.strip_suffix("_on").or_else(|| found.strip_suffix("_off"));
                bare.unwrap_or(found).to_owned()
            };
            let is_shown = |id| model.get(id).is_none_or(|submodel| submodel.visible);
            let mut before = std::collections::BTreeMap::<String, usize>::new();
            let found = eyes.iter().find(|(_, eye)| {
                points.iter().any(|point| {
                    let way = (*point - *eye).normalize_or_zero();
                    match controls.hit(None, is_shown, *eye, way) {
                        Some((distance, Some(hit))) if ending(&hit) == ending(&name) => distance < ARM,
                        Some((_, hit)) => {
                            let hit = hit.map_or("a wall".to_owned(), |hit| hit.to_string());
                            *before.entry(hit).or_default() += 1;
                            false
                        }
                        None => false,
                    }
                })
            });
            match found {
                Some(("seat", _)) => counts.seat += 1,
                Some((from, _)) => {
                    // somebody stands there with it an arm away, and still has the train
                    let seat = cab.sitting.map_or(Vec3::ZERO, Vec3::from);
                    let away = points.iter().map(|point| {
                        let away = *point - seat;
                        away.x.hypot(away.z)
                    });
                    let away = away.fold(f32::MAX, f32::min);
                    counts.away.push(format!(
                        "cab {number}: {} ({name}), {from}, {away:.1} m from the seat",
                        label(control)
                    ));
                    if away > CAB + 1.0 {
                        counts.far.push(label(control));
                    }
                }
                None => {
                    let most = before.iter().max_by_key(|(_, count)| **count);
                    let what = most.map_or("nothing is met".to_owned(), |(hit, _)| format!("behind {hit}"));
                    counts
                        .missed
                        .push(format!("cab {number}: {} ({name}), {what}", label(control)));
                }
            }
        }
    }
    counts
}

fn label(control: Control) -> String {
    control.key().trim_end_matches(':').to_owned()
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn the_mouse_finds_the_controls_of_real_cabs() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        eprintln!("RSZ_MASZYNA_DIR isn't set");
        return;
    };
    let files = mount(&game, None, None, false).expect("the installation");
    let mut all = (0, 0);
    for (folder, definition) in VEHICLES {
        let counts = look(&files, folder, definition);
        println!(
            "{definition}: {} controls to be worked, {} found from the seat, {} not at all",
            counts.seen,
            counts.seat,
            counts.missed.len()
        );
        for away in &counts.away {
            println!("    not from the seat: {away}");
        }
        for missed in &counts.missed {
            println!("    not at all: {missed}");
        }
        assert!(counts.seen > 20, "{definition}");
        println!("    too far to stand up for: {:?}", counts.far);
        all = (all.0 + counts.seen, all.1 + counts.missed.len());
    }
    assert!(all.1 * 10 <= all.0, "{} of {} can't be reached", all.1, all.0);
}
