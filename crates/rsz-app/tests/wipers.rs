// SPDX-License-Identifier: MPL-2.0
//! Whether every cab of an installation has wipers which go over the glass its driver looks through, whether they are those of its model where
//! that has some, and whether these go into nothing on their way. Without pictures, so it takes seconds and not hours; `seen::wipers` looks at pictures of some.
//!
//! `cargo test -p rsz-app --test wipers -- --ignored --nocapture`, with `RSZ_MASZYNA_DIR`. `RSZ_ONLY` takes the vehicles whose folder or name has
//! that in it.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rsz_app::content::files::mount;
use rsz_app::content::materials::Materials;
use rsz_app::content::models::ModelShelf;
use rsz_app::content::vehicle::VehicleKind;
use rsz_app::stage::effects::arms;
use rsz_app::stage::effects::glass::GlassOfCab;
use rsz_app::stage::effects::known::{Known, dress_glass};
use rsz_app::stage::effects::wipers::clearance::{depths, nearest, torn};
use rsz_app::stage::effects::wipers::{Wiper, Wipers, find};
use rsz_app::world::scene::VehicleModel;
use rsz_core::End;
use rsz_core::glam::Vec3;
use rsz_model::Model;
use rsz_scenery::{Node, Vehicle};
use rsz_text::Diagnostics;
use rsz_vehicle::own_wipers::has_own;
use rsz_vehicle_def::cab::{Control, Shows};
use rsz_vfs::Vfs;

/// So many vehicles are read at once.
const THREADS: usize = 8;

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

/// The folder and the name of every definition of a vehicle.
fn all(game: &Path) -> Vec<(String, String)> {
    let list = |folder: &Path| -> Vec<PathBuf> {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        let mut all: Vec<_> = entries.map(|entry| entry.path()).collect();
        all.sort();
        all
    };
    let name = |path: Option<&std::ffi::OsStr>| path.unwrap_or_default().to_string_lossy().into_owned();
    let mut found = Vec::new();
    for owner in list(&game.join("dynamic")) {
        for folder in list(&owner) {
            for file in list(&folder) {
                if file
                    .extension()
                    .is_some_and(|ending| ending.eq_ignore_ascii_case("mmd"))
                {
                    let place = format!("{}/{}", name(owner.file_name()), name(folder.file_name()));
                    found.push((place, name(file.file_stem())));
                }
            }
        }
    }
    found
}

/// How it is with the glass of a cab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Case {
    /// Those found in the model go over what the driver looks through.
    Model,
    /// Those found in the model go over the glass beside it.
    Beside,
    /// The model has none, and our own go over what the driver looks through.
    Own,
    /// Those of the content have blades or a picture of their field.
    Content,
    /// No glass is found before the driver, so nothing lies on it either.
    NoGlass,
    /// There is glass, and nothing wipes it.
    Blind,
}

type Done = Mutex<HashSet<(String, [u32; 3])>>;

/// How the wipers of the models go, of all cabs.
#[derive(Default)]
struct Ways {
    /// How deep each goes into what stands still, more than where the model has it, metres, and how far from its axle that is.
    depths: Vec<(f32, f32, String)>,
    /// How near two of one end come to each other, metres: on their way, and where they turn back.
    pairs: Vec<([f32; 2], String)>,
    /// How far each turns, radians.
    turns: Vec<(f32, String)>,
    /// How far the parts of each come apart, metres.
    torn: Vec<(f32, String)>,
}

impl Ways {
    fn add(&mut self, models: &[&Model], glass: &GlassOfCab, wipers: &[Wiper], name: &str) {
        for (wiper, depth) in wipers.iter().zip(depths(models, glass, wipers)) {
            self.depths.push((depth.more, depth.from_pivot, name.to_owned()));
            self.turns.push((wiper.turn.abs(), name.to_owned()));
            self.torn.push((torn(models, wiper), name.to_owned()));
        }
        for (number, one) in wipers.iter().enumerate() {
            for other in &wipers[number + 1..] {
                // where the model has them they may cross
                let away = [4..=20, 20..=24].map(|places| nearest(one, other, places));
                self.pairs.push((away, name.to_owned()));
            }
        }
    }

    /// Tells the worst ones, and what is wrong with them all.
    fn faults(&mut self) -> Vec<String> {
        self.depths.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.turns.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (more, from_axle, name) in self.depths.iter().take(12) {
            println!(
                "{:.0} mm deep at {from_axle:.2} m from the axle: {name}",
                more * 1000.0
            );
        }
        for (turn, name) in self.turns.iter().take(12) {
            println!("only {:.0} degrees: {name}", turn.to_degrees());
        }
        let mut faults = Vec::new();
        self.torn.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (away, name) in self.torn.iter().filter(|(away, _)| *away > 0.03) {
            faults.push(format!("its parts come {away:.3} m apart: {name}"));
        }
        for ([between, end], name) in &self.pairs {
            if *between < 0.09 || *end < 0.035 {
                faults.push(format!("two come as near as {between:.3} and {end:.3} m: {name}"));
            }
        }
        // the hub of an axle often lies in the body already
        let blades = self
            .depths
            .iter()
            .filter(|(more, from_axle, _)| *more > 0.012 && *from_axle > 0.25);
        let blades = blades.count();
        println!(
            "{} wipers, {blades} of them with the blade in something",
            self.depths.len()
        );
        if blades * 100 > self.depths.len() {
            faults.push(format!("{blades} of {} go into something", self.depths.len()));
        }
        faults
    }
}

fn look(
    files: &Vfs,
    folder: &str,
    definition: &str,
    known: &Done,
    ways: &Mutex<Ways>,
) -> Vec<(Case, bool, String)> {
    let diagnostics = Arc::new(Diagnostics::default());
    let Ok(kind) = VehicleKind::read(files, &vehicle(folder, definition), &diagnostics) else {
        return Vec::new();
    };
    let materials = Materials::new(
        files.clone(),
        rsz_model::Conditions::default(),
        Arc::clone(&diagnostics),
    );
    let shelf = ModelShelf::default();
    let wipers = Wipers::of(&kind, files, &materials, &shelf, &diagnostics);
    let cabs = &kind.def.mmd.cabs;
    let mut found = Vec::new();
    for (number, end, cab) in [(1, End::Front, &cabs.front), (2, End::Rear, &cabs.rear)] {
        let Some((cab, eyes)) = cab.as_ref().and_then(|cab| Some((cab, cab.eyes()?))) else {
            continue;
        };
        if cab.controls.is_empty() {
            continue;
        }
        let own = kind
            .models
            .iter()
            .filter(|(which, _)| *which == VehicleModel::Cab(number));
        let any = kind
            .models
            .iter()
            .filter(|(which, _)| matches!(which, VehicleModel::Cab(_)));
        let Some((_, path)) = own.chain(any).next() else {
            continue;
        };
        let body = kind.models.iter().find(|(which, _)| *which == VehicleModel::Main);
        if !known.lock().expect("no panic").insert((
            format!("{path} {:?} {number}", body.map(|(_, path)| path)),
            eyes.map(f32::to_bits),
        )) {
            continue;
        }
        let glass_of = |path: &str, skin| {
            let loaded = kind
                .load_model(files, &materials, &shelf, path, &diagnostics)
                .ok()?;
            let loaded = dress_glass(loaded, skin);
            let field = loaded.materials.iter().any(|(name, spec)| {
                let spec = spec
                    .as_ref()
                    .filter(|_| rsz_app::stage::effects::known::is_wet(name));
                spec.is_some_and(|spec| spec.material.texture(2, "wipermask").is_some())
            });
            let glass = GlassOfCab::find(&loaded.model, |_| None);
            let blades = Known::of_vehicle(&loaded.model, &kind).blades.len();
            Some((glass, field, blades, loaded.model))
        };
        let no_skin = [None, None, None, None];
        let of_cab = glass_of(path, None);
        let of_body = body.and_then(|(_, path)| glass_of(path, Some(&no_skin)));
        let models: Vec<_> = [&of_cab, &of_body]
            .into_iter()
            .flatten()
            .map(|(.., model)| model.clone())
            .collect();
        let of_cab = of_cab.filter(|(glass, ..)| !glass.panes.is_empty());
        let has_field = of_cab.as_ref().is_some_and(|(_, field, ..)| *field);
        let blades = of_body.as_ref().map_or(0, |(_, _, blades, _)| *blades);
        let Some((glass, ..)) = of_cab.or(of_body) else {
            continue;
        };
        if has_own(&kind.def) {
            let models: Vec<&Model> = models.iter().map(|model| &**model).collect();
            let own = find(&models, &glass, Vec3::from(eyes), end);
            let name = format!("{folder}/{definition} cab {number}");
            ways.lock().expect("no panic").add(&models, &glass, &own, &name);
        }
        let view = arms::view(&glass, Vec3::from(eyes), end);
        let arms = &glass.arms_of(&kind)[end.index()];
        let case = match view {
            None => Case::NoGlass,
            Some(view) if wipers.at(end).any(|wiper| wiper.wipes(view)) => Case::Model,
            Some(_) if wipers.at(end).next().is_some() => Case::Beside,
            Some(view) if has_own(&kind.def) => {
                if arms.first().is_some_and(|arm| arm.wipes(&glass, view)) {
                    Case::Own
                } else {
                    Case::Blind
                }
            }
            Some(_) if has_field || blades > 0 => Case::Content,
            Some(_) => Case::Blind,
        };
        let has_switch = cab.controls.iter().any(|control| {
            matches!(
                control.shows,
                Shows::Control(Control::WipersSwitch | Control::WiperSwitch(_))
            )
        });
        if std::env::var_os("RSZ_ONLY").is_some() {
            println!("{folder}/{definition} cab {number}, eyes {eyes:?}, looks through {view:?}");
            for pane in glass.panes.list() {
                let (at, out, half) = (pane.centre, pane.out, pane.half);
                println!(
                    "    a pane at {at:.2}, out {out:.2}, half {half:.2}, {:.2} m2",
                    pane.area
                );
            }
            for wiper in wipers.at(end) {
                let (pivot, turn) = (wiper.pivot, wiper.turn.to_degrees());
                println!(
                    "    a wiper turns at {pivot:.2} by {turn:.0} degrees, rods: {}",
                    wiper.has_rods
                );
            }
            println!("    our own: {arms:.2?}");
        }
        let wide = view.map_or(0, |_| arms.len());
        let panes = glass.panes.list().len();
        found.push((
            case,
            has_switch,
            format!("{folder}/{definition} cab {number}: {wide} arms, {panes} panes, eyes {eyes:?}"),
        ));
    }
    found
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn every_driver_has_wipers_before_his_eyes() {
    let Some(game) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let only = std::env::var("RSZ_ONLY").unwrap_or_default().to_lowercase();
    let files = mount(&game, None, None, false).expect("the folder of the game");
    let mut all = all(&game);
    all.retain(|(folder, name)| format!("{folder}/{name}").to_lowercase().contains(&only));
    let (next, known, found) = (AtomicUsize::new(0), Done::default(), Mutex::new(Vec::new()));
    let ways = Mutex::new(Ways::default());
    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                while let Some((folder, name)) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let own = look(&files, folder, name, &known, &ways);
                    found.lock().expect("no panic").extend(own);
                }
            });
        }
    });
    let mut found = found.into_inner().expect("no panic");
    found.sort();
    let count = |case: Case| found.iter().filter(|(own, ..)| *own == case).count();
    for (case, _, name) in found.iter().filter(|(case, ..)| *case != Case::Model) {
        println!("{case:?}: {name}");
    }
    let knobs = found.iter().filter(|(_, has_switch, _)| *has_switch).count();
    let [model, beside, own] = [Case::Model, Case::Beside, Case::Own].map(count);
    let [content, none, blind] = [Case::Content, Case::NoGlass, Case::Blind].map(count);
    println!(
        "{} definitions, {} different cabs: {content} with wipers of the definition, {model} with those of the model, {beside} with those beside the view, \
         {own} with our own",
        all.len(),
        found.len()
    );
    println!("{none} without glass before the driver, {blind} blind; {knobs} have a switch to click");
    assert!(
        !only.is_empty() || (own + beside) * 20 <= model,
        "the wipers of the models are missed: {own} and {beside}, {model} found"
    );
    assert!(
        blind * 50 <= found.len(),
        "{blind} of {} drivers can't see out",
        found.len()
    );
    let faults = ways.into_inner().expect("no panic").faults();
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
