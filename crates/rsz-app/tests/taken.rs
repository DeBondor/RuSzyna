// SPDX-License-Identifier: MPL-2.0
//! Whatever a player can put on a key, and every sound a vehicle can bring, has somebody who takes it. A match with `_ => {}` hides what
//! was forgotten, so the names are looked for in the sources.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use rsz_input::{Action, Response, Target};

/// The sources of a folder of the workspace, one after the other, without the tests in them.
fn sources(folder: &str) -> String {
    fn add(path: &Path, all: &mut String) {
        let mut inside: Vec<PathBuf> = std::fs::read_dir(path)
            .expect("the sources")
            .flatten()
            .map(|entry| entry.path())
            .collect();
        inside.sort();
        for path in inside {
            if path.is_dir() {
                add(&path, all);
            } else if path.extension().is_some_and(|end| end == "rs") {
                let text = std::fs::read_to_string(&path).expect("a source");
                all.push_str(text.split("#[cfg(test)]\nmod tests").next().unwrap_or_default());
            }
        }
    }
    let mut all = String::new();
    add(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(folder),
        &mut all,
    );
    all.replace("\r\n", "\n")
}

/// The words of a text which begin with a prefix, without it.
fn named(text: &str, prefix: &str) -> BTreeSet<String> {
    let word = |at: usize| {
        let rest = &text[at + prefix.len()..];
        let end = rest.find(|c: char| !c.is_alphanumeric()).unwrap_or(rest.len());
        rest[..end].to_owned()
    };
    text.match_indices(prefix).map(|(at, _)| word(at)).collect()
}

#[test]
fn every_action_the_player_can_put_on_a_key_is_taken() {
    let game = sources("rsz-app/src");
    let commands = named(&game, "Command::");
    let actions = named(&game, "PlayerAction::");
    let mut idle = Vec::new();
    for action in Action::all().filter(|action| action.takes_keys() && !action.is_for_debugging()) {
        let is_taken = match action {
            Action::Command(command) if command.info().target == Target::Vehicle => {
                rsz_cab::is_handled(command)
            }
            // the directions come as one movement, which has two numbers
            Action::Command(command) if command.info().response == Response::Hold => {
                let name = format!("{command:?}");
                let axis = if name.ends_with("Up") || name.ends_with("Down") {
                    "MoveVertical"
                } else {
                    "MoveHorizontal"
                };
                commands.contains(axis)
            }
            Action::Command(command) => commands.contains(&format!("{command:?}")),
            Action::Player(action) => {
                let name = format!("{action:?}");
                action.scenery_event().is_some()
                    || name.starts_with("Walk") && actions.contains("Walk")
                    // `rsz-input` shows and hides the cursor by itself
                    || name == "ToggleCursor"
                    || actions.contains(&name)
            }
        };
        if !is_taken {
            idle.push(action.name());
        }
    }
    assert!(idle.is_empty(), "nobody takes {idle:?}");
}

/// The names in a table of a macro: the first word of each line with a key in quotation marks.
fn rows(text: &str, table: &str) -> Vec<String> {
    let at = text.find(table).expect("the table");
    let lines = text[at..]
        .lines()
        .skip(1)
        .take_while(|line| !line.starts_with('}'));
    let row = |line: &str| {
        let line = line.trim();
        let is_row = line.contains(":\"") && !line.starts_with("//");
        is_row.then(|| line.split(' ').next().unwrap_or_default().to_owned())
    };
    lines.filter_map(row).collect()
}

#[test]
fn every_sound_of_vehicles_and_cabs_is_played_by_somebody() {
    let definitions = sources("rsz-vehicle-def/src");
    let (game, cab) = (sources("rsz-app/src"), sources("rsz-cab/src"));
    let mut played = named(&game, "SoundSlot::");
    // the rules of the trains and of the cab use short names
    played.extend(named(&sources("rsz-app/src/sound/trains"), "S::"));
    played.extend(named(&cab, "SoundSlot::"));
    let slots = rows(&definitions, "\nslots! {");
    assert!(slots.len() > 80, "{}", slots.len());
    let idle: Vec<_> = slots.iter().filter(|slot| !played.contains(*slot)).collect();
    assert!(idle.is_empty(), "nobody plays {idle:?}");

    let played = named(&cab, "CabSound::");
    let sounds = rows(&definitions, "\ncab_sounds! {");
    assert!(sounds.len() > 25, "{}", sounds.len());
    let idle: Vec<_> = sounds.iter().filter(|sound| !played.contains(*sound)).collect();
    assert!(idle.is_empty(), "nobody plays {idle:?}");
}
