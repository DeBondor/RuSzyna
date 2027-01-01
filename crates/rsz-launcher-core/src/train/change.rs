// SPDX-License-Identifier: MPL-2.0
// Ported from MaSzyna (https://github.com/MaSzyna-EU07/maszyna): launcher/scenery_list.cpp
//! A scenario with another train in the place of one of its own.
//!
//! The whole text of the scenario is written with only that trainset changed, so both RuSzyna and the original read it as any
//! other. A trainset which stands in a file the scenario includes is changed by putting the text of that file in the place of
//! its `include`, which the game reads the same way.

use std::fmt::Write;

use rsz_text::{Diagnostics, NoFiles, Reader, decode, encode_1250};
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

/// The tasks of the driver in the text of a trainset, `assignment ... endassignment`, as they are written.
fn tasks_of(old: &str) -> String {
    let diagnostics = Diagnostics::default();
    // the quotes and the comments are those of the game. The include directives in it are of no use here
    let mut reader = Reader::from_text(&NoFiles, "", "", old, &diagnostics).keep_includes();
    let mut tasks = String::new();
    let mut begin = None;
    while let Some(token) = reader.token() {
        // a keyword between quotes counts for the game as well
        let (is_begin, is_end) = (token.text == "assignment", token.text == "endassignment");
        if !is_begin && !is_end {
            continue;
        }
        let read = old.len() - reader.rest().map_or(0, |rest| rest.bytes.len());
        let before = old.get(..read).unwrap_or_default().to_ascii_lowercase();
        match begin {
            None if is_begin => begin = before.rfind("assignment"),
            Some(from) if is_end => {
                let to = before.rfind("endassignment").map(|at| at + "endassignment".len());
                tasks.push_str(to.and_then(|to| old.get(from..to)).unwrap_or_default());
                tasks.push('\n');
                begin = None;
            }
            _ => {}
        }
    }
    tasks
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
    let old = text.get(from..to)?;
    let tasks = tasks_of(old);
    // the marks inside, as the description, stay
    let marks: Vec<&str> = old
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("//$") && !tasks.contains(line))
        .collect();
    let mut new = train.to_owned();
    // the task of the driver stays too, after the vehicles (MaSzyna #1412)
    let end = new.rfind("endtrainset").unwrap_or(new.len());
    new.insert_str(end, &tasks);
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

#[cfg(test)]
mod tests {
    use rsz_scenery::{Assignment, read_header};
    use rsz_text::Diagnostics;

    use super::*;

    /// Of `tests/unit/test_scenario_index.cpp` of MaSzyna: two languages, with a quote mark, more lines than one, and what would be
    /// a keyword outside of the quotes.
    const TASK: &str = "assignment\npl \"Zgłoś \\\"gotowy\\\" do endtrainset\n\n1. [D] Kierunek\" // by the player\n\
                        en \"Report \\\"ready\\\"\"\nendassignment\n";

    fn scenario(before: &str, among: &str, after: &str) -> String {
        format!(
            "trainset none Start 1 0\n{before}node -1 0 Loco dynamic pkp/303e loco.dds 303e 0.0 headdriver 3 0 enddynamic\n{among}\
             node -1 0 Car dynamic pkp/wagon car wagon 0.0 nobody 0 0 enddynamic\n{after}endtrainset\n"
        )
    }

    fn tasks(bytes: &[u8]) -> Vec<Vec<Assignment>> {
        let header = read_header(bytes, "a.scn", &Diagnostics::default());
        header
            .trainsets
            .into_iter()
            .map(|train| train.assignments)
            .collect()
    }

    /// The scenario with other vehicles in its first trainset.
    fn changed(text: &str) -> Vec<u8> {
        let bytes = encode_1250(text);
        let header = read_header(&bytes, "a.scn", &Diagnostics::default());
        let place = TrainPlace {
            file: "a.scn".to_owned(),
            lines: header.trainsets[0].lines,
        };
        let train = train_text(&Train::default(), &[Car::default()]);
        with_train(&bytes, "a.scn", &place, None, &train).unwrap()
    }

    #[test]
    fn the_task_of_the_driver_stays_with_a_changed_train() {
        for text in [
            scenario(TASK, "", ""),
            scenario("", TASK, ""),
            scenario("", "", TASK),
        ] {
            // the one after it has none
            let text = text + &scenario("", "", "");
            let before = tasks(&encode_1250(&text));
            assert_eq!((before.len(), before[0].len(), before[1].len()), (2, 2, 0));
            assert_eq!(before[0][1].text, "Report \"ready\"");
            let written = changed(&text);
            assert_eq!(tasks(&written), before);
            let written = decode(&written).into_owned();
            assert!(
                !written
                    .split("trainset none Start")
                    .next()
                    .unwrap()
                    .contains("Loco"),
                "{written}"
            );
            assert!(written.contains("enddynamic\nassignment\n"), "{written}");
            assert!(written.contains("endassignment\nendtrainset\n"), "{written}");
        }
    }

    #[test]
    fn a_task_which_never_ends_isnt_kept() {
        let text = "trainset none Start 1 0\nassignment\npl \"Text\"\nendtrainset";
        assert_eq!(tasks_of(text), "");
        // a word alone isn't one, nor is one in a comment
        assert_eq!(tasks_of("// assignment a b endassignment\n\"assignment\" x"), "");
        assert_eq!(
            tasks_of("x ASSIGNMENT pl Text EndAssignment y"),
            "ASSIGNMENT pl Text EndAssignment\n"
        );
    }

    #[test]
    fn a_mark_in_the_task_isnt_written_twice() {
        let task = "assignment\npl \"One\n//$o two\"\nendassignment\n";
        let written = decode(&changed(&scenario(task, "//$o The train\n", ""))).into_owned();
        assert_eq!(written.matches("//$o two").count(), 1, "{written}");
        assert_eq!(written.matches("//$o The train").count(), 1, "{written}");
    }
}
