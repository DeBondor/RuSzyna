// SPDX-License-Identifier: MPL-2.0
//! What the events of sceneries do to models is seen: the submodel they move goes in the picture with all that hangs on it, the lights
//! and the skins they set are there, and what they hide can be hidden.
//!
//! For all sceneries of an installation: `cargo test -p rsz-app --test scenery_events -- --ignored --nocapture`, with `RSZ_MASZYNA_DIR`;
//! `RSZ_SCENERY` picks those with that word in their names, `RSZ_FINDINGS` is a file for the whole list.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use rsz_app::content::files::mount;
use rsz_app::content::materials::Materials;
use rsz_app::content::models::{LoadedModel, Purpose, load, material_folder, model_file, prepare};
use rsz_model::{ClockTime, Kind, Motion, Surface, Surroundings};
use rsz_render::PreparedModel;
use rsz_render::material::ModelMaterials;
use rsz_scenery::{Action, Animation, Entry, Item, Lines, Name, Options, Sources, Triangles, Visitor};
use rsz_text::Diagnostics;
use rsz_vfs::Vfs;

/// The entries of a scenery without its shapes.
#[derive(Default)]
struct Entries(Vec<Entry>);

impl Visitor for Entries {
    fn entry(&mut self, entry: Entry) {
        self.0.push(entry);
    }
    fn triangles(&mut self, _: Triangles) {}
    fn lines(&mut self, _: Lines) {}
}

/// Something an event does to a model, wherever it is asked for.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Asked {
    Move(String),
    Light(usize),
    Skin(u8),
    Text,
}

/// What became of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
enum Outcome {
    Seen,
    /// The original shows nothing either: the model has no such thing.
    Nothing(&'static str),
    /// Only the original shows it.
    Lost(&'static str),
}

struct Game {
    files: Vfs,
    materials: Materials,
    diagnostics: Arc<Diagnostics>,
}

impl Game {
    fn new(folder: &Path) -> Self {
        let files = mount(folder, None, None, false).expect("the folder of the game");
        let diagnostics = Arc::new(Diagnostics::default());
        let conditions = rsz_model::Conditions::default();
        Self {
            materials: Materials::new(files.clone(), conditions, Arc::clone(&diagnostics)),
            files,
            diagnostics,
        }
    }

    fn entries(&self, scenery: &str) -> Result<Vec<Entry>, String> {
        let mut entries = Entries::default();
        let options = Options {
            geometry: false,
            ..Options::default()
        };
        let sources = Sources::of_vfs(&self.files);
        rsz_scenery::read_from(&sources, scenery, &options, &self.diagnostics, &mut entries)
            .map_err(|error| error.to_string())?;
        Ok(entries.0)
    }

    /// A model as the stage has it, given the submodels events move. Without `free` only what its file says can move.
    fn model(&self, name: &str, moved: &HashSet<String>, free: bool) -> Option<(LoadedModel, PreparedModel)> {
        let path = model_file(&self.files, name)?;
        let mut loaded = load(
            &self.files,
            &self.materials,
            &path,
            &material_folder(name),
            Purpose::Scenery,
            &self.diagnostics,
        )
        .ok()?;
        if free {
            loaded.let_move(moved);
        }
        let named = ModelMaterials::default();
        let prepared = prepare(&loaded, &named, &|_, name| moved.contains(&name.to_lowercase()));
        Some((loaded, prepared))
    }
}

/// Whether what hangs on a submodel goes with it, and nothing else does.
fn moves(loaded: &LoadedModel, prepared: &PreparedModel, name: &str) -> Outcome {
    let tree = &loaded.info.tree;
    let Some(id) = tree.find(name) else {
        return Outcome::Nothing("no such submodel");
    };
    let branch: BTreeSet<u32> = tree.branch(id).map(|id| id.index() as u32).collect();
    let is_drawn = |id: &u32| {
        loaded.model.iter().any(|(own, submodel)| {
            let has_shape = match &submodel.kind {
                Kind::Mesh(geometry) => !geometry.indices().is_empty(),
                Kind::Stars(_) | Kind::Light(_) => true,
                _ => false,
            };
            own.index() as u32 == *id && has_shape && submodel.passes != rsz_model::Passes::None
        })
    };
    if !branch.iter().any(is_drawn) {
        return Outcome::Nothing("nothing to be seen in the submodel");
    }
    let now = Surroundings {
        time: ClockTime::from_seconds(0.0),
        latitude_degrees: 52.0,
    };
    let motion = Motion::RotateXyz {
        degrees: [20.0, 30.0, 40.0].into(),
        offset: [1.0, 2.0, 3.0].into(),
    };
    let rest = tree.pose(&now, |_| Motion::None);
    let moved = tree.pose(&now, |own| if own == id { motion } else { Motion::None });
    if rest[id.index()].abs_diff_eq(moved[id.index()], 1e-4) {
        return Outcome::Lost("the submodel can't move");
    }
    let stays = |place: Option<u32>| match place {
        Some(place) => rest[place as usize].abs_diff_eq(moved[place as usize], 1e-4),
        None => true,
    };
    let melted = prepared
        .parts()
        .iter()
        .any(|part| branch.contains(&part.origin) && stays(part.submodel));
    let own = |part: &rsz_render::mesh::Part| part.submodel.is_some_and(|own| branch.contains(&own));
    let shapes = tree.branch(id).filter(|id| match &loaded.model[*id].kind {
        Kind::Mesh(geometry) => !geometry.indices().is_empty(),
        _ => false,
    });
    let corners: usize = shapes
        .filter(|id| loaded.model[*id].passes != rsz_model::Passes::None)
        .filter_map(|id| Some(loaded.model[id].geometry()?.indices().len()))
        .sum();
    let drawn: u32 = prepared
        .parts()
        .iter()
        .filter(|part| own(part))
        .map(|part| part.index_count)
        .sum();
    if melted || drawn as usize != corners {
        return Outcome::Lost("melted into what stands still");
    }
    Outcome::Seen
}

fn lights(loaded: &LoadedModel, prepared: &PreparedModel, number: usize) -> Outcome {
    let parts = loaded.info.lights.get(number).copied().unwrap_or_default();
    if parts == [None; 2] {
        return Outcome::Nothing("no such light");
    }
    let mut drawn = false;
    for part in parts.into_iter().flatten() {
        let id = loaded
            .model
            .iter()
            .find(|(id, _)| id.index() as u32 == part)
            .expect("it is there")
            .0;
        let below: BTreeSet<u32> = loaded.model.branch(id).map(|id| id.index() as u32).collect();
        for shape in prepared.parts() {
            drawn |= below.contains(&shape.origin);
            if below.contains(&shape.origin) && !shape.submodel.is_some_and(|own| below.contains(&own)) {
                return Outcome::Lost("melted into what stands still");
            }
        }
    }
    let _ = drawn;
    Outcome::Seen
}

fn outcome(loaded: &LoadedModel, prepared: &PreparedModel, asked: &Asked) -> Outcome {
    match asked {
        Asked::Move(name) => moves(loaded, prepared, name),
        Asked::Light(number) => lights(loaded, prepared, *number),
        Asked::Skin(slot) => {
            let is_it = |surface: &Surface| matches!(surface, Surface::Skin(skin) if skin.index() + 1 == usize::from(*slot));
            if loaded.model.iter().any(|(_, submodel)| is_it(&submodel.surface)) {
                Outcome::Seen
            } else {
                Outcome::Nothing("no surface with that skin")
            }
        }
        Asked::Text if loaded.info.displays.is_empty() => Outcome::Nothing("no display"),
        Asked::Text => Outcome::Seen,
    }
}

/// What the events of a scenery ask of its models, by the names of their files; and all else they do, counted.
#[derive(Default)]
struct Wishes {
    models: BTreeMap<String, BTreeSet<Asked>>,
    others: BTreeMap<String, usize>,
    missing: BTreeSet<String>,
}

fn wishes(entries: &[Entry]) -> Wishes {
    let mut models: HashMap<Name, Name> = HashMap::new();
    let mut tracks: HashSet<Name> = HashSet::new();
    let mut wires: HashSet<Name> = HashSet::new();
    let mut sounds: HashSet<Name> = HashSet::new();
    for entry in entries {
        match &entry.item {
            Item::Model(model) => {
                if let Some(name) = &model.node.name {
                    models.insert(name.clone(), model.model.clone());
                }
            }
            Item::Track(track) => tracks.extend(track.node.name.clone()),
            Item::Traction(wire) => wires.extend(wire.node.name.clone()),
            Item::Sound(sound) => sounds.extend(sound.node.name.clone()),
            _ => {}
        }
    }
    let mut found = Wishes::default();
    for entry in entries {
        let Item::Event(event) = &entry.item else { continue };
        if event.ignored {
            continue;
        }
        let asked: Vec<Asked> = match &event.action {
            Action::Animation(Animation::Rotate { submodel, .. } | Animation::Translate { submodel, .. }) => {
                vec![Asked::Move(submodel.to_lowercase())]
            }
            Action::Lights(lights) => {
                let given = lights.iter().map_while(|light| *light).enumerate();
                given
                    .filter(|(_, light)| *light != -1.0)
                    .map(|(number, _)| Asked::Light(number))
                    .collect()
            }
            Action::Texture { skin, .. } if skin.starts_with('*') => vec![Asked::Text],
            Action::Texture { slot, .. } => vec![Asked::Skin(*slot)],
            _ => Vec::new(),
        };
        let mut count = |what: &str| *found.others.entry(what.to_owned()).or_default() += 1;
        match &event.action {
            Action::Animation(Animation::Digital { .. }) => count("animation: digital"),
            Action::Animation(Animation::File { .. }) => count("animation: vmd"),
            Action::Animation(Animation::Clip { .. }) => count("animation: clip"),
            Action::Animation(Animation::Channel { .. }) => count("animation: channel"),
            Action::Message(_) => count("message"),
            Action::Visible(shown) => {
                for target in &event.targets {
                    let kind = if models.contains_key(target) {
                        "a model"
                    } else if tracks.contains(target) {
                        "a track"
                    } else if wires.contains(target) {
                        "a wire"
                    } else {
                        "nothing which is there"
                    };
                    count(&format!("visible {shown}: {kind}"));
                }
            }
            Action::Sound { .. } => {
                for target in &event.targets {
                    count(if sounds.contains(target) {
                        "sound: there"
                    } else {
                        "sound: not there"
                    });
                }
            }
            _ => {}
        }
        for target in event.targets.iter().filter(|_| !asked.is_empty()) {
            match models.get(target) {
                Some(model) => found
                    .models
                    .entry(model.to_string())
                    .or_default()
                    .extend(asked.iter().cloned()),
                None => {
                    found.missing.insert(target.to_string());
                }
            }
        }
    }
    found
}

fn moved(asked: &BTreeSet<Asked>) -> HashSet<String> {
    let names = asked.iter().filter_map(|asked| match asked {
        Asked::Move(name) => Some(name.clone()),
        _ => None,
    });
    names.collect()
}

#[test]
fn what_events_do_to_the_models_of_testowo_is_seen() {
    let game = Game::new(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo"));
    let entries = game
        .entries(rsz_app::content::files::OWN_SCENERY)
        .expect("the scenery");
    let mut seen = 0;
    for (name, asked) in wishes(&entries).models {
        let (loaded, prepared) = game.model(&name, &moved(&asked), true).expect("the model");
        for asked in asked {
            assert_eq!(
                outcome(&loaded, &prepared, &asked),
                Outcome::Seen,
                "{name}: {asked:?}"
            );
            seen += 1;
        }
    }
    println!("{seen} things events do to models");
    assert!(seen > 5, "only {seen}");
}

#[test]
fn a_part_whose_file_says_nothing_moves_for_an_event() {
    let submodel = |parent: &str, name: &str, high: f32| {
        format!(
            "Parent: {parent} Type: Mesh Name: {name} Anim: false Ambient: 255 255 255 Diffuse: 255 255 255 Specular: 0 0 0 SelfIllum: false
             Wire: false WireSize: 1.0 Opacity: 100.0 Map: none MaxDistance: -1 MinDistance: 0
             Transform: 1 0 0 0  0 1 0 0  0 0 1 0  0 0 0 1
             NumVerts: 3 1  0 0 {high} 0 0  1 0 {high} 1 0  0 1 {high} 0 1\n"
        )
    };
    let overlay = tempfile::tempdir().expect("a folder");
    let write = |path: &str, text: String| {
        let path = overlay.path().join(path);
        std::fs::create_dir_all(path.parent().expect("its folder")).expect("a folder");
        std::fs::write(path, text).expect("a file");
    };
    write(
        "models/bar.t3d",
        [submodel("none", "post", 0.0), submodel("post", "bar", 1.0)].concat(),
    );
    let scenery = "node -1 0 gate model 0 0 0 0 bar.t3d none endmodel
        event lift animation 0 gate rotate BAR 0 0 80 20 endevent
        FirstInit\n";
    write("scenery/gate.scn", scenery.into());
    let game = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../content/testowo");
    let files = mount(&game, Some(overlay.path()), None, false).expect("the files");
    let wish = rsz_app::content::Wish {
        scenery: "gate.scn".into(),
        ..Default::default()
    };
    let content = rsz_app::content::Content::load(files, &wish, &Default::default()).expect("the scenery");
    let place = &content.places.models[0];
    let path = place.path.as_deref().expect("the model");
    // as the stage takes it
    let loaded = rsz_app::content::footing::scenery_model(&content, path, &place.folder).expect("it");
    let prepared = prepare(&loaded, &ModelMaterials::default(), &|_, name| {
        content.places.is_moved(path, name)
    });
    assert_eq!(moves(&loaded, &prepared, "bar"), Outcome::Seen);
}

/// Of the kinds of models asked for, with the sceneries which ask.
type All = BTreeMap<String, (BTreeSet<Asked>, BTreeSet<String>)>;

#[test]
#[ignore = "needs a MaSzyna installation"]
fn what_events_do_to_the_models_of_every_scenery_is_seen() {
    let Some(folder) = std::env::var_os("RSZ_MASZYNA_DIR").map(PathBuf::from) else {
        return;
    };
    let game = Game::new(&folder);
    let word = std::env::var("RSZ_SCENERY").unwrap_or_default().to_lowercase();
    let mut sceneries: Vec<(u64, String)> = std::fs::read_dir(folder.join("scenery"))
        .expect("the sceneries")
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_one = name.to_lowercase().ends_with(".scn") && name.to_lowercase().contains(&word);
            is_one.then(|| (entry.metadata().map_or(0, |data| data.len()), name))
        })
        .collect();
    sceneries.sort_by(|one, other| other.cmp(one));
    let next = AtomicUsize::new(0);
    let all: Mutex<All> = Mutex::default();
    let others: Mutex<BTreeMap<String, (usize, BTreeSet<String>)>> = Mutex::default();
    let read = AtomicUsize::new(0);
    let work = || {
        while let Some((_, scenery)) = sceneries.get(next.fetch_add(1, Ordering::Relaxed)) {
            let entries = match game.entries(scenery) {
                Ok(entries) => entries,
                Err(error) => {
                    println!("{scenery}: {error}");
                    continue;
                }
            };
            read.fetch_add(1, Ordering::Relaxed);
            let own = wishes(&entries);
            drop(entries);
            let mut all = all.lock().expect("no panic");
            for (name, asked) in own.models {
                let (known, places) = all.entry(name).or_default();
                known.extend(asked);
                places.insert(scenery.clone());
            }
            drop(all);
            let mut others = others.lock().expect("no panic");
            let mut add = |what: String, count: usize| {
                let (known, places) = others.entry(what).or_default();
                *known += count;
                places.insert(scenery.clone());
            };
            own.others.into_iter().for_each(|(what, count)| add(what, count));
            if !own.missing.is_empty() {
                add("a model which isn't there".into(), own.missing.len());
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(work);
        }
    });
    let all: Vec<_> = all.into_inner().expect("no panic").into_iter().collect();
    next.store(0, Ordering::Relaxed);
    let findings: Vec<OnceLock<Vec<(Asked, Outcome, bool)>>> = all.iter().map(|_| OnceLock::new()).collect();
    let check = || {
        loop {
            let number = next.fetch_add(1, Ordering::Relaxed);
            let Some((name, (asked, _))) = all.get(number) else {
                break;
            };
            let names = moved(asked);
            let Some((loaded, prepared)) = game.model(name, &names, true) else {
                let gone = Outcome::Nothing("no file of the model");
                let _ = findings[number].set(
                    asked
                        .iter()
                        .map(|own| (own.clone(), gone.clone(), true))
                        .collect(),
                );
                continue;
            };
            let bare = game.model(name, &names, false);
            let each = asked.iter().map(|asked| {
                let stuck = matches!(
                    (&bare, asked),
                    (Some((loaded, prepared)), Asked::Move(name)) if moves(loaded, prepared, name) != Outcome::Seen
                );
                (asked.clone(), outcome(&loaded, &prepared, asked), !stuck)
            });
            let _ = findings[number].set(each.collect());
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..6 {
            scope.spawn(check);
        }
    });
    let mut counts: BTreeMap<(&str, Outcome), (usize, BTreeSet<&String>)> = BTreeMap::new();
    let (mut lines, mut lost, mut unmarked) = (Vec::new(), Vec::new(), 0);
    for ((name, (_, places)), found) in all.iter().zip(&findings) {
        for (asked, outcome, marked) in found.get().expect("all were looked at") {
            let kind = match asked {
                Asked::Move(_) => "moved",
                Asked::Light(_) => "lights",
                Asked::Skin(_) => "skin",
                Asked::Text => "text",
            };
            let (count, all) = counts.entry((kind, outcome.clone())).or_default();
            *count += 1;
            all.extend(places);
            let line = format!(
                "{name}: {asked:?}: {outcome:?}, {} sceneries, first {:?}",
                places.len(),
                places.first()
            );
            if matches!(outcome, Outcome::Lost(_)) {
                lost.push(line.clone());
            }
            if !marked && *outcome == Outcome::Seen {
                unmarked += 1;
                lines.push(format!("only by its events: {line}"));
            } else if *outcome != Outcome::Seen {
                lines.push(line);
            }
        }
    }
    println!(
        "{} of {} sceneries read, {} models which events change",
        read.into_inner(),
        sceneries.len(),
        all.len()
    );
    for ((kind, outcome), (count, places)) in &counts {
        println!("  {kind}: {outcome:?}: {count} in {} sceneries", places.len());
    }
    println!("  {unmarked} submodels move only since events ask for it, their files don't say that they can");
    for (what, (count, places)) in others.into_inner().expect("no panic") {
        println!(
            "  {what}: {count} in {} sceneries, first {:?}",
            places.len(),
            places.first()
        );
    }
    if let Some(file) = std::env::var_os("RSZ_FINDINGS") {
        std::fs::write(file, lines.join("\n")).expect("the list");
    }
    assert!(lost.is_empty(), "{}", lost.join("\n"));
}
