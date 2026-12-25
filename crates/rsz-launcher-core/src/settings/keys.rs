// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): launcher/keymapper.cpp
//! The keys, for a screen on which the player changes them. What they are and how they collide is the business of
//! `rsz-input`; its file `keys.toml` is written here.

use std::str::FromStr;

use rsz_input::{Action, Chord, Context, InputConfig, KeyLayout, OnConflict};
use rsz_vfs::UserDir;
use serde::{Deserialize, Serialize};

use crate::store::read_text;
use crate::text::{Failure, Level, Message, Notice, Result, plain, say};

/// The file of the keys.
const FILE: &str = "keys.toml";

/// Whether the player sits at the controls or walks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Place {
    /// At the controls.
    #[default]
    Driving,
    /// On foot.
    Walking,
}

impl From<Place> for Context {
    fn from(place: Place) -> Self {
        match place {
            Place::Driving => Context::Driving,
            Place::Walking => Context::Walking,
        }
    }
}

/// A key or a combination of keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyLabel {
    /// As the file has it: `ctrl+shift+a`.
    pub chord: String,
    /// As the player reads it.
    pub label: Message,
}

/// Something a key can do, with its keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyRow {
    /// What to change it by.
    pub action: String,
    /// What it belongs to.
    pub group: Message,
    /// What it is called.
    pub name: Message,
    /// What it does.
    pub help: Message,
    /// Its keys.
    pub keys: Vec<KeyLabel>,
    /// They aren't those of the layout.
    pub changed: bool,
}

/// Several things on the same keys.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeyCollision {
    /// The keys.
    pub key: KeyLabel,
    /// What they are to do, the last one being what they do.
    pub actions: Vec<Message>,
}

/// A set of keys to begin with.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Layout {
    /// What to choose it by.
    pub id: String,
    /// What it is called.
    pub name: Message,
    /// Whom it is for.
    pub help: Message,
}

/// Everything about the keys, for a screen.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Keys {
    /// The layout the keys began with.
    pub layout: String,
    /// The layouts there are.
    pub layouts: Vec<Layout>,
    /// The actions, by what they belong to.
    pub rows: Vec<KeyRow>,
    /// Keys wanted by several.
    pub collisions: Vec<KeyCollision>,
    /// How fast the mouse turns the view, 1 being usual.
    pub mouse_sensitivity: f64,
    /// Moving the mouse away looks down.
    pub mouse_inverted: bool,
}

fn both(of: impl Fn(rsz_input::Language) -> String, key: &str) -> Message {
    Message {
        key: key.to_owned(),
        pl: of(rsz_input::Language::Polish),
        en: of(rsz_input::Language::English),
    }
}

fn label(chord: Chord) -> KeyLabel {
    KeyLabel {
        chord: chord.to_string(),
        label: both(|language| chord.label(language), "key"),
    }
}

pub(crate) fn name(action: Action) -> Message {
    both(
        |language| action.text(language).name.to_owned(),
        &action.text_key(),
    )
}

/// Reads the keys from the player's folder, with a word on each entry which is wrong.
pub fn load(dir: &UserDir) -> Result<(InputConfig, Vec<Notice>)> {
    let Some(text) = read_text(dir, FILE)? else {
        return Ok((InputConfig::default(), Vec::new()));
    };
    let (config, warnings) = InputConfig::from_toml(&text);
    let notices = warnings.iter().map(|warning| Notice {
        level: Level::Warning,
        message: say!("settings.ini_warning", file = FILE, reason = warning.to_string()),
    });
    Ok((config, notices.collect()))
}

/// Writes the keys into the player's folder. Comments the player has put into the file stay.
pub fn save(dir: &UserDir, config: &InputConfig) -> Result<()> {
    let old = read_text(dir, FILE)?;
    let text = match old.map(|old| config.update_toml(&old)) {
        Some(Ok(text)) => text,
        // a file which can't be changed is kept beside the new one
        Some(Err(_)) => {
            let old = dir.read(FILE, u64::MAX)?;
            dir.write(&format!("{FILE}.damaged"), &old)?;
            config.to_toml()
        }
        None => config.to_toml(),
    };
    Ok(dir.write(FILE, text.as_bytes())?)
}

/// The keys of a place, for a screen. With a search only the actions whose names have all of its words.
pub fn keys(config: &InputConfig, place: Place, search: &str) -> Keys {
    let context = Context::from(place);
    let map = config.keys(context);
    let usual = config.layout().keys(context);
    let search = plain(search);
    let mut actions: Vec<Action> = Action::all()
        .filter(|action| map.check(*action).is_ok() && !action.is_for_debugging())
        .collect();
    actions.sort_by_key(|action| action.group());
    let rows = actions.into_iter().map(|action| KeyRow {
        action: action.name().to_owned(),
        group: both(|language| action.group().text(language).to_owned(), "key.group"),
        name: name(action),
        help: both(
            |language| action.text(language).description.to_owned(),
            "key.help",
        ),
        keys: map.chords(action).iter().map(|chord| label(*chord)).collect(),
        changed: map.chords(action) != usual.chords(action),
    });
    let fits = |row: &KeyRow| {
        let keys = row
            .keys
            .iter()
            .map(|key| format!("{} {} {}", key.chord, key.label.pl, key.label.en));
        let keys: Vec<String> = keys.collect();
        let all = [&row.action, &row.name.pl, &row.name.en, &keys.join(" ")]
            .map(|text| plain(text))
            .join(" ");
        search.split_whitespace().all(|word| all.contains(word))
    };
    let rows = rows.filter(fits).collect();
    let collisions = map.conflicts().into_iter().map(|conflict| KeyCollision {
        key: label(conflict.chord),
        actions: conflict.actions.iter().map(|action| name(*action)).collect(),
    });
    Keys {
        layout: config.layout().name().to_owned(),
        layouts: LAYOUTS
            .iter()
            .map(|layout| Layout {
                id: layout.name().to_owned(),
                name: both(|language| layout.text(language).name.to_owned(), "key.layout"),
                help: both(
                    |language| layout.text(language).description.to_owned(),
                    "key.layout.help",
                ),
            })
            .collect(),
        rows,
        collisions: collisions.collect(),
        mouse_sensitivity: config.mouse.sensitivity,
        mouse_inverted: config.mouse.invert_y,
    }
}

const LAYOUTS: [KeyLayout; 2] = [KeyLayout::Standard, KeyLayout::Laptop];

/// A change of the keys.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "change", rename_all = "snake_case", deny_unknown_fields)]
pub enum KeyChange {
    /// Another key for an action. Without `take` nothing happens when the key does something already.
    Add {
        /// The action.
        action: String,
        /// The key.
        chord: String,
        /// Whether to take the key from whatever has it.
        #[serde(default)]
        take: bool,
    },
    /// An action loses one of its keys.
    Remove {
        /// The action.
        action: String,
        /// The key.
        chord: String,
    },
    /// An action gets the keys of the layout again.
    Reset {
        /// The action.
        action: String,
    },
    /// All keys become those of a layout.
    Layout {
        /// The layout.
        layout: String,
    },
    /// How the mouse turns the view.
    Mouse {
        /// How fast, 1 being usual.
        sensitivity: f64,
        /// Moving the mouse away looks down.
        inverted: bool,
    },
}

/// Makes a change.
pub fn change(config: &mut InputConfig, place: Place, change: &KeyChange) -> Result<()> {
    let context = Context::from(place);
    let action_of = |name: &str| Action::from_name(name).ok_or_else(|| say!("keys.no_action", action = name));
    let chord_of = |text: &str| Chord::from_str(text).map_err(|_| say!("keys.no_key", key = text));
    let refused = |action: Action| move |_| Failure::from(say!("keys.not_here", action = name(action)));
    match change {
        KeyChange::Add { action, chord, take } => {
            let (action, chord) = (action_of(action)?, chord_of(chord)?);
            let on = if *take {
                OnConflict::Take
            } else {
                OnConflict::Refuse
            };
            let others = config
                .keys_mut(context)
                .add(action, chord, on)
                .map_err(refused(action))?;
            if let (false, Some(other)) = (*take, others.first()) {
                return Err(say!("keys.taken", key = label(chord).label, action = name(*other)).into());
            }
        }
        KeyChange::Remove { action, chord } => {
            config
                .keys_mut(context)
                .remove(action_of(action)?, chord_of(chord)?);
        }
        KeyChange::Reset { action } => {
            let action = action_of(action)?;
            let usual = config.layout().keys(context);
            config
                .keys_mut(context)
                .set(action, usual.chords(action))
                .map_err(refused(action))?;
        }
        KeyChange::Layout { layout } => {
            let layout =
                KeyLayout::from_name(layout).ok_or_else(|| say!("keys.no_layout", layout = layout))?;
            config.set_layout(layout);
        }
        KeyChange::Mouse {
            sensitivity,
            inverted,
        } => {
            if sensitivity.is_finite() {
                config.mouse.sensitivity = sensitivity.clamp(0.05, 20.0);
            }
            config.mouse.invert_y = *inverted;
        }
    }
    Ok(())
}
