// SPDX-License-Identifier: MPL-2.0
//! From the simulation to the picture: whatever a running world moves, shows, hides or lights in the models of a vehicle has to be a
//! part of its own once the model is ready for the card, or the player never sees it.
//!
//! For all vehicles of an installation: `cargo test -p rsz-app --lib seen_tests -- --ignored --nocapture`, with `RSZ_MASZYNA_DIR`,
//! `RSZ_SCRATCH` for the sceneries it writes, and `RSZ_ONLY` for those whose path has this in it.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use rsz_core::{PlayerId, VehicleId};
use rsz_model::{Kind as Shape, Passes, SubmodelId};
use rsz_render::material::ModelMaterials;
use rsz_sim::net::Terms;
use rsz_sim::{Action, walker_of};
use rsz_vfs::Vfs;

use super::*;
use crate::content::files::{mount, own_world};
use crate::content::models::{LoadedModel, prepare};
use crate::content::{Watch, Wish};
use crate::stage::controls::{apart, turning_below};
use crate::stage::trains::look_of;
use crate::world::scene::VehicleModel;

/// The name of the vehicle in the sceneries written here.
const TRIED: &str = "tried";

/// A world with a player at the desk of a vehicle, if that has one.
pub(super) struct Trial {
    pub world: RunningWorld,
    pub id: VehicleId,
    /// Whether they sit there, and why not.
    pub sits: Result<(), rsz_sim::Refusal>,
}

impl Trial {
    pub fn begin(files: &Vfs, scenery: &str, vehicle: &str, cab: u8) -> Result<Self, String> {
        let wish = Wish {
            scenery: scenery.into(),
            seed: 1,
            ..Wish::default()
        };
        let content = Content::load(files.clone(), &wish, &Watch::default());
        let content = Arc::new(content.map_err(|error| format!("{error:?}"))?);
        let simulated = making::read(&content, &Watch::default()).map_err(|error| error.en)?;
        let rules = crate::session::rules::of(&Default::default());
        let mut simulation = Simulation::new(&simulated, rules);
        let me = simulation.enter_alone("Player", DVec3::ZERO, 0.0);
        let id = simulation
            .vehicles()
            .find(&vehicle.to_lowercase())
            .ok_or("it isn't there")?;
        simulation.seat_person(walker_of(me), id, cab);
        let sits = simulation.act(me, &Action::TakeCab { vehicle: id, cab });
        let terms = Terms::of(&content.simulated_wish, simulation.rules(), 0);
        let kinds = Kinds::new(&content);
        let rules = RulesFacts {
            chosen: Default::default(),
            locked: false,
            debug: false,
        };
        let saver = Saver::new(None, terms);
        let ears = Arc::new(noises::Ears::default());
        let mut world = RunningWorld::new(&content, Party::alone(simulation), kinds, saver, &ears, rules);
        world.me = PlayerId(0);
        let mut trial = Self { world, id, sits };
        trial.go(0.1);
        Ok(trial)
    }

    /// The time goes on \[s\].
    pub fn go(&mut self, seconds: f64) {
        for _ in 0..(seconds / FRAME).round().max(1.0) as u32 {
            self.world.simulation.step();
        }
        self.world.look_over(true);
    }

    pub fn kind(&self) -> Arc<VehicleKind> {
        Arc::clone(&self.world.kept[&self.id].kind)
    }

    pub fn scene(&mut self) -> Scene {
        let mut scene = Scene::default();
        self.world.show(&mut scene);
        scene
    }

    pub fn load(&self, path: &str) -> Option<LoadedModel> {
        let content = &self.world.content;
        let shelf = &content.shelf;
        let kind = &self.world.kept[&self.id].kind;
        kind.load_model(
            &content.files,
            &content.materials,
            shelf,
            path,
            &content.diagnostics,
        )
        .ok()
    }
}

/// The triangles below a submodel, itself included: as the file has them, and as they follow it on the card.
fn below(loaded: &LoadedModel, ready: &rsz_render::PreparedModel, top: SubmodelId) -> [usize; 2] {
    let branch: HashSet<u32> = loaded.model.branch(top).map(|id| id.index() as u32).collect();
    let of_file = loaded
        .model
        .iter()
        .filter(|(id, _)| branch.contains(&(id.index() as u32)));
    let of_file = of_file.map(|(_, submodel)| match &submodel.kind {
        Shape::Mesh(geometry) if submodel.passes != Passes::None => geometry.indices().len() / 3,
        _ => 0,
    });
    let on_card = ready.parts().iter();
    let on_card = on_card.filter(|part| part.submodel.is_some_and(|own| branch.contains(&own)));
    [
        of_file.sum(),
        on_card.map(|part| part.index_count as usize / 3).sum(),
    ]
}

/// What was found in a vehicle.
#[derive(Default)]
pub(super) struct Findings {
    /// The submodels asked for and looked at.
    pub looked_at: usize,
    /// Names, each with the model it is in: melted into what is around them.
    pub melted: BTreeSet<(VehicleModel, String)>,
    /// Asked for by the state of the vehicle, in none of its models.
    pub nowhere: BTreeSet<String>,
    /// The file of each model, the submodels kept apart and those asked for: two vehicles may have one file.
    pub models: Vec<(String, BTreeSet<u32>, BTreeSet<u32>)>,
    /// Names two submodels of a model have, of which the original moves the first only.
    pub twice: BTreeSet<(VehicleModel, String)>,
}

/// Looks for what the world asks of the models of a vehicle in vain.
pub(super) fn look_at(trial: &mut Trial) -> Findings {
    let mut findings = Findings::default();
    let scene = trial.scene();
    let vehicle = scene.vehicle(trial.id).expect("it is there");
    let kind = trial.kind();
    let load = kind.model_of_load(vehicle.works.load.kind.as_deref());
    let load = load.map(|path| (VehicleModel::Load, path.to_owned()));
    let files: Vec<_> = kind.models.iter().cloned().chain(load).collect();
    let mut there: HashSet<String> = HashSet::new();
    for (which, path) in &files {
        let Some(loaded) = trial.load(path) else { continue };
        let own = apart(&kind, &loaded.model, kind.is_load(path));
        let alone = |id: u32, _: &str| own.contains(&id);
        let ready = prepare(&loaded, &ModelMaterials::default(), &alone);
        let (_, states) = look_of(
            &loaded.info,
            *which,
            vehicle,
            &scene,
            true,
            None,
            &mut Default::default(),
        );
        // the light of a room shines on all in it: what is joined within the room gets it too
        let lit: HashSet<u32> = states.iter().map(|state| state.submodel).collect();
        let within = |id: u32| {
            let own = loaded.model.iter().nth(id as usize);
            own.and_then(|(_, own)| own.parent())
                .is_some_and(|above| lit.contains(&(above.index() as u32)))
        };
        let states = states
            .iter()
            .filter(|state| state.visible.is_some() || !within(state.submodel));
        let mut asked: BTreeSet<u32> = states.map(|state| state.submodel).collect();
        asked.extend(turning_below(&kind, &loaded.model));
        for part in vehicle.parts.iter().filter(|part| part.model == *which) {
            let found = loaded.info.tree.find_all(&part.submodel);
            let found: Vec<_> = found.into_iter().collect();
            if !found.is_empty() {
                there.insert(part.submodel.to_lowercase());
            }
            if found.len() > 1 {
                findings.twice.insert((*which, part.submodel.to_string()));
            }
            asked.extend(found.first().map(|id| id.index() as u32));
        }
        let kept = own.iter().copied();
        let kept = kept.chain(
            (0_u32..)
                .zip(loaded.model.iter())
                .filter_map(|(number, (_, submodel))| submodel.animated.then_some(number)),
        );
        findings
            .models
            .push((path.clone(), kept.collect(), asked.clone()));
        for (id, submodel) in loaded.model.iter() {
            if !asked.contains(&(id.index() as u32)) {
                continue;
            }
            findings.looked_at += 1;
            let [of_file, on_card] = below(&loaded, &ready, id);
            if of_file != on_card {
                findings.melted.insert((*which, submodel.name.clone()));
            }
        }
    }
    let parts = vehicle.parts.iter();
    let lost = parts.filter(|part| !there.contains(&part.submodel.to_lowercase()));
    findings
        .nowhere
        .extend(lost.map(|part| part.submodel.to_string()));
    findings
}

/// A kind of vehicles, and two sets of the submodels it has in a model.
type Marks = (String, BTreeSet<u32>, BTreeSet<u32>);

#[test]
fn whatever_the_world_changes_in_our_own_vehicles_is_a_part_of_its_own() {
    let files = mount(&own_world().expect("our own world"), None, None, false).expect("its files");
    for vehicle in ["TEK4-007", "TWP2-011", "TWE1-0231", "TWK1-0417"] {
        let mut trial = Trial::begin(&files, "testowo_jazda.scn", vehicle, 1).expect("a world");
        assert_eq!(trial.sits.is_ok(), vehicle.starts_with("TEK4"), "{vehicle}");
        let found = look_at(&mut trial);
        assert!(found.looked_at > 5, "{vehicle}: {}", found.looked_at);
        assert!(found.melted.is_empty(), "{vehicle}: {:?}", found.melted);
        assert!(found.nowhere.is_empty(), "{vehicle}: {:?}", found.nowhere);
    }
}

/// A definition of the installation: its folder below `dynamic/`, its name and a load it takes.
struct Entry {
    folder: String,
    name: String,
    load: Option<String>,
    /// The others of its unit, if it is of one: before it and behind it, each with its coupling to the next.
    unit: [Vec<Member>; 2],
}

/// A vehicle of a train: its folder, its definition and its coupling with the next one.
type Member = (String, String, u32);
/// The coupling by a control cable, which makes a unit of vehicles.
const CONTROL: u32 = 4;
/// Longer ones are trains and not units.
const LONGEST_UNIT: usize = 8;

/// The units the trains of the sceneries have: for each vehicle the shortest one it is in, and its place there.
fn units(game: &Path) -> BTreeMap<(String, String), (Vec<Member>, usize)> {
    let mut all: BTreeMap<(String, String), (Vec<Member>, usize)> = BTreeMap::new();
    for entry in std::fs::read_dir(game.join("scenery"))
        .into_iter()
        .flatten()
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().to_lowercase();
        if !name.ends_with(".scn") {
            continue;
        }
        let text = std::fs::read(entry.path()).unwrap_or_default();
        let text = String::from_utf8_lossy(&text).to_lowercase().replace('\\', "/");
        let mut unit: Vec<Member> = Vec::new();
        for line in text.lines() {
            let mut words = line
                .split_whitespace()
                .skip_while(|word| *word != "dynamic")
                .skip(1);
            let member = (|| {
                let (folder, name) = (words.next()?, words.nth(1)?);
                let coupling = words.nth(2)?.split('.').next()?.parse().ok()?;
                Some((folder.trim_matches('/').to_owned(), name.to_owned(), coupling))
            })();
            let is_joined = unit
                .last()
                .is_some_and(|(_, _, coupling)| coupling & CONTROL != 0);
            if !is_joined || member.is_none() {
                let whole = std::mem::take(&mut unit);
                for (at, (folder, name, _)) in whole.iter().enumerate() {
                    let known = all.get(&(folder.clone(), name.clone()));
                    let is_shorter = known.is_none_or(|(known, _)| whole.len() < known.len());
                    if (2..=LONGEST_UNIT).contains(&whole.len()) && is_shorter {
                        all.insert((folder.clone(), name.clone()), (whole.clone(), at));
                    }
                }
            }
            unit.extend(member);
        }
    }
    all
}

/// A straight track with a wire over it, and the vehicle with its unit on it, ready to go.
fn scenery(entry: &Entry, driver: &str) -> String {
    let others = |side: usize| -> String {
        let all = entry.unit[side].iter().enumerate();
        let all = all.map(|(number, (folder, name, coupling))| {
            format!("node -1 0 other{side}{number} dynamic {folder} none {name} 0 nobody {coupling} 0 enddynamic\n")
        });
        all.collect()
    };
    // the coupling of the vehicle itself is behind it
    let own = entry.unit[1].first().map_or(0, |_| 247);
    let load = match &entry.load {
        Some(load) => format!("5 {load}"),
        None => "0".to_owned(),
    };
    format!(
        "atmo 0.6 0.74 0.9 900 4000 0.72 0.8 0.88 0.25 endatmo\ntime 10:00 6:00 19:30 endtime\n\
         node -1 0 way track normal 600 1.435 0.15 25 20 0 flat vis\nrail 2.4 bed 0.35 0.75 0.6\n\
         0 0.2 -300 0\n0 0 0\n0 0 0\n0 0.2 300 0\n0\nendtrack\n\
         node -1 0 feeder tractionpowersource -16 0 0 3300 0 0.1 3500 5 3 15 end\n\
         node -1 0 wire traction feeder 3300 3000 0.01 cu 12 0\n0 5.8 -300\n0 5.8 300\n0 7.1 -300\n0 7.1 300\n\
         0.5 8 2 0 vis endtraction\nFirstInit\n\
         trainset none way 450 0.1\n{}\
         node -1 0 {TRIED} dynamic {} none {} 0 {driver} {own} {load} enddynamic\n{}endtrainset\n",
        others(0),
        entry.folder,
        entry.name,
        others(1)
    )
}

/// All definitions there are, a scenery for each written into a folder which lies over the installation.
pub(super) struct Installation {
    pub files: Vfs,
    pub entries: Vec<(String, String)>,
}

impl Installation {
    /// None without an installation.
    pub fn find() -> Option<Self> {
        let game = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from)?;
        let scratch = std::env::var_os("RSZ_SCRATCH").map_or_else(std::env::temp_dir, PathBuf::from);
        let over = tempfile::Builder::new()
            .prefix("seen")
            .tempdir_in(scratch)
            .expect("a folder");
        let over = over.keep();
        std::fs::create_dir_all(over.join("scenery")).expect("a folder");
        let bare = mount(&game, None, None, false).expect("the installation");
        let only = std::env::var("RSZ_ONLY").unwrap_or_default().to_lowercase();
        let mut entries = Vec::new();
        let units = units(&game);
        for (folder, name) in definitions(&game) {
            let label = format!("{folder}/{name}");
            if !label.to_lowercase().contains(&only) {
                continue;
            }
            let file = format!("seen{}", entries.len());
            let load = load_of(&bare, &folder, &name);
            let unit = units.get(&(folder.to_lowercase(), name.clone())).cloned();
            let (whole, at) = unit.unwrap_or_default();
            let behind = whole.get(at + 1..).unwrap_or_default().to_vec();
            let unit = [whole[..at].to_vec(), behind];
            let entry = Entry {
                folder,
                name,
                load,
                unit,
            };
            for (cab, driver) in [(1, "headdriver"), (2, "reardriver")] {
                let path = over.join("scenery").join(format!("{file}_{cab}.scn"));
                std::fs::write(path, scenery(&entry, driver)).expect("a file");
            }
            entries.push((label, file));
        }
        Some(Self {
            files: mount(&game, Some(&over), None, false).expect("the installation"),
            entries,
        })
    }

    /// Does something with each vehicle, on eight threads.
    pub fn each(&self, cab: u8, work: impl Fn(&str, Result<Trial, String>) + Sync) {
        let next = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    while let Some((label, file)) = self.entries.get(next.fetch_add(1, Ordering::Relaxed)) {
                        let file = format!("{file}_{cab}.scn");
                        work(label, Trial::begin(&self.files, &file, TRIED, cab));
                    }
                });
            }
        });
    }
}

fn load_of(files: &Vfs, folder: &str, name: &str) -> Option<String> {
    let source = rsz_vehicle_def::VehicleSource {
        folder: &format!("dynamic/{folder}/"),
        type_name: name,
        name,
        skin: "none",
    };
    let def = rsz_vehicle_def::read_vehicle(files, source, None, &Default::default()).ok()?;
    Some(def.fiz.load.accepted.first()?.name.clone())
}

pub(super) fn definitions(game: &Path) -> Vec<(String, String)> {
    let mut found = Vec::new();
    let mut folders = vec![(game.join("dynamic"), String::new())];
    while let Some((folder, path)) = folders.pop() {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let below = if path.is_empty() {
                name.clone()
            } else {
                format!("{path}/{name}")
            };
            if entry.path().is_dir() {
                folders.push((entry.path(), below));
            } else if let Some(stem) = name.to_lowercase().strip_suffix(".mmd") {
                found.push((path.clone(), stem.to_owned()));
            }
        }
    }
    found.sort();
    found
}

/// Counts of findings, each with some of the vehicles it is in.
#[derive(Default)]
pub(super) struct Tally(Mutex<BTreeMap<String, (usize, Vec<String>)>>);

impl Tally {
    pub fn add(&self, what: String, vehicle: &str) {
        let mut all = self.0.lock().expect("no panic");
        let (count, some) = all.entry(what).or_default();
        *count += 1;
        if some.len() < 3 {
            some.push(vehicle.to_owned());
        }
    }

    pub fn print(&self, title: &str) -> usize {
        let all = self.0.lock().expect("no panic");
        println!("== {title}: {}", all.len());
        for (what, (count, some)) in &*all {
            println!("{count:5} {what}: {}", some.join(", "));
        }
        all.len()
    }
}

#[test]
#[ignore = "needs a MaSzyna installation"]
fn whatever_the_world_changes_in_any_vehicle_is_a_part_of_its_own() {
    let Some(all) = Installation::find() else { return };
    let [melted, nowhere, twice, failed, desks, bare] = std::array::from_fn(|_| Tally::default());
    let looked_at = AtomicUsize::new(0);
    let shared: Mutex<BTreeMap<String, Vec<Marks>>> = Mutex::default();
    all.each(1, |label, trial| {
        let mut trial = match trial {
            Ok(trial) => trial,
            Err(why) => return failed.add(why, label),
        };
        if let Err(why) = trial.sits {
            let kind = trial.kind();
            let named = kind.def.mmd.cabs.front.as_ref();
            if let Some(controls) = named.map(|cab| cab.controls.len()).filter(|count| *count > 0) {
                let powered = kind.def.fiz.body.power > 0.0;
                desks.add(
                    format!(
                        "{why:?}, power: {powered}, more than ten controls: {}",
                        controls > 10
                    ),
                    label,
                );
            }
        }
        if !trial
            .kind()
            .models
            .iter()
            .any(|(which, _)| *which == VehicleModel::Main)
        {
            // a file which others include
            return bare.add("it has no model".to_owned(), label);
        }
        let found = look_at(&mut trial);
        looked_at.fetch_add(found.looked_at, Ordering::Relaxed);
        for (path, kept, asked) in found.models {
            let mut shared = shared.lock().expect("no panic");
            let known = shared.entry(path).or_default();
            if !known
                .iter()
                .any(|(_, own, wanted)| *own == kept && *wanted == asked)
            {
                known.push((label.to_owned(), kept, asked));
            }
        }
        for (which, name) in found.melted {
            melted.add(format!("{which:?} {}", name.to_lowercase()), label);
        }
        for name in found.nowhere {
            nowhere.add(name.to_lowercase(), label);
        }
        for (which, name) in found.twice {
            twice.add(format!("{which:?} {}", name.to_lowercase()), label);
        }
    });
    let others = Tally::default();
    for (path, users) in shared.into_inner().expect("no panic") {
        for (first, kept, _) in &users {
            for (second, own, asked) in &users {
                let lost = asked
                    .iter()
                    .filter(|id| own.contains(id) && !kept.contains(id))
                    .count();
                if lost > 0 {
                    others.add(path.clone(), &format!("{second} after {first}: {lost}"));
                }
            }
        }
    }
    others.print("melted when another vehicle with the same model came first");
    println!(
        "{} vehicles, {} submodels",
        all.entries.len(),
        looked_at.load(Ordering::Relaxed)
    );
    failed.print("not read");
    bare.print("not seen");
    desks.print("without a desk");
    twice.print("two of one name");
    let lost = nowhere.print("asked for and nowhere");
    let still = melted.print("melted");
    assert_eq!((still, lost), (0, 0));
}
