// SPDX-License-Identifier: MPL-2.0
//! Whether two machines have the same files, and if not, what differs. Files are never sent.

use crate::bounded::{Line, List};
use crate::text::{Language, Sentence};
use serde::{Deserialize, Serialize};

/// The most parts of a manifest.
pub const MAX_PARTS: usize = 512;
/// The most differences which are told.
pub const MAX_DIFFERENCES: usize = 32;

/// What a part of the content is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum PartKind {
    /// The scenery which is played, with all it includes.
    Scenery,
    /// The vehicles of the scenery.
    Vehicles,
    /// The installation of MaSzyna.
    Installation,
    /// An add-on from the register of the launcher.
    Addon,
}

/// Something both machines need the same of.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub kind: PartKind,
    /// The name as the player knows it.
    pub name: Line<96>,
    /// Empty if it has none.
    pub version: Line<32>,
    /// `fingerprint()` of its files.
    pub hash: [u8; 16],
}

/// Everything which has to be the same. What may differ (sounds, textures) doesn't belong here.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub parts: List<Part, MAX_PARTS>,
}

/// The fingerprint of some files. Neither their order, nor the case of their names, nor the kind of the slashes counts.
pub fn fingerprint<'a>(files: impl IntoIterator<Item = (&'a str, &'a [u8])>) -> [u8; 16] {
    let mut all: Vec<[u8; 32]> = files
        .into_iter()
        .map(|(name, content)| {
            let name = name.replace('\\', "/").to_lowercase();
            let mut hasher = blake3::Hasher::new();
            hasher.update(&(name.len() as u64).to_le_bytes());
            hasher.update(name.as_bytes());
            hasher.update(content);
            *hasher.finalize().as_bytes()
        })
        .collect();
    all.sort_unstable();
    let hash = blake3::hash(all.as_flattened());
    let mut short = [0; 16];
    short.copy_from_slice(&hash.as_bytes()[..16]);
    short
}

/// Something which isn't the same on both machines, as the one who joins sees it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Difference {
    /// The host has it, the player doesn't.
    Missing { name: Line<96>, version: Line<32> },
    /// The player has it, the host doesn't.
    Extra { name: Line<96> },
    /// Both have it in other versions.
    Version {
        name: Line<96>,
        host: Line<32>,
        own: Line<32>,
    },
    /// The same version, or none, but other files.
    Changed { name: Line<96> },
}

/// What differs between two manifests.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Differences {
    pub first: List<Difference, MAX_DIFFERENCES>,
    /// How many there are, also those which aren't listed.
    pub count: u32,
}

impl Differences {
    /// Compares what the one who joins has (`own`) with what the host has.
    pub fn between(host: &Manifest, own: &Manifest) -> Self {
        let same = |a: &Part, b: &Part| a.kind == b.kind && a.name.to_lowercase() == b.name.to_lowercase();
        let mut found = Vec::new();
        for part in host.parts.iter() {
            match own.parts.iter().find(|known| same(known, part)) {
                None => found.push(Difference::Missing {
                    name: part.name.clone(),
                    version: part.version.clone(),
                }),
                Some(known) if known.hash == part.hash => {}
                Some(known) if known.version != part.version => found.push(Difference::Version {
                    name: part.name.clone(),
                    host: part.version.clone(),
                    own: known.version.clone(),
                }),
                Some(_) => found.push(Difference::Changed {
                    name: part.name.clone(),
                }),
            }
        }
        for part in own.parts.iter() {
            if !host.parts.iter().any(|known| same(known, part)) {
                found.push(Difference::Extra {
                    name: part.name.clone(),
                });
            }
        }
        Self {
            count: found.len() as u32,
            first: List::first(found),
        }
    }

    /// Whether both have the same.
    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// The differences in one line: the first eight of them, and how many more there are.
    pub fn explain(&self, language: Language) -> String {
        const SHOWN: usize = 8;
        let mut parts: Vec<String> = self
            .first
            .iter()
            .take(SHOWN)
            .map(|one| one.sentence().render(language))
            .collect();
        let rest = (self.count as usize).saturating_sub(parts.len());
        if rest > 0 {
            parts.push(
                Sentence::new("net.content.more")
                    .with("count", rest)
                    .render(language),
            );
        }
        parts.join("; ")
    }
}

impl Difference {
    /// What to say to the player.
    pub fn sentence(&self) -> Sentence {
        match self {
            Difference::Missing { name, version } if version.is_empty() => {
                Sentence::new("net.content.missing").with("name", name)
            }
            Difference::Missing { name, version } => Sentence::new("net.content.missing_version")
                .with("name", name)
                .with("version", version),
            Difference::Extra { name } => Sentence::new("net.content.extra").with("name", name),
            Difference::Version { name, host, own } => {
                let told = |version: &Line<32>| {
                    if version.is_empty() {
                        "?".to_owned()
                    } else {
                        version.to_string()
                    }
                };
                Sentence::new("net.content.version")
                    .with("name", name)
                    .with("host", told(host))
                    .with("own", told(own))
            }
            Difference::Changed { name } => Sentence::new("net.content.changed").with("name", name),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn part(kind: PartKind, name: &str, version: &str, content: &str) -> Part {
        Part {
            kind,
            name: Line::tidy(name),
            version: Line::tidy(version),
            hash: fingerprint([("a.txt", content.as_bytes())]),
        }
    }

    fn manifest(parts: Vec<Part>) -> Manifest {
        Manifest {
            parts: List::new(parts).unwrap(),
        }
    }

    #[test]
    fn the_fingerprint_counts_names_and_bytes_only() {
        let a = fingerprint([("Scenery\\A.scn", &b"x"[..]), ("b.inc", b"y")]);
        assert_eq!(a, fingerprint([("b.inc", &b"y"[..]), ("scenery/a.scn", b"x")]));
        assert_ne!(a, fingerprint([("b.inc", &b"y"[..]), ("scenery/a.scn", b"z")]));
        // a letter can't move from the name to the content
        assert_ne!(fingerprint([("ab", &b"c"[..])]), fingerprint([("a", &b"bc"[..])]));
    }

    #[test]
    fn what_differs_is_told_by_name() {
        let host = manifest(vec![
            part(PartKind::Scenery, "Próbna", "", "1"),
            part(PartKind::Addon, "Lokomotywa", "1.2", "2"),
            part(PartKind::Addon, "Wagony", "3", "3"),
            part(PartKind::Installation, "Podstawa", "25.12", "4"),
        ]);
        let own = manifest(vec![
            part(PartKind::Scenery, "PRÓBNA", "", "other"),
            part(PartKind::Addon, "Lokomotywa", "1.1", "old"),
            part(PartKind::Installation, "Podstawa", "25.12", "4"),
            part(PartKind::Addon, "Dodatek", "", "5"),
        ]);
        assert!(Differences::between(&host, &host).is_empty());
        let found = Differences::between(&host, &own);
        assert_eq!(found.count, 4);
        assert_eq!(
            found.explain(Language::English),
            "Próbna: the files are different; Lokomotywa: the host has 1.2, you have 1.1; missing: Wagony 3; the host doesn't have: Dodatek"
        );
        assert!(found.explain(Language::Polish).contains("brakuje: Wagony 3"));
    }

    #[test]
    fn a_long_list_is_cut() {
        let host = manifest(
            (0..100)
                .map(|i| part(PartKind::Addon, &format!("a{i}"), "", "x"))
                .collect(),
        );
        let found = Differences::between(&host, &Manifest::default());
        assert_eq!((found.count, found.first.len()), (100, MAX_DIFFERENCES));
        assert!(found.explain(Language::English).ends_with("and 92 more"));
    }
}
