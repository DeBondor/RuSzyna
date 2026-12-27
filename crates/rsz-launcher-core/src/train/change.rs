// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): launcher/scenery_list.cpp
//! A scenario with another train in the place of one of its own.
//!
//! The whole text of the scenario is written with only that trainset changed, so both RuSzyna and the original read it as any
//! other. A trainset which stands in a file the scenario includes is changed by putting the text of that file in the place of
//! its `include`, which the game reads the same way.

use std::fmt::Write;

use rsz_text::{decode, encode_1250};
use serde::{Deserialize, Serialize};

use super::{Car, Coupling};
use crate::library::Train;
use crate::text::{Result, say};

/// Which trainset of a scenario is changed.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrainPlace {
    /// Its file, from the folder `scenery/`.
    pub file: String,
    /// Its first and its last line.
    pub lines: (u32, u32),
}

/// One word of a scenery: without anything which would end it.
pub(super) fn word(text: &str) -> String {
    let end = |letter: char| letter.is_whitespace() || letter.is_control() || matches!(letter, ';' | '"');
    let mut word: String = text
        .trim()
        .chars()
        .map(|letter| if end(letter) { '_' } else { letter })
        .collect();
    // two slashes begin a comment
    while word.contains("//") {
        word = word.replace("//", "/");
    }
    if word.is_empty() { "none".to_owned() } else { word }
}

/// The text of a trainset for a scenery: the given train with these vehicles.
pub fn train_text(train: &Train, cars: &[Car]) -> String {
    let mut text = String::new();
    let limit = train.speed_limit.map(|limit| limit.to_string());
    let name = train.timetable.as_deref().or(limit.as_deref()).unwrap_or("none");
    // writing to a String can't fail
    let _ = write!(
        text,
        "trainset {} {} {} {}",
        word(name),
        word(&train.track),
        train.offset,
        train.velocity
    );
    text.push_str(if train.reversed { " reversed\n" } else { "\n" });
    for (place, car) in cars.iter().enumerate() {
        // nothing stands behind the last one, and only then it carries the signals of the end
        let coupling = if place + 1 == cars.len() { 0 } else { car.coupling };
        let kinds = coupling & !Coupling::PERMANENT;
        let coupling = if coupling & Coupling::PERMANENT != 0 && kinds != 0 {
            format!("-{kinds}")
        } else {
            coupling.to_string()
        };
        let parameters = car.settings().text();
        let dot = if parameters.is_empty() { "" } else { "." };
        let gap = if car.turned {
            "-1".to_owned()
        } else {
            car.gap.to_string()
        };
        let _ = write!(
            text,
            "node -1 0 {} dynamic {} {} {} {gap} {} {coupling}{dot}{}",
            word(&car.name),
            word(&car.folder),
            word(car.skin.as_deref().unwrap_or("none")),
            word(&car.model),
            word(car.crew.word()),
            if parameters.is_empty() {
                String::new()
            } else {
                word(&parameters)
            },
        );
        match &car.load {
            Some(load) if load.count > 0 => {
                let _ = write!(text, " {} {}", load.count, word(&load.kind));
            }
            _ => text.push_str(" 0"),
        }
        if let Some(destination) = &car.destination {
            let _ = write!(text, " destination {}", word(destination));
        }
        text.push_str(" enddynamic\n");
    }
    text.push_str("endtrainset\n");
    text
}

/// The scenario with the text of a trainset in the place of the one at `place`. `include` is the content of the file the
/// trainset is in, if that isn't the scenario itself.
pub fn with_train(
    scenario: &[u8],
    own_file: &str,
    place: &TrainPlace,
    include: Option<&[u8]>,
    train: &str,
) -> Result<Vec<u8>> {
    let lost = || say!("train.place_lost", file = &place.file, line = place.lines.0);
    let text = decode(scenario);
    let changed = if place.file.eq_ignore_ascii_case(own_file) {
        replace_lines(&text, place.lines, train).ok_or_else(lost)?
    } else {
        let included = decode(include.ok_or_else(lost)?);
        let included = replace_lines(&included, place.lines, train).ok_or_else(lost)?;
        let (from, to) = find_include(&text, &place.file).ok_or_else(lost)?;
        let (before, after) = (
            text.get(..from).unwrap_or_default(),
            text.get(to..).unwrap_or_default(),
        );
        format!("{before}\n{included}\n{after}")
    };
    Ok(encode_1250(&changed))
}

/// Puts a text in the place of a trainset, from the word `trainset` in the first line to `endtrainset` in the last one.
fn replace_lines(text: &str, (first, last): (u32, u32), train: &str) -> Option<String> {
    let start_of = |line: u32| match line {
        0 => None,
        1 => Some(0),
        _ => text
            .match_indices('\n')
            .nth(line as usize - 2)
            .map(|(at, _)| at + 1),
    };
    let (from, last_line) = (start_of(first)?, start_of(last)?);
    let line = text.get(from..)?.lines().next()?;
    let from = from + find_word(line, "trainset")?;
    let line = text.get(last_line..)?.lines().next()?;
    // a trainset without its end goes up to the line of the next thing
    let to = last_line + find_word(line, "endtrainset").map_or(0, |at| at + "endtrainset".len());
    if to < from {
        return None;
    }
    // the marks inside, as the description, stay
    let old = text.get(from..to)?;
    let marks: Vec<&str> = old
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("//$"))
        .collect();
    let mut new = train.to_owned();
    if let (false, Some(end)) = (marks.is_empty(), new.find('\n')) {
        new.insert_str(end + 1, &(marks.join("\n") + "\n"));
    }
    Some(format!("{}{new}{}", text.get(..from)?, text.get(to..)?))
}

/// The first place a word stands by itself, in any case, outside of a comment.
fn find_word(line: &str, word: &str) -> Option<usize> {
    let line = line.split("//").next().unwrap_or_default();
    let is_end = |letter: Option<char>| letter.is_none_or(|letter| letter.is_whitespace() || letter == ';');
    let lower = line.to_ascii_lowercase();
    let mut places = lower.match_indices(word);
    places
        .find(|(at, _)| {
            is_end(lower.get(..*at).and_then(|before| before.chars().next_back()))
                && is_end(
                    lower
                        .get(at + word.len()..)
                        .and_then(|after| after.chars().next()),
                )
        })
        .map(|(at, _)| at)
}

/// From where to where `include <file> end` stands.
fn find_include(text: &str, file: &str) -> Option<(usize, usize)> {
    let same = |name: &str| {
        name.replace('\\', "/")
            .eq_ignore_ascii_case(&file.replace('\\', "/"))
    };
    let mut words: Vec<(usize, &str)> = Vec::new();
    let mut at = 0;
    for line in text.split_inclusive('\n') {
        let content = line.split("//").next().unwrap_or_default();
        let mut from = 0;
        for piece in content.split(|letter: char| letter.is_whitespace() || letter == ';') {
            if !piece.is_empty() {
                words.push((at + from, piece));
                if let [.., (start, include), (_, name), (last, end)] = words[..]
                    && include.eq_ignore_ascii_case("include")
                    && end.eq_ignore_ascii_case("end")
                    && same(name)
                {
                    return Some((start, last + end.len()));
                }
            }
            from += piece.len() + 1;
        }
        at += line.len();
    }
    None
}
