// SPDX-License-Identifier: MPL-2.0
//! Writing settings into a file the player has written in, without touching what still holds.

use super::{InputConfig, write};
use crate::action::{Action, Context};
use crate::key::Chord;
use toml_edit::{Array, DocumentMut, Item, Table, TableLike, Value};

/// Why a settings file can't be changed. [`InputConfig::to_toml`] makes a new one, without anything the old one had.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpdateError {
    /// The file isn't TOML, so there is no telling what belongs where.
    #[error("the file can't be changed while it has a fault: {0}")]
    Broken(String),
    /// Something in the file keeps the settings from being read back.
    #[error("the file has something in it which gets in the way of the settings")]
    InTheWay,
}

/// The parts of the file other than the keys.
const SECTIONS: [&str; 10] = [
    "layout",
    "mouse",
    "cab_controls",
    "pad",
    "desk",
    "head_tracking",
    "motion",
    "card",
    "keyboard",
    "programs",
];

pub(super) fn update(config: &InputConfig, file: &str) -> Result<String, UpdateError> {
    let broken = |error: toml_edit::TomlError| UpdateError::Broken(error.message().to_owned());
    let mut document: DocumentMut = file.parse().map_err(broken)?;
    let (before, _) = InputConfig::from_toml(file);
    if before == *config {
        return Ok(file.to_owned());
    }
    // what a new file would have, and the same with all that is as usual
    let brief: DocumentMut = write::write(config).parse().map_err(broken)?;
    let whole: DocumentMut = write::sections(config, true)
        .to_string()
        .parse()
        .map_err(broken)?;
    let old: DocumentMut = write::write(&before).parse().map_err(broken)?;
    for section in SECTIONS {
        if same(old.get(section), brief.get(section)) {
            continue;
        }
        merge_entry(
            document.as_table_mut(),
            section,
            brief.get(section),
            whole.get(section),
        );
    }

    // Each round names the actions whose keys come out otherwise. That takes keys away from others, which are named in the
    // next one. An action named has what it should, so this ends.
    for _ in 0..Action::all().count() {
        let text = document.to_string();
        let (now, _) = InputConfig::from_toml(&text);
        if now == *config {
            return Ok(text);
        }
        let mut changed = false;
        for context in Context::ALL {
            let (now, wanted) = (now.keys(context), config.keys(context));
            for action in Action::all().filter(|a| now.chords(*a) != wanted.chords(*a)) {
                set_keys(&mut document, context, action, wanted.chords(action))?;
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    Err(UpdateError::InTheWay)
}

/// Whether two items say the same, however they are written.
fn same(a: Option<&Item>, b: Option<&Item>) -> bool {
    let (a, b) = match (a, b) {
        (None, None) => return true,
        (Some(a), Some(b)) => (a, b),
        _ => return false,
    };
    if let (Some(a), Some(b)) = (a.as_table_like(), b.as_table_like()) {
        return a.len() == b.len() && a.iter().all(|(key, value)| same(Some(value), b.get(key)));
    }
    match (a, b) {
        (Item::Value(a), Item::Value(b)) => same_value(a, b),
        (Item::ArrayOfTables(a), Item::ArrayOfTables(b)) => {
            let tables = a.iter().zip(b.iter());
            a.len() == b.len()
                && tables.into_iter().all(|(a, b)| {
                    a.len() == b.len() && a.iter().all(|(key, value)| same(Some(value), b.get(key)))
                })
        }
        _ => false,
    }
}

fn same_value(a: &Value, b: &Value) -> bool {
    let number = |v: &Value| v.as_float().or_else(|| v.as_integer().map(|i| i as f64));
    match (a, b) {
        (Value::String(a), Value::String(b)) => a.value() == b.value(),
        (Value::Boolean(a), Value::Boolean(b)) => a.value() == b.value(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b.iter()).all(|(a, b)| same_value(a, b))
        }
        (Value::InlineTable(a), Value::InlineTable(b)) => {
            a.len() == b.len()
                && a.iter()
                    .all(|(key, a)| b.get(key).is_some_and(|b| same_value(a, b)))
        }
        _ => number(a).zip(number(b)).is_some_and(|(a, b)| a == b),
    }
}

/// Makes an entry say what `brief` says. Where that says nothing because the setting is as usual, an entry there is gets the
/// value from `whole`, so that the comment beside it stays.
fn merge_entry(table: &mut dyn TableLike, key: &str, brief: Option<&Item>, whole: Option<&Item>) {
    let is_there = table.get(key).is_some_and(|item| !item.is_none());
    let Some(wanted) = brief.or(whole.filter(|_| is_there)) else {
        table.remove(key);
        return;
    };
    if same(table.get(key), Some(wanted)) {
        return;
    }
    let Some(item) = table.get_mut(key).filter(|_| is_there) else {
        table.insert(key, detached(wanted.clone()));
        return;
    };
    if let (Some(old), Some(_)) = (item.as_table_like_mut(), wanted.as_table_like()) {
        let new = brief.and_then(Item::as_table_like);
        let usual = whole.and_then(Item::as_table_like);
        let mut keys: Vec<String> = old.iter().map(|(key, _)| key.to_owned()).collect();
        let named = new.into_iter().flat_map(|new| new.iter());
        let more: Vec<_> = named
            .map(|(key, _)| key.to_owned())
            .filter(|key| !keys.contains(key))
            .collect();
        keys.extend(more);
        for key in keys {
            let (brief, whole) = (new.and_then(|t| t.get(&key)), usual.and_then(|t| t.get(&key)));
            merge_entry(old, &key, brief, whole);
        }
        return;
    }
    replace(item, detached(wanted.clone()));
}

/// Puts another value in the place of one, with the spaces and the comment around it.
fn replace(item: &mut Item, new: Item) {
    let mut new = new;
    if let (Some(old), Some(new)) = (item.as_value(), new.as_value_mut()) {
        *new.decor_mut() = old.decor().clone();
    }
    *item = new;
}

/// An item from another document, without its place there.
fn detached(mut item: Item) -> Item {
    fn detach(table: &mut Table) {
        table.set_position(None);
        for (_, item) in table.iter_mut() {
            detach_item(item);
        }
    }
    fn detach_item(item: &mut Item) {
        match item {
            Item::Table(table) => detach(table),
            Item::ArrayOfTables(tables) => tables.iter_mut().for_each(detach),
            Item::None | Item::Value(_) => {}
        }
    }
    detach_item(&mut item);
    item
}

/// The table of a name, made if there is none.
fn subtable<'a>(
    table: &'a mut dyn TableLike,
    name: &str,
    implicit: bool,
) -> Result<&'a mut dyn TableLike, UpdateError> {
    let item = table.entry(name).or_insert_with(|| {
        let mut new = Table::new();
        // without a line of its own when there are only tables in it
        new.set_implicit(implicit);
        Item::Table(new)
    });
    item.as_table_like_mut().ok_or(UpdateError::InTheWay)
}

fn set_keys(
    document: &mut DocumentMut,
    context: Context,
    action: Action,
    chords: &[Chord],
) -> Result<(), UpdateError> {
    let context = subtable(document.as_table_mut(), context.name(), true)?;
    let keys = subtable(context, "keys", false)?;
    let new = match chords {
        [one] => Value::from(one.to_string()),
        several => Value::Array(several.iter().map(ToString::to_string).collect::<Array>()),
    };
    match keys.get_mut(action.name()) {
        Some(item) => {
            if let Some(array) = item.as_array_mut()
                && change_list(array, chords)
            {
                return Ok(());
            }
            replace(item, Item::Value(new));
        }
        None => {
            keys.insert(action.name(), Item::Value(new));
        }
    }
    Ok(())
}

/// Changes a list of keys in its place, with the comments between them. Returns whether that gave the keys in their order.
fn change_list(array: &mut Array, chords: &[Chord]) -> bool {
    let read = |value: &Value| value.as_str().and_then(|text| text.parse::<Chord>().ok());
    array.retain(|value| read(value).is_some_and(|chord| chords.contains(&chord)));
    let present: Vec<_> = array.iter().filter_map(read).collect();
    for chord in chords.iter().filter(|chord| !present.contains(chord)) {
        array.push(chord.to_string());
    }
    array.iter().filter_map(read).eq(chords.iter().copied())
}

#[cfg(test)]
#[path = "update_tests.rs"]
mod tests;
