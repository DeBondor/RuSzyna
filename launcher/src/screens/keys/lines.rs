// SPDX-License-Identifier: MPL-2.0
//! What the list of the keys shows: which actions fit, under which headings, and who else wants the same key.

use rsz_input::Chord;
use rsz_launcher_core::settings::keys::{KeyCollision, KeyRow, Keys};
use rsz_launcher_core::text::{Message, plain};

/// A line of the list.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    /// What the actions below belong to.
    Heading(Message),
    /// An action, by its place among all of them.
    Action(usize),
}

/// What is looked for.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Wanted {
    /// Words of the name, of what it belongs to, of its help or of its keys.
    pub typed: String,
    /// Only what this key does.
    pub key: Option<Chord>,
    /// Only what wants a key somebody else has, too.
    pub clashes: bool,
}

/// All an action is found by, folded for searching.
pub fn words(row: &KeyRow) -> String {
    let mut all = String::new();
    let messages = [&row.group, &row.name, &row.help];
    let messages = messages.into_iter().chain(row.keys.iter().map(|key| &key.label));
    for message in messages {
        for text in [&message.pl, &message.en] {
            all.push_str(&plain(text));
            all.push(' ');
        }
    }
    all
}

/// The lines for what is wanted. `words` are those of the rows, in their order.
pub fn lines(keys: &Keys, words: &[String], wanted: &Wanted) -> Vec<Line> {
    let typed = plain(&wanted.typed);
    let typed: Vec<&str> = typed.split_whitespace().collect();
    let key = wanted.key.map(|key| key.to_string());
    let mut lines = Vec::new();
    let mut group: Option<&Message> = None;
    for (place, row) in keys.rows.iter().enumerate() {
        let all = words.get(place).map_or("", String::as_str);
        let fits = typed.iter().all(|word| all.contains(word))
            && key
                .as_ref()
                .is_none_or(|key| row.keys.iter().any(|own| own.chord == *key))
            && (!wanted.clashes || row.keys.iter().any(|own| clash(keys, &own.chord).is_some()));
        if !fits {
            continue;
        }
        if group != Some(&row.group) {
            group = Some(&row.group);
            lines.push(Line::Heading(row.group.clone()));
        }
        lines.push(Line::Action(place));
    }
    lines
}

/// Several who want this key.
pub fn clash<'k>(keys: &'k Keys, chord: &str) -> Option<&'k KeyCollision> {
    keys.collisions
        .iter()
        .find(|collision| collision.key.chord == chord)
}

/// How an action fares whose key others want.
#[derive(Clone, Debug, PartialEq)]
pub enum Fate<'k> {
    /// The key does this one, and not the others.
    Wins(&'k KeyCollision),
    /// The key does the last one named instead.
    Loses(&'k KeyCollision, &'k Message),
}

/// How an action fares with the first of its keys which others want, too.
pub fn fate<'k>(keys: &'k Keys, row: &KeyRow) -> Option<Fate<'k>> {
    let clashes = row.keys.iter().filter_map(|key| clash(keys, &key.chord));
    let mut won = None;
    for collision in clashes {
        let last = collision.actions.last()?;
        // where it loses matters more: there the player presses in vain
        if *last != row.name {
            return Some(Fate::Loses(collision, last));
        }
        won = won.or(Some(Fate::Wins(collision)));
    }
    won
}

/// How many keys of an action stand in its row, so that they leave room for its name.
pub fn fitting(labels: &[&str], room: usize) -> usize {
    let mut taken = 0;
    let fit = labels.iter().take_while(|label| {
        taken += label.chars().count() + 2;
        taken <= room
    });
    fit.count().max(labels.len().min(1))
}

#[cfg(test)]
mod tests {
    use rsz_input::Key;
    use rsz_launcher_core::settings::keys::KeyLabel;

    use super::*;

    fn message(pl: &str, en: &str) -> Message {
        Message {
            pl: pl.to_owned(),
            en: en.to_owned(),
            ..Message::plain("")
        }
    }

    fn key(chord: &str) -> KeyLabel {
        KeyLabel {
            chord: chord.to_owned(),
            label: Message::plain(chord.to_uppercase()),
        }
    }

    fn row(group: &str, pl: &str, keys: &[&str]) -> KeyRow {
        KeyRow {
            action: pl.to_owned(),
            group: Message::plain(group),
            name: message(pl, "Something"),
            help: Message::plain(""),
            keys: keys.iter().map(|chord| key(chord)).collect(),
            changed: false,
        }
    }

    fn some() -> (Keys, Vec<String>) {
        let rows = vec![
            row("Jazda", "Nastawnik wyżej", &["num_+"]),
            row("Jazda", "Syrena", &["a", "b"]),
            row("Światła", "Reflektor", &["b"]),
        ];
        let collisions = vec![KeyCollision {
            key: key("b"),
            actions: vec![rows[1].name.clone(), rows[2].name.clone()],
        }];
        let words = rows.iter().map(words).collect();
        let keys = Keys {
            layout: String::new(),
            layouts: Vec::new(),
            rows,
            collisions,
            mouse_sensitivity: 1.0,
            mouse_inverted: false,
        };
        (keys, words)
    }

    fn places(lines: &[Line]) -> Vec<usize> {
        let of = |line: &Line| match line {
            Line::Action(place) => Some(*place),
            Line::Heading(_) => None,
        };
        lines.iter().filter_map(of).collect()
    }

    #[test]
    fn each_group_has_one_heading() {
        let (keys, words) = some();
        let lines = lines(&keys, &words, &Wanted::default());
        assert_eq!(lines.len(), 5);
        assert_eq!(lines[0], Line::Heading(Message::plain("Jazda")));
        assert_eq!(lines[3], Line::Heading(Message::plain("Światła")));
        assert_eq!(places(&lines), [0, 1, 2]);
    }

    #[test]
    fn actions_are_found_by_words_and_by_keys() {
        let (keys, words) = some();
        let found = |typed: &str| {
            let typed = typed.to_owned();
            places(&lines(
                &keys,
                &words,
                &Wanted {
                    typed,
                    ..Wanted::default()
                },
            ))
        };
        assert_eq!(found("wyzej"), [0], "without the marks of letters");
        assert_eq!(found("jazda syrena"), [1]);
        assert_eq!(found("num_+"), [0]);
        assert_eq!(found("nothing"), Vec::<usize>::new());
        let of_key = |key| {
            let key = Some(Chord::plain(key));
            places(&lines(
                &keys,
                &words,
                &Wanted {
                    key,
                    ..Wanted::default()
                },
            ))
        };
        assert_eq!(of_key(Key::B), [1, 2]);
        assert_eq!(of_key(Key::C), Vec::<usize>::new());
        let clashes = Wanted {
            clashes: true,
            ..Wanted::default()
        };
        assert_eq!(places(&lines(&keys, &words, &clashes)), [1, 2]);
    }

    #[test]
    fn the_last_one_has_the_key() {
        let (keys, _) = some();
        assert_eq!(fate(&keys, &keys.rows[0]), None);
        assert!(matches!(fate(&keys, &keys.rows[1]), Some(Fate::Loses(_, last)) if last.pl == "Reflektor"));
        assert!(matches!(fate(&keys, &keys.rows[2]), Some(Fate::Wins(_))));
    }

    #[test]
    fn keys_leave_room_for_the_name() {
        assert_eq!(fitting(&[], 26), 0);
        assert_eq!(fitting(&["F4"], 26), 1);
        assert_eq!(fitting(&["Num +", "Kółko myszy"], 26), 2);
        assert_eq!(fitting(&["Shift + Num +", "Shift + Kółko myszy w górę"], 26), 1);
        assert_eq!(fitting(&["Ctrl + Shift + Alt + Page Down and more"], 26), 1);
    }
}
