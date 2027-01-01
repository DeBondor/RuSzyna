// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): tests/scenarios/run.py (build_scenery and what it calls)
//! The scenery of a case, made from one of the game. Texts come in and go out: nothing is read or written here.

use std::collections::BTreeMap;

use regex::{Captures, Regex};

use super::case::{Case, CaseFault};

/// The files of the game a case is made from: a path from its folder, as `scenery/td.scn`, gives the text.
pub type GameFiles<'a> = &'a dyn Fn(&str) -> Option<String>;

/// The texts beside the case.
#[derive(Clone, Copy, Debug, Default)]
pub struct CaseFiles<'a> {
    /// The text of its fragment.
    pub fragment: Option<&'a str>,
    /// The text of its timetable.
    pub timetable: Option<&'a str>,
    /// The text of its script.
    pub script: Option<&'a str>,
}

/// The scenery of a case.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CaseScenery {
    /// The file to begin, in `scenery/`.
    pub scenery: String,
    /// All files by their paths from the folder of the game. They have to lie in a layer over the game, never in it.
    pub files: BTreeMap<String, String>,
}

fn unfit(fault: String) -> CaseFault {
    CaseFault::Unfit(fault)
}

/// Parts a text into everything else and its trains, `trainset` to `endtrainset`.
fn split_trainsets(text: &str) -> (String, String) {
    let (mut rest, mut trains) = (String::new(), String::new());
    let mut inside = false;
    for line in text.split_inclusive('\n') {
        let mut words = line
            .split("//")
            .next()
            .unwrap_or_default()
            .split_whitespace()
            .peekable();
        inside |= words
            .peek()
            .is_some_and(|word| word.eq_ignore_ascii_case("trainset"));
        if !inside {
            rest.push_str(line);
            continue;
        }
        trains.push_str(line);
        inside = !words.any(|word| word.eq_ignore_ascii_case("endtrainset"));
    }
    (rest, trains)
}

fn replace(mut text: String, pairs: &[[String; 2]], file: &str) -> Result<String, CaseFault> {
    for [old, new] in pairs {
        if old.is_empty() || !text.contains(old) {
            return Err(unfit(format!("{file} has no \"{old}\" to replace")));
        }
        text = text.replace(old, new);
    }
    Ok(text)
}

/// Adds lines to a track, before its `endtrack`.
fn add_to_track(text: &mut String, track: &str, lines: &[String]) -> Result<(), CaseFault> {
    let track_name = regex::escape(track);
    let pattern =
        format!(r"(?ims)^[^\S\n]*node\s+\S+\s+\S+\s+{track_name}\s+track\b.*?^([^\S\n]*endtrack\b)");
    let place = Regex::new(&pattern)?
        .captures(text)
        .and_then(|found| found.get(1))
        .map(|end| end.start());
    let Some(place) = place else {
        return Err(unfit(format!(
            "there is no track {track} in the scenery itself (track_events)"
        )));
    };
    let lines: String = lines.iter().map(|line| format!("{line}\n")).collect();
    text.insert_str(place, &lines);
    Ok(())
}

/// Puts the values into their places, `{{name}}`. Places in `later` are left for the next time.
fn fill(text: &str, values: &BTreeMap<String, String>, later: &[&str]) -> Result<String, CaseFault> {
    let mut missing = None;
    let filled = Regex::new(r"\{\{(\w+)\}\}")?.replace_all(text, |found: &Captures<'_>| {
        let (whole, name) = (&found[0], &found[1]);
        match values.get(name) {
            _ if later.contains(&name) => whole.to_owned(),
            Some(value) => value.clone(),
            None => {
                missing.get_or_insert_with(|| name.to_owned());
                String::new()
            }
        }
    });
    match missing {
        Some(name) => Err(unfit(format!(
            "the fragment has a place {{{{{name}}}}}, and the case nothing to put there"
        ))),
        None => Ok(filled.into_owned()),
    }
}

/// The folder and the name of a path with `/` or `\`.
fn split_path(path: &str) -> (&str, &str) {
    path.rfind(['/', '\\'])
        .map_or(("", path), |at| (&path[..at], &path[at + 1..]))
}

/// A path of a case has to stay in the folder of the game.
fn inside(path: &str) -> Result<&str, CaseFault> {
    let bad = path.starts_with(['/', '\\'])
        || path.contains(':')
        || path.split(['/', '\\']).any(|part| part == "..");
    if bad {
        Err(unfit(format!("{path} leads out of the folder of the game")))
    } else {
        Ok(path)
    }
}

impl Case {
    /// Makes the scenery of the case with this name (that of its file). `game` gives the texts of the game's files, `beside` those
    /// which lie beside the case.
    ///
    /// Its launchers, events and settings go before `FirstInit`, for read after it they would never work; its trains go after it,
    /// for before it they would stand on tracks which aren't joined yet.
    pub fn scenery(
        &self,
        name: &str,
        game: GameFiles<'_>,
        beside: CaseFiles<'_>,
    ) -> Result<CaseScenery, CaseFault> {
        let read = |path: String| {
            inside(&path)?;
            game(&path).ok_or_else(|| unfit(format!("the game has no {path}")))
        };
        let own = |part: &str| format!("autotest_{name}{part}");
        let base = &self.base_scenery;
        let mut text = read(format!("scenery/{base}"))?;
        if self.strip_trainsets {
            text = split_trainsets(&text).0;
        }
        if let Some(time) = &self.time {
            let start = Regex::new(r"(?im)^(\s*time\s+)\d{1,2}:\d{2}")?;
            text = start
                .replace(&text, |found: &Captures<'_>| format!("{}{time}", &found[1]))
                .into_owned();
        }
        if let Some(friction) = self.track_friction {
            let track = r"(?im)^(\s*node\s+\S+\s+\S+\s+\S+\s+track\s+\S+\s+\S+\s+\S+\s+)[-\d.]+";
            let set = |found: &Captures<'_>| format!("{}{friction}", &found[1]);
            text = Regex::new(track)?.replace_all(&text, set).into_owned();
        }
        for (track, lines) in &self.track_events {
            add_to_track(&mut text, track, lines.all())?;
        }
        text = replace(text, &self.replace, base)?;

        let mut files = BTreeMap::new();
        let vehicle = self.vehicle_name(name);
        let mut names = BTreeMap::from([
            ("vehicle".to_owned(), vehicle.clone()),
            ("timetable".to_owned(), own("")),
            ("script".to_owned(), own(".lua")),
        ]);
        for variant in &self.vehicle_variants {
            let file = own(&format!("_{}", variant.name));
            names.insert(format!("variant_{}", variant.name), file.clone());
            let (folder, model) = split_path(&variant.from);
            let source =
                |given: &Option<String>, ending| given.clone().unwrap_or(format!("{}{ending}", variant.from));
            let fiz = source(&variant.fiz_from, ".fiz");
            let text = replace(read(format!("dynamic/{fiz}"))?, &variant.replace, &fiz)?;
            files.insert(format!("dynamic/{folder}/{file}.fiz"), text);
            let mmd = source(&variant.mmd_from, ".mmd");
            let text = replace(read(format!("dynamic/{mmd}"))?, &variant.mmd_replace, &mmd)?;
            // the game hands the definition its own name, by which some find their model: the copy has the first one's
            files.insert(
                format!("dynamic/{folder}/{file}.mmd"),
                text.replace("(p2)", model),
            );
        }
        for variant in &self.file_variants {
            let (folder, file) = split_path(&variant.from);
            let ending = file.rfind('.').map_or("", |dot| &file[dot..]);
            let path = format!("{folder}/{}{ending}", own(&format!("_{}", variant.name)));
            // a scenery names a file without its topmost folder
            let named = path
                .split_once(['/', '\\'])
                .map_or(path.as_str(), |(_, rest)| rest)
                .replace('/', "\\");
            names.insert(format!("file_{}", variant.name), named);
            let text = replace(read(variant.from.clone())?, &variant.replace, &variant.from)?;
            files.insert(path, text);
        }

        let mut fragment = String::new();
        if self.fragment.is_some() {
            let text = beside
                .fragment
                .ok_or_else(|| unfit("the text of the fragment is missing".to_owned()))?;
            // the values first: they may have the names of the case in them
            let values = self
                .vars
                .iter()
                .map(|(key, value)| (key.clone(), value.text()))
                .collect();
            let later: Vec<&str> = names.keys().map(String::as_str).collect();
            fragment = fill(&fill(text, &values, &later)?, &names, &[])?;
        }
        let (before, trains) = split_trainsets(&fragment);
        let mut config = format!("config\ntest.vehicle {vehicle}\n");
        for line in &self.test_config {
            config.push_str(line);
            config.push('\n');
        }
        let before = format!("\n// ---- autotest: {name} ----\n{config}endconfig\n{before}\n");
        match Regex::new(r"(?im)^[^\S\n]*firstinit\b")?
            .find(&text)
            .map(|found| found.start())
        {
            Some(place) => text.insert_str(place, &before),
            None => text.push_str(&before),
        }
        text.push_str(&format!("\n// ---- autotest: {name} ----\n{trains}\n"));
        let scenery = own(".scn");
        files.insert(format!("scenery/{scenery}"), text);
        if self.timetable.is_some() {
            let text = beside
                .timetable
                .ok_or_else(|| unfit("the text of the timetable is missing".to_owned()))?;
            files.insert(format!("scenery/{}", own(".txt")), text.to_owned());
        }
        if self.script.is_some() {
            let text = beside
                .script
                .ok_or_else(|| unfit("the text of the script is missing".to_owned()))?;
            files.insert(format!("scenery/{}", own(".lua")), text.to_owned());
        }
        for path in files.keys() {
            inside(path)?;
        }
        Ok(CaseScenery { scenery, files })
    }
}
