// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): world/catenary_scene.cpp
//! Reads what a scenery says of its lines: the nodes in its files, and the files its `catenary` directives name.

use rsz_scenery::{Entry, Item};
use rsz_text::{Diagnostics, Files, Location, Reader, Severity};

use super::entry::Plan;

/// The most words read of one file.
const MOST_WORDS: usize = 4_000_000;
/// The kinds of nodes which are read here.
const KINDS: [&str; 7] = [
    "suspension",
    "chain",
    "gantry",
    "anchor",
    "earthing",
    "disconnector",
    "substation",
];

/// What a scenery says of its lines, file by file: the names in one file mean nothing in another one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plans {
    /// The name of each file and what it has.
    pub files: Vec<(String, Plan)>,
}

impl Plans {
    /// Takes the nodes of a scenery, and reads the files its `catenary` directives name. `files` finds them in `scenery/`.
    pub fn read<'a>(
        entries: impl IntoIterator<Item = &'a Entry>,
        files: &dyn Files,
        diagnostics: &Diagnostics,
    ) -> Self {
        let mut plans = Self::default();
        // the nodes of a file come one by one, so its chains are looked at once all are there
        let mut inline = Vec::new();
        for entry in entries {
            let mut faults = Vec::new();
            match &entry.item {
                Item::Other {
                    kind,
                    node,
                    place,
                    words,
                } if KINDS.contains(&&**kind) => {
                    let (max, min) = (node.range_max.to_string(), node.range_min.to_string());
                    let end = format!("end{kind}");
                    let name = node.name.as_deref().unwrap_or("none");
                    let mut all = vec!["node", &max, &min, name, &**kind];
                    all.extend(words.iter().map(String::as_str));
                    all.push(&end);
                    let mut plan = Plan::read(&all, &entry.at.file, false, &mut faults);
                    plan.shift(place.offset());
                    inline.push(plans.file(&entry.at.file, plan));
                }
                Item::CatenarySkin(skin) => {
                    let plan = Plan {
                        skin: skin.to_string(),
                        ..Plan::default()
                    };
                    plans.file(&entry.at.file, plan);
                }
                Item::Catenary { file, place } => {
                    let mut plan = read_file(files, file, &entry.at, diagnostics, &mut faults);
                    plan.shift(place.offset());
                    plans.file(file, plan);
                }
                _ => {}
            }
            tell(&faults, &entry.at, diagnostics);
        }
        inline.sort_unstable();
        inline.dedup();
        for index in inline {
            let (name, plan) = &mut plans.files[index];
            let mut faults = Vec::new();
            plan.check_chains(name, &mut faults);
            tell(&faults, &Location::new(name.as_str(), 0), diagnostics);
        }
        plans
    }

    /// Adds to what is known of a file.
    fn file(&mut self, name: &str, plan: Plan) -> usize {
        let known = self.files.iter().position(|(file, _)| file == name);
        let index = known.unwrap_or_else(|| {
            self.files.push((name.to_owned(), Plan::default()));
            self.files.len() - 1
        });
        self.files[index].1.append(plan);
        index
    }

    /// The symbols of the types which are named.
    pub fn types(&self) -> impl Iterator<Item = &str> {
        self.files.iter().flat_map(|(_, plan)| {
            let anchors = plan.anchors.iter().map(|anchor| &*anchor.kind);
            plan.chains.iter().map(|chain| &*chain.kind).chain(anchors)
        })
    }

    /// Whether there is anything.
    pub fn is_empty(&self) -> bool {
        self.files.iter().all(|(_, plan)| {
            plan.suspensions.is_empty() && plan.gantries.is_empty() && plan.anchors.is_empty()
        })
    }
}

fn tell(faults: &[String], at: &Location, diagnostics: &Diagnostics) {
    for fault in faults {
        diagnostics.report(Severity::Error, at.clone(), fault.clone());
    }
}

fn read_file(
    files: &dyn Files,
    name: &str,
    at: &Location,
    diagnostics: &Diagnostics,
    faults: &mut Vec<String>,
) -> Plan {
    let mut words = Vec::new();
    match Reader::open(files, "scenery/", name, diagnostics) {
        Ok(mut reader) => {
            while let Some(token) = reader.token_cased() {
                if words.len() >= MOST_WORDS {
                    break;
                }
                words.push(token.text.to_owned());
            }
        }
        Err(fault) => {
            let message = format!("can't open the catenary file \"{name}\": {fault}");
            diagnostics.report(Severity::Error, at.clone(), message);
            return Plan::default();
        }
    }
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    Plan::read(&words, name, true, faults)
}
