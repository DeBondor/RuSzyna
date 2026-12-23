// SPDX-License-Identifier: MPL-2.0
//! The faults which were found, put together.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::Hash;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rsz_text::{Diagnostic, Location, Phrase, Severity};
use rsz_vfs::{LayerKind, Vfs};

use crate::fault::{Fault, Kind};
use crate::watch::Stage;

/// The most different faults one report holds; the rest are only counted.
pub const MOST_FAULTS: usize = 300_000;
/// How many users of a missing thing are told.
const USERS: usize = 4;

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A file as it is on the disk, and the id of its layer.
type FileOfLayer = (Arc<str>, Arc<str>);

type Key = (Arc<str>, u32, Kind, String);

/// Takes the faults from all the threads.
pub(crate) struct Collector<'v> {
    vfs: &'v Vfs,
    faults: Mutex<BTreeMap<Key, Fault>>,
    left_out: Mutex<u64>,
    /// The names files are opened by, with those on the disk and their layers.
    places: Mutex<HashMap<Arc<str>, FileOfLayer>>,
}

impl<'v> Collector<'v> {
    pub fn new(vfs: &'v Vfs) -> Self {
        Self {
            vfs,
            faults: Mutex::default(),
            left_out: Mutex::default(),
            places: Mutex::default(),
        }
    }

    /// The file as it is on the disk, and the layer it is in.
    fn place(&self, file: &Arc<str>) -> FileOfLayer {
        if let Some(place) = lock(&self.places).get(file) {
            return place.clone();
        }
        // what a directive brings along is told as `file (a "terrain" directive)`
        let path = file.split(" (").next().unwrap_or_default();
        let found = self.vfs.find(path).or_else(|| self.vfs.find(file));
        let place = found.map_or_else(
            || (file.clone(), "".into()),
            |found| (found.path().as_str().into(), found.layer().id().into()),
        );
        lock(&self.places).insert(file.clone(), place.clone());
        place
    }

    pub fn add(&self, mut fault: Fault) {
        let (file, layer) = self.place(&fault.at.file);
        fault.at.file = file.clone();
        if fault.layer.is_empty() {
            fault.layer = layer;
        }
        let key = (file, fault.at.line, fault.kind, fault.target.clone());
        let mut faults = lock(&self.faults);
        let full = faults.len() >= MOST_FAULTS;
        match faults.entry(key) {
            Entry::Occupied(mut known) => join(known.get_mut(), fault),
            Entry::Vacant(place) if !full => {
                place.insert(fault);
            }
            Entry::Vacant(_) => *lock(&self.left_out) += 1,
        }
    }

    /// The faults a parser told of.
    pub fn add_text(&self, diagnostics: Vec<Diagnostic>, user: &str) {
        self.add_text_of(&"".into(), diagnostics, user);
    }

    /// The same for a file of a layer another one hides.
    pub fn add_text_of(&self, layer: &Arc<str>, diagnostics: Vec<Diagnostic>, user: &str) {
        for Diagnostic {
            severity,
            at,
            message,
            phrase,
            included_from,
            count,
        } in diagnostics
        {
            let mut fault = match phrase.as_ref().and_then(missing_include) {
                Some((name, detail)) => Fault::new(Kind::MissingInclude, at, name).detail(detail),
                None => {
                    let mut fault = Fault::new(Kind::Text, at, message).severity(severity);
                    fault.phrase = phrase;
                    fault
                }
            };
            fault.layer = layer.clone();
            fault.included_from = included_from;
            fault.count = count;
            if !user.is_empty() {
                fault.users = vec![user.to_owned()];
            }
            self.add(fault);
        }
    }

    /// All that was found.
    pub fn finish(self, checked: BTreeMap<Stage, usize>, complete: bool) -> Report {
        let layers = self.vfs.layers().iter().map(|layer| LayerInfo {
            id: layer.id().into(),
            is_addon: layer.kind() == LayerKind::Addon,
        });
        Report {
            layers: layers.collect(),
            faults: self
                .faults
                .into_inner()
                .unwrap_or_else(PoisonError::into_inner)
                .into_values()
                .collect(),
            checked,
            complete,
            left_out: self.left_out.into_inner().unwrap_or_else(PoisonError::into_inner),
        }
    }
}

/// The file and the reason of a phrase which says that an included file isn't there.
fn missing_include(phrase: &Phrase) -> Option<(String, String)> {
    if phrase.key != "text.include-failed" {
        return None;
    }
    let (name, reason) = (phrase.arg("name")?, phrase.arg("reason")?);
    let lost = [
        "no layer has",
        "not found",
        "no such file",
        "there is no",
        "isn't there",
    ];
    let lower = reason.to_lowercase();
    lost.iter()
        .any(|sign| lower.contains(sign))
        .then(|| (name.replace('\\', "/"), reason.to_owned()))
}

/// Puts the same fault, found again, to the one which is known. The outcome doesn't depend on the order.
fn join(known: &mut Fault, again: Fault) {
    known.severity = known.severity.max(again.severity);
    known.count = match known.kind {
        // the same file is read for each vehicle and scenery which has it, and says the same each time
        Kind::Text | Kind::MissingInclude => known.count.max(again.count),
        _ => known.count.saturating_add(again.count),
    };
    if again.detail < known.detail {
        known.detail = again.detail;
    }
    if known.included_from.is_empty()
        || (!again.included_from.is_empty() && order(&again.included_from) < order(&known.included_from))
    {
        known.included_from = again.included_from;
    }
    known.hint = known.hint.take().or(again.hint);
    for user in again.users {
        if let Err(place) = known.users.binary_search(&user) {
            known.users.insert(place, user);
            known.users.truncate(USERS);
        }
    }
}

fn order(places: &[Location]) -> Vec<(&str, u32)> {
    places.iter().map(|at| (&*at.file, at.line)).collect()
}

/// A layer which was checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayerInfo {
    /// Its id: `maszyna`, or that of the add-on.
    pub id: Arc<str>,
    /// It is an add-on.
    pub is_addon: bool,
}

/// What a check found.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    /// The layers, the highest last.
    pub layers: Vec<LayerInfo>,
    /// The faults, by the file and the line.
    pub faults: Vec<Fault>,
    /// How many files of each stage were checked.
    pub checked: BTreeMap<Stage, usize>,
    /// The check was let to its end.
    pub complete: bool,
    /// Faults over [`MOST_FAULTS`].
    pub left_out: u64,
}

/// Faults of one kind about one thing, in one layer.
#[derive(Clone, Debug, PartialEq)]
pub struct Group<'r> {
    /// The id of the layer; empty for files no layer has.
    pub layer: &'r str,
    /// What is wrong.
    pub kind: Kind,
    /// The worst of them.
    pub severity: Severity,
    /// What they share: the name of what is missing, or the message of the parser without its names and numbers.
    pub pattern: String,
    /// The faults, by the file and the line. There is always one.
    pub faults: Vec<&'r Fault>,
    /// In how many files they are.
    pub files: usize,
    /// How many times they were come across.
    pub count: u64,
}

impl Report {
    /// The faults put together, those of one layer after another, and in each the worst and the most frequent first.
    pub fn groups(&self) -> Vec<Group<'_>> {
        let mut groups: BTreeMap<(&str, Kind, String), Vec<&Fault>> = BTreeMap::new();
        for fault in &self.faults {
            let key = (&*fault.layer, fault.kind, pattern(fault));
            groups.entry(key).or_default().push(fault);
        }
        let mut groups: Vec<Group<'_>> = groups
            .into_iter()
            .map(|((layer, kind, pattern), faults)| Group {
                layer,
                kind,
                severity: faults
                    .iter()
                    .map(|fault| fault.severity)
                    .max()
                    .unwrap_or(kind.severity()),
                files: distinct(faults.iter().map(|fault| &fault.at.file)),
                count: faults.iter().map(|fault| u64::from(fault.count)).sum(),
                pattern,
                faults,
            })
            .collect();
        let height = |id: &str| self.layers.iter().position(|layer| &*layer.id == id);
        groups.sort_by(|a, b| {
            // add-ons first: they are what is mostly asked about
            (height(b.layer).cmp(&height(a.layer)))
                .then(b.severity.cmp(&a.severity))
                .then(b.faults.len().cmp(&a.faults.len()))
                .then(a.kind.cmp(&b.kind))
                .then_with(|| a.pattern.cmp(&b.pattern))
        });
        groups
    }

    /// How many faults there are of a severity, in one layer or in all.
    pub fn count(&self, severity: Severity, layer: Option<&str>) -> usize {
        self.faults
            .iter()
            .filter(|fault| fault.severity == severity && layer.is_none_or(|id| id == &*fault.layer))
            .count()
    }

    /// Something is missing or broken.
    pub fn has_errors(&self) -> bool {
        self.count(Severity::Error, None) > 0
    }

    /// Leaves only faults at least as bad as that.
    pub fn retain(&mut self, least: Severity) {
        self.faults.retain(|fault| fault.severity >= least);
    }
}

fn distinct<T: Eq + Hash>(items: impl Iterator<Item = T>) -> usize {
    items.collect::<HashSet<_>>().len()
}

fn pattern(fault: &Fault) -> String {
    match fault.kind {
        Kind::Text => {
            let file = &*fault.at.file;
            let extension = file.rsplit_once('.').map_or("", |(_, extension)| extension);
            format!("{}: {}", extension.to_lowercase(), shape(&fault.target))
        }
        Kind::Package
        | Kind::BrokenModel
        | Kind::BrokenTexture
        | Kind::OddTexture
        | Kind::UnsupportedTexture
        | Kind::BrokenTimetable => shape(&fault.target),
        // tracks, vehicles, models: each kind apart
        Kind::RepeatedName => fault.detail.split(',').next().unwrap_or_default().to_owned(),
        Kind::LoadNotTaken => fault.target.clone(),
        kind if kind.is_missing() => fault.target.to_lowercase(),
        _ => String::new(),
    }
}

/// A message without what differs from place to place: names in quotes and numbers.
pub fn shape(message: &str) -> String {
    let mut shape = String::with_capacity(message.len());
    let mut rest = message.chars().peekable();
    while let Some(letter) = rest.next() {
        match letter {
            '"' | '`' => {
                shape.push(letter);
                shape.push('*');
                // a quote without its pair goes to the end
                if rest.any(|other| other == letter) {
                    shape.push(letter);
                }
            }
            digit if digit.is_ascii_digit() => {
                while rest
                    .next_if(|next| next.is_ascii_digit() || *next == '.')
                    .is_some()
                {}
                shape.push('#');
            }
            other => shape.push(other),
        }
    }
    shape
}

#[cfg(test)]
mod tests {
    use std::fs;

    use proptest::prelude::*;
    use rsz_text::Message;
    use rsz_vfs::{Layer, LayerSource};

    use super::*;

    fn vfs(folder: &std::path::Path) -> Vfs {
        fs::create_dir_all(folder.join("game/scenery")).unwrap();
        fs::create_dir_all(folder.join("extra/scenery")).unwrap();
        fs::write(folder.join("game/scenery/One.scn"), "").unwrap();
        fs::write(folder.join("extra/scenery/two.scn"), "").unwrap();
        let layers = [
            LayerSource::installation(folder.join("game")),
            LayerSource::addon("extra", folder.join("extra")),
        ];
        Vfs::new(
            layers
                .map(|source| Arc::new(Layer::scan(source).unwrap()))
                .to_vec(),
        )
        .unwrap()
    }

    #[test]
    fn faults_are_joined_told_apart_by_layer_and_grouped() {
        let folder = tempfile::tempdir().unwrap();
        let vfs = vfs(folder.path());
        let collector = Collector::new(&vfs);
        let missing = |file: &str, line, name: &str, user: &str| {
            Fault::new(Kind::MissingModel, Location::new(file, line), name).user(user)
        };
        collector.add(missing("scenery/one.scn", 3, "House", "b"));
        collector.add(missing("SCENERY/ONE.SCN", 3, "House", "a"));
        collector.add(missing("scenery/one.scn", 9, "house", "a"));
        collector.add(missing("scenery/two.scn", 1, "house", "a"));
        collector.add_text(
            vec![
                Diagnostic {
                    severity: Severity::Warning,
                    at: Location::new("scenery/one.scn", 5),
                    message: "expected a number for x, found \"a\"".into(),
                    phrase: None,
                    included_from: Vec::new(),
                    count: 2,
                };
                2
            ],
            "a",
        );
        let report = collector.finish(BTreeMap::new(), true);
        assert_eq!(report.faults.len(), 4);
        let first = &report.faults[0];
        assert_eq!((&*first.at.file, first.count), ("scenery/One.scn", 2));
        assert_eq!(first.users, ["a", "b"]);
        let groups = report.groups();
        let seen: Vec<_> = groups
            .iter()
            .map(|group| (group.layer, group.kind, group.faults.len(), group.count))
            .collect();
        assert_eq!(
            seen,
            [
                ("extra", Kind::MissingModel, 1, 1),
                ("maszyna", Kind::MissingModel, 2, 3),
                ("maszyna", Kind::Text, 1, 2),
            ]
        );
        assert_eq!(report.count(Severity::Error, Some("extra")), 1);
        assert_eq!(groups[2].pattern, "scn: expected a number for x, found \"*\"");
    }

    #[test]
    fn missing_includes_are_told_from_other_messages() {
        let of = |key, name, reason| {
            let message = Message::new(key, "cannot include \"{name}\": {reason}");
            missing_include(message.with("name", name).with("reason", reason).phrase())
        };
        let found = of("text.include-failed", "a\\b.inc", "not found: scenery/a/b.inc");
        assert_eq!(found.unwrap().0, "a/b.inc");
        assert_eq!(of("text.include-failed", "a.inc", "it includes itself"), None);
        assert_eq!(of("text.include-open", "a.inc", "not found"), None);
    }

    proptest! {
        #[test]
        fn any_message_has_a_shape(message in "\\PC{0,80}") {
            let shape = shape(&message);
            prop_assert!(!shape.chars().any(|c| c.is_ascii_digit()));
            prop_assert!(shape.chars().count() <= 2 * message.chars().count() + 2);
        }
    }
}
