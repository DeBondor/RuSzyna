// SPDX-License-Identifier: MPL-2.0
//! What has to be the same on two computers: the scenery, with all it includes, and the definitions of its vehicles.
//! Pictures, models and sounds may differ. The game a scenery comes from and the add-ons are named besides, to say *why*
//! something differs.

use std::collections::BTreeSet;

use rayon::prelude::*;
use rsz_net::bounded::{Line, List};
use rsz_net::content::{MAX_PARTS, Manifest, Part, PartKind, fingerprint};
use rsz_vfs::{Vfs, VfsFile};

use crate::library::Scenery;
use crate::text::{Result, say};
use crate::train::Car;

/// Larger files of a scenery are terrain. Of them only the size is compared: some sceneries have gigabytes of it.
const WHOLE: u64 = 16 << 20;
/// The most files of one scenery. The largest known has some thousands.
const MOST_FILES: usize = 100_000;
/// How the installation is called in a comparison.
const GAME: &str = "MaSzyna";

/// An add-on as others know it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AddonLabel {
    /// Its id in the register.
    pub id: String,
    /// Its name.
    pub name: String,
    /// Its version.
    pub version: String,
}

/// The names behind each `include` of a text. Those made of a parameter are left out: which file it is depends on the use.
fn includes(text: &[u8]) -> Vec<String> {
    let mut names = Vec::new();
    let mut expected = false;
    for line in text.split(|byte| *byte == b'\n') {
        let end = line
            .windows(2)
            .position(|pair| pair == b"//")
            .unwrap_or(line.len());
        let words = line
            .get(..end)
            .unwrap_or(line)
            .split(|byte| byte.is_ascii_whitespace() || matches!(byte, b';' | b','));
        for word in words.filter(|word| !word.is_empty()) {
            if expected {
                expected = false;
                if !word.contains(&b'(') {
                    names.push(rsz_text::decode(word).into_owned());
                }
            } else {
                expected = word.eq_ignore_ascii_case(b"include");
            }
        }
    }
    names
}

/// The fingerprint of a scenery with everything it includes, and the add-ons its files come from.
fn scenery_hash(vfs: &Vfs, file: &str) -> Option<([u8; 16], BTreeSet<String>)> {
    // of a scenario whose files are gone, what is kept beside the packages
    let first = crate::library::stored::find(vfs, file)?;
    let mut addons = BTreeSet::new();
    let mut seen = BTreeSet::from([first.path().key().to_owned()]);
    let mut level = vec![first];
    let mut hashes: Vec<(String, [u8; 32])> = Vec::new();
    while !level.is_empty() {
        let read = |file: &VfsFile| {
            let path = file.path().key().to_owned();
            match file.read_limited(WHOLE) {
                Ok(bytes) => {
                    let text = path
                        .strip_prefix("scenery/source/files/")
                        .and_then(|name| name.strip_suffix(".eu07"))
                        .and_then(|name| crate::library::stored::read(vfs, name, WHOLE));
                    let hash = *blake3::hash(&bytes).as_bytes();
                    (path, hash, includes(text.as_deref().unwrap_or(&bytes)))
                }
                Err(_) => (
                    path,
                    *blake3::hash(&file.indexed_size().to_le_bytes()).as_bytes(),
                    Vec::new(),
                ),
            }
        };
        let mut names = Vec::new();
        addons.extend(level.iter().filter_map(crate::library::addon_of));
        for (path, hash, found) in level.par_iter().map(read).collect::<Vec<_>>() {
            hashes.push((path, hash));
            names.extend(found);
        }
        level = names
            .iter()
            .filter_map(|name| crate::library::stored::find(vfs, name))
            .filter(|file| seen.len() < MOST_FILES && seen.insert(file.path().key().to_owned()))
            .collect();
    }
    Some((
        fingerprint(hashes.iter().map(|(path, hash)| (path.as_str(), hash.as_slice()))),
        addons,
    ))
}

/// The definition of a vehicle by its name in a comparison, as `pkp/ep07_v1/303e`.
fn vehicle_hash(vfs: &Vfs, id: &str) -> Option<([u8; 16], Option<String>)> {
    let file = vfs.find(&format!("dynamic/{id}.fiz"))?;
    let bytes = file.read_limited(WHOLE).ok()?;
    Some((
        fingerprint([(id, bytes.as_slice())]),
        crate::library::addon_of(&file),
    ))
}

fn part(kind: PartKind, name: &str, version: &str, hash: [u8; 16]) -> Part {
    Part {
        kind,
        name: Line::tidy(name),
        version: Line::tidy(version),
        hash,
    }
}

fn label(addon: &AddonLabel) -> Part {
    let hash = fingerprint([(addon.id.as_str(), addon.version.as_bytes())]);
    part(PartKind::Addon, &addon.name, &addon.version, hash)
}

fn game(version: &str) -> Part {
    part(
        PartKind::Installation,
        GAME,
        version,
        fingerprint([("", version.as_bytes())]),
    )
}

/// The file of a scenery as it is told to others: a changed copy, `$td.scn`, counts as the one it was made of. The copy is on
/// the computer of the host alone, and the host sends its trains anyway.
pub fn scenery_of(scenario: &str) -> &str {
    scenario.trim().trim_start_matches('$')
}

/// What a host needs others to have for this scenery: of a changed copy, the one it was made of. `cars` are vehicles which aren't
/// in the scenery, as those of a changed train. `version` is that of the game, `addons` are the enabled ones.
pub fn offer(
    vfs: &Vfs,
    scenery: &Scenery,
    cars: &[Car],
    version: &str,
    addons: &[AddonLabel],
) -> Result<Manifest> {
    let file = scenery_of(&scenery.file);
    let (hash, mut from) = scenery_hash(vfs, file)
        // a saved drive keeps its copy, also when the scenery it was made of is gone
        .or_else(|| scenery_hash(vfs, &scenery.file))
        .ok_or_else(|| say!("play.no_scenery", file = file))?;
    let mut parts = vec![part(PartKind::Scenery, file, "", hash)];
    let used = scenery.trains.iter().flat_map(|train| &train.cars).chain(cars);
    let ids: BTreeSet<String> = used
        .map(|car| crate::library::vehicle_id(&car.folder, &car.model))
        .collect();
    // one which isn't here can't be asked of others
    for (id, (hash, addon)) in ids.iter().filter_map(|id| Some((id, vehicle_hash(vfs, id)?))) {
        parts.push(part(PartKind::Vehicles, id, "", hash));
        from.extend(addon);
    }
    let labels = addons.iter().filter(|addon| from.contains(&addon.id)).map(label);
    let explaining: Vec<Part> = std::iter::once(game(version)).chain(labels).collect();
    parts.truncate(MAX_PARTS.saturating_sub(explaining.len()));
    // what explains comes first, as the first differences are the ones which are shown
    Ok(Manifest {
        parts: List::first(explaining.into_iter().chain(parts).collect()),
    })
}

/// What a player has of all a host asks for. While the scenery and the vehicles are the same, it is of no interest where
/// they come from: then the game and the add-ons count as the same, too.
pub fn answer(host: &Manifest, vfs: &Vfs, version: &str, addons: &[AddonLabel]) -> Manifest {
    let mut one_scenery = true;
    let own: Vec<Option<Part>> = (host.parts.iter())
        .map(|wanted| match wanted.kind {
            // reading a scenery takes a while, and only one is played
            PartKind::Scenery if std::mem::take(&mut one_scenery) => {
                scenery_hash(vfs, &wanted.name).map(|(hash, _)| Part {
                    hash,
                    ..wanted.clone()
                })
            }
            PartKind::Scenery => None,
            PartKind::Vehicles => vehicle_hash(vfs, &wanted.name).map(|(hash, _)| Part {
                hash,
                ..wanted.clone()
            }),
            PartKind::Installation => Some(game(version)),
            PartKind::Addon => {
                let same = |addon: &&AddonLabel| *Line::<96>::tidy(&addon.name) == *wanted.name;
                addons.iter().find(same).map(label)
            }
        })
        .collect();
    let explains = |part: &Part| matches!(part.kind, PartKind::Installation | PartKind::Addon);
    let same = host
        .parts
        .iter()
        .zip(&own)
        .all(|(wanted, own)| explains(wanted) || own.as_ref() == Some(wanted));
    if same {
        host.clone()
    } else {
        Manifest {
            parts: List::first(own.into_iter().flatten().collect()),
        }
    }
}
