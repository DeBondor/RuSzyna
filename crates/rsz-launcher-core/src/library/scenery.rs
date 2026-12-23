// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): launcher/scenery_scanner.cpp, launcher/scenery_list.cpp
//! The sceneries with their scenarios: what a player reads and chooses from.

use std::collections::HashMap;

use rsz_scenery::{Header, Time, Trainset, Vehicle, read_header};
use rsz_text::Diagnostics;
use rsz_vfs::{Vfs, VfsFile, VfsPath, split_extension};
use serde::{Deserialize, Serialize};

use super::cache::{Kept, Work, bring_up_to_date};
use super::index::{Index, IndexTrainset, parse};
use super::local::{LocalText, Translations, read_translation};
use crate::train::{Car, Cargo, Crew};

/// The largest file looked into for trainsets. Those of terrain are larger and have none.
const INCLUDE_LIMIT: u64 = 32 << 20;

/// A document which comes with a scenery.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Document {
    /// The language it is in: `pl`, `en`; empty when nobody says.
    pub language: String,
    /// The file, from the folder of the game.
    pub path: String,
    /// What to call it.
    pub label: String,
    /// Whether the file is there.
    pub there: bool,
}

/// A train of a scenery.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Train {
    /// The file it is in: the scenery itself, or one it includes, from the folder `scenery/`.
    pub file: String,
    /// Its first and its last line there. With the file they tell it from all others.
    pub lines: (u32, u32),
    /// The name of its timetable.
    pub timetable: Option<String>,
    /// The speed limit it goes by in place of a timetable, km/h.
    pub speed_limit: Option<f32>,
    /// The track it stands on.
    pub track: String,
    /// Where its front is, metres from the start of the track.
    pub offset: f32,
    /// How fast it goes at the beginning, km/h.
    pub velocity: f32,
    /// It faces the start of the track.
    pub reversed: bool,
    /// What it is, by the author of the scenery.
    pub description: LocalText,
    /// What the player is to do with it.
    pub task: LocalText,
    /// Somebody drives it, so that the player may take their place.
    pub drivable: bool,
    /// The game is meant to drive it by itself: its description begins with a dash.
    pub automatic: bool,
    /// The vehicle the player begins in.
    pub start_in: Option<String>,
    /// Its vehicles, from the first to the last.
    pub cars: Vec<Car>,
}

/// A scenery with its scenarios.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Scenery {
    /// Its file in the folder `scenery/`, as `td.scn`.
    pub file: String,
    /// Its title, or its file without the ending.
    pub title: LocalText,
    /// What it is about, in lines.
    pub description: LocalText,
    /// The group it belongs to.
    pub category: LocalText,
    /// A picture of it, from the folder of the game.
    pub picture: Option<String>,
    /// What there is to read about it.
    pub documents: Vec<Document>,
    /// It is an old one.
    pub old: bool,
    /// The add-on it comes from. Nothing for those of the game.
    pub addon: Option<String>,
    /// When it begins: the hour and the minute.
    pub begins: Option<(u8, u8)>,
    /// Its trains, those of the files it includes behind its own.
    pub trains: Vec<Train>,
}

/// What is kept of one file: a scenery, or one it includes.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(super) struct Part {
    title: Option<String>,
    description: String,
    category: Option<String>,
    image: Option<String>,
    links: Vec<(String, String, String)>,
    old: bool,
    begins: Option<(u8, u8)>,
    trains: Vec<PartTrain>,
    includes: Vec<String>,
}

/// A train with its texts as they are written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
struct PartTrain {
    train: Train,
    description: Option<String>,
    tasks: Vec<(String, String)>,
}

/// What of the sceneries is kept for the next start.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct SceneryCache {
    sceneries: Vec<Kept<Part>>,
    includes: Vec<Kept<Part>>,
}

/// Lists the sceneries of all layers, by their files.
pub(super) fn list(vfs: &Vfs, cache: SceneryCache) -> (Vec<Scenery>, SceneryCache, Work) {
    let is_scenery = |file: &VfsFile| {
        let path = file.path();
        // `$td.scn` is a copy which the starter of the original made for its own use
        path.extension() == Some("scn") && !path.file_name().starts_with('$')
    };
    let files: Vec<VfsFile> = vfs
        .files_in("scenery")
        .map(|files| files.filter(is_scenery).collect())
        .unwrap_or_default();
    let (mut parts, mut work) = bring_up_to_date(cache.sceneries, &files, |file| {
        let name = file.path().file_name().to_owned();
        Some(read_part(&file.read().ok()?, &name))
    });
    let own: HashMap<String, VfsFile> = files
        .into_iter()
        .map(|file| (file.path().key().to_owned(), file))
        .collect();

    let folder = VfsPath::parse("scenery").unwrap_or_default();
    let place = |name: &str| folder.resolve(name).ok();
    let mut wanted: HashMap<String, VfsFile> = HashMap::new();
    for include in parts.values().flat_map(|part| &part.value.includes) {
        if let Some(path) = place(include)
            && !wanted.contains_key(path.key())
            && let Some(file) = vfs.find(path.as_str())
            && file.indexed_size() <= INCLUDE_LIMIT
        {
            wanted.insert(path.key().to_owned(), file);
        }
    }
    let wanted: Vec<VfsFile> = wanted.into_values().collect();
    let (includes, more) = bring_up_to_date(cache.includes, &wanted, |file| {
        let bytes = file.read_limited(INCLUDE_LIMIT * 2).ok()?;
        // most have none, and looking for a word is much faster than reading
        let mut part = if has_word(&bytes, b"trainset") {
            read_part(&bytes, file.path().as_str().trim_start_matches("scenery/"))
        } else {
            Part::default()
        };
        // files deeper down aren't looked into, neither by the original
        part.includes.clear();
        Some(part)
    });
    work.add(more);

    let translations = translations(vfs);
    let mut sceneries: Vec<Scenery> = own
        .iter()
        .filter_map(|(key, file)| {
            let part = &parts.get(key)?.value;
            let more = part
                .includes
                .iter()
                .filter_map(|include| Some(&includes.get(place(include)?.key())?.value));
            let name = file.path().file_name().to_owned();
            Some(put_together(
                vfs,
                &name,
                addon_of(file),
                part,
                more,
                &translations,
            ))
        })
        .collect();
    sceneries.extend(packed(vfs, &own, &translations));
    sceneries.sort_by_cached_key(|scenery| scenery.file.to_lowercase());
    let cache = SceneryCache {
        sceneries: parts.drain().map(|(_, part)| part).collect(),
        includes: includes.into_values().collect(),
    };
    (sceneries, cache, work)
}

/// The add-on a file is of.
pub(crate) fn addon_of(file: &VfsFile) -> Option<String> {
    let layer = file.layer();
    (layer.kind() == rsz_vfs::LayerKind::Addon).then(|| layer.id().to_owned())
}

/// Whether the bytes have the word, in any case.
fn has_word(bytes: &[u8], word: &[u8]) -> bool {
    let Some((first, rest)) = word.split_first() else {
        return true;
    };
    let mut from = 0;
    while let Some(at) = bytes
        .get(from..)
        .and_then(|bytes| bytes.iter().position(|byte| byte.to_ascii_lowercase() == *first))
    {
        from += at + 1;
        if bytes
            .get(from..from + rest.len())
            .is_some_and(|found| found.eq_ignore_ascii_case(rest))
        {
            return true;
        }
    }
    false
}

fn read_part(bytes: &[u8], file: &str) -> Part {
    // the faults of the content are the business of the check, not of a list
    let header = read_header(bytes, file, &Diagnostics::default());
    from_header(header, file)
}

fn from_header(header: Header, file: &str) -> Part {
    Part {
        title: header.title,
        description: header.description.join("\n"),
        category: header.category,
        image: header.image,
        links: header
            .links
            .into_iter()
            .map(|link| (link.language, link.file, link.label))
            .collect(),
        old: header.old,
        begins: header.time.map(|Time { hour, minute }| (hour, minute)),
        trains: header
            .trainsets
            .iter()
            .map(|trainset| from_trainset(trainset, file))
            .collect(),
        includes: header.includes.iter().map(|name| name.to_string()).collect(),
    }
}

fn from_trainset(trainset: &Trainset, file: &str) -> PartTrain {
    let train = Train {
        file: file.to_owned(),
        lines: trainset.lines,
        track: trainset.track.to_string(),
        offset: trainset.offset,
        velocity: trainset.velocity,
        reversed: trainset.reversed,
        cars: trainset.vehicles.iter().map(from_vehicle).collect(),
        ..Train::default()
    };
    PartTrain {
        train: with_timetable(train, &trainset.name),
        description: trainset.description.clone(),
        tasks: trainset
            .assignments
            .iter()
            .map(|task| (task.language.to_string(), task.text.clone()))
            .collect(),
    }
}

/// The name of a trainset is that of its timetable, or a speed limit.
fn with_timetable(mut train: Train, name: &str) -> Train {
    match name.parse::<f32>() {
        Ok(limit) => train.speed_limit = Some(limit).filter(|limit| limit.is_finite()),
        Err(_) if name.is_empty() || name.eq_ignore_ascii_case("none") => {}
        Err(_) => train.timetable = Some(name.to_owned()),
    }
    train
}

fn from_vehicle(vehicle: &Vehicle) -> Car {
    Car {
        name: vehicle.node.name.as_deref().unwrap_or_default().to_owned(),
        folder: vehicle.folder.to_string(),
        skin: vehicle.skin.as_ref().map(|skin| skin.to_string()),
        model: vehicle.definition.to_string(),
        gap: vehicle.offset,
        turned: vehicle.turned,
        crew: Crew::from_word(&vehicle.driver),
        coupling: vehicle.coupling,
        parameters: vehicle.parameters.as_ref().map(|text| text.to_string()),
        load: vehicle.load.as_ref().map(|load| Cargo {
            kind: load.kind.to_string(),
            count: load.count,
        }),
        destination: vehicle.destination.as_ref().map(|text| text.to_string()),
    }
}

/// The files of translations, by the name of the scenery in lower case.
fn translations(vfs: &Vfs) -> HashMap<String, Translations> {
    let mut all: HashMap<String, Translations> = HashMap::new();
    for file in vfs.files_in("scenery/i18n").into_iter().flatten() {
        let path = file.path();
        let (stem, extension) = split_extension(path.file_name());
        if let Some((scenery, language)) = stem.rsplit_once('_')
            && extension.is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
            && let Ok(bytes) = file.read_limited(16 << 20)
        {
            let texts = all.entry(scenery.to_lowercase()).or_default();
            texts.0.insert(language.to_lowercase(), read_translation(&bytes));
        }
    }
    all
}

fn put_together<'p>(
    vfs: &Vfs,
    file: &str,
    addon: Option<String>,
    part: &'p Part,
    more: impl Iterator<Item = &'p Part>,
    translations: &HashMap<String, Translations>,
) -> Scenery {
    let stem = split_extension(file).0;
    let nothing = Translations::default();
    let translations = translations.get(&stem.to_lowercase()).unwrap_or(&nothing);
    let local = |text: &str| LocalText::translated(text, translations);
    let trains = part.trains.iter().chain(more.flat_map(|part| &part.trains));
    Scenery {
        file: file.to_owned(),
        title: local(
            part.title
                .as_deref()
                .filter(|title| !title.trim().is_empty())
                .unwrap_or(stem),
        ),
        description: local(&part.description),
        category: part.category.as_deref().map(local).unwrap_or_default(),
        picture: part.image.as_ref().and_then(|image| {
            let places = ["scenery/images/", "", "scenery/"];
            places
                .iter()
                .find_map(|place| Some(vfs.find(&format!("{place}{}", image.trim()))?.path().to_string()))
        }),
        documents: part
            .links
            .iter()
            .map(|(language, path, label)| Document {
                language: language.clone(),
                path: path.clone(),
                label: label.clone(),
                there: vfs.find(path).is_some(),
            })
            .collect(),
        old: part.old,
        addon,
        begins: part.begins,
        trains: trains.map(|one| finished(one, translations)).collect(),
    }
}

fn finished(part: &PartTrain, translations: &Translations) -> Train {
    let mut train = part.train.clone();
    if let Some(description) = &part.description {
        train.automatic = description.trim_start().starts_with('-');
        train.description = LocalText::translated(description, translations);
    }
    for (language, text) in &part.tasks {
        train.task.0.insert(language.to_lowercase(), text.clone());
    }
    // the player takes the place of the first person in the train
    train.start_in = train
        .cars
        .iter()
        .find(|car| car.crew != Crew::Nobody)
        .map(|car| car.name.clone());
    train.drivable = train
        .cars
        .iter()
        .any(|car| matches!(car.crew, Crew::Front | Crew::Rear));
    train
}

/// The scenarios whose files are packed, known by their indexes only.
fn packed(
    vfs: &Vfs,
    own: &HashMap<String, VfsFile>,
    translations: &HashMap<String, Translations>,
) -> Vec<Scenery> {
    let mut sceneries = Vec::new();
    for file in vfs.files_in("scenery/source").into_iter().flatten() {
        let path = file.path();
        let Some(name) = path
            .key()
            .strip_prefix("scenery/source/")
            .and_then(|name| name.strip_suffix(".scenario.eu07"))
        else {
            continue;
        };
        // the index of a scenario which is there unpacked as well says nothing new
        if own.contains_key(&format!("scenery/{name}.scn")) {
            continue;
        }
        let Some(index) = file
            .read_limited(256 << 20)
            .ok()
            .and_then(|bytes| parse(&bytes).ok())
        else {
            continue;
        };
        let file_name = format!("{}.scn", path.file_name().get(..name.len()).unwrap_or(name));
        let part = from_index(&index);
        sceneries.push(put_together(
            vfs,
            &file_name,
            addon_of(&file),
            &part,
            std::iter::empty(),
            translations,
        ));
    }
    sceneries
}

/// The marks and the statements are put back into the text they came from, so that they are read in one place only.
fn from_index(index: &Index) -> Part {
    let mut text = String::new();
    let marks = index
        .marks
        .iter()
        .map(|(line, mark)| (*line, format!("//${mark}")));
    let statements = index
        .statements
        .iter()
        .map(|(line, statement)| (*line, statement.clone()));
    let mut lines: Vec<(u32, String)> = marks.chain(statements).collect();
    lines.sort_by_key(|(line, _)| *line);
    for (_, line) in lines {
        text.push_str(line.trim_end_matches('\r'));
        text.push('\n');
    }
    let mut part = read_part(text.as_bytes(), &index.scenario);
    part.trains = index.trainsets.iter().map(from_index_trainset).collect();
    part
}

fn from_index_trainset(trainset: &IndexTrainset) -> PartTrain {
    let some = |text: &str| (!text.is_empty() && text != "none").then(|| text.to_owned());
    let cars = trainset.vehicles.iter().map(|vehicle| Car {
        name: vehicle.name.clone(),
        folder: vehicle.folder.replace('\\', "/"),
        skin: some(&vehicle.skin),
        model: vehicle.definition.clone(),
        gap: if vehicle.offset == -1.0 {
            0.0
        } else {
            f64::from(vehicle.offset)
        },
        turned: vehicle.offset == -1.0,
        crew: Crew::from_word(&vehicle.driver),
        coupling: Car::coupling_from_number(vehicle.coupling),
        parameters: some(&vehicle.parameters),
        load: some(&vehicle.load_kind)
            .filter(|_| vehicle.load_count > 0)
            .map(|kind| Cargo {
                kind,
                count: vehicle.load_count,
            }),
        destination: None,
    });
    let train = Train {
        file: trainset.file.replace('\\', "/"),
        lines: trainset.lines,
        track: trainset.track.clone(),
        offset: trainset.offset,
        velocity: trainset.velocity,
        reversed: trainset.reversed,
        cars: cars.collect(),
        ..Train::default()
    };
    PartTrain {
        train: with_timetable(train, &trainset.name),
        description: trainset
            .description
            .as_ref()
            .map(|text| text.trim_end_matches('\r').to_owned()),
        tasks: Vec::new(),
    }
}

impl Scenery {
    /// The train which begins at this line of this file.
    pub fn train(&self, file: &str, line: u32) -> Option<&Train> {
        self.trains
            .iter()
            .find(|train| train.lines.0 == line && train.file.eq_ignore_ascii_case(file))
    }

    /// The trains a player may drive.
    pub fn drivable(&self) -> impl Iterator<Item = &Train> {
        self.trains.iter().filter(|train| train.drivable)
    }
}
