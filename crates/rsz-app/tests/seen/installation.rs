// SPDX-License-Identifier: MPL-2.0
//! The same for every cab of an installation: each part of it which moves is bent, each control is taken with the mouse, and the picture has to change.
//!
//! `RSZ_SHARE` as `2/6` takes the second of six shares, so that some run side by side; `RSZ_ONLY` takes those whose folder or name has that in it;
//! `RSZ_REPORT` names a file which gets the findings.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rsz_app::camera::View;
use rsz_app::content::Wish;
use rsz_app::content::files::mount;
use rsz_app::content::vehicle::VehicleKind;
use rsz_app::world::scene::VehicleModel;
use rsz_input::Command;
use rsz_scenery::{Node, Vehicle};
use rsz_text::Diagnostics;
use rsz_vfs::Vfs;

use crate::cab::take_each;
use crate::eye::{Eye, Opening, spread, turn};
use crate::parts::follow;

/// So many vehicles stand in a scenery at once.
const TOGETHER: usize = 6;

/// A definition of a vehicle: its folder under `dynamic` and its name.
pub type Stock = (String, String);

fn read(files: &Vfs, (folder, definition): &Stock, diagnostics: &Arc<Diagnostics>) -> Option<VehicleKind> {
    let vehicle = Vehicle {
        node: Node {
            name: Some("test".into()),
            ..Node::default()
        },
        folder: folder.as_str().into(),
        skin: None,
        definition: definition.as_str().into(),
        own_track: None,
        offset: 0.0,
        turned: false,
        driver: "nobody".into(),
        coupling: 0,
        parameters: None,
        load: None,
        destination: None,
        at: ("".into(), 0),
    };
    VehicleKind::read(files, &vehicle, diagnostics).ok()
}

/// One vehicle for every model of a front cab.
fn cabs(game: &Path) -> Vec<Stock> {
    let files = mount(game, None, None, false).expect("the folder of the game");
    let diagnostics = Arc::new(Diagnostics::default());
    let list = |folder: &Path| {
        let mut all: Vec<PathBuf> = std::fs::read_dir(folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .collect();
        all.sort();
        all
    };
    let name = |path: &Path| {
        path.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    };
    let mut known = HashSet::new();
    let mut found = Vec::new();
    for owner in list(&game.join("dynamic")) {
        for folder in list(&owner) {
            for file in list(&folder) {
                let ending = file.extension().unwrap_or_default();
                if !ending.eq_ignore_ascii_case("mmd") {
                    continue;
                }
                let stem = file
                    .file_stem()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let stock = (format!("{}/{}", name(&owner), name(&folder)), stem);
                let Some(kind) = read(&files, &stock, &diagnostics) else {
                    continue;
                };
                let cab = kind
                    .models
                    .iter()
                    .find(|(which, _)| *which == VehicleModel::Cab(1));
                if let Some((_, path)) = cab
                    && kind.def.mmd.cabs.front.is_some()
                    && known.insert(path.to_lowercase())
                {
                    found.push(stock);
                }
            }
        }
    }
    found
}

/// A scenery with a track for each vehicle. Its definition may go on with `@` and its livery, and with `+` and what is coupled to it for good.
pub fn yard(folder: &Path, stock: &[Stock]) {
    let scenery = folder.join("scenery");
    std::fs::create_dir_all(&scenery).expect("a folder");
    let mut text = String::from("FirstInit\n");
    for (number, (place, definitions)) in stock.iter().enumerate() {
        let x = number * 40;
        let _ = write!(
            text,
            "node -1 0 long{number} track normal 400 1.435 0.15 25 20 0 flat unvis\n\
             {x} 0.2 0 0\n0 0 0\n0 0 0\n{x} 0.2 400 0\n0\nendtrack\n\
             trainset none long{number} 200 0\n"
        );
        let last = definitions.matches('+').count();
        for (at, definition) in definitions.split('+').enumerate() {
            let (definition, livery) = definition.split_once('@').unwrap_or((definition, "none"));
            let name = if at == 0 {
                format!("seen{number}")
            } else {
                format!("seen{number}-{at}")
            };
            let driver = if at == 0 { "headdriver" } else { "nobody" };
            let coupling = if at < last { 247 } else { 0 };
            let _ = writeln!(
                text,
                "node -1 0 {name} dynamic {place} {livery} {definition} 0 {driver} {coupling} 0 enddynamic"
            );
        }
        text += "endtrainset\n";
    }
    text += "time 12:00 4:30 20:00 endtime\n";
    std::fs::write(scenery.join("rsz_seen.scn"), text).expect("it can be written");
}

/// The vehicles `RSZ_CABS` names, as `pkp/303e_v1/303e-ep-zez-1xxx-np`, with commas between, and whether it is the rear cab, with `:2` after one.
pub fn wanted(usual: &str) -> Vec<(Stock, bool)> {
    let text = std::env::var("RSZ_CABS").unwrap_or_else(|_| usual.to_owned());
    let one = |cab: &str| {
        let (cab, is_rear) = cab.split_once(':').map_or((cab, false), |(cab, _)| (cab, true));
        let (folder, name) = cab.trim().rsplit_once('/')?;
        Some(((folder.to_owned(), name.to_owned()), is_rear))
    };
    text.split(',').filter_map(one).collect()
}

fn share() -> (usize, usize) {
    let text = std::env::var("RSZ_SHARE").unwrap_or_default();
    let two = text
        .split_once('/')
        .and_then(|(own, all)| Some((own.parse().ok()?, all.parse().ok()?)));
    two.filter(|(own, all)| (1..=*all).contains(own))
        .unwrap_or((1, 1))
}

#[test]
#[ignore = "needs a MaSzyna installation, and takes long"]
fn every_cab_of_an_installation_is_seen_to_move() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let _turn = turn();
    let only = std::env::var("RSZ_ONLY").unwrap_or_default().to_lowercase();
    let (own, all) = share();
    let stock: Vec<Stock> = cabs(&game)
        .into_iter()
        .filter(|(folder, name)| format!("{folder}/{name}").to_lowercase().contains(&only))
        .enumerate()
        .filter(|(number, _)| number % all == own - 1)
        .map(|(_, stock)| stock)
        .collect();
    println!("{} cabs", stock.len());
    let (mut seen, mut unseen, mut absent, mut moved, mut stuck) = (0, 0, 0, 0, 0);
    let mut report = String::new();
    let mut blind: Vec<String> = Vec::new();
    for some in stock.chunks(TOGETHER) {
        let overlay = tempfile::tempdir().expect("a folder");
        yard(overlay.path(), some);
        let opening = Opening {
            wish: Wish {
                scenery: "rsz_seen.scn".into(),
                seed: 1,
                ..Wish::default()
            },
            installation: Some(game.clone()),
            overlay: Some(overlay.path().to_owned()),
            vehicle: Some("seen0".into()),
            ..Opening::default()
        };
        let Some(mut eye) = Eye::open(opening) else { return };
        for (number, (folder, definition)) in some.iter().enumerate() {
            let begun = std::time::Instant::now();
            let name = format!("seen{number}");
            let scene = eye.scene();
            let Some(vehicle) = scene.vehicles.iter().find(|vehicle| *vehicle.name == *name) else {
                let _ = writeln!(report, "{folder}/{definition}: it isn't there");
                continue;
            };
            let id = vehicle.id;
            eye.play().sit(id, 1);
            eye.pass(1.0);
            eye.settle();
            for command in [
                Command::BatteryEnable,
                Command::CabActivationEnable,
                Command::RadioEnable,
            ] {
                eye.command(command, 1.0);
            }
            // from the seat one has to see the cab and out of it
            eye.play().camera.set_view(View::Eyes);
            eye.settle();
            let whole = eye.whole();
            let varied = spread(&eye.picture(&format!("seat-{definition}")), whole);
            if varied < 6.0 {
                let _ = writeln!(report, "    blind: {folder}/{definition}, {varied:.1}");
                blind.push(format!("{folder}/{definition}"));
            }
            let found = follow(&mut eye, id, &|part| matches!(part.model, VehicleModel::Cab(_)));
            let (well, faults) = take_each(&mut eye, &name);
            let _ = writeln!(
                report,
                "{folder}/{definition}: {} parts seen, {} unseen, {} not in the model; the mouse moved {well}, {} not; {:.1} s",
                found.seen.len(),
                found.unseen.len(),
                found.absent,
                faults.len(),
                begun.elapsed().as_secs_f64()
            );
            for part in &found.unseen {
                let _ = writeln!(report, "    unseen {part}");
            }
            for fault in &faults {
                let _ = writeln!(report, "    mouse {fault}");
            }
            seen += found.seen.len();
            unseen += found.unseen.len();
            absent += found.absent;
            moved += well;
            stuck += faults.len();
            if let Some(file) = std::env::var_os("RSZ_REPORT") {
                std::fs::write(file, &report).expect("the report");
            }
        }
    }
    println!(
        "{report}\ntogether: {seen} parts seen, {unseen} unseen, {absent} not in the models; the mouse moved {moved}, {stuck} not"
    );
    assert!(blind.is_empty(), "nothing is seen from the seat of {blind:?}");
    assert!(
        seen > unseen * 3,
        "{unseen} parts are never seen to move, {seen} are"
    );
}
